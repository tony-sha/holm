import Foundation
import Synchronization

#if canImport(AVFoundation)
@preconcurrency import AVFoundation
#endif

/// Errors raised while capturing or encoding a short in-memory voice clip.
public enum AudioClipRecorderError: Error, Sendable, Equatable {
    case permissionDenied
    case noInputDevice
    case audioEngineFailed(String)
    case deviceConfigurationChanged
    case tooShortOrSilent
    case unsupportedPlatform

    public func localizedReason(isEnglish: Bool) -> String {
        switch self {
        case .permissionDenied:
            return isEnglish
                ? "Microphone permission is off. Allow Holm in System Settings → Privacy & Security, or keep typing."
                : "未开启麦克风权限，请在系统「隐私与安全性」中允许 Holm 使用麦克风，也可继续键盘输入。"
        case .noInputDevice:
            return isEnglish
                ? "No microphone input available on this device."
                : "当前设备暂无可用麦克风输入。"
        case .audioEngineFailed:
            return isEnglish
                ? "Could not start the microphone. You can keep typing."
                : "无法启动麦克风，可继续使用键盘输入。"
        case .deviceConfigurationChanged:
            return isEnglish
                ? "Audio input device changed while recording. Tap the microphone to try again."
                : "录音期间音频输入设备发生变化，请重新点击麦克风重试。"
        case .tooShortOrSilent:
            return isEnglish
                ? "Recording was too short or silent. Tap the microphone and speak clearly."
                : "录音过短或未检测到清晰声音，请重试。"
        case .unsupportedPlatform:
            return isEnglish
                ? "Voice recording is not supported on this platform."
                : "当前平台暂不支持语音录制，可继续使用键盘输入。"
        }
    }
}

/// Completed in-memory 16 kHz mono PCM16 WAV clip ready for upload.
public struct RecordedAudioClip: Sendable, Equatable {
    public let wavData: Data
    public let durationSeconds: Double
    public let peakRMS: Float
    public let pcmByteCount: Int

    public init(
        wavData: Data,
        durationSeconds: Double,
        peakRMS: Float,
        pcmByteCount: Int
    ) {
        self.wavData = wavData
        self.durationSeconds = durationSeconds
        self.peakRMS = peakRMS
        self.pcmByteCount = pcmByteCount
    }
}

/// Abstraction over live microphone capture so unit tests can drive cloud transcription
/// deterministically without accessing real audio hardware.
@MainActor
public protocol AudioClipRecording: AnyObject {
    func requestMicrophonePermission() async -> Bool
    func startRecording(
        onElapsedSecondsChanged: (@MainActor @Sendable (Int) -> Void)?,
        onMaxDurationReached: (@MainActor @Sendable () -> Void)?,
        onConfigurationChanged: (@MainActor @Sendable () -> Void)?
    ) throws
    func stopRecording() throws -> RecordedAudioClip
    func cancelRecording()
}

/// Pure non-isolated mutable PCM buffer protected by `Mutex`, kept strictly outside `@MainActor`
/// so real-time audio callbacks never touch main-executor isolation assertions.
internal final class AudioCaptureBufferState: Sendable {
    struct Storage {
        var pcmBytes: Data = Data()
        var peakRMS: Float = 0
        var lastReportedWholeSecond: Int = 0
        var didReachMaxDuration: Bool = false
        var isActive: Bool = false

        mutating func wipe() {
            if !pcmBytes.isEmpty {
                pcmBytes.resetBytes(in: 0..<pcmBytes.count)
            }
            pcmBytes = Data()
            peakRMS = 0
            lastReportedWholeSecond = 0
            didReachMaxDuration = false
            isActive = false
        }
    }

    private let mutex = Mutex(Storage())

    init() {}

    func activate(initialCapacity: Int = 64_000) {
        mutex.withLock { storage in
            storage.wipe()
            storage.pcmBytes.reserveCapacity(initialCapacity)
            storage.isActive = true
        }
    }

    struct AppendOutcome: Sendable {
        let elapsedSecondsToReport: Int?
        let reachedMaxDurationNow: Bool
    }

