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
    /// Per-model persisted reasoning effort/toggle wire values (default empty = follow provider).
    public var reasoningEffortByModel: [String: String]
    /// Optional free-text advanced override used only when provider catalog omits reasoning metadata (State 3).
    public var manualReasoningEffortOverride: String?

    private enum CodingKeys: String, CodingKey {
        case id, name, providerId, protocolFamily, baseURL, modelId
        case requiresAPIKey, secretAccount, sourceKind, temperature
        case customHeaders, sensitiveHeaderAccounts
        case lastVerifiedLatencyMs, lastVerifiedAtMs
        case reasoningEffortByModel, manualReasoningEffortOverride
    }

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
        lastVerifiedAtMs: Int64? = nil,
        reasoningEffortByModel: [String: String] = [:],
        manualReasoningEffortOverride: String? = nil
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
        self.reasoningEffortByModel = reasoningEffortByModel
        self.manualReasoningEffortOverride = manualReasoningEffortOverride
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try container.decode(String.self, forKey: .id)
        self.name = try container.decode(String.self, forKey: .name)
        self.providerId = try container.decode(String.self, forKey: .providerId)
        self.protocolFamily = try container.decode(ProtocolFamily.self, forKey: .protocolFamily)
        self.baseURL = try container.decode(String.self, forKey: .baseURL)
        self.modelId = try container.decode(String.self, forKey: .modelId)
        self.requiresAPIKey = try container.decode(Bool.self, forKey: .requiresAPIKey)
        self.secretAccount = try container.decode(String.self, forKey: .secretAccount)
        self.sourceKind = try container.decodeIfPresent(ProfileSourceKind.self, forKey: .sourceKind) ?? .manual
        self.temperature = try container.decodeIfPresent(Double.self, forKey: .temperature) ?? 0.2
        self.customHeaders = try container.decodeIfPresent([String: String].self, forKey: .customHeaders) ?? [:]
        self.sensitiveHeaderAccounts = try container.decodeIfPresent([String: String].self, forKey: .sensitiveHeaderAccounts) ?? [:]
        self.lastVerifiedLatencyMs = try container.decodeIfPresent(Int.self, forKey: .lastVerifiedLatencyMs)
        self.lastVerifiedAtMs = try container.decodeIfPresent(Int64.self, forKey: .lastVerifiedAtMs)
        self.reasoningEffortByModel = try container.decodeIfPresent([String: String].self, forKey: .reasoningEffortByModel) ?? [:]
        self.manualReasoningEffortOverride = try container.decodeIfPresent(String.self, forKey: .manualReasoningEffortOverride)
    }

    public var isLocalProvider: Bool {
        providerId == "local_gateway" || providerId == "ollama" || providerId == "lm_studio" || providerId == "mlx"
    }

    /// Resolves the effective wire reasoning effort and parameter style for the active `modelId`.
    ///
    /// - Parameters:
    ///   - reasoningCapability: Cached provider-reported capability for `modelId` (if any).
    ///   - hasVerifiedCatalog: `true` when the provider model catalog has been fetched for this profile
    ///     (distinguishing a confirmed State 3 omission from an unpopulated cold-start cache).
    public func resolvedReasoningParameters(
        reasoningCapability: ModelReasoningCapability? = nil,
        hasVerifiedCatalog: Bool = false
    ) -> (effort: String?, style: ReasoningParameterStyle, budgetMin: UInt32?, budgetMax: UInt32?) {
        let trimmedModel = modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedModel.isEmpty else {
            return (nil, .none, nil, nil)
        }

        let stored = reasoningEffortByModel[trimmedModel]?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let manual = manualReasoningEffortOverride?
            .trimmingCharacters(in: .whitespacesAndNewlines)

        if let capability = reasoningCapability, capability.isConfigurable {
            if let stored, !stored.isEmpty, capability.isValidSelection(stored) {
                return (stored, capability.parameterStyle, capability.budgetMin, capability.budgetMax)
            }
            return (nil, .none, capability.budgetMin, capability.budgetMax)
        }

        if !hasVerifiedCatalog, let stored, !stored.isEmpty {
            let inferredStyle = Self.fallbackWireStyle(
                for: protocolFamily,
                providerId: providerId,
                wireValue: stored
            )
            return (stored, inferredStyle, nil, nil)
        }

        if let manual, !manual.isEmpty {
            let manualStyle = Self.fallbackWireStyle(
                for: protocolFamily,
                providerId: providerId,
                wireValue: manual
            )
            return (manual, manualStyle, nil, nil)
        }

        return (nil, .none, nil, nil)
    }

    public func toSnapshot(
        reasoningCapability: ModelReasoningCapability? = nil,
        hasVerifiedCatalog: Bool = false
    ) -> ActiveProfileSnapshotBox.Snapshot {
        let resolved = resolvedReasoningParameters(
            reasoningCapability: reasoningCapability,
            hasVerifiedCatalog: hasVerifiedCatalog
        )
        return ActiveProfileSnapshotBox.Snapshot(
            profileId: id,
            protocolFamily: protocolFamily,
            baseURL: baseURL,
            modelId: modelId,
            requiresAPIKey: requiresAPIKey,
            temperature: temperature,
            secretAccount: secretAccount,
            customHeaders: customHeaders,
            sensitiveHeaderAccounts: sensitiveHeaderAccounts,
            defaultBearerToken: (!requiresAPIKey && providerId == "local_gateway" && LlmHttpClient.isDefaultLocalGatewayEndpoint(baseURL)) ? "local" : nil,
            reasoningEffort: resolved.effort,
            reasoningStyle: resolved.style,
            reasoningBudgetMin: resolved.budgetMin,
            reasoningBudgetMax: resolved.budgetMax
        )
    }

    private static func fallbackWireStyle(
        for protocolFamily: ProtocolFamily,
        providerId: String,
        wireValue: String
    ) -> ReasoningParameterStyle {
        let isBooleanSentinel = wireValue == ModelReasoningCapability.booleanOnToken
            || wireValue == ModelReasoningCapability.booleanOffToken
        if providerId == "ollama" {
            return .ollamaThink
        }
        switch protocolFamily {
        case .openAICompatible:
            if providerId == "openrouter" && isBooleanSentinel {
                return .openAiNestedReasoning
            }
            return .openAiReasoningEffort
        case .anthropicMessages:
            return isBooleanSentinel ? .anthropicThinking : .anthropicOutputConfigEffort
        case .geminiRest:
            if isBooleanSentinel || UInt32(wireValue) != nil {
                return .geminiThinkingBudget
            }
            return .geminiThinkingLevel
        }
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
    public var reasoningEffortByModel: [String: String]
    public var manualReasoningEffortOverride: String?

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
        sensitiveHeaderAccounts: [String: String] = [:],
        reasoningEffortByModel: [String: String] = [:],
        manualReasoningEffortOverride: String? = nil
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
        self.reasoningEffortByModel = reasoningEffortByModel
        self.manualReasoningEffortOverride = manualReasoningEffortOverride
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
        self.reasoningEffortByModel = profile.reasoningEffortByModel
        self.manualReasoningEffortOverride = profile.manualReasoningEffortOverride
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
        self.reasoningEffortByModel = [:]
        self.manualReasoningEffortOverride = nil
    }

    public var currentModelReasoningEffort: String? {
        get {
            let trimmed = modelId.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { return nil }
            let val = reasoningEffortByModel[trimmed]?.trimmingCharacters(in: .whitespacesAndNewlines)
            return (val?.isEmpty == false) ? val : nil
        }
        set {
            let trimmedModel = modelId.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmedModel.isEmpty else { return }
            let trimmedVal = newValue?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if trimmedVal.isEmpty {
                reasoningEffortByModel.removeValue(forKey: trimmedModel)
            } else {
                reasoningEffortByModel[trimmedModel] = trimmedVal
            }
        }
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
