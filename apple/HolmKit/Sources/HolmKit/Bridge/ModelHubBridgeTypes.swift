import Foundation
import Synchronization

// MARK: - Protocol & Capability Enums

public enum ProtocolFamily: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case openAICompatible
    case anthropicMessages
    case geminiRest

    /// Compatibility alias matching Rust/design-doc naming (`GeminiGenerateContent`).
    public static var geminiGenerateContent: ProtocolFamily { .geminiRest }

    public var displayName: String {
        switch self {
        case .openAICompatible:
            return "OpenAI Compatible"
        case .anthropicMessages:
            return "Anthropic Messages"
        case .geminiRest:
            return "Gemini REST"
        }
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        switch raw {
        case "openAICompatible", "openAiCompatible", "OpenAiCompatible", "OpenAICompatible":
            self = .openAICompatible
        case "anthropicMessages", "AnthropicMessages":
            self = .anthropicMessages
        case "geminiRest", "geminiGenerateContent", "GeminiGenerateContent", "GeminiRest":
            self = .geminiRest
        default:
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Unknown ProtocolFamily raw value: \(raw)"
            )
        }
    }
}

public enum CapabilityTier: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case fast
    case balanced
    case reasoning

    public var displayName: String {
        switch self {
        case .fast:
            return "Fast"
        case .balanced:
            return "Balanced"
        case .reasoning:
            return "Reasoning"
        }
    }
}

public enum ProviderLayer: String, Sendable, Equatable, Hashable, Codable {
    case localDiscovered
    case officialPreset
    case customGateway
}

// MARK: - Error Mapping & LlmHubError

public enum LlmErrorCategory: String, Sendable, Equatable, Hashable, Codable {
    case missingCredentials
    case invalidApiKey
    case permissionDenied
    case insufficientQuota
    case rateLimited
    case modelOrEndpointNotFound
    case badRequestOrUnsupportedModel
    case timeout
    case networkUnreachable
    case tlsError
    case serverOverloaded
    case invalidResponse
    case cancelled
}

public struct LlmMappedError: Sendable, Equatable, Codable {
    public let category: LlmErrorCategory
    public let httpStatus: UInt16?
    public let title: String
    public let message: String
    public let actionableHint: String
    public let retryable: Bool

    public init(
        category: LlmErrorCategory,
        httpStatus: UInt16? = nil,
        title: String,
        message: String,
        actionableHint: String,
        retryable: Bool
    ) {
        self.category = category
        self.httpStatus = httpStatus
        self.title = title
        self.message = message
        self.actionableHint = actionableHint
        self.retryable = retryable
    }
}

public struct LlmHubError: Error, LocalizedError, Sendable, Equatable {
    public let mapped: LlmMappedError

    public init(_ mapped: LlmMappedError) {
        self.mapped = mapped
    }

    public var errorDescription: String? {
        "\(mapped.title)：\(mapped.actionableHint)"
    }
}

public enum TransportErrorKind: String, Sendable, Equatable, Hashable, Codable {
    case none
    case timedOut
    case cannotConnect
    case networkOffline
    case tlsFailure
    case appTransportSecurity
    case cancelled
    case other

