import Foundation
import Observation

#if canImport(AVFoundation) && canImport(Speech)
@preconcurrency import AVFoundation
@preconcurrency import Speech
#endif

/// Represents the current state of voice input (cloud endpoint transcription or on-device dictation).
public enum VoiceInputState: Sendable, Equatable {
    case idle
    case requestingPermission
    case listening(partialTranscript: String)
    case transcribing
    case finished(transcript: String)
    case unavailable(reason: String)

    public var isListening: Bool {
        if case .listening = self { return true }
        return false
    }

    public var isTranscribing: Bool {
        if case .transcribing = self { return true }
        return false
    }

    public var isActive: Bool {
        switch self {
        case .requestingPermission, .listening, .transcribing:
            return true
        case .idle, .finished, .unavailable:
            return false
        }
    }

    public var currentTranscript: String {
        switch self {
        case let .listening(text), let .finished(text):
            return text
        default:
            return ""
        }
    }
}

/// Abstracts permission and recognizer availability checks so unit tests can deterministically
/// exercise denied/unavailable branches without touching system dialogs or hardware.
public struct VoiceInputEnvironment: Sendable {
    public typealias RecognitionEventHandler = @Sendable (_ transcript: String?, _ isFinal: Bool, _ error: NSError?) -> Void
    public typealias SessionCancelHandler = @MainActor @Sendable () -> Void
    public typealias SessionStarter = @MainActor @Sendable (
        _ locale: Locale,
        _ onEvent: @escaping RecognitionEventHandler
    ) throws -> SessionCancelHandler

    public var requestPermissions: @Sendable () async -> Bool
    public var isOnDeviceAvailable: @Sendable (Locale) -> Bool
    /// Optional capture driver override used by unit tests to simulate live/async recognition
    /// callbacks without touching system audio hardware or Speech XPC services.
    public var startSession: SessionStarter?

    public init(
        requestPermissions: @escaping @Sendable () async -> Bool,
        isOnDeviceAvailable: @escaping @Sendable (Locale) -> Bool,
        startSession: SessionStarter? = nil
    ) {
        self.requestPermissions = requestPermissions
        self.isOnDeviceAvailable = isOnDeviceAvailable
        self.startSession = startSession
    }

    public static let live = VoiceInputEnvironment(
        requestPermissions: {
            #if canImport(AVFoundation) && canImport(Speech)
            let speechGranted = await withCheckedContinuation { continuation in
                SFSpeechRecognizer.requestAuthorization { status in
                    continuation.resume(returning: status == .authorized)
                }
            }
            guard speechGranted else { return false }
            return await requestMicrophonePermission()
            #else
            return false
            #endif
        },
        isOnDeviceAvailable: { locale in
            #if canImport(Speech)
            guard let recognizer = SFSpeechRecognizer(locale: locale) else { return false }
            return recognizer.isAvailable && recognizer.supportsOnDeviceRecognition
            #else
            return false
            #endif
        }
    )

    #if canImport(AVFoundation)
    private static func requestMicrophonePermission() async -> Bool {
        #if os(iOS)
        return await AVAudioApplication.requestRecordPermission()
        #else
        return await withCheckedContinuation { continuation in
            AVCaptureDevice.requestAccess(for: .audio) { granted in
                continuation.resume(returning: granted)
            }
        }
        #endif
    }
    #endif
}

/// Unified voice input controller supporting:
/// - `.cloudEndpoint`: microphone-only in-memory WAV capture (`AudioClipRecorder`, zero `Speech`
///   calls) transcribed through the user's configured active AI endpoint (`CloudVoiceTranscribing`).
/// - `.onDevice`: strict on-device `SFSpeechRecognizer` (`requiresOnDeviceRecognition = true`).
///
/// Guarantees:
/// - Strictly isolated inside `HolmKit` (zero references in `HolmWidgetShared` / `HolmWidgetExtension`).
/// - Defaults to `.onDevice` when no `voiceModeProvider` or `cloudTranscriber` is injected so legacy
///   tests and callers preserve exact existing behavior.
/// - Gracefully falls back to keyboard input when permission is denied or transcription fails.
@MainActor
@Observable
public final class OnDeviceVoiceInput {
    public private(set) var state: VoiceInputState = .idle
    public private(set) var latestTranscript: String = ""
    /// Whole-second recording duration throttled to `<= 1 Hz` for compact UI indicators.
    public private(set) var recordingElapsedSeconds: Int = 0
    /// Mode captured when the current active session began (prevents mid-session mode-switch races).
    public private(set) var activeSessionMode: VoiceInputMode = .onDevice

