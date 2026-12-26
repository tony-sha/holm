import Foundation
import XCTest
@testable import HolmKit

#if canImport(AVFoundation) && canImport(Speech)
@preconcurrency import AVFoundation
@preconcurrency import Speech
#endif

/// Item 105 (v2) regression tests covering:
/// - A1: non-isolated `AVAudioNodeTapBlock` and `SFSpeechRecognizer.recognitionTask` result handler
///   factories invoked from a real background queue (`DispatchQueue.global(qos: .userInitiated)`)
///   with zero Swift 6 `@MainActor` runtime isolation traps.
/// - A2: `kLSRErrorDomain Code=201` ("Siri and Dictation are disabled") bilingual mapping,
///   dynamic app-language locale resolution, and real-time `onUnavailable` propagation into
///   `AgentTalkController.noticeBanner` after `startListening` has already returned `.listening`.
/// - A3: `activeSessionID` & `voiceSessionToken` isolation discarding late callbacks after
///   manual `stopListening()` or starting a new listening session.
final class Item105VoiceInputTests: XCTestCase {

    // MARK: - Helpers

    private static let lsrDictationDisabledError = NSError(
        domain: "kLSRErrorDomain",
        code: 201,
        userInfo: [NSLocalizedDescriptionKey: "Siri and Dictation are disabled"]
    )