    public static func from(error: any Error) -> TransportErrorKind {
        if error is CancellationError {
            return .cancelled
        }
        if let urlError = error as? URLError {
            switch urlError.code {
            case .cancelled:
                return .cancelled
            case .timedOut:
                return .timedOut
            case .appTransportSecurityRequiresSecureConnection:
                return .appTransportSecurity
            case .secureConnectionFailed,
                 .serverCertificateHasBadDate,
                 .serverCertificateUntrusted,
                 .serverCertificateHasUnknownRoot,
                 .serverCertificateNotYetValid,
                 .clientCertificateRejected,
                 .clientCertificateRequired:
                return .tlsFailure
            case .notConnectedToInternet,
                 .dataNotAllowed:
                return .networkOffline
            case .cannotFindHost,
                 .cannotConnectToHost,
                 .networkConnectionLost,
                 .dnsLookupFailed:
                return .cannotConnect
            default:
                return .other
            }
        }
        let nsError = error as NSError
        if nsError.domain == NSURLErrorDomain {
            switch nsError.code {
            case NSURLErrorCancelled:
                return .cancelled
            case NSURLErrorTimedOut:
                return .timedOut
            case NSURLErrorAppTransportSecurityRequiresSecureConnection:
                return .appTransportSecurity
            case NSURLErrorSecureConnectionFailed,
                 NSURLErrorServerCertificateHasBadDate,
                 NSURLErrorServerCertificateUntrusted,
                 NSURLErrorServerCertificateHasUnknownRoot,
                 NSURLErrorServerCertificateNotYetValid,
                 NSURLErrorClientCertificateRejected,
                 NSURLErrorClientCertificateRequired:
                return .tlsFailure
            case NSURLErrorNotConnectedToInternet,
                 NSURLErrorDataNotAllowed:
                return .networkOffline
            case NSURLErrorCannotFindHost,
                 NSURLErrorCannotConnectToHost,
                 NSURLErrorNetworkConnectionLost,
                 NSURLErrorDNSLookupFailed:
                return .cannotConnect
            default:
                return .other
            }
        }
        return .other
    }
}

// MARK: - Provider Presets & Key Sniffing

public struct CuratedModelInfo: Sendable, Equatable, Codable, Identifiable {
    public let rawId: String
    public let displayName: String
    public let tier: CapabilityTier
    public let summary: String
    public let isDefault: Bool
    public let isReasoningModel: Bool

    public var id: String { rawId }

    public init(
        rawId: String,
        displayName: String,
        tier: CapabilityTier,
        summary: String,
        isDefault: Bool,
        isReasoningModel: Bool
    ) {
        self.rawId = rawId
        self.displayName = displayName
        self.tier = tier
        self.summary = summary
        self.isDefault = isDefault
        self.isReasoningModel = isReasoningModel
    }
}

public struct ProviderPresetInfo: Sendable, Equatable, Codable, Identifiable {
    public let providerId: String
    public let displayName: String
    public let layer: ProviderLayer
    public let protocolFamily: ProtocolFamily
    public let defaultBaseURL: String
    public let requiresAPIKey: Bool
    public let envVarName: String?
    public let apiKeyHelpURL: String?
    public let defaultModelId: String
    public let curatedModels: [CuratedModelInfo]

    public var id: String { providerId }

    public init(
        providerId: String,
        displayName: String,
        layer: ProviderLayer,
        protocolFamily: ProtocolFamily,
        defaultBaseURL: String,
        requiresAPIKey: Bool,
        envVarName: String?,
        apiKeyHelpURL: String?,
        defaultModelId: String,
        curatedModels: [CuratedModelInfo]
    ) {
        self.providerId = providerId
        self.displayName = displayName
        self.layer = layer
        self.protocolFamily = protocolFamily
        self.defaultBaseURL = defaultBaseURL
        self.requiresAPIKey = requiresAPIKey
        self.envVarName = envVarName
        self.apiKeyHelpURL = apiKeyHelpURL
        self.defaultModelId = defaultModelId
        self.curatedModels = curatedModels
    }
}

public enum KeySniffMatch: Sendable, Equatable, Hashable {
    case empty
    case exact(providerId: String)
    case ambiguous(candidateProviderIds: [String])
    case unknown
}

public struct KeySniffResult: Sendable, Equatable {
    public let matchKind: KeySniffMatch
    public let maskedPreview: String

    public init(matchKind: KeySniffMatch, maskedPreview: String) {
        self.matchKind = matchKind
        self.maskedPreview = maskedPreview
    }
}

// MARK: - Vendor Dynamic Reasoning Capability (Pillar B: 100% Provider Metadata Driven)