    private let fixedLocale: Locale?
    private let environment: VoiceInputEnvironment
    private let voiceModeProvider: (@MainActor () -> VoiceInputMode)?
    private let cloudTranscriber: (any CloudVoiceTranscribing)?
    private var clipRecorder: (any AudioClipRecording)?

    private var activeSessionID: UInt64 = 0
    private var customSessionCancel: VoiceInputEnvironment.SessionCancelHandler?
    private var cloudTranscribeTask: Task<Void, Never>?
    private var activeCloudOnTranscript: (@MainActor @Sendable (String) -> Void)?
    private var activeCloudOnUnavailable: (@MainActor @Sendable (String) -> Void)?
    private var activeCloudIsEnglish: Bool = false

    #if canImport(AVFoundation) && canImport(Speech)
    private var audioEngine: AVAudioEngine?
    private var recognitionRequest: SFSpeechAudioBufferRecognitionRequest?
    private var recognitionTask: SFSpeechRecognitionTask?
    #endif

    public init(
        locale: Locale? = nil,
        environment: VoiceInputEnvironment = .live,
        voiceModeProvider: (@MainActor () -> VoiceInputMode)? = nil,
        cloudTranscriber: (any CloudVoiceTranscribing)? = nil,
        clipRecorder: (any AudioClipRecording)? = nil
    ) {
        self.fixedLocale = locale
        self.environment = environment
        self.voiceModeProvider = voiceModeProvider
        self.cloudTranscriber = cloudTranscriber
        self.clipRecorder = clipRecorder
    }

    /// Reactive voice input mode (tracks `@Observable` `ModelHubStore.voiceTranscriptionConfig` when wired).
    public var effectiveMode: VoiceInputMode {
        if let voiceModeProvider {
            return voiceModeProvider()
        }
        return cloudTranscriber != nil ? .cloudEndpoint : .onDevice
    }

    /// Resolves the active speech-recognition locale: honors an explicit test/caller `locale`
    /// when supplied at `init`, otherwise tracks the current app language dynamically.
    internal var effectiveLocale: Locale {
        if let fixedLocale { return fixedLocale }
        return Locale(identifier: HolmKitL10n.isEnglish() ? "en-US" : "zh-CN")
    }

    internal var effectiveIsEnglish: Bool {
        if let fixedLocale {
            return (fixedLocale.language.languageCode?.identifier ?? "zh") != "zh"
        }
        return HolmKitL10n.isEnglish()
    }

    /// Maps an `NSError` from `SFSpeechRecognitionTask` / `localspeechrecognition` into a clear,
    /// actionable bilingual message without leaking raw error codes.
    public nonisolated static func unavailableReason(for error: NSError, isEnglish: Bool) -> String {
        let allErrors = errorChain(startingAt: error)
        let isDictationDisabled = allErrors.contains { err in
            if err.domain == "kLSRErrorDomain", err.code == 201 {
                return true
            }
            let desc = err.localizedDescription.lowercased()
            return desc.contains("siri and dictation are disabled")
                || desc.contains("dictation is disabled")
                || desc.contains("dictation are disabled")
        }
        if isDictationDisabled {
            return isEnglish
                ? "macOS Dictation is turned off, blocking on-device speech recognition. Enable it in System Settings → Keyboard → Dictation, or keep typing."
                : "系统「听写」未开启，macOS 拦截了端侧语音识别。请前往「系统设置 → 键盘 → 听写」开启后重试，也可继续键盘输入。"
        }

        let isPermissionRestricted = allErrors.contains { err in
            if err.domain == "kAFAssistantErrorDomain", err.code == 1700 {
                return true
            }
            let desc = err.localizedDescription.lowercased()
            return desc.contains("not authorized")
                || desc.contains("permission")
                || desc.contains("access denied")
                || desc.contains("denied")
                || desc.contains("restricted")
        }
        if isPermissionRestricted {
            return isEnglish
                ? "Speech recognition or microphone access is restricted. Allow Holm in System Settings → Privacy & Security, or keep typing."
                : "语音识别或麦克风权限受限，请在系统「隐私与安全性」中允许 Holm 使用语音识别与麦克风，也可继续键盘输入。"
        }

        return isEnglish
            ? "Dictation stopped. You can keep typing."
            : "语音识别暂未成功，可继续使用键盘输入"
    }

