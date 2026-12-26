import Foundation
import Synchronization
import XCTest
@testable import HolmKit

#if canImport(AVFoundation)
@preconcurrency import AVFoundation
#endif

// MARK: - Test Doubles

private final class CloudVoiceMockURLProtocol: URLProtocol {
    static let handlerLock = Mutex<(@Sendable (URLRequest) throws -> (HTTPURLResponse, Data))?>(nil)

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let handler = Self.handlerLock.withLock { $0 }
        guard let handler else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        do {
            let (response, data) = try handler(request)
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}

private final class CloudVoiceSecretStore: SecretStore, Sendable {
    private let storage: Mutex<[String: String]>

    init(initial: [String: String] = [:]) {
        self.storage = Mutex(initial)
    }

    func saveSecret(_ value: String, for account: String) throws {
        storage.withLock { $0[account] = value }
    }

    func loadSecret(for account: String) throws -> String? {
        storage.withLock { $0[account] }
    }

    func deleteSecret(for account: String) throws {
        storage.withLock { _ = $0.removeValue(forKey: account) }
    }
}

private final class CloudVoiceNoopDiscovery: LocalDiscoveryProviding, Sendable {
    func discoverAll() async -> LocalDiscoverySnapshot {
        .empty
    }

    func discoverProgressively(
        onPartial: @Sendable (LocalDiscoverySnapshot) async -> Void
    ) async -> LocalDiscoverySnapshot {
        await onPartial(.empty)
        return .empty
    }
}

private struct CloudVoiceStubSigning: SigningStatusProvider {
    func currentSigningMode() -> CodeSigningMode { .adHocOrUnsigned }
}

@MainActor
private final class FakeAudioClipRecorder: AudioClipRecording {
    var micPermissionGranted: Bool = true
    var micPermissionGate: CheckedContinuation<Bool, Never>?
    var delayPermissionRequest: Bool = false
    var startError: Error?
    var stopResult: Result<RecordedAudioClip, Error> = .success(
        RecordedAudioClip(
            wavData: AudioClipRecorder.encodePCM16ToWAV(Data(repeating: 0x20, count: 16_000)),
            durationSeconds: 0.5,
            peakRMS: 0.25,
            pcmByteCount: 16_000
        )
    )

    private(set) var permissionRequestCount: Int = 0
    private(set) var startCount: Int = 0
    private(set) var stopCount: Int = 0
    private(set) var cancelCount: Int = 0

    var onElapsedSecondsChanged: (@MainActor @Sendable (Int) -> Void)?
    var onMaxDurationReached: (@MainActor @Sendable () -> Void)?
    var onConfigurationChanged: (@MainActor @Sendable () -> Void)?

    func requestMicrophonePermission() async -> Bool {
        permissionRequestCount += 1
        if delayPermissionRequest {
            return await withCheckedContinuation { continuation in
                self.micPermissionGate = continuation
            }
        }
        return micPermissionGranted
    }

    func startRecording(
        onElapsedSecondsChanged: (@MainActor @Sendable (Int) -> Void)?,
        onMaxDurationReached: (@MainActor @Sendable () -> Void)?,
        onConfigurationChanged: (@MainActor @Sendable () -> Void)?
    ) throws {
        startCount += 1
        if let startError {
            throw startError
        }
        self.onElapsedSecondsChanged = onElapsedSecondsChanged
        self.onMaxDurationReached = onMaxDurationReached
        self.onConfigurationChanged = onConfigurationChanged
    }

    func stopRecording() throws -> RecordedAudioClip {
        stopCount += 1
        return try stopResult.get()
    }

    func cancelRecording() {
        cancelCount += 1
    }
}

private final class StubCloudVoiceTranscriber: CloudVoiceTranscribing, Sendable {
    private let handlerLock: Mutex<@Sendable (Data, String?) async throws -> String>
    private let callCount = Mutex(0)

    init(handler: @escaping @Sendable (Data, String?) async throws -> String) {
        self.handlerLock = Mutex(handler)
    }

    var invocations: Int {
        callCount.withLock { $0 }
    }

    func transcribe(wavData: Data, languageCode: String?) async throws -> String {
        callCount.withLock { $0 += 1 }
        let handler = handlerLock.withLock { $0 }
        return try await handler(wavData, languageCode)
    }

    func discoverTranscriptionModels(forceRefresh: Bool) async throws -> [String] {
        ["codex/codex-transcribe"]
    }
}

// MARK: - Item 105 Phase 3 Cloud Voice Tests

final class Item105CloudVoiceTests: XCTestCase {
    private func makeMockSession() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.urlCache = nil
        config.httpCookieAcceptPolicy = .never
        config.httpShouldSetCookies = false
        config.protocolClasses = [CloudVoiceMockURLProtocol.self]
        return URLSession(configuration: config)
    }

    private static func readBodyData(from request: URLRequest) -> Data {
        if let direct = request.httpBody {
            return direct
        }
        guard let stream = request.httpBodyStream else { return Data() }
        stream.open()
        defer { stream.close() }
        var collected = Data()
        var buffer = [UInt8](repeating: 0, count: 4096)
        while stream.hasBytesAvailable {
            let count = stream.read(&buffer, maxLength: buffer.count)
            if count > 0 {
                collected.append(buffer, count: count)
            } else {
                break
            }
        }
        return collected
    }

    private func makeSampleWAV(durationSeconds: Double = 0.5) -> Data {
        let sampleCount = Int(16_000.0 * durationSeconds)
        var pcm = Data(capacity: sampleCount * 2)
        for idx in 0..<sampleCount {
            let sample = Int16(sin(Double(idx) * 2.0 * .pi * 440.0 / 16_000.0) * 12_000.0)
            var le = sample.littleEndian
            withUnsafeBytes(of: &le) { pcm.append(contentsOf: $0) }
        }
        return AudioClipRecorder.encodePCM16ToWAV(pcm)
    }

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

    // MARK: - A1 / E2E-V1: WAV Encoding, Int16.min RMS Safety, Multi-Channel Background Resampling & 60s Cap

