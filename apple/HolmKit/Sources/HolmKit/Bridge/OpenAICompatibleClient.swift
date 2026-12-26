import Foundation

public protocol LlmCompleting: Sendable {
    func complete(system: String, user: String) async throws -> String
    func makeSessionClient() -> any LlmCompleting
}

/// Captures an immutable session-scoped LLM client at the start of a multi-step loop
/// so mid-flight profile switches do not tear an active Shaper session across providers.
public protocol LlmSessionProviding: LlmCompleting {
    func makeSessionClient() -> any LlmCompleting
}

public extension LlmCompleting {
    func makeSessionClient() -> any LlmCompleting { self }
}

public enum OpenAIProviderPreset: String, CaseIterable, Sendable, Codable, Identifiable {
    case openAI
    case deepSeek
    case openRouter
    case ollama

    public var id: String { rawValue }

    public var displayName: String {
        switch self {
        case .openAI: return "OpenAI"
        case .deepSeek: return "DeepSeek"
        case .openRouter: return "OpenRouter"
        case .ollama: return "本地 Ollama"
        }
    }

    public var defaultBaseURL: URL {
        switch self {
        case .openAI: return URL(string: "https://api.openai.com/v1")!
        case .deepSeek: return URL(string: "https://api.deepseek.com/v1")!
        case .openRouter: return URL(string: "https://openrouter.ai/api/v1")!
        case .ollama: return URL(string: "http://localhost:11434/v1")!
        }
    }

    public var defaultModel: String {
        switch self {
        case .openAI, .deepSeek, .openRouter, .ollama:
            return ""
        }
    }

    public var requiresAPIKey: Bool {
        self != .ollama
    }
}

public struct OpenAIConfig: Sendable, Codable, Equatable {
    public var baseURL: URL
    public var model: String
    public var temperature: Double
    public var timeoutSeconds: TimeInterval
    public var requiresAPIKey: Bool

    public init(
        baseURL: URL = OpenAIProviderPreset.openAI.defaultBaseURL,
        model: String = "",
        temperature: Double = 0.2,
        timeoutSeconds: TimeInterval = 60,
        requiresAPIKey: Bool = true
    ) {
        self.baseURL = baseURL
        self.model = model
        self.temperature = temperature
        self.timeoutSeconds = timeoutSeconds
        self.requiresAPIKey = requiresAPIKey
    }
}

public enum OpenAIClientError: Error, LocalizedError, Sendable, Equatable {
    case missingModel
    case missingAPIKey
    case invalidEndpoint(String)
    case httpError(statusCode: Int, body: String)
    case emptyResponse
    case invalidResponsePayload(String)

    public var errorDescription: String? {
        switch self {
        case .missingModel:
            return "尚未选择模型，请先在 AI 设置中选择或填写模型。"
        case .missingAPIKey:
            return "尚未配置 API Key，请先在设置中填写 BYOK 密钥。"
        case let .invalidEndpoint(raw):
            return "无效的 OpenAI Compatible 接口地址：\(raw)"
        case let .httpError(statusCode, body):
            let trimmed = body.prefix(200)
            return "模型接口返回 HTTP \(statusCode)：\(trimmed)"
        case .emptyResponse:
            return "模型返回了空内容"
        case let .invalidResponsePayload(detail):
            return "解析模型响应失败：\(detail)"
        }
    }
}

public struct ChatCompletionsRequest: Sendable, Codable, Equatable {
    public struct Message: Sendable, Codable, Equatable {
        public let role: String
        public let content: String

        public init(role: String, content: String) {
            self.role = role
            self.content = content
        }
    }

    public let model: String
    public let messages: [Message]
    public let temperature: Double

    public init(model: String, messages: [Message], temperature: Double) {
        self.model = model
        self.messages = messages
        self.temperature = temperature
    }
}

public struct ChatCompletionsResponse: Sendable, Codable, Equatable {
    public struct Choice: Sendable, Codable, Equatable {
        public struct Message: Sendable, Codable, Equatable {
            public let role: String?
            public let content: String?
        }

        public let index: Int?
        public let message: Message
    }

    public let id: String?
    public let choices: [Choice]
}

/// Native `async/await` `URLSession` client speaking the OpenAI `/chat/completions` protocol,
/// supporting OpenAI, DeepSeek, OpenRouter, and local Ollama with native Swift `Task` cancellation.
public struct OpenAICompatibleClient: LlmSessionProviding, Sendable {
    public static let defaultSecretAccount = "openai_compatible_api_key"

    private let configProvider: @Sendable () -> OpenAIConfig
    private let apiKeyProvider: @Sendable () throws -> String?
    private let session: URLSession

    public init(
        config: OpenAIConfig,
        apiKey: String?,
        session: URLSession = .shared
    ) {
        self.configProvider = { config }
        self.apiKeyProvider = { apiKey }
        self.session = session
    }

    public init(
        configProvider: @escaping @Sendable () -> OpenAIConfig,
        secretStore: any SecretStore = KeychainStore(),
        secretAccount: String = OpenAICompatibleClient.defaultSecretAccount,
        session: URLSession = .shared
    ) {
        self.configProvider = configProvider
        self.apiKeyProvider = { try secretStore.loadSecret(for: secretAccount) }
        self.session = session
    }

    public func buildURLRequest(system: String, user: String) throws -> URLRequest {
        let config = configProvider()
        let model = config.model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !model.isEmpty else {
            throw OpenAIClientError.missingModel
        }
        let endpoint = Self.chatCompletionsURL(from: config.baseURL)

        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.timeoutInterval = config.timeoutSeconds
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")

        let rawKey = try apiKeyProvider()?.trimmingCharacters(in: .whitespacesAndNewlines)
        if config.requiresAPIKey {
            guard let key = rawKey, !key.isEmpty else {
                throw OpenAIClientError.missingAPIKey
            }
            request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        } else if let key = rawKey, !key.isEmpty {
            request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        }

        let payload = ChatCompletionsRequest(
            model: model,
            messages: [
                .init(role: "system", content: system),
                .init(role: "user", content: user),
            ],
            temperature: config.temperature
        )
        request.httpBody = try JSONEncoder().encode(payload)
        return request
    }

    public func complete(system: String, user: String) async throws -> String {
        try Task.checkCancellation()
        let request = try buildURLRequest(system: system, user: user)

        let (data, response) = try await session.data(for: request)
        try Task.checkCancellation()

        guard let http = response as? HTTPURLResponse else {
            throw OpenAIClientError.invalidResponsePayload("非 HTTP 响应")
        }

        guard (200..<300).contains(http.statusCode) else {
            let body = String(data: data, encoding: .utf8) ?? ""
            throw OpenAIClientError.httpError(statusCode: http.statusCode, body: body)
        }

        let decoded: ChatCompletionsResponse
        do {
            decoded = try JSONDecoder().decode(ChatCompletionsResponse.self, from: data)
        } catch {
            throw OpenAIClientError.invalidResponsePayload(error.localizedDescription)
        }

        guard let content = decoded.choices.first?.message.content,
              !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw OpenAIClientError.emptyResponse
        }
        return content
    }

    public static func parseResponseData(_ data: Data) throws -> String {
        let decoded = try JSONDecoder().decode(ChatCompletionsResponse.self, from: data)
        guard let content = decoded.choices.first?.message.content,
              !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw OpenAIClientError.emptyResponse
        }
        return content
    }

    public static func chatCompletionsURL(from baseURL: URL) -> URL {
        let trimmedPath = baseURL.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        if trimmedPath.hasSuffix("chat/completions") {
            return baseURL
        }
        return baseURL.appending(path: "chat/completions")
    }
}