    private nonisolated static func errorChain(startingAt error: NSError) -> [NSError] {
        var chain: [NSError] = []
        var current: NSError? = error
        var depth = 0
        while let err = current, depth < 5 {
            chain.append(err)
            current = err.userInfo[NSUnderlyingErrorKey] as? NSError
            depth += 1
        }
        return chain
    }

    #if canImport(AVFoundation) && canImport(Speech)
    /// Constructs the `AVAudioNodeTapBlock` outside `@MainActor` isolation so Swift 6 never emits
    /// a main-executor assertion (`swift_task_isCurrentExecutorWithFlagsImpl`) when AVFAudio
    /// invokes the tap on `RealtimeMessenger.mServiceQueue`.
    internal nonisolated static func makeAudioTapBlock(
        request: SFSpeechAudioBufferRecognitionRequest
    ) -> AVAudioNodeTapBlock {
        { buffer, _ in
            request.append(buffer)
        }
    }

    /// Removes any existing tap and installs a non-isolated audio tap on bus 0.
    internal nonisolated static func installAudioTap(
        on inputNode: AVAudioInputNode,
        format: AVAudioFormat,
        request: SFSpeechAudioBufferRecognitionRequest
    ) {
        inputNode.removeTap(onBus: 0)
        inputNode.installTap(
            onBus: 0,
            bufferSize: 1024,
            format: format,
            block: makeAudioTapBlock(request: request)
        )
    }

    /// Constructs the `SFSpeechRecognizer.recognitionTask` result handler outside `@MainActor`
    /// isolation so Swift 6 never emits a main-executor assertion if Speech/XPC invokes the
    /// handler off the main thread.
    internal nonisolated static func makeRecognitionResultHandler(
        onEvent: @escaping VoiceInputEnvironment.RecognitionEventHandler
    ) -> (SFSpeechRecognitionResult?, (any Error)?) -> Void {
        { result, error in
            let transcript = result?.bestTranscription.formattedString
            let isFinal = result?.isFinal ?? false
            let nsError = error as NSError?
            onEvent(transcript, isFinal, nsError)
        }
    }

    internal nonisolated static func startRecognitionTask(
        recognizer: SFSpeechRecognizer,
        request: SFSpeechAudioBufferRecognitionRequest,
        onEvent: @escaping VoiceInputEnvironment.RecognitionEventHandler
    ) -> SFSpeechRecognitionTask {
        recognizer.recognitionTask(
            with: request,
            resultHandler: makeRecognitionResultHandler(onEvent: onEvent)
        )
    }
    #endif