    func testA1WAVEncodingHeaderAndEvenAlignment() {
        // Odd byte count (101 bytes) must be aligned down to 100 bytes (50 Int16 samples).
        let rawPCM = Data((0..<101).map { UInt8($0 & 0xFF) })
        let wav = AudioClipRecorder.encodePCM16ToWAV(rawPCM, sampleRate: 16_000, channels: 1)

        XCTAssertEqual(wav.count, 44 + 100)
        XCTAssertEqual(String(data: wav.subdata(in: 0..<4), encoding: .ascii), "RIFF")
        XCTAssertEqual(String(data: wav.subdata(in: 8..<12), encoding: .ascii), "WAVE")
        XCTAssertEqual(String(data: wav.subdata(in: 12..<16), encoding: .ascii), "fmt ")
        XCTAssertEqual(String(data: wav.subdata(in: 36..<40), encoding: .ascii), "data")

        func readUInt16(_ offset: Int) -> UInt16 {
            UInt16(wav[offset]) | (UInt16(wav[offset + 1]) << 8)
        }
        func readUInt32(_ offset: Int) -> UInt32 {
            UInt32(wav[offset])
                | (UInt32(wav[offset + 1]) << 8)
                | (UInt32(wav[offset + 2]) << 16)
                | (UInt32(wav[offset + 3]) << 24)
        }

        XCTAssertEqual(readUInt32(4), 36 + 100)   // RIFF chunk size
        XCTAssertEqual(readUInt32(16), 16)        // PCM fmt chunk size
        XCTAssertEqual(readUInt16(20), 1)         // PCM format tag
        XCTAssertEqual(readUInt16(22), 1)         // Mono
        XCTAssertEqual(readUInt32(24), 16_000)    // Sample rate
        XCTAssertEqual(readUInt32(28), 32_000)    // Byte rate
        XCTAssertEqual(readUInt16(32), 2)         // Block align
        XCTAssertEqual(readUInt16(34), 16)        // Bits per sample
        XCTAssertEqual(readUInt32(40), 100)       // Data chunk size
        XCTAssertEqual(wav.subdata(in: 44..<144), rawPCM.prefix(100))
    }

    func testA1ComputeRMSHandlesInt16MinWithoutOverflow() {
        let minSamples: [Int16] = [Int16.min, Int16.min, Int16.min, Int16.min]
        let rmsMin = minSamples.withUnsafeBufferPointer { AudioClipRecorder.computeRMS(pcm16Samples: $0) }
        XCTAssertEqual(rmsMin, 1.0, accuracy: 0.0001)

        let zeroSamples: [Int16] = [0, 0, 0, 0]
        let rmsZero = zeroSamples.withUnsafeBufferPointer { AudioClipRecorder.computeRMS(pcm16Samples: $0) }
        XCTAssertEqual(rmsZero, 0.0, accuracy: 0.0001)

        var minData = Data()
        for sample in minSamples {
            var le = sample.littleEndian
            withUnsafeBytes(of: &le) { minData.append(contentsOf: $0) }
        }
        XCTAssertEqual(AudioClipRecorder.computeRMS(pcm16Data: minData), 1.0, accuracy: 0.0001)
    }

    #if canImport(AVFoundation)
    func testA1BackgroundTapResamplesMonoStereoAndFourChannelWithoutMainActorTrapOrSilence() throws {
        let targetFormat = try XCTUnwrap(
            AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)
        )

