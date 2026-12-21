import Foundation
#if canImport(AVFoundation)
import AVFoundation
#endif
#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Discrete tactile and synthesized micro-audio cues used across Holm v0.5.0.
public enum HolmSensoryCue: String, CaseIterable, Sendable, Equatable, Hashable {
    /// Crisp 12ms mechanical detent tick when crossing a dial step.
    case tick
    /// Warm 65ms damped thump when stamping a habit tile.
    case stamp
    /// Airy 35ms card flip snap for blind-box reveals.
    case flip
    /// Soft dual-tone bell chime (C5 + E5) on goal/timer completion.
    case chime
    /// Short 18ms muted stop bump when a dial clamps at min/max.
    case boundary

    /// Target synthesized PCM waveform duration in seconds.
    public var durationSeconds: Double {
        switch self {
        case .tick: return 0.012
        case .stamp: return 0.065
        case .flip: return 0.035
        case .chime: return 0.180
        case .boundary: return 0.018
        }
    }
}

/// Pure-code, zero-asset PCM waveform synthesizer for Holm's optional micro-sound feedback.
///
/// Generates short enveloped waveforms entirely in memory — **0** `.mp3` / `.wav` asset files,
/// zero bundle bloat.
public enum HolmSensorySynthesizer {
    public static let defaultSampleRate: Double = 22_050

    /// Synthesizes mono float PCM samples strictly bounded within `[-1.0, 1.0]`.
    public static func synthesizeSamples(
        for cue: HolmSensoryCue,
        sampleRate: Double = defaultSampleRate
    ) -> [Float] {
        let safeRate = max(8_000, sampleRate)
        let frameCount = max(1, Int((cue.durationSeconds * safeRate).rounded()))
        var samples = [Float](repeating: 0, count: frameCount)
        let twoPi = 2.0 * Double.pi
        var phase = 0.0

        for i in 0..<frameCount {
            let progress = Double(i) / Double(max(1, frameCount - 1))
            let t = Double(i) / safeRate
            let value: Double

            switch cue {
            case .tick:
                // Fast damped mechanical click (1800 Hz -> 850 Hz).
                let freq = 1_800.0 - 950.0 * progress
                phase += twoPi * freq / safeRate
                let env = exp(-progress * 8.5) * min(1.0, progress / 0.08)
                value = sin(phase) * env * 0.28

            case .stamp:
                // Warm low thump (165 Hz -> 56 Hz) + subtle initial transient.
                let freq = 165.0 - 109.0 * pow(progress, 0.55)
                phase += twoPi * freq / safeRate
                let bodyEnv = exp(-progress * 5.2) * min(1.0, progress / 0.04)
                let click = sin(twoPi * 920.0 * t) * exp(-progress * 28.0) * 0.16
                value = (sin(phase) * bodyEnv * 0.42) + click

            case .flip:
                // Soft airy card sweep with deterministic pseudo-texture.
                let freq = 520.0 + 680.0 * progress
                phase += twoPi * freq / safeRate
                let env = sin(progress * Double.pi) * exp(-progress * 2.2)
                let ripple = sin(twoPi * 2_400.0 * t + sin(twoPi * 310.0 * t)) * 0.25
                value = (sin(phase) * 0.75 + ripple) * env * 0.22

            case .chime:
                // Dual-tone gentle bell (C5 + E5) with soft staggered entry.
                let env1 = exp(-progress * 4.4) * min(1.0, progress / 0.025)
                let e5Progress = max(0.0, progress - 0.18) / 0.82
                let env2 = progress >= 0.18
                    ? exp(-e5Progress * 4.0) * min(1.0, e5Progress / 0.03)
                    : 0.0
                let tone1 = sin(twoPi * 523.25 * t) * env1
                let tone2 = sin(twoPi * 659.25 * t) * env2
                value = (tone1 * 0.24) + (tone2 * 0.20)

            case .boundary:
                // Subtle muted double bump when clamping at min/max.
                let freq = 240.0 - 90.0 * progress
                phase += twoPi * freq / safeRate
                let bump1 = exp(-pow((progress - 0.2) * 14.0, 2.0))
                let bump2 = exp(-pow((progress - 0.7) * 14.0, 2.0)) * 0.65
                value = sin(phase) * (bump1 + bump2) * 0.25
            }

            // Smooth tail fade to zero to guarantee click-free buffer edges.
            let tailFade = progress > 0.92 ? max(0.0, (1.0 - progress) / 0.08) : 1.0
            let clamped = max(-1.0, min(1.0, value * tailFade))
            samples[i] = Float(clamped.isFinite ? clamped : 0.0)
        }

        return samples
    }
}

/// Unified haptic + optional synthesized micro-sound engine for Holm v0.5.0.
///
/// Key invariants (TC-V050-36):
/// - **Micro-sound strictly defaults to `false` (off)** and supports one-tap toggle.
/// - Zero bundled `.mp3` / `.wav` audio files; waveforms are synthesized in pure code.
/// - iOS audio configures `.ambient` session so the hardware mute switch is always respected.
/// - Any audio subsystem failure silently degrades to pure haptics without throwing or crashing.
@MainActor
public final class HolmSensoryEngine {
    public static let shared = HolmSensoryEngine()

    public static let soundEnabledDefaultsKey = "holm.sensory.sound_enabled"
    public static let hapticsEnabledDefaultsKey = "holm.sensory.haptics_enabled"

    private let defaults: UserDefaults
    public private(set) var isSoundEnabled: Bool
    public private(set) var isHapticsEnabled: Bool