    /// Starts listening in either `.cloudEndpoint` mode (microphone-only WAV capture + configured AI
    /// endpoint transcription) or `.onDevice` mode (Apple on-device `SFSpeechRecognizer`).
    public func startListening(
        onTranscript: (@MainActor @Sendable (String) -> Void)? = nil,
        onUnavailable: (@MainActor @Sendable (String) -> Void)? = nil
    ) async {
        stopListening(emitFinished: false)
        activeSessionID &+= 1
        let sessionID = activeSessionID
        let mode = effectiveMode
        activeSessionMode = mode
        state = .requestingPermission
        latestTranscript = ""
        recordingElapsedSeconds = 0

        let isEnglish = effectiveIsEnglish
        if mode == .cloudEndpoint {
            await startCloudListening(
                sessionID: sessionID,
                isEnglish: isEnglish,
                onTranscript: onTranscript,
                onUnavailable: onUnavailable
            )
            return
        }

        let locale = effectiveLocale
        let granted = await environment.requestPermissions()
        guard activeSessionID == sessionID else { return }
        guard granted else {
            markUnavailable(
                isEnglish
                    ? "Voice input permission is off. You can keep typing."
                    : "未开启语音输入权限，可继续使用键盘输入",
                onUnavailable: onUnavailable
            )
            return
        }

        guard environment.isOnDeviceAvailable(locale) else {
            markUnavailable(
                isEnglish
                    ? "On-device dictation isn't available yet. You can keep typing."
                    : "当前设备暂未准备好离线语音识别，可继续使用键盘输入",
                onUnavailable: onUnavailable
            )
            return
        }

        let eventBridge: VoiceInputEnvironment.RecognitionEventHandler = { [weak self] transcript, isFinal, nsError in
            Task { @MainActor [weak self] in
                self?.handleRecognitionEvent(
                    sessionID: sessionID,
                    transcript: transcript,
                    isFinal: isFinal,
                    error: nsError,
                    isEnglish: isEnglish,
                    onTranscript: onTranscript,
                    onUnavailable: onUnavailable
                )
            }
        }

        if let startSession = environment.startSession {
            do {
                let cancelHandler = try startSession(locale, eventBridge)
                guard activeSessionID == sessionID else {
                    cancelHandler()
                    return
                }
                self.customSessionCancel = cancelHandler
                self.state = .listening(partialTranscript: "")
            } catch {
                guard activeSessionID == sessionID else { return }
                markUnavailable(
                    Self.unavailableReason(for: error as NSError, isEnglish: isEnglish),
                    onUnavailable: onUnavailable
                )
            }
            return
        }

        #if canImport(AVFoundation) && canImport(Speech)
        guard let recognizer = SFSpeechRecognizer(locale: locale),
              recognizer.isAvailable,
              recognizer.supportsOnDeviceRecognition
        else {
            markUnavailable(
                isEnglish
                    ? "On-device dictation isn't available. You can keep typing."
                    : "当前设备暂不支持离线语音识别，可继续使用键盘输入",
                onUnavailable: onUnavailable
            )
            return
        }

        #if os(iOS)
        do {
            let audioSession = AVAudioSession.sharedInstance()
            try audioSession.setCategory(.record, mode: .measurement, options: .duckOthers)
            try audioSession.setActive(true, options: .notifyOthersOnDeactivation)
        } catch {
            markUnavailable(
                isEnglish
                    ? "Microphone is unavailable. You can keep typing."
                    : "麦克风暂时不可用，可继续使用键盘输入",
                onUnavailable: onUnavailable
            )
            return
        }
        #endif

        let engine = AVAudioEngine()
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.shouldReportPartialResults = true
        request.requiresOnDeviceRecognition = true

        let inputNode = engine.inputNode
        let format = inputNode.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else {
            teardownEngine()
            markUnavailable(
                isEnglish
                    ? "No microphone input available on this device."
                    : "当前设备暂无可用麦克风输入。",
                onUnavailable: onUnavailable
            )
            return
        }

        Self.installAudioTap(on: inputNode, format: format, request: request)

        do {
            engine.prepare()
            try engine.start()
        } catch {
            inputNode.removeTap(onBus: 0)
            markUnavailable(
                isEnglish
                    ? "Could not start the microphone. You can keep typing."
                    : "无法启动麦克风，可继续使用键盘输入",
                onUnavailable: onUnavailable
            )
            return
        }

        self.audioEngine = engine
        self.recognitionRequest = request
        self.state = .listening(partialTranscript: "")
        self.recognitionTask = Self.startRecognitionTask(
            recognizer: recognizer,
            request: request,
            onEvent: eventBridge
        )
        #else
        markUnavailable(
            isEnglish
                ? "Voice input is not supported on this platform."
                : "当前平台暂不支持语音输入，可继续使用键盘输入",
            onUnavailable: onUnavailable
        )
        #endif
    }

    internal func handleRecognitionEvent(
        sessionID: UInt64,
        transcript: String?,
        isFinal: Bool,
        error: NSError?,
        isEnglish: Bool,
        onTranscript: (@MainActor @Sendable (String) -> Void)?,
        onUnavailable: (@MainActor @Sendable (String) -> Void)?
    ) {
        guard activeSessionID == sessionID else { return }
        if let transcript, !transcript.isEmpty {
            latestTranscript = transcript
            state = isFinal ? .finished(transcript: transcript) : .listening(partialTranscript: transcript)
            onTranscript?(transcript)
        }
        if isFinal || error != nil {
            activeSessionID &+= 1
            teardownEngine()
            if let error, latestTranscript.isEmpty {
                let reason = Self.unavailableReason(for: error, isEnglish: isEnglish)
                markUnavailable(reason, onUnavailable: onUnavailable)
            } else if case .listening = state {
                state = .finished(transcript: latestTranscript)
            }
        }
    }