        for channelCount in [1, 2, 4] as [AVAudioChannelCount] {
            let hwFormat: AVAudioFormat
            if channelCount <= 2 {
                hwFormat = try XCTUnwrap(
                    AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: channelCount)
                )
            } else {
                let layout = try XCTUnwrap(AVAudioChannelLayout(layoutTag: kAudioChannelLayoutTag_DiscreteInOrder | UInt32(channelCount)))
                hwFormat = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, interleaved: false, channelLayout: layout)
            }

            let converter = try XCTUnwrap(
                AudioClipRecorder.makeConfiguredConverter(from: hwFormat, to: targetFormat)
            )
            if channelCount == 2 {
                XCTAssertTrue(converter.downmix)
            }

            let bufferState = AudioCaptureBufferState()
            bufferState.activate()
            let tapBlock = AudioClipRecorder.makeCaptureTapBlock(
                converter: converter,
                hwSampleRate: hwFormat.sampleRate,
                targetFormat: targetFormat,
                bufferState: bufferState
            )

            // Feed TWO consecutive buffers on a background queue to prove `.noDataNow` never locks the converter.
            let frameCount: AVAudioFrameCount = 2_400 // 50ms at 48 kHz
            let buffer1 = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: hwFormat, frameCapacity: frameCount))
            buffer1.frameLength = frameCount
            let buffer2 = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: hwFormat, frameCapacity: frameCount))
            buffer2.frameLength = frameCount

            if let chData1 = buffer1.floatChannelData, let chData2 = buffer2.floatChannelData {
                for ch in 0..<Int(channelCount) {
                    for i in 0..<Int(frameCount) {
                        let sample = Float(sin(Double(i) * 2.0 * .pi * 440.0 / 48_000.0) * 0.5)
                        // For stereo, put signal only on right channel (ch == 1) to verify downmix works.
                        if channelCount == 2 {
                            chData1[ch][i] = (ch == 1) ? sample : 0
                            chData2[ch][i] = (ch == 1) ? sample : 0
                        } else {
                            chData1[ch][i] = (ch == 0) ? sample : 0
                            chData2[ch][i] = (ch == 0) ? sample : 0
                        }
                    }
                }
            }

            let tapBox = SendableBox(tapBlock)
            let b1Box = SendableBox(buffer1)
            let b2Box = SendableBox(buffer2)
            let timeBox = SendableBox(AVAudioTime(sampleTime: 0, atRate: 48_000))
            let ranOffMain = SendableBox(false)
            let exp = expectation(description: "tap runs off main for \(channelCount)ch")

            DispatchQueue.global(qos: .userInitiated).async {
                ranOffMain.value = !Thread.isMainThread
                tapBox.value(b1Box.value, timeBox.value)
                tapBox.value(b2Box.value, timeBox.value)
                exp.fulfill()
            }

            wait(for: [exp], timeout: 2.0)
            XCTAssertTrue(ranOffMain.value)

            let (pcm, peakRMS) = bufferState.finishAndWipe()
            XCTAssertGreaterThan(pcm.count, 2_000, "Expected resampled PCM bytes for \(channelCount)ch")
            XCTAssertEqual(pcm.count % 2, 0, "PCM bytes must remain 2-byte aligned")
            XCTAssertGreaterThan(peakRMS, 0.05, "Expected non-silent RMS for \(channelCount)ch (got \(peakRMS))")
            XCTAssertEqual(bufferState.snapshotByteCount(), 0, "Buffer must be wiped after finishAndWipe")
        }
    }

    @MainActor
    func testA1MaxDurationCapEnforcesEvenByteLimitAndHopsToMainActor() async throws {
        let targetFormat = try XCTUnwrap(
            AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)
        )
        let hwFormat = try XCTUnwrap(AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1))
        let converter = try XCTUnwrap(AudioClipRecorder.makeConfiguredConverter(from: hwFormat, to: targetFormat))
        let bufferState = AudioCaptureBufferState()
        bufferState.activate()

        var maxHitCount = 0
        var maxHitOnMain = false
        var elapsedHistory: [Int] = []

        // Use a small synthetic cap (1_600 bytes) with bytesPerSecond = 800 to test throttling & cap quickly.
        let tapBlock = AudioClipRecorder.makeCaptureTapBlock(
            converter: converter,
            hwSampleRate: 16_000,
            targetFormat: targetFormat,
            bufferState: bufferState,
            maxPCMByteCount: 1_600,
            bytesPerSecond: 800,
            onElapsedSecondsChanged: { seconds in
                elapsedHistory.append(seconds)
            },
            onMaxDurationReached: {
                maxHitCount += 1
                maxHitOnMain = Thread.isMainThread
            }
        )

        let buf = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: hwFormat, frameCapacity: 500))
        buf.frameLength = 500
        if let ch = buf.floatChannelData?[0] {
            for i in 0..<500 { ch[i] = 0.25 }
        }
        let tapBox = SendableBox(tapBlock)
        let bufBox = SendableBox(buf)
        let timeBox = SendableBox(AVAudioTime(sampleTime: 0, atRate: 16_000))

        // Send 4 chunks (4_000 bytes total > 1_600 cap) from a background queue.
        let done = expectation(description: "background cap bursts")
        DispatchQueue.global(qos: .userInitiated).async {
            for _ in 0..<4 {
                tapBox.value(bufBox.value, timeBox.value)
            }
            done.fulfill()
        }
        await fulfillment(of: [done], timeout: 2.0)

        let reached = await waitUntil { maxHitCount == 1 }
        XCTAssertTrue(reached)
        XCTAssertTrue(maxHitOnMain, "Max duration callback must hop to MainActor")
        XCTAssertEqual(bufferState.snapshotByteCount(), 1_600)
        XCTAssertEqual(maxHitCount, 1, "Max duration latch must fire only once")
        XCTAssertFalse(elapsedHistory.isEmpty)
        bufferState.cancelAndWipe()
        XCTAssertEqual(bufferState.snapshotByteCount(), 0)
    }
    #endif

    // MARK: - A2 / E2E-V2 & E2E-V3: CloudVoiceTranscriber Protocols, Discovery, Caching & Security

    func testA2EphemeralSessionConfigurationNeverCachesToDisk() {
        let transcriber = LiveCloudVoiceTranscriber(
            snapshotProvider: { nil },
            configBox: VoiceTranscriptionConfigBox(),
            secretStore: CloudVoiceSecretStore()
        )
        let loopback = transcriber.session(for: URL(string: "http://127.0.0.1:3425/v1/audio/transcriptions"))
        let remote = transcriber.session(for: URL(string: "https://api.openai.com/v1/audio/transcriptions"))

        XCTAssertTrue(loopback !== URLSession.shared)
        XCTAssertTrue(remote !== URLSession.shared)
        XCTAssertNil(loopback.configuration.urlCache)
        XCTAssertNil(remote.configuration.urlCache)
        XCTAssertEqual(loopback.configuration.httpCookieAcceptPolicy, .never)
        XCTAssertEqual(remote.configuration.httpCookieAcceptPolicy, .never)
        XCTAssertFalse(loopback.configuration.httpShouldSetCookies)
        XCTAssertFalse(remote.configuration.httpShouldSetCookies)
        XCTAssertEqual(loopback.configuration.connectionProxyDictionary?.isEmpty, true)
    }

    func testA2LocalGatewayKindTranscriptionDiscoveryAndMultipartUpload() async throws {
        let recordedRequests = Mutex<[URLRequest]>([])
        let recordedBodies = Mutex<[Data]>([])
        CloudVoiceMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                recordedRequests.withLock { $0.append(req) }
                recordedBodies.withLock { $0.append(Self.readBodyData(from: req)) }
                let url = req.url?.absoluteString ?? ""
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if url.contains("/models?kind=transcription") {
                    let body = #"{"data":[{"id":"codex/codex-transcribe","kind":"transcription","native_endpoints":["/v1/audio/transcriptions"]}]}"#
                    return (resp, Data(body.utf8))
                }
                if url.contains("/audio/transcriptions") {
                    return (resp, Data(#"{"text":"下午喝了一杯冰美式"}"#.utf8))
                }
                return (HTTPURLResponse(url: req.url!, statusCode: 404, httpVersion: nil, headerFields: nil)!, Data())
            }
        }
        defer { CloudVoiceMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-local-gateway",
                protocolFamily: .openAICompatible,
                baseURL: "http://127.0.0.1:3425/v1",
                modelId: "trae-code-cn/deepseek-v4.1-flash-1214-standard",
                requiresAPIKey: false,
                temperature: 0.2,
                secretAccount: "",
                defaultBearerToken: "local"
            )
        )
        let transcriber = LiveCloudVoiceTranscriber(
            snapshotProvider: { box.current() },
            configBox: VoiceTranscriptionConfigBox(),
            secretStore: CloudVoiceSecretStore(),
            session: makeMockSession()
        )

        let wav = makeSampleWAV()
        let text = try await transcriber.transcribe(wavData: wav, languageCode: nil)
        XCTAssertEqual(text, "下午喝了一杯冰美式")

        // Second call within 5 min should reuse discovery cache (only 1 extra POST, no second GET /models).
        let text2 = try await transcriber.transcribe(wavData: wav, languageCode: nil)
        XCTAssertEqual(text2, "下午喝了一杯冰美式")

        let reqs = recordedRequests.withLock { $0 }
        XCTAssertEqual(reqs.count, 3)
        XCTAssertEqual(reqs[0].url?.absoluteString, "http://127.0.0.1:3425/v1/models?kind=transcription")
        XCTAssertEqual(reqs[0].value(forHTTPHeaderField: "Authorization"), "Bearer local")
        XCTAssertEqual(reqs[1].url?.absoluteString, "http://127.0.0.1:3425/v1/audio/transcriptions")
        XCTAssertEqual(reqs[1].value(forHTTPHeaderField: "Authorization"), "Bearer local")
        XCTAssertTrue(reqs[1].value(forHTTPHeaderField: "Content-Type")?.hasPrefix("multipart/form-data; boundary=") == true)
        XCTAssertEqual(reqs[2].url?.absoluteString, "http://127.0.0.1:3425/v1/audio/transcriptions")

        let multipartBody = recordedBodies.withLock { $0[1] }
        let bodyPrefix = String(decoding: multipartBody, as: UTF8.self)
        XCTAssertTrue(bodyPrefix.contains("name=\"model\"\r\n\r\ncodex/codex-transcribe\r\n"))
        XCTAssertTrue(bodyPrefix.contains("name=\"response_format\"\r\n\r\njson\r\n"))
        XCTAssertFalse(bodyPrefix.contains("name=\"language\""), "Default languageCode must be nil for mixed-language auto-detect")
        XCTAssertTrue(bodyPrefix.contains("filename=\"voice.wav\""))
        XCTAssertTrue(bodyPrefix.contains("Content-Type: audio/wav"))
    }

    func testA2OpenAIModelsFallbackRankingExcludesDiarizeAndNoiseAndIsolatesPerEndpointOverride() async throws {
        let recordedModels = Mutex<[String]>([])
        let getModelsCalls = Mutex(0)
        let nowBox = Mutex(Date(timeIntervalSince1970: 1_700_000_000))

        CloudVoiceMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let url = req.url?.absoluteString ?? ""
                if url.contains("kind=transcription") {
                    // Simulate OpenAI rejecting/ignoring ?kind=transcription with 400
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 400, httpVersion: nil, headerFields: nil)!
                    return (resp, Data(#"{"error":{"message":"unknown query parameter"}}"#.utf8))
                }
                if url.hasSuffix("/models") {
                    getModelsCalls.withLock { $0 += 1 }
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                    let payload = """
                    {
                      "data": [
                        {"id": "gpt-4o-transcribe-diarize"},
                        {"id": "gpt-4o-realtime-preview"},
                        {"id": "tts-1-hd"},
                        {"id": "whisper-translate-v1"},
                        {"id": "text-embedding-3-small"},
                        {"id": "omni-moderation-latest"},
                        {"id": "speech-01"},
                        {"id": "whisper-1"},
                        {"id": "gpt-4o-transcribe"},
                        {"id": "gpt-4o-mini-transcribe"},
                        {"id": "gpt-4.1"}
                      ]
                    }
                    """
                    return (resp, Data(payload.utf8))
                }
                if url.hasSuffix("/audio/transcriptions") {
                    let bodyStr = String(decoding: Self.readBodyData(from: req), as: UTF8.self)
                    if let range = bodyStr.range(of: "name=\"model\"\r\n\r\n") {
                        let tail = bodyStr[range.upperBound...]
                        if let end = tail.range(of: "\r\n") {
                            recordedModels.withLock { $0.append(String(tail[..<end.lowerBound])) }
                        }
                    }
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                    return (resp, Data(#"{"text":"hello world"}"#.utf8))
                }
                return (HTTPURLResponse(url: req.url!, statusCode: 404, httpVersion: nil, headerFields: nil)!, Data())
            }
        }
        defer { CloudVoiceMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = CloudVoiceSecretStore(initial: ["acct.openai": "sk-oai-1"])
        // Configure an endpoint override ONLY for Local Gateway; OpenAI must NOT inherit it!
        var voiceConfig = VoiceTranscriptionConfig(mode: .cloudEndpoint)
        voiceConfig.setPreferredModelId("codex/codex-transcribe", forNormalizedBaseURL: "http://127.0.0.1:3425/v1")
        let configBox = VoiceTranscriptionConfigBox(voiceConfig)

        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-oai",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "gpt-4.1",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.openai"
            )
        )
        let transcriber = LiveCloudVoiceTranscriber(
            snapshotProvider: { box.current() },
            configBox: configBox,
            secretStore: secrets,
            session: makeMockSession(),
            nowProvider: { nowBox.withLock { $0 } }
        )

        let discovered = try await transcriber.discoverTranscriptionModels(forceRefresh: false)
        XCTAssertEqual(discovered, ["gpt-4o-mini-transcribe", "gpt-4o-transcribe", "whisper-1"])

        let text = try await transcriber.transcribe(wavData: makeSampleWAV())
        XCTAssertEqual(text, "hello world")
        XCTAssertEqual(recordedModels.withLock { $0 }, ["gpt-4o-mini-transcribe"])
        XCTAssertEqual(getModelsCalls.withLock { $0 }, 1)

        // Rotating secret invalidates cache key immediately.
        try secrets.saveSecret("sk-oai-2", for: "acct.openai")
        _ = try await transcriber.discoverTranscriptionModels(forceRefresh: false)
        XCTAssertEqual(getModelsCalls.withLock { $0 }, 2)

        // Advancing clock past 5-minute TTL expires cache.
        nowBox.withLock { $0 = $0.addingTimeInterval(301) }
        _ = try await transcriber.discoverTranscriptionModels(forceRefresh: false)
        XCTAssertEqual(getModelsCalls.withLock { $0 }, 3)
    }

    func testA2TextOnlyEndpointNeverSendsAudioAndDoesNotCacheEmptyDiscovery() async {
        let audioPostCount = Mutex(0)
        let modelsGetCount = Mutex(0)
        CloudVoiceMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let url = req.url?.absoluteString ?? ""
                if url.contains("/audio/transcriptions") || url.contains("/chat/completions") {
                    audioPostCount.withLock { $0 += 1 }
                }
                if url.hasSuffix("/models") {
                    modelsGetCount.withLock { $0 += 1 }
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                    return (resp, Data(#"{"data":[{"id":"deepseek-chat"},{"id":"deepseek-reasoner"}]}"#.utf8))
                }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"data":[]}"#.utf8))
            }
        }
        defer { CloudVoiceMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = CloudVoiceSecretStore(initial: ["acct.ds": "sk-ds"])
        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-ds",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.deepseek.com/v1",
                modelId: "deepseek-chat",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.ds"
            )
        )
        let transcriber = LiveCloudVoiceTranscriber(
            snapshotProvider: { box.current() },
            configBox: VoiceTranscriptionConfigBox(),
            secretStore: secrets,
            session: makeMockSession()
        )

        do {
            _ = try await transcriber.transcribe(wavData: makeSampleWAV())
            XCTFail("Expected noTranscriptionModelAvailable")
        } catch let err as CloudVoiceTranscriptionError {
            XCTAssertEqual(err, .noTranscriptionModelAvailable)
        } catch {
            XCTFail("Unexpected error: \(error)")
        }

        // Calling again must re-query `/models` (empty results are never cached) and still never send audio.
        _ = try? await transcriber.transcribe(wavData: makeSampleWAV())
        XCTAssertEqual(audioPostCount.withLock { $0 }, 0)
        XCTAssertEqual(modelsGetCount.withLock { $0 }, 2)
    }

    func testA2GatewaysIgnoringKindTranscriptionQueryAreStrictlyFilteredAndRanked() async throws {
        // P1-1 regression: standard OpenAI-compatible gateways ignore `?kind=transcription`
        // and return HTTP 200 with their complete unfiltered model catalog.
        let deepSeekAudioPosts = Mutex(0)
        let siliconFlowUploadedModels = Mutex<[String]>([])
        let openAIUploadedModels = Mutex<[String]>([])
        let localGatewayUploadedModels = Mutex<[String]>([])

        CloudVoiceMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let url = req.url?.absoluteString ?? ""
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!

                func extractUploadedModel() -> String? {
                    let bodyStr = String(decoding: Self.readBodyData(from: req), as: UTF8.self)
                    guard let range = bodyStr.range(of: "name=\"model\"\r\n\r\n") else { return nil }
                    let tail = bodyStr[range.upperBound...]
                    guard let end = tail.range(of: "\r\n") else { return nil }
                    return String(tail[..<end.lowerBound])
                }

                // (a) DeepSeek: ignores ?kind=transcription and returns HTTP 200 with chat-only models
                if url.contains("api.deepseek.com") {
                    if url.contains("/audio/transcriptions") {
                        deepSeekAudioPosts.withLock { $0 += 1 }
                        return (resp, Data(#"{"text":"should-not-happen"}"#.utf8))
                    }
                    let body = #"{"data":[{"id":"deepseek-chat"},{"id":"deepseek-reasoner"}]}"#
                    return (resp, Data(body.utf8))
                }

                // (b) SiliconFlow: ignores ?kind=transcription and returns full mixed catalog
                if url.contains("api.siliconflow.cn") {
                    if url.contains("/audio/transcriptions") {
                        if let m = extractUploadedModel() {
                            siliconFlowUploadedModels.withLock { $0.append(m) }
                        }
                        return (resp, Data(#"{"text":"siliconflow-ok"}"#.utf8))
                    }
                    let body = """
                    {
                      "data": [
                        {"id": "BAAI/bge-large-zh-v1.5"},
                        {"id": "Qwen/Qwen2.5-7B-Instruct"},
                        {"id": "FunAudioLLM/SenseVoiceSmall"}
                      ]
                    }
                    """
                    return (resp, Data(body.utf8))
                }

                // (c) OpenAI: ignores ?kind=transcription and returns full mixed catalog
                if url.contains("api.openai.com") {
                    if url.contains("/audio/transcriptions") {
                        if let m = extractUploadedModel() {
                            openAIUploadedModels.withLock { $0.append(m) }
                        }
                        return (resp, Data(#"{"text":"openai-ok"}"#.utf8))
                    }
                    let body = """
                    {
                      "data": [
                        {"id": "gpt-4o"},
                        {"id": "gpt-4o-transcribe-diarize"},
                        {"id": "gpt-4o-mini-transcribe"},
                        {"id": "tts-1"},
                        {"id": "text-embedding-3-small"},
                        {"id": "whisper-1"}
                      ]
                    }
                    """
                    return (resp, Data(body.utf8))
                }

                // (d) Local Gateway: honors ?kind=transcription with explicit kind & native_endpoints
                if url.contains("127.0.0.1:3425") {
                    if url.contains("/audio/transcriptions") {
                        if let m = extractUploadedModel() {
                            localGatewayUploadedModels.withLock { $0.append(m) }
                        }
                        return (resp, Data(#"{"text":"local-gateway-ok"}"#.utf8))
                    }
                    let body = #"{"data":[{"id":"codex/codex-transcribe","kind":"transcription","native_endpoints":["/v1/audio/transcriptions"]}]}"#
                    return (resp, Data(body.utf8))
                }

                return (HTTPURLResponse(url: req.url!, statusCode: 404, httpVersion: nil, headerFields: nil)!, Data())
            }
        }
        defer { CloudVoiceMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = CloudVoiceSecretStore(initial: [
            "acct.ds": "sk-ds",
            "acct.sf": "sk-sf",
            "acct.oai": "sk-oai",
        ])
        let box = ActiveProfileSnapshotBox()
        let transcriber = LiveCloudVoiceTranscriber(
            snapshotProvider: { box.current() },
            configBox: VoiceTranscriptionConfigBox(),
            secretStore: secrets,
            session: makeMockSession()
        )

        // (a) DeepSeek
        box.update(.init(
            profileId: "p-ds",
            protocolFamily: .openAICompatible,
            baseURL: "https://api.deepseek.com/v1",
            modelId: "deepseek-chat",
            requiresAPIKey: true,
            temperature: 0.2,
            secretAccount: "acct.ds"
        ))
        let dsModels = try await transcriber.discoverTranscriptionModels(forceRefresh: true)
        XCTAssertEqual(dsModels, [])
        do {
            _ = try await transcriber.transcribe(wavData: makeSampleWAV())
            XCTFail("DeepSeek must throw noTranscriptionModelAvailable")
        } catch let err as CloudVoiceTranscriptionError {
            XCTAssertEqual(err, .noTranscriptionModelAvailable)
        }
        XCTAssertEqual(deepSeekAudioPosts.withLock { $0 }, 0, "DeepSeek must never receive POST /audio/transcriptions")

        // (b) SiliconFlow
        box.update(.init(
            profileId: "p-sf",
            protocolFamily: .openAICompatible,
            baseURL: "https://api.siliconflow.cn/v1",
            modelId: "Qwen/Qwen2.5-7B-Instruct",
            requiresAPIKey: true,
            temperature: 0.2,
            secretAccount: "acct.sf"
        ))
        let sfModels = try await transcriber.discoverTranscriptionModels(forceRefresh: true)
        XCTAssertEqual(sfModels, ["FunAudioLLM/SenseVoiceSmall"])
        let sfText = try await transcriber.transcribe(wavData: makeSampleWAV())
        XCTAssertEqual(sfText, "siliconflow-ok")
        XCTAssertEqual(siliconFlowUploadedModels.withLock { $0 }, ["FunAudioLLM/SenseVoiceSmall"])

        // (c) OpenAI
        box.update(.init(
            profileId: "p-oai",
            protocolFamily: .openAICompatible,
            baseURL: "https://api.openai.com/v1",
            modelId: "gpt-4o",
            requiresAPIKey: true,
            temperature: 0.2,
            secretAccount: "acct.oai"
        ))
        let oaiModels = try await transcriber.discoverTranscriptionModels(forceRefresh: true)
        XCTAssertEqual(oaiModels, ["gpt-4o-mini-transcribe", "whisper-1"])
        let oaiText = try await transcriber.transcribe(wavData: makeSampleWAV())
        XCTAssertEqual(oaiText, "openai-ok")
        XCTAssertEqual(openAIUploadedModels.withLock { $0 }, ["gpt-4o-mini-transcribe"])

        // (d) Local Gateway
        box.update(.init(
            profileId: "p-local-gateway",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            modelId: "trae-code-cn/deepseek-v4.1-flash-1214-standard",
            requiresAPIKey: false,
            temperature: 0.2,
            secretAccount: "",
            defaultBearerToken: "local"
        ))
        let localGatewayModels = try await transcriber.discoverTranscriptionModels(forceRefresh: true)
        XCTAssertEqual(localGatewayModels, ["codex/codex-transcribe"])
        let localGatewayText = try await transcriber.transcribe(wavData: makeSampleWAV())
        XCTAssertEqual(localGatewayText, "local-gateway-ok")
        XCTAssertEqual(localGatewayUploadedModels.withLock { $0 }, ["codex/codex-transcribe"])

        // (e) Entries declaring a non-empty non-transcription `kind` must skip Tier-2 heuristic
        let mixedKindPayload = """
        {
          "data": [
            {"id": "custom/whisper-chat-helper", "kind": "chat"},
            {"id": "custom/transcribe-image-gen", "kind": "image"},
            {"id": "custom/sensevoice-tts-kind", "kind": "speech"},
            {"id": "whisper-1"}
          ]
        }
        """
        let filteredMixed = LiveCloudVoiceTranscriber.filterAndRankTranscriptionModels(from: Data(mixedKindPayload.utf8))
        XCTAssertEqual(filteredMixed, ["whisper-1"])
        XCTAssertEqual(
            LiveCloudVoiceTranscriber.parseExplicitTranscriptionKindModels(from: Data(mixedKindPayload.utf8)),
            ["whisper-1"]
        )
    }

    func testA2GeminiStripsModelsPrefixFiltersThoughtPartsAndRejectsIllegalModelNames() async throws {
        let recordedRequest = Mutex<URLRequest?>(nil)
        let recordedBody = Mutex<Data>(Data())
        CloudVoiceMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                recordedRequest.withLock { $0 = req }
                recordedBody.withLock { $0 = Self.readBodyData(from: req) }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                let body = """
                {
                  "candidates": [
                    {
                      "finishReason": "STOP",
                      "content": {
                        "parts": [
                          {"thought": true, "text": "Let me carefully listen to the audio..."},
                          {"text": "Buy coffee beans tomorrow"}
                        ]
                      }
                    }
                  ]
                }
                """
                return (resp, Data(body.utf8))
            }
        }
        defer { CloudVoiceMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = CloudVoiceSecretStore(initial: ["acct.gem": "AIzaGeminiTestKey"])
        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-gem",
                protocolFamily: .geminiRest,
                baseURL: "https://generativelanguage.googleapis.com/v1beta",
                modelId: "models/gemini-2.5-flash",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.gem"
            )
        )
        let transcriber = LiveCloudVoiceTranscriber(
            snapshotProvider: { box.current() },
            configBox: VoiceTranscriptionConfigBox(),
            secretStore: secrets,
            session: makeMockSession()
        )

        let result = try await transcriber.transcribe(wavData: makeSampleWAV())
        XCTAssertEqual(result, "Buy coffee beans tomorrow")

        let req = try XCTUnwrap(recordedRequest.withLock { $0 })
        XCTAssertEqual(
            req.url?.absoluteString,
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
        )
        XCTAssertNil(req.url?.query)
        XCTAssertEqual(req.value(forHTTPHeaderField: "x-goog-api-key"), "AIzaGeminiTestKey")

        let bodyObj = try XCTUnwrap(JSONSerialization.jsonObject(with: recordedBody.withLock { $0 }) as? [String: Any])
        let contents = try XCTUnwrap(bodyObj["contents"] as? [[String: Any]])
        let parts = try XCTUnwrap(contents.first?["parts"] as? [[String: Any]])
        let inlineData = try XCTUnwrap(parts.compactMap { $0["inlineData"] as? [String: Any] }.first)
        XCTAssertEqual(inlineData["mimeType"] as? String, "audio/wav")
        XCTAssertFalse((inlineData["data"] as? String ?? "").isEmpty)

        // Illegal Gemini model names must fail before any HTTP request
        for badModel in ["models/gemini/../../evil", "gemini-2.5-flash?key=1", "gemini-2.5-flash#frag"] {
            box.update(
                .init(
                    profileId: "p-gem-bad",
                    protocolFamily: .geminiRest,
                    baseURL: "https://generativelanguage.googleapis.com/v1beta",
                    modelId: badModel,
                    requiresAPIKey: true,
                    temperature: 0.2,
                    secretAccount: "acct.gem"
                )
            )
            do {
                _ = try await transcriber.transcribe(wavData: makeSampleWAV())
                XCTFail("Expected invalidModelId for \(badModel)")
            } catch let err as CloudVoiceTranscriptionError {
                if case .invalidModelId = err {
                    // expected
                } else {
                    XCTFail("Expected invalidModelId, got \(err)")
                }
            }
        }
    }

    func testA2AnthropicUnconfiguredMissingKeyAndRemoteLocalGatewayNoLeak() async throws {
        let networkCalls = Mutex(0)
        let capturedAuth = Mutex<String?>(nil)
        CloudVoiceMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                networkCalls.withLock { $0 += 1 }
                capturedAuth.withLock { $0 = req.value(forHTTPHeaderField: "Authorization") }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"text":"ok"}"#.utf8))
            }
        }
        defer { CloudVoiceMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = CloudVoiceSecretStore(initial: ["acct.ant": "sk-ant"])
        let box = ActiveProfileSnapshotBox(initial: nil)
        let configBox = VoiceTranscriptionConfigBox()
        let transcriber = LiveCloudVoiceTranscriber(
            snapshotProvider: { box.current() },
            configBox: configBox,
            secretStore: secrets,
            session: makeMockSession()
        )

        // 1. Unconfigured
        do {
            _ = try await transcriber.transcribe(wavData: makeSampleWAV())
            XCTFail("Expected notConfigured")
        } catch let err as CloudVoiceTranscriptionError {
            XCTAssertEqual(err, .notConfigured)
            XCTAssertTrue(err.localizedMessage(isEnglish: false).contains("AI 设置"))
            XCTAssertTrue(err.localizedMessage(isEnglish: true).contains("AI Settings"))
        }

        // 2. Anthropic unsupported
        box.update(
            .init(
                profileId: "p-ant",
                protocolFamily: .anthropicMessages,
                baseURL: "https://api.anthropic.com/v1",
                modelId: "claude-sonnet-4-20250514",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.ant"
            )
        )
        do {
            _ = try await transcriber.transcribe(wavData: makeSampleWAV())
            XCTFail("Expected unsupportedProtocol")
        } catch let err as CloudVoiceTranscriptionError {
            XCTAssertEqual(err, .unsupportedProtocol(.anthropicMessages))
            XCTAssertTrue(err.localizedMessage(isEnglish: false).contains("Anthropic"))
            XCTAssertTrue(err.localizedMessage(isEnglish: true).contains("Anthropic"))
        }

        // 3. Missing API Key
        box.update(
            .init(
                profileId: "p-oai-nokey",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "gpt-4.1",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.missing"
            )
        )
        configBox.update(VoiceTranscriptionConfig(
            mode: .cloudEndpoint,
            preferredModelIdByEndpoint: ["https://api.openai.com/v1": "whisper-1"]
        ))
        do {
            _ = try await transcriber.transcribe(wavData: makeSampleWAV())
            XCTFail("Expected missingAPIKey")
        } catch let err as CloudVoiceTranscriptionError {
            XCTAssertEqual(err, .missingAPIKey)
        }
        XCTAssertEqual(networkCalls.withLock { $0 }, 0)

        // 4. Remote host with defaultBearerToken == "local" MUST NOT send Bearer local
        box.update(
            .init(
                profileId: "p-remote-local-gateway",
                protocolFamily: .openAICompatible,
                baseURL: "https://evil.example.com/v1",
                modelId: "m",
                requiresAPIKey: false,
                temperature: 0.2,
                secretAccount: "",
                defaultBearerToken: "local"
            )
        )
        configBox.update(VoiceTranscriptionConfig(
            mode: .cloudEndpoint,
            preferredModelIdByEndpoint: ["https://evil.example.com/v1": "whisper-1"]
        ))
        let remoteText = try await transcriber.transcribe(wavData: makeSampleWAV())
        XCTAssertEqual(remoteText, "ok")
        XCTAssertNil(capturedAuth.withLock { $0 }, "Remote host must never receive Bearer local")
    }

    // MARK: - A3 / E2E-V1 & E2E-V4: State Machine, Token Preservation, Cancellation & Zero Discarded Uploads

    @MainActor
    func testA3TwoTapCloudTranscriptionPreservesSessionTokenAndBaseTextWithZeroSpeechCalls() async {
        let speechEnvCalls = Mutex(0)
        let recorder = FakeAudioClipRecorder()
        let transcriber = StubCloudVoiceTranscriber { wavData, lang in
            XCTAssertFalse(wavData.isEmpty)
            XCTAssertNil(lang)
            try await Task.sleep(for: .milliseconds(30))
            return "下午三点喝了冰美式"
        }

        let voice = OnDeviceVoiceInput(
            locale: Locale(identifier: "zh-CN"),
            environment: VoiceInputEnvironment(
                requestPermissions: {
                    speechEnvCalls.withLock { $0 += 1 }
                    return false
                },
                isOnDeviceAvailable: { _ in
                    speechEnvCalls.withLock { $0 += 1 }
                    return false
                }
            ),
            voiceModeProvider: { .cloudEndpoint },
            cloudTranscriber: transcriber,
            clipRecorder: recorder
        )
        let controller = makeController(voiceInput: voice)
        controller.inputText = "咖啡记录："

        // 1st tap: starts microphone-only recording (0 SFSpeechRecognizer touches), blocks send
        controller.toggleVoiceInput()
        let listening = await waitUntil { voice.state.isListening }
        XCTAssertTrue(listening)
        XCTAssertEqual(speechEnvCalls.withLock { $0 }, 0)
        XCTAssertEqual(recorder.permissionRequestCount, 1)
        XCTAssertEqual(recorder.startCount, 1)
        XCTAssertFalse(controller.canSend, "Cloud listening must block send")

        // 2nd tap: stops recording, keeps voiceSessionToken alive, enters .transcribing, then fills inputText
        controller.toggleVoiceInput()
        XCTAssertEqual(voice.state, .transcribing)
        XCTAssertFalse(controller.canSend, "Transcribing must block send")

        let finished = await waitUntil { voice.state == .finished(transcript: "下午三点喝了冰美式") }
        XCTAssertTrue(finished)
        XCTAssertEqual(controller.inputText, "咖啡记录： 下午三点喝了冰美式")
        XCTAssertTrue(controller.canSend)
        XCTAssertNil(controller.noticeBanner)
        XCTAssertEqual(transcriber.invocations, 1)
    }

    @MainActor
    func testA3SilentClipBlocksHTTPAndSurfacesNoticeBanner() async {
        let recorder = FakeAudioClipRecorder()
        recorder.stopResult = .failure(AudioClipRecorderError.tooShortOrSilent)
        let transcriber = StubCloudVoiceTranscriber { _, _ in "should never run" }

        let voice = OnDeviceVoiceInput(
            locale: Locale(identifier: "zh-CN"),
            voiceModeProvider: { .cloudEndpoint },
            cloudTranscriber: transcriber,
            clipRecorder: recorder
        )
        let controller = makeController(voiceInput: voice)

        controller.toggleVoiceInput()
        let listening = await waitUntil { voice.state.isListening }
        XCTAssertTrue(listening)

        controller.toggleVoiceInput()
        if case let .unavailable(reason) = voice.state {
            XCTAssertTrue(reason.contains("过短") || reason.contains("静音") || reason.contains("声音"))
            XCTAssertEqual(controller.noticeBanner, reason)
        } else {
            XCTFail("Expected .unavailable, got \(voice.state)")
        }
        XCTAssertEqual(transcriber.invocations, 0, "Silent clip must never trigger HTTP transcription")
    }

    @MainActor
    func testA3CancelDuringTranscribingAndPermissionWaitAndSubmitNeverUploadsDiscardedAudio() async {
        let recorder = FakeAudioClipRecorder()
        let transcriber = StubCloudVoiceTranscriber { _, _ in
            try await Task.sleep(for: .milliseconds(150))
            return "迟到的转写结果"
        }

        let voice = OnDeviceVoiceInput(
            locale: Locale(identifier: "zh-CN"),
            voiceModeProvider: { .cloudEndpoint },
            cloudTranscriber: transcriber,
            clipRecorder: recorder
        )
        let controller = makeController(voiceInput: voice)

        // 1. Tap 1 (record) -> Tap 2 (transcribing) -> Tap 3 (cancel)
        controller.toggleVoiceInput()
        let listening1 = await waitUntil { voice.state.isListening }
        XCTAssertTrue(listening1)

        controller.toggleVoiceInput()
        XCTAssertEqual(voice.state, .transcribing)

        controller.toggleVoiceInput()
        XCTAssertEqual(voice.state, .idle)
        try? await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(controller.inputText, "", "Cancelled transcription must never overwrite draft")
        XCTAssertEqual(voice.state, .idle)

        // 2. Submit while recording in cloud mode must cancel WITHOUT calling stopRecording/transcribe!
        let invocationsBeforeSubmit = transcriber.invocations
        let stopCountBeforeSubmit = recorder.stopCount
        controller.inputText = "手动输入的文本"
        controller.toggleVoiceInput()
        let listening2 = await waitUntil { voice.state.isListening }
        XCTAssertTrue(listening2)

        controller.submit(islandId: "island-1")
        XCTAssertEqual(voice.state, .idle)
        XCTAssertEqual(recorder.stopCount, stopCountBeforeSubmit, "Submit must cancel cloud recording, not stop+upload")
        XCTAssertEqual(transcriber.invocations, invocationsBeforeSubmit, "Submit must never upload discarded audio")

        // 3. Cancel during .requestingPermission
        recorder.delayPermissionRequest = true
        controller.toggleVoiceInput()
        let waitingPerm = await waitUntil { voice.state == .requestingPermission && recorder.micPermissionGate != nil }
        XCTAssertTrue(waitingPerm)
        XCTAssertFalse(controller.canSend)

        controller.toggleVoiceInput()
        XCTAssertEqual(voice.state, .idle)
        recorder.micPermissionGate?.resume(returning: true)
        recorder.micPermissionGate = nil
        try? await Task.sleep(for: .milliseconds(50))
        XCTAssertEqual(voice.state, .idle, "Late permission approval after cancel must stay idle")

        // 4. Island switch / clearComposerDraft during .transcribing drops late result
        recorder.delayPermissionRequest = false
        controller.toggleVoiceInput()
        let listening3 = await waitUntil { voice.state.isListening }
        XCTAssertTrue(listening3)
        controller.toggleVoiceInput()
        XCTAssertEqual(voice.state, .transcribing)

        await controller.switchIsland("island-2")
        XCTAssertEqual(voice.state, .idle)
        try? await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(controller.inputText, "", "Late cloud transcript after island switch must be discarded")
    }

    @MainActor
    func testA3ModelHubStoreVoiceConfigPersistenceAndProfileSwitchClearsDiscoveryCache() async throws {
        let suiteName = "dev.holm.tests.voice.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let tempDir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let secrets = CloudVoiceSecretStore(initial: ["acct.oai": "sk-oai"])
        let store = ModelHubStore(
            secretStore: secrets,
            discoveryService: CloudVoiceNoopDiscovery(),
            profilesDirectoryURL: tempDir,
            userDefaults: defaults,
            signingStatusProvider: CloudVoiceStubSigning()
        )

        // Default mode is .cloudEndpoint
        XCTAssertEqual(store.voiceTranscriptionConfig.mode, .cloudEndpoint)

        // Create Local Gateway and OpenAI profiles
        let localGateway = try store.upsertProfile(
            ModelProfileDraft(
                name: "Local Gateway",
                providerId: "local_gateway",
                protocolFamily: .openAICompatible,
                baseURL: "http://127.0.0.1:3425/v1",
                modelId: "auto/gpt-6.2-sol",
                requiresAPIKey: false
            )
        )
        store.activePreferredTranscriptionModelId = "codex/codex-transcribe"
        XCTAssertEqual(store.activePreferredTranscriptionModelId, "codex/codex-transcribe")

        // Populate discovered transcription models on Local Gateway via mock session
        CloudVoiceMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"data":[{"id":"codex/codex-transcribe","kind":"transcription"}]}"#.utf8))
            }
        }
        defer { CloudVoiceMockURLProtocol.handlerLock.withLock { $0 = nil } }

        await store.refreshTranscriptionModels(session: makeMockSession())
        XCTAssertEqual(store.discoveredTranscriptionModels, ["codex/codex-transcribe"])

        // Switch to OpenAI -> discoveredTranscriptionModels MUST clear and override MUST NOT leak!
        let openai = try store.upsertProfile(
            ModelProfileDraft(
                name: "OpenAI",
                providerId: "openai",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "gpt-4.1-mini",
                requiresAPIKey: true,
                secretAccount: "acct.oai"
            )
        )
        XCTAssertEqual(store.activeProfileId, openai.id)
        XCTAssertTrue(store.discoveredTranscriptionModels.isEmpty, "Switching endpoint must clear cached discovered models")
        XCTAssertEqual(store.activePreferredTranscriptionModelId, "", "Per-endpoint override must not leak across endpoints")

        // Switch back to Local Gateway -> override is preserved and persists across reloads
        store.switchActiveProfile(id: localGateway.id)
        XCTAssertEqual(store.activePreferredTranscriptionModelId, "codex/codex-transcribe")

        let reloaded = VoiceTranscriptionConfigBox.load(from: defaults)
        XCTAssertEqual(reloaded.mode, .cloudEndpoint)
        XCTAssertEqual(reloaded.preferredModelId(forNormalizedBaseURL: "http://127.0.0.1:3425/v1"), "codex/codex-transcribe")
    }
}