    #if canImport(AVFoundation)
    private var audioEngine: AVAudioEngine?
    private var playerNode: AVAudioPlayerNode?
    private var pcmFormat: AVAudioFormat?
    private var cachedBuffers: [HolmSensoryCue: AVAudioPCMBuffer] = [:]
    private var audioInitFailed = false
    #endif

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        // Sound strictly defaults OFF when unset.
        if defaults.object(forKey: Self.soundEnabledDefaultsKey) == nil {
            self.isSoundEnabled = false
        } else {
            self.isSoundEnabled = defaults.bool(forKey: Self.soundEnabledDefaultsKey)
        }
        // Haptics default ON when unset.
        if defaults.object(forKey: Self.hapticsEnabledDefaultsKey) == nil {
            self.isHapticsEnabled = true
        } else {
            self.isHapticsEnabled = defaults.bool(forKey: Self.hapticsEnabledDefaultsKey)
        }
    }

    /// One-tap toggle for optional synthesized micro-sounds.
    public func setSoundEnabled(_ enabled: Bool) {
        isSoundEnabled = enabled
        defaults.set(enabled, forKey: Self.soundEnabledDefaultsKey)
        #if canImport(AVFoundation)
        if !enabled {
            playerNode?.stop()
        }
        #endif
    }

    /// Toggles `isSoundEnabled` and returns the new value.
    @discardableResult
    public func toggleSound() -> Bool {
        setSoundEnabled(!isSoundEnabled)
        return isSoundEnabled
    }

    /// Enables or disables platform haptic feedback.
    public func setHapticsEnabled(_ enabled: Bool) {
        isHapticsEnabled = enabled
        defaults.set(enabled, forKey: Self.hapticsEnabledDefaultsKey)
    }

    /// Plays tactile haptics (if enabled) and synthesized micro-sound (only if explicitly enabled).
    public func play(_ cue: HolmSensoryCue) {
        if isHapticsEnabled {
            triggerHaptic(cue)
        }
        if isSoundEnabled {
            playSynthesizedSound(cue)
        }
    }

    private func triggerHaptic(_ cue: HolmSensoryCue) {
        #if canImport(UIKit) && !os(watchOS)
        switch cue {
        case .tick:
            let generator = UISelectionFeedbackGenerator()
            generator.selectionChanged()
        case .stamp:
            let generator = UIImpactFeedbackGenerator(style: .medium)
            generator.impactOccurred(intensity: 0.9)
        case .flip:
            let generator = UIImpactFeedbackGenerator(style: .light)
            generator.impactOccurred(intensity: 0.7)
        case .chime:
            let generator = UINotificationFeedbackGenerator()
            generator.notificationOccurred(.success)
        case .boundary:
            let generator = UIImpactFeedbackGenerator(style: .rigid)
            generator.impactOccurred(intensity: 0.65)
        }
        #elseif canImport(AppKit)
        let performer = NSHapticFeedbackManager.defaultPerformer
        switch cue {
        case .tick:
            performer.perform(.alignment, performanceTime: .now)
        case .stamp:
            performer.perform(.generic, performanceTime: .now)
        case .flip:
            performer.perform(.levelChange, performanceTime: .now)
        case .chime:
            performer.perform(.levelChange, performanceTime: .now)
        case .boundary:
            performer.perform(.generic, performanceTime: .now)
        }
        #endif
    }

    private func playSynthesizedSound(_ cue: HolmSensoryCue) {
        #if canImport(AVFoundation)
        guard !audioInitFailed else { return }
        guard ensureAudioReady(),
              let engine = audioEngine,
              let player = playerNode,
              let buffer = buffer(for: cue)
        else {
            return
        }
        if !engine.isRunning {
            do {
                try engine.start()
            } catch {
                audioInitFailed = true
                return
            }
        }
        player.stop()
        player.scheduleBuffer(buffer, at: nil, options: [], completionHandler: nil)
        player.play()
        #endif
    }

    #if canImport(AVFoundation)
    private func ensureAudioReady() -> Bool {
        if audioEngine != nil && playerNode != nil && pcmFormat != nil {
            return true
        }
        #if os(iOS) || os(tvOS)
        do {
            let session = AVAudioSession.sharedInstance()
            // `.ambient` respects the hardware silent switch and mixes politely with other audio.
            try session.setCategory(.ambient, options: [.mixWithOthers])
            try session.setActive(true)
        } catch {
            audioInitFailed = true
            return false
        }
        #endif
        guard let format = AVAudioFormat(
            commonFormat: .pcmFormatFloat32,
            sampleRate: HolmSensorySynthesizer.defaultSampleRate,
            channels: 1,
            interleaved: false
        ) else {
            audioInitFailed = true
            return false
        }
        let engine = AVAudioEngine()
        let player = AVAudioPlayerNode()
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        do {
            try engine.start()
            self.audioEngine = engine
            self.playerNode = player
            self.pcmFormat = format
            return true
        } catch {
            audioInitFailed = true
            return false
        }
    }

    private func buffer(for cue: HolmSensoryCue) -> AVAudioPCMBuffer? {
        if let existing = cachedBuffers[cue] {
            return existing
        }
        guard let format = pcmFormat else { return nil }
        let samples = HolmSensorySynthesizer.synthesizeSamples(
            for: cue,
            sampleRate: format.sampleRate
        )
        guard let buffer = AVAudioPCMBuffer(
            pcmFormat: format,
            frameCapacity: AVAudioFrameCount(samples.count)
        ),
              let channel = buffer.floatChannelData?[0]
        else {
            return nil
        }
        buffer.frameLength = AVAudioFrameCount(samples.count)
        samples.withUnsafeBufferPointer { src in
            if let base = src.baseAddress {
                channel.update(from: base, count: samples.count)
            }
        }
        cachedBuffers[cue] = buffer
        return buffer
    }
    #endif
}