    func appendPCM16(
        bytes: UnsafeRawPointer,
        byteCount: Int,
        chunkRMS: Float,
        maxPCMByteCount: Int,
        bytesPerSecond: Int
    ) -> AppendOutcome {
        mutex.withLock { storage in
            guard storage.isActive, !storage.didReachMaxDuration else {
                return AppendOutcome(elapsedSecondsToReport: nil, reachedMaxDurationNow: false)
            }
            let remaining = max(0, maxPCMByteCount - storage.pcmBytes.count)
            // Keep strictly 2-byte aligned (Int16 sample boundary).
            let alignedCopyCount = min(byteCount, remaining) & ~1
            if alignedCopyCount > 0 {
                storage.pcmBytes.append(
                    bytes.assumingMemoryBound(to: UInt8.self),
                    count: alignedCopyCount
                )
                if chunkRMS > storage.peakRMS {
                    storage.peakRMS = chunkRMS
                }
            }

            let wholeSecond = bytesPerSecond > 0 ? (storage.pcmBytes.count / bytesPerSecond) : 0
            var reportSecond: Int?
            if wholeSecond > storage.lastReportedWholeSecond {
                storage.lastReportedWholeSecond = wholeSecond
                reportSecond = wholeSecond
            }

            let reachedNow = storage.pcmBytes.count >= maxPCMByteCount
            if reachedNow {
                storage.didReachMaxDuration = true
            }
            return AppendOutcome(
                elapsedSecondsToReport: reportSecond,
                reachedMaxDurationNow: reachedNow
            )
        }
    }

    func finishAndWipe() -> (pcmBytes: Data, peakRMS: Float) {
        mutex.withLock { storage in
            let copy = Data(storage.pcmBytes)
            let rms = storage.peakRMS
            storage.wipe()
            return (copy, rms)
        }
    }

    func cancelAndWipe() {
        mutex.withLock { storage in
            storage.wipe()
        }
    }

    func snapshotByteCount() -> Int {
        mutex.withLock { $0.pcmBytes.count }
    }

    func snapshotPeakRMS() -> Float {
        mutex.withLock { $0.peakRMS }
    }
}

/// Pure microphone-only in-memory WAV clip recorder (zero `Speech` imports).
///
/// Guarantees:
/// - Requests ONLY microphone permission (`AVCaptureDevice` / `AVAudioApplication`), never touches
///   `SFSpeechRecognizer` so macOS Dictation disabled (`kLSRErrorDomain Code=201`) never interferes.
/// - All `AVAudioEngine` tap and converter callbacks are constructed in `nonisolated static` helpers
///   with zero `@MainActor` runtime executor assertions (`swift_task_isCurrentExecutorWithFlagsImpl`).
/// - Captures in memory only, hard-capped at 60 seconds (`1_920_000` PCM16 bytes), and zeroes out
///   the internal buffer immediately on stop or cancel.
@MainActor
public final class AudioClipRecorder: AudioClipRecording {
    public nonisolated static let targetSampleRate: Double = 16_000
    public nonisolated static let targetSampleRateUInt32: UInt32 = 16_000
    public nonisolated static let targetChannels: UInt16 = 1
    public nonisolated static let bytesPerSample: Int = 2
    public nonisolated static let bytesPerSecond: Int = Int(targetSampleRateUInt32) * Int(targetChannels) * bytesPerSample
    public nonisolated static let maxDurationSeconds: Int = 60
    public nonisolated static let maxPCMByteCount: Int = 1_920_000 // 60s * 16_000 * 2 (even Int16 boundary)
    public nonisolated static let minPCMByteCount: Int = 8_000     // 0.25s * 16_000 * 2
    public nonisolated static let minPeakRMS: Float = 0.003

    private let bufferState = AudioCaptureBufferState()

    #if canImport(AVFoundation)
    private var audioEngine: AVAudioEngine?
    private var configChangeObserver: NSObjectProtocol?
    #endif

    public init() {}

    // MARK: - Pure Non-Isolated Encoding & DSP Helpers

    /// Encodes 16-bit signed little-endian PCM into a standard 44-byte RIFF/WAVE container.
    public nonisolated static func encodePCM16ToWAV(
        _ pcmBytes: Data,
        sampleRate: UInt32 = 16_000,
        channels: UInt16 = 1
    ) -> Data {
        let alignedLength = pcmBytes.count & ~1
        let dataSize = UInt32(truncatingIfNeeded: alignedLength)
        let riffChunkSize = UInt32(36) &+ dataSize
        let bitsPerSample: UInt16 = 16
        let blockAlign: UInt16 = channels &* (bitsPerSample / 8)
        let byteRate: UInt32 = sampleRate &* UInt32(blockAlign)

        var wav = Data(capacity: 44 + alignedLength)
        wav.append(contentsOf: [0x52, 0x49, 0x46, 0x46]) // "RIFF"
        appendLittleEndian(riffChunkSize, to: &wav)
        wav.append(contentsOf: [0x57, 0x41, 0x56, 0x45]) // "WAVE"
        wav.append(contentsOf: [0x66, 0x6D, 0x74, 0x20]) // "fmt "
        appendLittleEndian(UInt32(16), to: &wav)          // PCM subchunk size
        appendLittleEndian(UInt16(1), to: &wav)           // AudioFormat = 1 (PCM)
        appendLittleEndian(channels, to: &wav)
        appendLittleEndian(sampleRate, to: &wav)
        appendLittleEndian(byteRate, to: &wav)
        appendLittleEndian(blockAlign, to: &wav)
        appendLittleEndian(bitsPerSample, to: &wav)
        wav.append(contentsOf: [0x64, 0x61, 0x74, 0x61]) // "data"
        appendLittleEndian(dataSize, to: &wav)
        if alignedLength > 0 {
            wav.append(pcmBytes.prefix(alignedLength))
        }
        return wav
    }