    private func startCloudListening(
        sessionID: UInt64,
        isEnglish: Bool,
        onTranscript: (@MainActor @Sendable (String) -> Void)?,
        onUnavailable: (@MainActor @Sendable (String) -> Void)?
    ) async {
        guard cloudTranscriber != nil else {
            markUnavailable(
                CloudVoiceTranscriptionError.notConfigured.localizedMessage(isEnglish: isEnglish),
                onUnavailable: onUnavailable
            )
            return
        }

        let recorder: any AudioClipRecording
        if let existing = clipRecorder {
            recorder = existing
        } else {
            let created = AudioClipRecorder()
            clipRecorder = created
            recorder = created
        }

        // Request ONLY microphone permission; never invoke SFSpeechRecognizer in cloud mode.
        let granted = await recorder.requestMicrophonePermission()
        guard activeSessionID == sessionID else { return }
        guard granted else {
            markUnavailable(
                AudioClipRecorderError.permissionDenied.localizedReason(isEnglish: isEnglish),
                onUnavailable: onUnavailable
            )
            return
        }

        activeCloudOnTranscript = onTranscript
        activeCloudOnUnavailable = onUnavailable
        activeCloudIsEnglish = isEnglish

        do {
            try recorder.startRecording(
                onElapsedSecondsChanged: { [weak self] seconds in
                    guard let self, self.activeSessionID == sessionID, self.state.isListening else { return }
                    if self.recordingElapsedSeconds != seconds {
                        self.recordingElapsedSeconds = seconds
                    }
                },
                onMaxDurationReached: { [weak self] in
                    guard let self, self.activeSessionID == sessionID, self.state.isListening else { return }
                    self.stopListening(emitFinished: true)
                },
                onConfigurationChanged: { [weak self] in
                    guard let self, self.activeSessionID == sessionID, self.state.isListening else { return }
                    let unavailableCallback = self.activeCloudOnUnavailable
                    self.activeSessionID &+= 1
                    self.clipRecorder?.cancelRecording()
                    self.clearCloudCallbacks()
                    self.recordingElapsedSeconds = 0
                    self.markUnavailable(
                        AudioClipRecorderError.deviceConfigurationChanged.localizedReason(isEnglish: isEnglish),
                        onUnavailable: unavailableCallback
                    )
                }
            )
            guard activeSessionID == sessionID else {
                recorder.cancelRecording()
                clearCloudCallbacks()
                return
            }
            self.state = .listening(partialTranscript: "")
        } catch let recorderError as AudioClipRecorderError {
            guard activeSessionID == sessionID else { return }
            clearCloudCallbacks()
            markUnavailable(
                recorderError.localizedReason(isEnglish: isEnglish),
                onUnavailable: onUnavailable
            )
        } catch {
            guard activeSessionID == sessionID else { return }
            clearCloudCallbacks()
            markUnavailable(
                AudioClipRecorderError.audioEngineFailed(error.localizedDescription).localizedReason(isEnglish: isEnglish),
                onUnavailable: onUnavailable
            )
        }
    }

    private func clearCloudCallbacks() {
        activeCloudOnTranscript = nil
        activeCloudOnUnavailable = nil
    }

    private func markUnavailable(
        _ reason: String,
        onUnavailable: (@MainActor @Sendable (String) -> Void)?
    ) {
        state = .unavailable(reason: reason)
        onUnavailable?(reason)
    }

    public func stopListening(emitFinished: Bool = true) {
        if activeSessionMode == .cloudEndpoint {
            stopCloudListening(emitFinished: emitFinished)
            return
        }

        activeSessionID &+= 1
        teardownEngine()
        recordingElapsedSeconds = 0
        if emitFinished {
            if !latestTranscript.isEmpty {
                state = .finished(transcript: latestTranscript)
            } else if state.isListening || state == .requestingPermission {
                state = .idle
            }
        } else {
            state = .idle
        }
    }