/// Three-state dynamic reasoning capability discovered strictly from provider metadata.
public enum ReasoningCapabilitySupport: String, Sendable, Equatable, Hashable, Codable {
    /// Provider metadata explicitly returns an array of selectable reasoning/thinking levels (State 1).
    case explicitLevels = "explicit_levels"
    /// Provider metadata explicitly declares reasoning/thinking support without an explicit level array (State 2).
    case booleanToggle = "boolean_toggle"
    /// Provider metadata omits or does not declare reasoning capability (State 3).
    case unsupportedOrOmitted = "unsupported_or_omitted"
}

/// Wire serialization style determined strictly by protocol & provider capability metadata.
public enum ReasoningParameterStyle: String, Sendable, Equatable, Hashable, Codable {
    case none
    /// OpenAI-compatible `/chat/completions` top-level `"reasoning_effort": "<level>"`.
    case openAiReasoningEffort = "open_ai_reasoning_effort"
    /// Aggregator / nested `"reasoning": { "effort": "<level>" }` or `{ "enabled": bool }`.
    case openAiNestedReasoning = "open_ai_nested_reasoning"
    /// Anthropic `/v1/messages` `"output_config": { "effort": "<level>" }`.
    case anthropicOutputConfigEffort = "anthropic_output_config_effort"
    /// Anthropic `/v1/messages` `"thinking": { "type": "enabled" | "disabled", ... }`.
    case anthropicThinking = "anthropic_thinking"
    /// Gemini `generationConfig.thinkingConfig.thinkingLevel` (mutually exclusive with `thinkingBudget`).
    case geminiThinkingLevel = "gemini_thinking_level"
    /// Gemini `generationConfig.thinkingConfig.thinkingBudget` (mutually exclusive with `thinkingLevel`).
    case geminiThinkingBudget = "gemini_thinking_budget"
    /// Ollama OpenAI-compatible `/v1/chat/completions` `"think": true | false` (or explicit level).
    case ollamaThink = "ollama_think"
}

/// Provider-reported reasoning/thinking capability for a discovered model (zero hardcoded model tables).
public struct ModelReasoningCapability: Sendable, Equatable, Hashable, Codable {
    /// Internal wire sentinel for State 2 boolean thinking toggle ON.
    public static let booleanOnToken = "__on__"
    /// Internal wire sentinel for State 2 boolean thinking toggle OFF.
    public static let booleanOffToken = "__off__"
    /// Levels offered only when a provider explicitly declares `"reasoning_effort"` in `supported_parameters`
    /// without enumerating custom levels.
    public static let providerDeclaredEffortFallbackLevels: [String] = ["low", "medium", "high"]

    public let support: ReasoningCapabilitySupport
    /// Exact vendor wire tokens preserved in original order (deduplicated, never fabricated).
    public let availableLevels: [String]
    /// Provider-reported default level, if any.
    public let defaultLevel: String?
    public let parameterStyle: ReasoningParameterStyle
    public let budgetMin: UInt32?
    public let budgetMax: UInt32?

    private enum CodingKeys: String, CodingKey {
        case support
        case availableLevels = "available_levels"
        case defaultLevel = "default_level"
        case parameterStyle = "parameter_style"
        case budgetMin = "budget_min"
        case budgetMax = "budget_max"
    }

    public init(
        support: ReasoningCapabilitySupport,
        availableLevels: [String] = [],
        defaultLevel: String? = nil,
        parameterStyle: ReasoningParameterStyle,
        budgetMin: UInt32? = nil,
        budgetMax: UInt32? = nil
    ) {
        self.support = support
        self.availableLevels = availableLevels
        self.defaultLevel = defaultLevel
        self.parameterStyle = parameterStyle
        self.budgetMin = budgetMin
        self.budgetMax = budgetMax
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.support = try container.decode(ReasoningCapabilitySupport.self, forKey: .support)
        self.availableLevels = try container.decodeIfPresent([String].self, forKey: .availableLevels) ?? []
        self.defaultLevel = try container.decodeIfPresent(String.self, forKey: .defaultLevel)
        self.parameterStyle = try container.decode(ReasoningParameterStyle.self, forKey: .parameterStyle)
        self.budgetMin = try container.decodeIfPresent(UInt32.self, forKey: .budgetMin)
        self.budgetMax = try container.decodeIfPresent(UInt32.self, forKey: .budgetMax)
    }