    @MainActor
    private func makeController(voiceInput: OnDeviceVoiceInput) -> AgentTalkController {
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: MockAgentTransport())
        return AgentTalkController(session: session, engine: engine, voiceInput: voiceInput)
    }

    @MainActor
    private func waitUntil(
        timeout: TimeInterval = 3.0,
        _ condition: @MainActor () -> Bool
    ) async -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(10))
        }
        return condition()
    }

    private final class SendableBox<T>: @unchecked Sendable {
        var value: T
        init(_ value: T) { self.value = value }
    }

    // MARK: - A1: Background-Queue Execution Without Swift 6 @MainActor Crash

    #if canImport(AVFoundation) && canImport(Speech)
    func testA1AudioTapBlockRunsOnBackgroundQueueWithoutMainActorTrap() throws {
        let request = SFSpeechAudioBufferRecognitionRequest()
        let format = try XCTUnwrap(
            AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1)
        )
        let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 256))
        buffer.frameLength = 256
        let time = AVAudioTime(sampleTime: 0, atRate: 16_000)

        let tapBox = SendableBox(OnDeviceVoiceInput.makeAudioTapBlock(request: request))
        let bufferBox = SendableBox(buffer)
        let timeBox = SendableBox(time)
        let invokedOnBackground = expectation(description: "tap block invoked off main thread")
        let ranOffMain = SendableBox(false)

        DispatchQueue.global(qos: .userInitiated).async {
            ranOffMain.value = !Thread.isMainThread
            tapBox.value(bufferBox.value, timeBox.value)
            invokedOnBackground.fulfill()
        }

        wait(for: [invokedOnBackground], timeout: 2.0)
        XCTAssertTrue(ranOffMain.value, "Tap block must execute on a non-main queue")
        request.endAudio()
    }

    @MainActor
    func testA1RecognitionResultHandlerRunsOnBackgroundQueueAndUpdatesMainActorState() async throws {
        final class EventSlot: @unchecked Sendable {
            var onEvent: VoiceInputEnvironment.RecognitionEventHandler?
            var cancelCount = 0
        }
        let slot = EventSlot()
        let voice = OnDeviceVoiceInput(
            locale: Locale(identifier: "zh-CN"),
            environment: VoiceInputEnvironment(
                requestPermissions: { true },
                isOnDeviceAvailable: { _ in true },
                startSession: { _, onEvent in
                    slot.onEvent = onEvent
                    return { slot.cancelCount += 1 }
                }
            )
        )

        var unavailableNotice: String?
        await voice.startListening(
            onTranscript: nil,
            onUnavailable: { reason in unavailableNotice = reason }
        )
        XCTAssertEqual(voice.state, .listening(partialTranscript: ""))
        let capturedOnEvent = try XCTUnwrap(slot.onEvent)

        let handlerBox = SendableBox(OnDeviceVoiceInput.makeRecognitionResultHandler(onEvent: capturedOnEvent))
        let dispatched = expectation(description: "recognition result handler invoked off main thread")
        let ranOffMain = SendableBox(false)
        let lsrError = Self.lsrDictationDisabledError

        DispatchQueue.global(qos: .userInitiated).async {
            ranOffMain.value = !Thread.isMainThread
            handlerBox.value(nil, lsrError)
            dispatched.fulfill()
        }

        await fulfillment(of: [dispatched], timeout: 2.0)
        XCTAssertTrue(ranOffMain.value, "Result handler must execute on a non-main queue")

        let transitioned = await waitUntil { unavailableNotice != nil }
        XCTAssertTrue(transitioned)
        XCTAssertEqual(slot.cancelCount, 1)
        if case let .unavailable(reason) = voice.state {
            XCTAssertTrue(reason.contains("系统设置 → 键盘 → 听写"), "Got: \(reason)")
            XCTAssertEqual(unavailableNotice, reason)
        } else {
            XCTFail("Expected .unavailable, got \(voice.state)")
        }
    }
    #endif

    // MARK: - A2: Bilingual Error Mapping, Async Notice Propagation & Dynamic Locale

    func testA2UnavailableReasonMappingBilingual() {
        let lsr201 = Self.lsrDictationDisabledError
        let zhDictation = OnDeviceVoiceInput.unavailableReason(for: lsr201, isEnglish: false)
        let enDictation = OnDeviceVoiceInput.unavailableReason(for: lsr201, isEnglish: true)
        XCTAssertEqual(
            zhDictation,
            "系统「听写」未开启，macOS 拦截了端侧语音识别。请前往「系统设置 → 键盘 → 听写」开启后重试，也可继续键盘输入。"
        )
        XCTAssertEqual(
            enDictation,
            "macOS Dictation is turned off, blocking on-device speech recognition. Enable it in System Settings → Keyboard → Dictation, or keep typing."
        )

        // Wrapped underlying kLSRErrorDomain Code=201 also maps to Dictation guidance.
        let wrapped = NSError(
            domain: "com.apple.speech.wrapper",
            code: 1,
            userInfo: [NSUnderlyingErrorKey: lsr201]
        )
        XCTAssertEqual(OnDeviceVoiceInput.unavailableReason(for: wrapped, isEnglish: false), zhDictation)

        // Description-only match.
        let descOnly = NSError(
            domain: "CustomSpeechDomain",
            code: 99,
            userInfo: [NSLocalizedDescriptionKey: "Dictation is disabled on this Mac"]
        )
        XCTAssertEqual(OnDeviceVoiceInput.unavailableReason(for: descOnly, isEnglish: true), enDictation)

        // Permission / restricted error.
        let permError = NSError(
            domain: "kAFAssistantErrorDomain",
            code: 1700,
            userInfo: [NSLocalizedDescriptionKey: "Speech recognition request not authorized"]
        )
        XCTAssertTrue(OnDeviceVoiceInput.unavailableReason(for: permError, isEnglish: false).contains("隐私与安全性"))
        XCTAssertTrue(OnDeviceVoiceInput.unavailableReason(for: permError, isEnglish: true).contains("Privacy & Security"))

        // Generic fallback.
        let generic = NSError(domain: "UnknownDomain", code: -1, userInfo: [NSLocalizedDescriptionKey: "timeout"])
        XCTAssertEqual(
            OnDeviceVoiceInput.unavailableReason(for: generic, isEnglish: false),
            "语音识别暂未成功，可继续使用键盘输入"
        )
        XCTAssertEqual(
            OnDeviceVoiceInput.unavailableReason(for: generic, isEnglish: true),
            "Dictation stopped. You can keep typing."
        )
    }

    @MainActor
    func testA2AsyncLSR201ErrorPropagatesToAgentTalkControllerNoticeBanner() async throws {
        for (localeId, expectedSubstring) in [
            ("zh-CN", "系统设置 → 键盘 → 听写"),
            ("en-US", "System Settings → Keyboard → Dictation"),
        ] {
            final class Slot: @unchecked Sendable {
                var onEvent: VoiceInputEnvironment.RecognitionEventHandler?
                var cancelCount = 0
            }
            let slot = Slot()
            let voice = OnDeviceVoiceInput(
                locale: Locale(identifier: localeId),
                environment: VoiceInputEnvironment(
                    requestPermissions: { true },
                    isOnDeviceAvailable: { _ in true },
                    startSession: { _, onEvent in
                        slot.onEvent = onEvent
                        return { slot.cancelCount += 1 }
                    }
                )
            )
            let controller = makeController(voiceInput: voice)

            controller.toggleVoiceInput()
            let listening = await waitUntil { voice.state.isListening && slot.onEvent != nil }
            XCTAssertTrue(listening, "Controller must enter listening before async error arrives")
            XCTAssertNil(controller.noticeBanner)

            let onEvent = try XCTUnwrap(slot.onEvent)
            let lsrError = Self.lsrDictationDisabledError
            // Simulate macOS localspeechrecognition rejecting ~40ms after AVAudioEngine.start()
            DispatchQueue.global(qos: .userInitiated).asyncAfter(deadline: .now() + .milliseconds(40)) {
                #if canImport(AVFoundation) && canImport(Speech)
                let handler = OnDeviceVoiceInput.makeRecognitionResultHandler(onEvent: onEvent)
                handler(nil, lsrError)
                #else
                onEvent(nil, false, lsrError)
                #endif
            }

            let bannerAppeared = await waitUntil { controller.noticeBanner != nil }
            XCTAssertTrue(bannerAppeared, "Async .unavailable must update controller.noticeBanner for \(localeId)")
            XCTAssertEqual(slot.cancelCount, 1)
            XCTAssertFalse(controller.isOfflineNotice)
            XCTAssertTrue(
                controller.noticeBanner?.contains(expectedSubstring) == true,
                "Expected '\(expectedSubstring)' in '\(controller.noticeBanner ?? "nil")'"
            )
        }
    }

    @MainActor
    func testA2DynamicLocaleFollowsCurrentAppLanguageWhenUnpinned() async {
        let defaults = UserDefaults.standard
        let previous = defaults.object(forKey: AppLanguage.userDefaultsKey)
        defer {
            if let previous {
                defaults.set(previous, forKey: AppLanguage.userDefaultsKey)
            } else {
                defaults.removeObject(forKey: AppLanguage.userDefaultsKey)
            }
        }

        final class SeenLocale: @unchecked Sendable {
            var identifiers: [String] = []
        }
        let seen = SeenLocale()
        let dynamicVoice = OnDeviceVoiceInput(
            environment: VoiceInputEnvironment(
                requestPermissions: { true },
                isOnDeviceAvailable: { locale in
                    seen.identifiers.append(locale.identifier)
                    return false
                }
            )
        )

        AppLanguage.en.saveOverride(to: defaults)
        await dynamicVoice.startListening()
        XCTAssertEqual(seen.identifiers.last, "en-US")
        if case let .unavailable(reason) = dynamicVoice.state {
            XCTAssertTrue(reason.contains("keep typing"), "Expected English copy, got: \(reason)")
        } else {
            XCTFail("Expected .unavailable")
        }

        AppLanguage.zhHans.saveOverride(to: defaults)
        await dynamicVoice.startListening()
        XCTAssertEqual(seen.identifiers.last, "zh-CN")
        if case let .unavailable(reason) = dynamicVoice.state {
            XCTAssertTrue(reason.contains("键盘"), "Expected Chinese copy, got: \(reason)")
        } else {
            XCTFail("Expected .unavailable")
        }
    }

    // MARK: - A3: Late Callbacks After Stop or Restart Are Discarded

    @MainActor
    func testA3LateErrorAfterManualStopDoesNotPolluteStateOrBanner() async throws {
        final class Slot: @unchecked Sendable {
            var onEvent: VoiceInputEnvironment.RecognitionEventHandler?
            var cancelCount = 0
        }
        let slot = Slot()
        let voice = OnDeviceVoiceInput(
            locale: Locale(identifier: "zh-CN"),
            environment: VoiceInputEnvironment(
                requestPermissions: { true },
                isOnDeviceAvailable: { _ in true },
                startSession: { _, onEvent in
                    slot.onEvent = onEvent
                    return { slot.cancelCount += 1 }
                }
            )
        )
        let controller = makeController(voiceInput: voice)

        controller.toggleVoiceInput()
        let listening = await waitUntil { voice.state.isListening && slot.onEvent != nil }
        XCTAssertTrue(listening)
        let staleEvent = try XCTUnwrap(slot.onEvent)

        // User manually taps mic again to stop.
        controller.toggleVoiceInput()
        XCTAssertEqual(voice.state, .idle)
        XCTAssertEqual(slot.cancelCount, 1)
        XCTAssertNil(controller.noticeBanner)

        // Late error arrives from the stopped session on a background queue.
        let lsrError = Self.lsrDictationDisabledError
        DispatchQueue.global(qos: .userInitiated).async {
            staleEvent(nil, false, lsrError)
        }
        try? await Task.sleep(for: .milliseconds(80))

        XCTAssertEqual(voice.state, .idle, "Stopped session must remain .idle after late error")
        XCTAssertNil(controller.noticeBanner, "Manual stop must not surface stale error banner")
    }

    @MainActor
    func testA3LateCallbackFromOldSessionAfterRestartIsIgnoredAndOldNoticeClears() async throws {
        final class SessionRecorder: @unchecked Sendable {
            var events: [VoiceInputEnvironment.RecognitionEventHandler] = []
            var cancelCounts: [Int] = []
        }
        let recorder = SessionRecorder()
        let voice = OnDeviceVoiceInput(
            locale: Locale(identifier: "zh-CN"),
            environment: VoiceInputEnvironment(
                requestPermissions: { true },
                isOnDeviceAvailable: { _ in true },
                startSession: { _, onEvent in
                    let idx = recorder.events.count
                    recorder.events.append(onEvent)
                    recorder.cancelCounts.append(0)
                    return { recorder.cancelCounts[idx] += 1 }
                }
            )
        )
        let controller = makeController(voiceInput: voice)

        // 1. Start session 0 and let it fail asynchronously so a voice notice banner is shown.
        controller.toggleVoiceInput()
        let started0 = await waitUntil { voice.state.isListening && recorder.events.count == 1 }
        XCTAssertTrue(started0)
        let event0 = recorder.events[0]
        event0(nil, false, Self.lsrDictationDisabledError)
        let bannerShown = await waitUntil { controller.noticeBanner != nil }
        XCTAssertTrue(bannerShown)

        // 2. User taps mic again to retry -> old voice banner clears and session 1 starts.
        controller.toggleVoiceInput()
        let started1 = await waitUntil { voice.state.isListening && recorder.events.count == 2 }
        XCTAssertTrue(started1)
        XCTAssertNil(controller.noticeBanner, "Restarting voice input must clear previous voice notice")
        let event1 = recorder.events[1]

        // 3. Start session 2 directly over session 1 (simulating superseded session).
        await voice.startListening(
            onTranscript: { partial in controller.inputText = partial },
            onUnavailable: { _ in XCTFail("Session 2 should not receive session 1's error") }
        )
        XCTAssertEqual(recorder.events.count, 3)
        XCTAssertEqual(recorder.cancelCounts[1], 1, "Superseded session 1 must be cancelled")
        let event2 = recorder.events[2]

        // 4. Stale callbacks from session 0 and session 1 arrive late on background queue.
        let lsrError = Self.lsrDictationDisabledError
        DispatchQueue.global(qos: .userInitiated).async {
            event0("过时内容0", false, nil)
            event1("过时内容1", false, nil)
            event1(nil, false, lsrError)
        }
        try? await Task.sleep(for: .milliseconds(80))

        XCTAssertEqual(voice.state, .listening(partialTranscript: ""))
        XCTAssertEqual(controller.inputText, "")
        XCTAssertNil(controller.noticeBanner)
        XCTAssertEqual(recorder.cancelCounts[2], 0, "Active session 2 must remain alive")

        // 5. Active session 2 transcript still flows through normally.
        DispatchQueue.global(qos: .userInitiated).async {
            event2("今天喝了一杯拿铁", false, nil)
        }
        let updated = await waitUntil { controller.inputText == "今天喝了一杯拿铁" }
        XCTAssertTrue(updated)
        XCTAssertEqual(voice.state, .listening(partialTranscript: "今天喝了一杯拿铁"))
    }
}