    private nonisolated static func appendLittleEndian<T: FixedWidthInteger>(_ value: T, to data: inout Data) {
        var le = value.littleEndian
        withUnsafeBytes(of: &le) { bytes in
            data.append(contentsOf: bytes)
        }
    }

    /// Computes normalized RMS in `[0, 1]` from signed 16-bit PCM samples.
    /// Uses `Float(sample) / 32768.0` directly and NEVER calls `abs(Int16)`, preventing
    /// `Int16.min` (`-32768`) integer-overflow traps.
    public nonisolated static func computeRMS(pcm16Samples: UnsafeBufferPointer<Int16>) -> Float {
        guard !pcm16Samples.isEmpty else { return 0 }
        var sumSquares: Double = 0
        for sample in pcm16Samples {
            let normalized = Double(Float(sample) / 32768.0)
            sumSquares += normalized * normalized
        }
        return Float(sqrt(sumSquares / Double(pcm16Samples.count)))
    }

    /// Convenience RMS computation over raw little-endian Int16 PCM bytes (for unit testing).
    public nonisolated static func computeRMS(pcm16Data: Data) -> Float {
        let sampleCount = pcm16Data.count / MemoryLayout<Int16>.size
        guard sampleCount > 0 else { return 0 }
        var sumSquares: Double = 0
        pcm16Data.withUnsafeBytes { raw in
            for idx in 0..<sampleCount {
                let offset = idx * 2
                let lo = UInt16(raw[offset])
                let hi = UInt16(raw[offset + 1]) << 8
                let sample = Int16(bitPattern: lo | hi)
                let normalized = Double(Float(sample) / 32768.0)
                sumSquares += normalized * normalized
            }
        }
        return Float(sqrt(sumSquares / Double(sampleCount)))
    }

    #if canImport(AVFoundation)
    /// Configures an `AVAudioConverter` from hardware input format to 16 kHz mono Int16,
    /// explicitly enabling stereo downmix and forcing `channelMap = [0]` for multi-channel
    /// interfaces (4ch/8ch USB interfaces where default `channelMap` can be `[-1]` / silent).
    internal nonisolated static func makeConfiguredConverter(
        from hwFormat: AVAudioFormat,
        to targetFormat: AVAudioFormat
    ) -> AVAudioConverter? {
        guard let converter = AVAudioConverter(from: hwFormat, to: targetFormat) else {
            return nil
        }
        if hwFormat.channelCount == 2 {
            converter.downmix = true
        }
        let existingMap = converter.channelMap
        if existingMap.isEmpty || existingMap.allSatisfy({ $0.intValue < 0 }) {
            converter.channelMap = [NSNumber(value: 0)]
        }
        return converter
    }

    /// Computes dynamic output buffer capacity from the actual incoming tap buffer length.
    internal nonisolated static func outputFrameCapacity(
        for inputFrameLength: AVAudioFrameCount,
        inputSampleRate: Double,
        targetSampleRate: Double = AudioClipRecorder.targetSampleRate
    ) -> AVAudioFrameCount {
        guard inputFrameLength > 0, inputSampleRate > 0 else { return 256 }
        let estimated = Int(ceil(Double(inputFrameLength) * (targetSampleRate / inputSampleRate))) + 64
        return AVAudioFrameCount(max(256, estimated))
    }