    /// Whether the model exposes a user-facing dynamic reasoning selector (State 1 or State 2).
    public var isConfigurable: Bool {
        switch support {
        case .explicitLevels:
            return !availableLevels.isEmpty
        case .booleanToggle:
            return parameterStyle != .none
        case .unsupportedOrOmitted:
            return false
        }
    }

    /// Validates whether a persisted wire value is still legal for this capability.
    public func isValidSelection(_ rawValue: String) -> Bool {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        switch support {
        case .explicitLevels:
            return availableLevels.contains(trimmed)
        case .booleanToggle:
            if trimmed == Self.booleanOnToken || trimmed == Self.booleanOffToken {
                return true
            }
            if parameterStyle == .openAiReasoningEffort {
                return Self.providerDeclaredEffortFallbackLevels.contains(trimmed)
            }
            return false
        case .unsupportedOrOmitted:
            return false
        }
    }

    /// Bilingual display label for known standard wire tokens; unknown vendor tokens render verbatim.
    public static func localizedDisplayName(forLevel raw: String, isEnglish: Bool) -> String {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "none":
            return isEnglish ? "Off" : "关闭"
        case "minimal":
            return isEnglish ? "Minimal" : "极轻"
        case "low":
            return isEnglish ? "Low" : "轻度"
        case "medium":
            return isEnglish ? "Medium" : "均衡"
        case "high":
            return isEnglish ? "High" : "深度"
        case "xhigh":
            return isEnglish ? "Extra High" : "极深"
        case "max":
            return isEnglish ? "Max" : "最高"
        case booleanOnToken:
            return isEnglish ? "On" : "开启思考"
        case booleanOffToken:
            return isEnglish ? "Off" : "关闭思考"
        default:
            return raw
        }
    }
}

// MARK: - Model Discovery & Merging

public struct DiscoveredModelRaw: Sendable, Equatable, Hashable, Codable {
    public let rawId: String
    public let displayHint: String?
    public let ownedBy: String?
    public let parameterSize: String?
    public let reasoningCapability: ModelReasoningCapability?

    public init(
        rawId: String,
        displayHint: String? = nil,
        ownedBy: String? = nil,
        parameterSize: String? = nil,
        reasoningCapability: ModelReasoningCapability? = nil
    ) {
        self.rawId = rawId
        self.displayHint = displayHint
        self.ownedBy = ownedBy
        self.parameterSize = parameterSize
        self.reasoningCapability = reasoningCapability
    }
}

public enum ModelSourceGroup: String, Sendable, Equatable, Hashable, Codable {
    case localRunning
    case curatedRecommended
    case remoteAvailable
    case customManual
}

public struct CleanedModelName: Sendable, Equatable {
    public let displayName: String
    public let providerTag: String?

    public init(displayName: String, providerTag: String?) {
        self.displayName = displayName
        self.providerTag = providerTag
    }
}

public struct MergedModelOption: Sendable, Equatable, Identifiable, Codable {
    public let rawId: String
    public let displayName: String
    public let providerTag: String?
    public let tier: CapabilityTier
    public let sourceGroup: ModelSourceGroup
    public let isRecommended: Bool
    public let subtitle: String?
    public let reasoningCapability: ModelReasoningCapability?

    public var id: String { rawId }

    public init(
        rawId: String,
        displayName: String,
        providerTag: String? = nil,
        tier: CapabilityTier,
        sourceGroup: ModelSourceGroup,
        isRecommended: Bool,
        subtitle: String? = nil,
        reasoningCapability: ModelReasoningCapability? = nil
    ) {
        self.rawId = rawId
        self.displayName = displayName
        self.providerTag = providerTag
        self.tier = tier
        self.sourceGroup = sourceGroup
        self.isRecommended = isRecommended
        self.subtitle = subtitle
        self.reasoningCapability = reasoningCapability
    }
}