    private func stopCloudListening(emitFinished: Bool) {
        if emitFinished && state.isTranscribing {
            // Already uploading/transcribing; ignore duplicate finish taps.
            return
        }

        if emitFinished && state.isListening {
            // Keep activeSessionID intact while the async cloud transcription is in flight!
            let sessionID = activeSessionID
            let onTranscript = activeCloudOnTranscript
            let onUnavailable = activeCloudOnUnavailable
            let isEnglish = activeCloudIsEnglish
            clearCloudCallbacks()
            recordingElapsedSeconds = 0

            guard let recorder = clipRecorder else {
                activeSessionID &+= 1
                markUnavailable(
                    AudioClipRecorderError.audioEngineFailed("missing_recorder").localizedReason(isEnglish: isEnglish),
                    onUnavailable: onUnavailable
                )
                return
            }

            let clip: RecordedAudioClip
            do {
                clip = try recorder.stopRecording()
            } catch let recorderError as AudioClipRecorderError {
                activeSessionID &+= 1
                markUnavailable(
                    recorderError.localizedReason(isEnglish: isEnglish),
                    onUnavailable: onUnavailable
                )
                return
            } catch {
                activeSessionID &+= 1
                markUnavailable(
                    AudioClipRecorderError.audioEngineFailed(error.localizedDescription).localizedReason(isEnglish: isEnglish),
                    onUnavailable: onUnavailable
                )
                return
            }

            guard let transcriber = cloudTranscriber else {
                activeSessionID &+= 1
                markUnavailable(
                    CloudVoiceTranscriptionError.notConfigured.localizedMessage(isEnglish: isEnglish),
                    onUnavailable: onUnavailable
                )
                return
            }

            state = .transcribing
            let wavData = clip.wavData
            cloudTranscribeTask?.cancel()
            cloudTranscribeTask = Task { @MainActor [weak self] in
                defer {
                    if let self, self.activeSessionID == sessionID {
                        self.cloudTranscribeTask = nil
                    }
                }
                do {
                    let transcript = try await transcriber.transcribe(wavData: wavData, languageCode: nil)
                    guard !Task.isCancelled, let self, self.activeSessionID == sessionID else { return }
                    let trimmed = transcript.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmed.isEmpty else {
                        self.activeSessionID &+= 1
                        self.markUnavailable(
                            CloudVoiceTranscriptionError.emptyTranscript.localizedMessage(isEnglish: isEnglish),
                            onUnavailable: onUnavailable
                        )
                        return
                    }
                    self.latestTranscript = trimmed
                    self.state = .finished(transcript: trimmed)
                    onTranscript?(trimmed)
                    self.activeSessionID &+= 1
                } catch is CancellationError {
                    return
                } catch {
                    guard !Task.isCancelled, let self, self.activeSessionID == sessionID else { return }
                    self.activeSessionID &+= 1
                    let reason: String
                    if let cloudErr = error as? CloudVoiceTranscriptionError {
                        reason = cloudErr.localizedMessage(isEnglish: isEnglish)
                    } else if let hubErr = error as? LlmHubError, let desc = hubErr.errorDescription {
                        reason = desc
                    } else {
                        reason = CloudVoiceTranscriptionError.networkError(error.localizedDescription)
                            .localizedMessage(isEnglish: isEnglish)
                    }
                    self.markUnavailable(reason, onUnavailable: onUnavailable)
                }
            }
            return
        }

        // Explicit cancel (`emitFinished == false`) or stopping during `.requestingPermission`/non-listening.
        activeSessionID &+= 1
        cloudTranscribeTask?.cancel()
        cloudTranscribeTask = nil
        clipRecorder?.cancelRecording()
        clearCloudCallbacks()
        recordingElapsedSeconds = 0
        if !emitFinished || state.isActive {
            state = .idle
        }
    }

    public func reset() {
        stopListening(emitFinished: false)
        latestTranscript = ""
        recordingElapsedSeconds = 0
        state = .idle
    }

    private func teardownEngine() {
        if let cancel = customSessionCancel {
            customSessionCancel = nil
            cancel()
        }
        #if canImport(AVFoundation) && canImport(Speech)
        if let engine = audioEngine {
            if engine.isRunning {
                engine.stop()
            }
            engine.inputNode.removeTap(onBus: 0)
        }
        recognitionRequest?.endAudio()
        recognitionTask?.cancel()
        audioEngine = nil
        recognitionRequest = nil
        recognitionTask = nil
        #if os(iOS)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
        #endif
    }
}