    /// Constructs the real-time `AVAudioNodeTapBlock` strictly outside `@MainActor` isolation.
    internal nonisolated static func makeCaptureTapBlock(
        converter: AVAudioConverter,
        hwSampleRate: Double,
        targetFormat: AVAudioFormat,
        bufferState: AudioCaptureBufferState,
        maxPCMByteCount: Int = AudioClipRecorder.maxPCMByteCount,
        bytesPerSecond: Int = AudioClipRecorder.bytesPerSecond,
        onElapsedSecondsChanged: (@MainActor @Sendable (Int) -> Void)? = nil,
        onMaxDurationReached: (@MainActor @Sendable () -> Void)? = nil
    ) -> AVAudioNodeTapBlock {
        { buffer, _ in
            guard buffer.frameLength > 0, hwSampleRate > 0 else { return }
            let outCapacity = outputFrameCapacity(
                for: buffer.frameLength,
                inputSampleRate: hwSampleRate,
                targetSampleRate: targetFormat.sampleRate
            )
            guard let outBuf = AVAudioPCMBuffer(pcmFormat: targetFormat, frameCapacity: outCapacity) else {
                return
            }

            let consumed = Mutex(false)
            var conversionError: NSError?
            let status = converter.convert(to: outBuf, error: &conversionError) { _, outStatus in
                let shouldProvide = consumed.withLock { alreadyConsumed -> Bool in
                    if alreadyConsumed { return false }
                    alreadyConsumed = true
                    return true
                }
                if shouldProvide {
                    outStatus.pointee = .haveData
                    return buffer
                }
                // Never return .endOfStream here: that permanently locks AVAudioConverter for subsequent callbacks.
                outStatus.pointee = .noDataNow
                return nil
            }

            guard conversionError == nil,
                  status != .error,
                  outBuf.frameLength > 0,
                  let int16Ptr = outBuf.int16ChannelData?[0]
            else {
                return
            }

            let sampleCount = Int(outBuf.frameLength)
            let chunkRMS = computeRMS(
                pcm16Samples: UnsafeBufferPointer(start: int16Ptr, count: sampleCount)
            )
            let outcome = bufferState.appendPCM16(
                bytes: UnsafeRawPointer(int16Ptr),
                byteCount: sampleCount * MemoryLayout<Int16>.size,
                chunkRMS: chunkRMS,
                maxPCMByteCount: maxPCMByteCount,
                bytesPerSecond: bytesPerSecond
            )

            if let elapsed = outcome.elapsedSecondsToReport, let onElapsedSecondsChanged {
                Task { @MainActor in
                    onElapsedSecondsChanged(elapsed)
                }
            }
            if outcome.reachedMaxDurationNow, let onMaxDurationReached {
                // Hop asynchronously off AVFAudio's realtime tap thread before stopping the engine.
                Task { @MainActor in
                    onMaxDurationReached()
                }
            }
        }
    }

    /// Removes any existing tap and installs a purely non-isolated capture tap on bus 0.
    internal nonisolated static func installCaptureTap(
        on inputNode: AVAudioInputNode,
        hwFormat: AVAudioFormat,
        converter: AVAudioConverter,
        targetFormat: AVAudioFormat,
        bufferState: AudioCaptureBufferState,
        maxPCMByteCount: Int = AudioClipRecorder.maxPCMByteCount,
        bytesPerSecond: Int = AudioClipRecorder.bytesPerSecond,
        onElapsedSecondsChanged: (@MainActor @Sendable (Int) -> Void)? = nil,
        onMaxDurationReached: (@MainActor @Sendable () -> Void)? = nil
    ) {
        inputNode.removeTap(onBus: 0)
        inputNode.installTap(
            onBus: 0,
            bufferSize: 2048,
            format: hwFormat,
            block: makeCaptureTapBlock(
                converter: converter,
                hwSampleRate: hwFormat.sampleRate,
                targetFormat: targetFormat,
                bufferState: bufferState,
                maxPCMByteCount: maxPCMByteCount,
                bytesPerSecond: bytesPerSecond,
                onElapsedSecondsChanged: onElapsedSecondsChanged,
                onMaxDurationReached: onMaxDurationReached
            )
        )
    }