// MARK: - HTTP Request Specification

public enum HttpMethod: String, Sendable, Equatable, Hashable, Codable {
    case get = "GET"
    case post = "POST"
}

public struct HttpHeaderEntry: Sendable, Equatable, Hashable, Codable {
    public let name: String
    public let value: String

    public init(name: String, value: String) {
        self.name = name
        self.value = value
    }
}

public enum AuthInjection: String, Sendable, Equatable, Hashable, Codable {
    case none
    case bearerAuthorization
    case xApiKey
    case xGoogApiKey
}

public struct HttpRequestSpec: Sendable, Equatable, Codable {
    public let method: HttpMethod
    public let url: String
    public let headers: [HttpHeaderEntry]
    public let authInjection: AuthInjection
    public let bodyJSON: String?
    public let timeoutSecs: UInt32

    public init(
        method: HttpMethod,
        url: String,
        headers: [HttpHeaderEntry],
        authInjection: AuthInjection,
        bodyJSON: String?,
        timeoutSecs: UInt32
    ) {
        self.method = method
        self.url = url
        self.headers = headers
        self.authInjection = authInjection
        self.bodyJSON = bodyJSON
        self.timeoutSecs = timeoutSecs
    }
}

public struct ChatRequestParams: Sendable, Equatable {
    public let protocolFamily: ProtocolFamily
    public let baseURL: String
    public let modelId: String
    public let systemPrompt: String
    public let userPrompt: String
    public let temperature: Double
    public let maxTokens: UInt32?
    public let timeoutSecs: UInt32
    public let hasAPIKey: Bool
    public let isProbe: Bool
    public let isReasoningModel: Bool?

    public init(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        modelId: String,
        systemPrompt: String,
        userPrompt: String,
        temperature: Double = 0.2,
        maxTokens: UInt32? = nil,
        timeoutSecs: UInt32 = 60,
        hasAPIKey: Bool,
        isProbe: Bool = false,
        isReasoningModel: Bool? = nil
    ) {
        self.protocolFamily = protocolFamily
        self.baseURL = baseURL
        self.modelId = modelId
        self.systemPrompt = systemPrompt
        self.userPrompt = userPrompt
        self.temperature = temperature
        self.maxTokens = maxTokens
        self.timeoutSecs = timeoutSecs
        self.hasAPIKey = hasAPIKey
        self.isProbe = isProbe
        self.isReasoningModel = isReasoningModel
    }
}

// MARK: - Local Discovery & Connection Probe Results

public struct EnvKeyDiscovery: Sendable, Equatable, Identifiable, Codable {
    public let envVarName: String
    public let providerId: String
    public let displayName: String
    public let protocolFamily: ProtocolFamily
    public let defaultBaseURL: String
    public let defaultModelId: String
    public let maskedPreview: String

    public var id: String { envVarName }

    public init(
        envVarName: String,
        providerId: String,
        displayName: String,
        protocolFamily: ProtocolFamily,
        defaultBaseURL: String,
        defaultModelId: String,
        maskedPreview: String
    ) {
        self.envVarName = envVarName
        self.providerId = providerId
        self.displayName = displayName
        self.protocolFamily = protocolFamily
        self.defaultBaseURL = defaultBaseURL
        self.defaultModelId = defaultModelId
        self.maskedPreview = maskedPreview
    }
}

public struct LocalServiceDiscovery: Sendable, Equatable, Identifiable, Codable {
    public let providerId: String
    public let displayName: String
    public let protocolFamily: ProtocolFamily
    public let baseURL: String
    public let models: [DiscoveredModelRaw]
    public let latencyMs: Int

    public var id: String { providerId }

    public init(
        providerId: String,
        displayName: String,
        protocolFamily: ProtocolFamily,
        baseURL: String,
        models: [DiscoveredModelRaw],
        latencyMs: Int
    ) {
        self.providerId = providerId
        self.displayName = displayName
        self.protocolFamily = protocolFamily
        self.baseURL = baseURL
        self.models = models
        self.latencyMs = latencyMs
    }
}

