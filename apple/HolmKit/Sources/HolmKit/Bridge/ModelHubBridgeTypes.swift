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

// MARK: - Model Discovery & Merging

public struct DiscoveredModelRaw: Sendable, Equatable, Hashable, Codable {
    public let rawId: String
    public let displayHint: String?
    public let ownedBy: String?
    public let parameterSize: String?

    public init(
        rawId: String,
        displayHint: String? = nil,
        ownedBy: String? = nil,
        parameterSize: String? = nil
    ) {
        self.rawId = rawId
        self.displayHint = displayHint
        self.ownedBy = ownedBy
        self.parameterSize = parameterSize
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

    public var id: String { rawId }

    public init(
        rawId: String,
        displayName: String,
        providerTag: String? = nil,
        tier: CapabilityTier,
        sourceGroup: ModelSourceGroup,
        isRecommended: Bool,
        subtitle: String? = nil
    ) {
        self.rawId = rawId
        self.displayName = displayName
        self.providerTag = providerTag
        self.tier = tier
        self.sourceGroup = sourceGroup
        self.isRecommended = isRecommended
        self.subtitle = subtitle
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
            defaultBearerToken: String? = nil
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
