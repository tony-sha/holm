import Foundation

// MARK: - Profile & Readiness Types

public enum ProfileSourceKind: Sendable, Equatable, Hashable, Codable {
    case manual
    case migratedLegacy
    case importedFromEnv(envVarName: String)
    case localDiscovered

    public var displayBadge: String {
        switch self {
        case .manual:
            return "手动配置"
        case .migratedLegacy:
            return "旧版迁移"
        case let .importedFromEnv(envVarName):
            return "环境变量 \(envVarName)"
        case .localDiscovered:
            return "本机发现"
        }
    }
}

public struct ModelProfile: Identifiable, Codable, Sendable, Equatable {
    public let id: String
    public var name: String
    public var providerId: String
    public var protocolFamily: ProtocolFamily
    public var baseURL: String
    public var modelId: String
    public var requiresAPIKey: Bool
    public var secretAccount: String
    public var sourceKind: ProfileSourceKind
    public var temperature: Double
    public var customHeaders: [String: String]
    public var sensitiveHeaderAccounts: [String: String]
    public var lastVerifiedLatencyMs: Int?
    public var lastVerifiedAtMs: Int64?

    public init(
        id: String = UUID().uuidString,
        name: String,
        providerId: String,
        protocolFamily: ProtocolFamily,
        baseURL: String,
        modelId: String,
        requiresAPIKey: Bool,
        secretAccount: String,
        sourceKind: ProfileSourceKind = .manual,
        temperature: Double = 0.2,
        customHeaders: [String: String] = [:],
        sensitiveHeaderAccounts: [String: String] = [:],
        lastVerifiedLatencyMs: Int? = nil,
        lastVerifiedAtMs: Int64? = nil
    ) {
        self.id = id
        self.name = name
        self.providerId = providerId
        self.protocolFamily = protocolFamily
        self.baseURL = baseURL
        self.modelId = modelId
        self.requiresAPIKey = requiresAPIKey
        self.secretAccount = secretAccount
        self.sourceKind = sourceKind
        self.temperature = temperature
        self.customHeaders = customHeaders
        self.sensitiveHeaderAccounts = sensitiveHeaderAccounts
        self.lastVerifiedLatencyMs = lastVerifiedLatencyMs
        self.lastVerifiedAtMs = lastVerifiedAtMs
    }

    public var isLocalProvider: Bool {
        providerId == "magpie" || providerId == "ollama" || providerId == "lm_studio" || providerId == "mlx"
    }

    public func toSnapshot() -> ActiveProfileSnapshotBox.Snapshot {
        ActiveProfileSnapshotBox.Snapshot(
            profileId: id,
            protocolFamily: protocolFamily,
            baseURL: baseURL,
            modelId: modelId,
            requiresAPIKey: requiresAPIKey,
            temperature: temperature,
            secretAccount: secretAccount,
            customHeaders: customHeaders,
            sensitiveHeaderAccounts: sensitiveHeaderAccounts,
            defaultBearerToken: (!requiresAPIKey && providerId == "magpie") ? "magpie" : nil
        )
    }
}

public struct ModelProfileDraft: Sendable, Equatable {
    public var id: String?
    public var name: String
    public var providerId: String
    public var protocolFamily: ProtocolFamily
    public var baseURL: String
    public var modelId: String
    public var requiresAPIKey: Bool
    public var secretAccount: String?
    public var sourceKind: ProfileSourceKind
    public var temperature: Double
    public var customHeaders: [String: String]
    public var sensitiveHeaderAccounts: [String: String]

    public init(
        id: String? = nil,
        name: String,
        providerId: String,
        protocolFamily: ProtocolFamily,
        baseURL: String,
        modelId: String,
        requiresAPIKey: Bool,
        secretAccount: String? = nil,
        sourceKind: ProfileSourceKind = .manual,
        temperature: Double = 0.2,
        customHeaders: [String: String] = [:],
        sensitiveHeaderAccounts: [String: String] = [:]
    ) {
        self.id = id
        self.name = name
        self.providerId = providerId
        self.protocolFamily = protocolFamily
        self.baseURL = baseURL
        self.modelId = modelId
        self.requiresAPIKey = requiresAPIKey
        self.secretAccount = secretAccount
        self.sourceKind = sourceKind
        self.temperature = temperature
        self.customHeaders = customHeaders
        self.sensitiveHeaderAccounts = sensitiveHeaderAccounts
    }