public struct LocalDiscoverySnapshot: Sendable, Equatable, Codable {
    public let envKeys: [EnvKeyDiscovery]
    public let localServices: [LocalServiceDiscovery]
    public let discoveredAtMs: Int64

    public static let empty = LocalDiscoverySnapshot(
        envKeys: [],
        localServices: [],
        discoveredAtMs: 0
    )

    public var isEmpty: Bool {
        envKeys.isEmpty && localServices.isEmpty
    }

    public init(
        envKeys: [EnvKeyDiscovery],
        localServices: [LocalServiceDiscovery],
        discoveredAtMs: Int64
    ) {
        self.envKeys = envKeys
        self.localServices = localServices
        self.discoveredAtMs = discoveredAtMs
    }
}

public struct ConnectionProbeResult: Sendable, Equatable, Codable {
    public let isSuccess: Bool
    public let latencyMs: Int?
    public let error: LlmMappedError?
    public let responsePreview: String?

    public init(
        isSuccess: Bool,
        latencyMs: Int?,
        error: LlmMappedError?,
        responsePreview: String? = nil
    ) {
        self.isSuccess = isSuccess
        self.latencyMs = latencyMs
        self.error = error
        self.responsePreview = responsePreview
    }
}

// MARK: - Thread-Safe Active Profile Snapshot Container

public final class ActiveProfileSnapshotBox: Sendable {
    public struct Snapshot: Sendable, Equatable {
        public let profileId: String
        public let protocolFamily: ProtocolFamily
        public let baseURL: String
        public let modelId: String
        public let requiresAPIKey: Bool
        public let temperature: Double
        public let secretAccount: String
        public let customHeaders: [String: String]
        public let sensitiveHeaderAccounts: [String: String]
        public let defaultBearerToken: String?
        /// Effective wire reasoning effort/toggle token for `modelId` (`nil` = follow provider default).
        public let reasoningEffort: String?
        /// Wire parameter serialization style derived from provider metadata.
        public let reasoningStyle: ReasoningParameterStyle
        /// Optional provider-reported minimum thinking budget (Anthropic / Gemini).
        public let reasoningBudgetMin: UInt32?
        /// Optional provider-reported maximum thinking budget (Anthropic / Gemini).
        public let reasoningBudgetMax: UInt32?

        public init(
            profileId: String,
            protocolFamily: ProtocolFamily,
            baseURL: String,
            modelId: String,
            requiresAPIKey: Bool,
            temperature: Double,
            secretAccount: String,
            customHeaders: [String: String] = [:],
            sensitiveHeaderAccounts: [String: String] = [:],
            defaultBearerToken: String? = nil,
            reasoningEffort: String? = nil,
            reasoningStyle: ReasoningParameterStyle = .none,
            reasoningBudgetMin: UInt32? = nil,
            reasoningBudgetMax: UInt32? = nil
        ) {
            self.profileId = profileId
            self.protocolFamily = protocolFamily
            self.baseURL = baseURL
            self.modelId = modelId
            self.requiresAPIKey = requiresAPIKey
            self.temperature = temperature
            self.secretAccount = secretAccount
            self.customHeaders = customHeaders
            self.sensitiveHeaderAccounts = sensitiveHeaderAccounts
            self.defaultBearerToken = defaultBearerToken
            self.reasoningEffort = reasoningEffort
            self.reasoningStyle = reasoningStyle
            self.reasoningBudgetMin = reasoningBudgetMin
            self.reasoningBudgetMax = reasoningBudgetMax
        }
    }

    private let state: Mutex<Snapshot?>

    public init(initial: Snapshot? = nil) {
        self.state = Mutex(initial)
    }

    public func current() -> Snapshot? {
        state.withLock { $0 }
    }

    public func update(_ snapshot: Snapshot?) {
        state.withLock { $0 = snapshot }
    }
}