    /// Registers an `.AVAudioEngineConfigurationChange` observer outside `@MainActor` isolation
    /// and forwards notifications safely to the MainActor.
    internal nonisolated static func observeConfigurationChange(
        for engine: AVAudioEngine,
        onConfigurationChanged: @escaping @MainActor @Sendable () -> Void
    ) -> NSObjectProtocol {
        NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange,
            object: engine,
            queue: nil
        ) { _ in
            Task { @MainActor in
                onConfigurationChanged()
            }
        }
    }
    #endif

    // MARK: - AudioClipRecording

    private nonisolated static func requestSystemMicrophonePermission() async -> Bool {
        #if canImport(AVFoundation)
        #if os(iOS)
        return await AVAudioApplication.requestRecordPermission()
        #else
        return await withCheckedContinuation { continuation in
            AVCaptureDevice.requestAccess(for: .audio) { granted in
                continuation.resume(returning: granted)
            }
        }
        #endif
        #else
        return false
        #endif
    }

    public func requestMicrophonePermission() async -> Bool {
        await Self.requestSystemMicrophonePermission()
    }

    public func startRecording(
        onElapsedSecondsChanged: (@MainActor @Sendable (Int) -> Void)? = nil,
        onMaxDurationReached: (@MainActor @Sendable () -> Void)? = nil,
        onConfigurationChanged: (@MainActor @Sendable () -> Void)? = nil
    ) throws {
        cancelRecording()

        #if canImport(AVFoundation)
        #if os(iOS)
        // Must activate AVAudioSession BEFORE instantiating AVAudioEngine or inspecting inputNode format.
        do {
            let audioSession = AVAudioSession.sharedInstance()
            try audioSession.setCategory(.record, mode: .measurement, options: .duckOthers)
            try audioSession.setActive(true, options: .notifyOthersOnDeactivation)
        } catch {
            throw AudioClipRecorderError.audioEngineFailed(error.localizedDescription)
        }
        #endif

        let engine = AVAudioEngine()
        let inputNode = engine.inputNode
        let hwFormat = inputNode.outputFormat(forBus: 0)
        guard hwFormat.sampleRate > 0, hwFormat.channelCount > 0 else {
            deactivateIOSAudioSession()
            throw AudioClipRecorderError.noInputDevice
        }

        guard let targetFormat = AVAudioFormat(
            commonFormat: .pcmFormatInt16,
            sampleRate: Self.targetSampleRate,
            channels: AVAudioChannelCount(Self.targetChannels),
            interleaved: true
        ), let converter = Self.makeConfiguredConverter(from: hwFormat, to: targetFormat) else {
            deactivateIOSAudioSession()
            throw AudioClipRecorderError.audioEngineFailed("converter_unavailable")
        }

        bufferState.activate()
        Self.installCaptureTap(
            on: inputNode,
            hwFormat: hwFormat,
            converter: converter,
            targetFormat: targetFormat,
            bufferState: bufferState,
            onElapsedSecondsChanged: onElapsedSecondsChanged,
            onMaxDurationReached: onMaxDurationReached
        )

        if let onConfigurationChanged {
            configChangeObserver = Self.observeConfigurationChange(
                for: engine,
                onConfigurationChanged: onConfigurationChanged
            )
        }

        do {
            engine.prepare()
            try engine.start()
        } catch {
            inputNode.removeTap(onBus: 0)
            if let observer = configChangeObserver {
                NotificationCenter.default.removeObserver(observer)
                configChangeObserver = nil
            }
            bufferState.cancelAndWipe()
            deactivateIOSAudioSession()
            throw AudioClipRecorderError.audioEngineFailed(error.localizedDescription)
        }

        audioEngine = engine
        #else
        throw AudioClipRecorderError.unsupportedPlatform
        #endif
    }

    public func stopRecording() throws -> RecordedAudioClip {
        teardownAudioEngine()
        var (pcmBytes, peakRMS) = bufferState.finishAndWipe()
        let byteCount = pcmBytes.count
        guard byteCount >= Self.minPCMByteCount, peakRMS >= Self.minPeakRMS else {
            if !pcmBytes.isEmpty {
                pcmBytes.resetBytes(in: 0..<pcmBytes.count)
            }
            throw AudioClipRecorderError.tooShortOrSilent
        }

        let wav = Self.encodePCM16ToWAV(
            pcmBytes,
            sampleRate: Self.targetSampleRateUInt32,
            channels: Self.targetChannels
        )
        if !pcmBytes.isEmpty {
            pcmBytes.resetBytes(in: 0..<pcmBytes.count)
        }

        return RecordedAudioClip(
            wavData: wav,
            durationSeconds: Double(byteCount) / Double(Self.bytesPerSecond),
            peakRMS: peakRMS,
            pcmByteCount: byteCount
        )
    }

    public func cancelRecording() {
        teardownAudioEngine()
        bufferState.cancelAndWipe()
    }

    private func teardownAudioEngine() {
        #if canImport(AVFoundation)
        if let observer = configChangeObserver {
            NotificationCenter.default.removeObserver(observer)
            configChangeObserver = nil
        }
        if let engine = audioEngine {
            engine.inputNode.removeTap(onBus: 0)
            if engine.isRunning {
                engine.stop()
            }
            engine.reset()
        }
        audioEngine = nil
        deactivateIOSAudioSession()
        #endif
    }

    private func deactivateIOSAudioSession() {
        #if os(iOS)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }
}