    public init(profile: ModelProfile) {
        self.id = profile.id
        self.name = profile.name
        self.providerId = profile.providerId
        self.protocolFamily = profile.protocolFamily
        self.baseURL = profile.baseURL
        self.modelId = profile.modelId
        self.requiresAPIKey = profile.requiresAPIKey
        self.secretAccount = profile.secretAccount
        self.sourceKind = profile.sourceKind
        self.temperature = profile.temperature
        self.customHeaders = profile.customHeaders
        self.sensitiveHeaderAccounts = profile.sensitiveHeaderAccounts
    }

    public init(preset: ProviderPresetInfo, name: String? = nil) {
        self.id = nil
        self.name = name ?? preset.displayName
        self.providerId = preset.providerId
        self.protocolFamily = preset.protocolFamily
        self.baseURL = preset.defaultBaseURL
        self.modelId = ""
        self.requiresAPIKey = preset.requiresAPIKey
        self.secretAccount = nil
        self.sourceKind = preset.layer == .localDiscovered ? .localDiscovered : .manual
        self.temperature = 0.2
        self.customHeaders = [:]
        self.sensitiveHeaderAccounts = [:]
    }

    public init(localService: LocalServiceDiscovery) {
        self.init(
            name: localService.displayName,
            providerId: localService.providerId,
            protocolFamily: localService.protocolFamily,
            baseURL: localService.baseURL,
            modelId: "",
            requiresAPIKey: false,
            sourceKind: .localDiscovered
        )
    }

    public init(envDiscovery: EnvKeyDiscovery) {
        self.init(
            name: "\(envDiscovery.displayName) (Env)",
            providerId: envDiscovery.providerId,
            protocolFamily: envDiscovery.protocolFamily,
            baseURL: envDiscovery.defaultBaseURL,
            modelId: "",
            requiresAPIKey: true,
            sourceKind: .importedFromEnv(envVarName: envDiscovery.envVarName)
        )
    }
}

public enum ReadinessState: Sendable, Equatable {
    case unconfigured
    case offline
    case probing
    case error(LlmMappedError)
    case ready(latencyMs: Int?)

    public var isReady: Bool {
        if case .ready = self { return true }
        return false
    }

    public var statusTitle: String {
        switch self {
        case .unconfigured:
            return "未配置"
        case .offline:
            return "本机离线"
        case .probing:
            return "正在测试连接…"
        case let .error(mapped):
            return mapped.title
        case let .ready(latencyMs):
            if let latencyMs {
                return "已就绪 · \(latencyMs) ms"
            }
            return "已就绪"
        }
    }
}

public struct CachedModelList: Sendable, Equatable, Codable {
    public static let defaultTTLMs: Int64 = 300_000

    public let cacheKey: String
    public let models: [DiscoveredModelRaw]
    public let fetchedAtMs: Int64

    public init(
        cacheKey: String,
        models: [DiscoveredModelRaw],
        fetchedAtMs: Int64
    ) {
        self.cacheKey = cacheKey
        self.models = models
        self.fetchedAtMs = fetchedAtMs
    }

    public func isExpired(nowMs: Int64, ttlMs: Int64 = CachedModelList.defaultTTLMs) -> Bool {
        nowMs - fetchedAtMs >= ttlMs
    }
}

public struct ModelProfilesDocument: Codable, Sendable, Equatable {
    public static let currentSchemaVersion = 1

    public var schemaVersion: Int
    public var activeProfileId: String?
    public var profiles: [ModelProfile]

    public init(
        schemaVersion: Int = ModelProfilesDocument.currentSchemaVersion,
        activeProfileId: String? = nil,
        profiles: [ModelProfile] = []
    ) {
        self.schemaVersion = schemaVersion
        self.activeProfileId = activeProfileId
        self.profiles = profiles
    }
}
