import Foundation
import Observation

#if canImport(AVFoundation) && canImport(Speech)
@preconcurrency import AVFoundation
@preconcurrency import Speech
#endif

/// Represents the current state of on-device voice dictation.
public enum VoiceInputState: Sendable, Equatable {
    case idle
    case requestingPermission
    case listening(partialTranscript: String)
    case finished(transcript: String)
    case unavailable(reason: String)

    public var isListening: Bool {
        if case .listening = self { return true }
        return false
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
    public var requestPermissions: @Sendable () async -> Bool
    public var isOnDeviceAvailable: @Sendable (Locale) -> Bool

    public init(
        requestPermissions: @escaping @Sendable () async -> Bool,
        isOnDeviceAvailable: @escaping @Sendable (Locale) -> Bool
    ) {
        self.requestPermissions = requestPermissions
        self.isOnDeviceAvailable = isOnDeviceAvailable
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

/// Strict on-device voice dictation controller backed by `SFSpeechRecognizer` + `AVAudioEngine`.
///
/// Guarantees (Design v3 §4.4):
/// - Strictly isolated inside `HolmKit` (zero references in `HolmWidgetShared` / `HolmWidgetExtension`).
/// - Always sets `requiresOnDeviceRecognition = true` so **zero audio leaves the device**.
/// - Gracefully falls back to keyboard input when permission is denied or offline packs are absent.
@MainActor
@Observable
public final class OnDeviceVoiceInput {
    public private(set) var state: VoiceInputState = .idle
    public private(set) var latestTranscript: String = ""

    private let locale: Locale
    private let environment: VoiceInputEnvironment

    #if canImport(AVFoundation) && canImport(Speech)
    private var audioEngine: AVAudioEngine?
    private var recognitionRequest: SFSpeechAudioBufferRecognitionRequest?
    private var recognitionTask: SFSpeechRecognitionTask?
    #endif

    public init(
        locale: Locale = Locale(identifier: "zh-CN"),
        environment: VoiceInputEnvironment = .live
    ) {
        self.locale = locale
        self.environment = environment
    }

    /// Starts on-device listening; silently enters `.unavailable` if permissions or offline speech
    /// support are missing (never crashes or shows alarming error alerts).
    public func startListening(onTranscript: (@MainActor @Sendable (String) -> Void)? = nil) async {
        stopListening(emitFinished: false)
        state = .requestingPermission
        latestTranscript = ""

        let isZh = (locale.language.languageCode?.identifier ?? "zh") == "zh"
        let granted = await environment.requestPermissions()
        guard granted else {
            state = .unavailable(
                reason: isZh
                    ? "未开启语音输入权限，可继续使用键盘输入"
                    : "Voice input permission is off. You can keep typing."
            )
            return
        }

        guard environment.isOnDeviceAvailable(locale) else {
            state = .unavailable(
                reason: isZh
                    ? "当前设备暂未准备好离线语音识别，可继续使用键盘输入"
                    : "On-device dictation isn't available yet. You can keep typing."
            )
            return
        }

        #if canImport(AVFoundation) && canImport(Speech)
        guard let recognizer = SFSpeechRecognizer(locale: locale),
              recognizer.isAvailable,
              recognizer.supportsOnDeviceRecognition
        else {
            state = .unavailable(
                reason: isZh
                    ? "当前设备暂不支持离线语音识别，可继续使用键盘输入"
                    : "On-device dictation isn't available. You can keep typing."
            )
            return
        }

        #if os(iOS)
        do {
            let audioSession = AVAudioSession.sharedInstance()
            try audioSession.setCategory(.record, mode: .measurement, options: .duckOthers)
            try audioSession.setActive(true, options: .notifyOthersOnDeactivation)
        } catch {
            state = .unavailable(
                reason: isZh
                    ? "麦克风暂时不可用，可继续使用键盘输入"
                    : "Microphone is unavailable. You can keep typing."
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
            state = .unavailable(reason: HolmKitL10n.isEnglish() ? "No microphone input available on this device." : "当前设备暂无可用麦克风输入。")
            teardownEngine()
            return
        }
        inputNode.removeTap(onBus: 0)
        inputNode.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in
            request.append(buffer)
        }

        do {
            engine.prepare()
            try engine.start()
        } catch {
            inputNode.removeTap(onBus: 0)
            state = .unavailable(
                reason: isZh
                    ? "无法启动麦克风，可继续使用键盘输入"
                    : "Could not start the microphone. You can keep typing."
            )
            return
        }

        self.audioEngine = engine
        self.recognitionRequest = request
        self.state = .listening(partialTranscript: "")

        self.recognitionTask = recognizer.recognitionTask(with: request) { [weak self] result, error in
            let transcript = result?.bestTranscription.formattedString
            let isFinal = result?.isFinal ?? false
            let hasError = error != nil
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let transcript, !transcript.isEmpty {
                    self.latestTranscript = transcript
                    self.state = isFinal ? .finished(transcript: transcript) : .listening(partialTranscript: transcript)
                    onTranscript?(transcript)
                }
                if isFinal || hasError {
                    self.teardownEngine()
                    if hasError, self.latestTranscript.isEmpty {
                        self.state = .unavailable(
                            reason: isZh
                                ? "语音识别暂未成功，可继续使用键盘输入"
                                : "Dictation stopped. You can keep typing."
                        )
                    } else if case .listening = self.state {
                        self.state = .finished(transcript: self.latestTranscript)
                    }
                }
            }
        }
        #else
        state = .unavailable(
            reason: isZh
                ? "当前平台暂不支持语音输入，可继续使用键盘输入"
                : "Voice input is not supported on this platform."
        )
        #endif
    }

    public func stopListening(emitFinished: Bool = true) {
        #if canImport(AVFoundation) && canImport(Speech)
        teardownEngine()
        #endif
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

    public func reset() {
        stopListening(emitFinished: false)
        latestTranscript = ""
        state = .idle
    }

    #if canImport(AVFoundation) && canImport(Speech)
    private func teardownEngine() {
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
    }
    #endif
}
