import Foundation
import Synchronization

/// Selects how voice input transcribes spoken audio into text in the composer.
public enum VoiceInputMode: String, Codable, Sendable, CaseIterable, Identifiable {
    /// Default: records in-memory WAV audio and transcribes through the user's active AI endpoint.
    case cloudEndpoint = "cloud_endpoint"
    /// Strict Apple on-device speech recognition via `SFSpeechRecognizer`.
    case onDevice = "on_device"

    public var id: String { rawValue }

    public func displayName(isEnglish: Bool) -> String {
        switch self {
        case .cloudEndpoint:
            return isEnglish ? "Active AI Endpoint" : "当前 AI 模型端点"
        case .onDevice:
            return isEnglish ? "On-Device Dictation" : "系统端侧听写"
        }
    }
}

/// Non-sensitive voice transcription preferences persisted locally in `UserDefaults`.
///
/// `preferredModelIdByEndpoint` is keyed by normalized `baseURL` so switching between providers
/// (e.g. OpenAI, local gateway, Groq) never carries a stale transcription model ID across endpoints.
public struct VoiceTranscriptionConfig: Codable, Equatable, Sendable {
    public var mode: VoiceInputMode
    public var preferredModelIdByEndpoint: [String: String]

    public init(
        mode: VoiceInputMode = .cloudEndpoint,
        preferredModelIdByEndpoint: [String: String] = [:]
    ) {
        self.mode = mode
        var cleaned: [String: String] = [:]
        for (rawEndpoint, rawModel) in preferredModelIdByEndpoint {
            let endpoint = rawEndpoint.trimmingCharacters(in: .whitespacesAndNewlines)
            let model = rawModel.trimmingCharacters(in: .whitespacesAndNewlines)
            if !endpoint.isEmpty, !model.isEmpty {
                cleaned[endpoint] = model
            }
        }
        self.preferredModelIdByEndpoint = cleaned
    }

    public func preferredModelId(forNormalizedBaseURL normalizedBaseURL: String) -> String? {
        let key = normalizedBaseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty,
              let value = preferredModelIdByEndpoint[key]?.trimmingCharacters(in: .whitespacesAndNewlines),
              !value.isEmpty
        else {
            return nil
        }
        return value
    }

    public mutating func setPreferredModelId(
        _ modelId: String?,
        forNormalizedBaseURL normalizedBaseURL: String
    ) {
        let key = normalizedBaseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty else { return }
        let trimmed = modelId?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if trimmed.isEmpty {
            preferredModelIdByEndpoint.removeValue(forKey: key)
        } else {
            preferredModelIdByEndpoint[key] = trimmed
        }
    }
}

/// Local-only `UserDefaults` keys for voice transcription preferences.
/// Strictly non-sensitive: API keys and credentials are never stored here.
public enum HolmVoiceTranscriptionDefaultsKeys {
    public static let mode = "holm.agent.voice_transcription.mode"
    public static let preferredModelIdByEndpoint = "holm.agent.voice_transcription.preferred_model_id_by_endpoint"
}

/// Thread-safe snapshot box for voice transcription settings (read off `@MainActor` by `LiveCloudVoiceTranscriber`).
public final class VoiceTranscriptionConfigBox: Sendable {
    private let state: Mutex<VoiceTranscriptionConfig>

    public init(_ initial: VoiceTranscriptionConfig = VoiceTranscriptionConfig()) {
        self.state = Mutex(initial)
    }

    public func current() -> VoiceTranscriptionConfig {
        state.withLock { $0 }
    }

    public func update(_ config: VoiceTranscriptionConfig) {
        state.withLock { $0 = config }
    }

    public static func load(from userDefaults: UserDefaults) -> VoiceTranscriptionConfig {
        let mode = userDefaults
            .string(forKey: HolmVoiceTranscriptionDefaultsKeys.mode)
            .flatMap(VoiceInputMode.init(rawValue:)) ?? .cloudEndpoint

        var map: [String: String] = [:]
        if let data = userDefaults.data(forKey: HolmVoiceTranscriptionDefaultsKeys.preferredModelIdByEndpoint),
           let decoded = try? JSONDecoder().decode([String: String].self, from: data) {
            map = decoded
        } else if let dict = userDefaults.dictionary(forKey: HolmVoiceTranscriptionDefaultsKeys.preferredModelIdByEndpoint) as? [String: String] {
            map = dict
        }

        return VoiceTranscriptionConfig(mode: mode, preferredModelIdByEndpoint: map)
    }

    public static func save(_ config: VoiceTranscriptionConfig, to userDefaults: UserDefaults) {
        userDefaults.set(config.mode.rawValue, forKey: HolmVoiceTranscriptionDefaultsKeys.mode)
        if config.preferredModelIdByEndpoint.isEmpty {
            userDefaults.removeObject(forKey: HolmVoiceTranscriptionDefaultsKeys.preferredModelIdByEndpoint)
        } else if let encoded = try? JSONEncoder().encode(config.preferredModelIdByEndpoint) {
            userDefaults.set(encoded, forKey: HolmVoiceTranscriptionDefaultsKeys.preferredModelIdByEndpoint)
        }
    }
}
