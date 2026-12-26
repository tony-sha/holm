import Foundation

/// Multi-protocol `URLSession` LLM client supporting OpenAI Compatible, Anthropic Messages,
/// and Google Gemini REST, with session-scoped snapshot locking (`LlmSessionProviding`),
/// custom/sensitive header validation, `ContinuousClock` latency measurement, and `LlmHubError` diagnostics.
public struct LlmHttpClient: LlmSessionProviding, Sendable {
    private static let reservedAuthHeaderNames: Set<String> = [
        "authorization",
        "x-api-key",
        "x-goog-api-key",
    ]

    private let snapshotProvider: @Sendable () -> ActiveProfileSnapshotBox.Snapshot?
    private let secretStore: any SecretStore
    private let core: any ModelHubCoreClient
    private let customSession: URLSession?

    private static let defaultLoopbackSession = URLSession(
        configuration: makeLoopbackSessionConfiguration()
    )

    private static let shaperLoopbackSession = URLSession(
        configuration: makeShaperSessionConfiguration(loopback: true)
    )

    private static let shaperRemoteSession = URLSession(
        configuration: makeShaperSessionConfiguration(loopback: false)
    )

    public static let shaperRequestTimeoutSecs: TimeInterval = 240
    public static let shaperResourceTimeoutSecs: TimeInterval = 300

    public static func makeLoopbackSessionConfiguration() -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        config.connectionProxyDictionary = [:]
        config.waitsForConnectivity = false
        return config
    }

    public static func makeShaperSessionConfiguration(loopback: Bool) -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        if loopback {
            config.connectionProxyDictionary = [:]
        }
        config.waitsForConnectivity = false
        config.timeoutIntervalForRequest = shaperRequestTimeoutSecs
        config.timeoutIntervalForResource = shaperResourceTimeoutSecs
        return config
    }

    public static func isLoopbackURL(_ url: URL?) -> Bool {
        guard let host = url?.host?.lowercased() else { return false }
        let stripped = host.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        return stripped == "127.0.0.1" || stripped == "localhost" || stripped == "::1"
    }

    public static func isDefaultLocalGatewayEndpoint(_ baseURL: String) -> Bool {
        guard let url = URL(string: baseURL),
              isLoopbackURL(url),
              let components = URLComponents(url: url, resolvingAgainstBaseURL: false) else {
            return false
        }
        return components.port == 3425
    }

    public func session(for url: URL?) -> URLSession {
        if let customSession {
            return customSession
        }
        return Self.isLoopbackURL(url) ? Self.defaultLoopbackSession : .shared
    }

    public func shaperSession(for url: URL?) -> URLSession {
        if let customSession {
            return customSession
        }
        return Self.isLoopbackURL(url) ? Self.shaperLoopbackSession : Self.shaperRemoteSession
    }

    public init(
        snapshotProvider: @escaping @Sendable () -> ActiveProfileSnapshotBox.Snapshot?,
        secretStore: any SecretStore,
        core: any ModelHubCoreClient = LiveModelHubCoreClient(),
        session: URLSession? = nil
    ) {
        self.snapshotProvider = snapshotProvider
        self.secretStore = secretStore
        self.core = core
        if let session, session !== URLSession.shared {
            self.customSession = session
        } else {
            self.customSession = nil
        }
    }

    // MARK: - LlmSessionProviding & LlmCompleting

    public func makeSessionClient() -> any LlmCompleting {
        let captured = snapshotProvider()
        return LlmHttpClient(
            snapshotProvider: { captured },
            secretStore: secretStore,
            core: core,
            session: customSession
        )
    }

    /// Single-turn completion used by legacy non-agent callers.
    /// Per Pillar B §3.4.3, single-turn `complete` and `probeConnection` intentionally keep
    /// reasoning effort at provider default (`nil`) and never inject reasoning overrides.
    public func complete(system: String, user: String) async throws -> String {
        try Task.checkCancellation()
        guard let snapshot = snapshotProvider() else {
            throw LlmHubError(missingModelError())
        }
        let modelId = snapshot.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !modelId.isEmpty else {
            throw LlmHubError(missingModelError())
        }

        let resolvedKey = try resolveAPIKey(
            requiresAPIKey: snapshot.requiresAPIKey,
            secretAccount: snapshot.secretAccount,
            apiKeyOverride: nil,
            protocolFamily: snapshot.protocolFamily,
            baseURL: snapshot.baseURL,
            defaultBearerToken: snapshot.defaultBearerToken
        )

        let spec = try core.buildChatRequest(
            ChatRequestParams(
                protocolFamily: snapshot.protocolFamily,
                baseURL: snapshot.baseURL,
                modelId: modelId,
                systemPrompt: system,
                userPrompt: user,
                temperature: snapshot.temperature,
                maxTokens: nil,
                timeoutSecs: UInt32(Self.shaperRequestTimeoutSecs),
                hasAPIKey: resolvedKey != nil,
                isProbe: false,
                isReasoningModel: nil
            )
        )

        let request = try buildURLRequest(
            from: spec,
            apiKey: resolvedKey,
            customHeaders: snapshot.customHeaders,
            sensitiveHeaderAccounts: snapshot.sensitiveHeaderAccounts
        )

        let (data, httpResponse) = try await performRequest(
            request,
            protocolFamily: snapshot.protocolFamily,
            useShaperSession: true
        )
        let bodyString = String(data: data, encoding: .utf8) ?? ""

        guard (200..<300).contains(httpResponse.statusCode) else {
            throw LlmHubError(
                core.mapLlmError(
                    protocolFamily: snapshot.protocolFamily,
                    httpStatus: UInt16(clamping: httpResponse.statusCode),
                    rawBody: bodyString,
                    transportError: .none
                )
            )
        }

        return try core.parseChatResponse(protocolFamily: snapshot.protocolFamily, rawBody: bodyString).get()
    }

    // MARK: - Connection Probe & Model Discovery

    /// Probes connectivity and measures round-trip latency using `ContinuousClock`.
    /// Always uses provider default reasoning (`nil`) so liveness checks stay fast and unaffected
    /// by reasoning parameter compatibility.
    ///
    /// - Parameter apiKeyOverride:
    ///   - `nil`: reads from `secretStore` via `secretAccount`.
    ///   - `""` (empty or whitespace-only): explicitly treated as missing; NEVER falls back to `secretStore`.
    public func probeConnection(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        modelId: String,
        requiresAPIKey: Bool,
        secretAccount: String?,
        apiKeyOverride: String?,
        customHeaders: [String: String] = [:],
        sensitiveHeaderAccounts: [String: String] = [:],
        providerId: String? = nil
    ) async -> ConnectionProbeResult {
        let clock = ContinuousClock()
        let start = clock.now
        do {
            try Task.checkCancellation()
            let selectedModelId = modelId.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !selectedModelId.isEmpty else {
                throw LlmHubError(missingModelError())
            }
            let resolvedKey = try resolveAPIKey(
                requiresAPIKey: requiresAPIKey,
                secretAccount: secretAccount,
                apiKeyOverride: apiKeyOverride,
                protocolFamily: protocolFamily,
                baseURL: baseURL,
                providerId: providerId
            )

            let spec = try core.buildProbeRequest(
                protocolFamily: protocolFamily,
                baseURL: baseURL,
                modelId: selectedModelId,
                hasAPIKey: resolvedKey != nil,
                isReasoningModel: nil
            )

            let request = try buildURLRequest(
                from: spec,
                apiKey: resolvedKey,
                customHeaders: customHeaders,
                sensitiveHeaderAccounts: sensitiveHeaderAccounts
            )

            let (data, httpResponse) = try await performRequest(request, protocolFamily: protocolFamily)
            let bodyString = String(data: data, encoding: .utf8) ?? ""

            guard (200..<300).contains(httpResponse.statusCode) else {
                let mapped = core.mapLlmError(
                    protocolFamily: protocolFamily,
                    httpStatus: UInt16(clamping: httpResponse.statusCode),
                    rawBody: bodyString,
                    transportError: .none
                )
                return ConnectionProbeResult(isSuccess: false, latencyMs: nil, error: mapped, responsePreview: nil)
            }

            switch core.parseChatResponse(protocolFamily: protocolFamily, rawBody: bodyString) {
            case let .success(text):
                let elapsed = start.duration(to: clock.now)
                let ms = max(1, Self.durationMilliseconds(elapsed))
                return ConnectionProbeResult(
                    isSuccess: true,
                    latencyMs: ms,
                    error: nil,
                    responsePreview: String(text.prefix(120))
                )
            case let .failure(hubError):
                return ConnectionProbeResult(isSuccess: false, latencyMs: nil, error: hubError.mapped, responsePreview: nil)
            }
        } catch let hubError as LlmHubError {
            return ConnectionProbeResult(isSuccess: false, latencyMs: nil, error: hubError.mapped, responsePreview: nil)
        } catch {
            let mapped = core.mapLlmError(
                protocolFamily: protocolFamily,
                httpStatus: nil,
                rawBody: "",
                transportError: TransportErrorKind.from(error: error)
            )
            return ConnectionProbeResult(isSuccess: false, latencyMs: nil, error: mapped, responsePreview: nil)
        }
    }

    public func fetchModels(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        requiresAPIKey: Bool,
        secretAccount: String?,
        apiKeyOverride: String?,
        customHeaders: [String: String] = [:],
        sensitiveHeaderAccounts: [String: String] = [:],
        providerId: String? = nil
    ) async throws -> [DiscoveredModelRaw] {
        try Task.checkCancellation()
        let resolvedKey = try resolveAPIKey(
            requiresAPIKey: requiresAPIKey,
            secretAccount: secretAccount,
            apiKeyOverride: apiKeyOverride,
            protocolFamily: protocolFamily,
            baseURL: baseURL,
            providerId: providerId
        )

        let spec = try core.buildModelsRequest(
            protocolFamily: protocolFamily,
            baseURL: baseURL,
            hasAPIKey: resolvedKey != nil
        )

        let request = try buildURLRequest(
            from: spec,
            apiKey: resolvedKey,
            customHeaders: customHeaders,
            sensitiveHeaderAccounts: sensitiveHeaderAccounts
        )

        let (data, httpResponse) = try await performRequest(request, protocolFamily: protocolFamily)
        let bodyString = String(data: data, encoding: .utf8) ?? ""

        guard (200..<300).contains(httpResponse.statusCode) else {
            throw LlmHubError(
                core.mapLlmError(
                    protocolFamily: protocolFamily,
                    httpStatus: UInt16(clamping: httpResponse.statusCode),
                    rawBody: bodyString,
                    transportError: .none
                )
            )
        }

        return try core.parseModelsResponse(protocolFamily: protocolFamily, rawBody: bodyString).get()
    }

    /// Queries local loopback Ollama `POST /api/show` (`{"model": "<id>"}`) to dynamically inspect
    /// vendor-reported thinking capabilities (`capabilities: ["thinking"]`).
    /// Strictly restricted to loopback hosts; returns `nil` on any network or parse failure.
    public func fetchOllamaShowCapability(
        baseURL: String,
        modelId: String,
        overrideSession: URLSession? = nil
    ) async -> ModelReasoningCapability? {
        let trimmedModel = modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedModel.isEmpty else { return nil }
        let normalized = (try? core.normalizeBaseURL(baseURL)) ?? baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        let rootBase = normalized.hasSuffix("/v1")
            ? String(normalized.dropLast(3))
            : normalized
        guard let showURL = URL(string: "\(rootBase)/api/show"),
              Self.isLoopbackURL(showURL) else {
            return nil
        }

        var request = URLRequest(url: showURL)
        request.httpMethod = "POST"
        request.timeoutInterval = 3.0
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        guard let payload = try? JSONSerialization.data(withJSONObject: ["model": trimmedModel]) else {
            return nil
        }
        request.httpBody = payload

        let targetSession = overrideSession ?? customSession ?? Self.defaultLoopbackSession
        do {
            let (data, response) = try await targetSession.data(for: request)
            guard let http = response as? HTTPURLResponse,
                  (200..<300).contains(http.statusCode),
                  let body = String(data: data, encoding: .utf8) else {
                return nil
            }
            return core.parseOllamaShowCapability(rawBody: body)
        } catch {
            return nil
        }
    }

    // MARK: - Header Validation & Request Construction

    public static func validateCustomHeader(name: String, value: String) throws {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let containsForbiddenScalar: (String) -> Bool = { input in
            input.unicodeScalars.contains { scalar in
                scalar == "\r" || scalar == "\n" || scalar == "\0"
            }
        }
        guard !trimmedName.isEmpty,
              !containsForbiddenScalar(name),
              !containsForbiddenScalar(value),
              !trimmedName.contains(":") else {
            throw LlmHubError(
                LlmMappedError(
                    category: .badRequestOrUnsupportedModel,
                    httpStatus: nil,
                    title: "自定义请求头格式无效",
                    message: "请求头名称或值包含非法字符（如换行符或冒号）。",
                    actionableHint: "请移除自定义请求头中的换行符并确保名称非空。",
                    retryable: false
                )
            )
        }

        if reservedAuthHeaderNames.contains(trimmedName.lowercased()) {
            throw LlmHubError(
                LlmMappedError(
                    category: .badRequestOrUnsupportedModel,
                    httpStatus: nil,
                    title: "禁止覆盖协议鉴权请求头",
                    message: "自定义请求头不允许覆盖 \(trimmedName)。",
                    actionableHint: "请使用上方的 API Key 输入框配置鉴权凭证，勿在自定义请求头中填写 Authorization、x-api-key 或 x-goog-api-key。",
                    retryable: false
                )
            )
        }
    }

    public func buildAuthorizedURLRequest(
        url: URL,
        method: String,
        body: Data? = nil,
        contentType: String? = nil,
        protocolFamily: ProtocolFamily,
        normalizedBaseURL: String,
        requiresAPIKey: Bool,
        secretAccount: String?,
        customHeaders: [String: String] = [:],
        sensitiveHeaderAccounts: [String: String] = [:],
        defaultBearerToken: String? = nil,
        timeoutInterval: TimeInterval = 30
    ) throws -> URLRequest {
        guard let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              let host = url.host, !host.isEmpty else {
            throw LlmHubError(
                LlmMappedError(
                    category: .modelOrEndpointNotFound,
                    httpStatus: nil,
                    title: "请求 URL 无效",
                    message: "仅支持 http 或 https 目标端点地址。",
                    actionableHint: "请检查 Base URL 配置是否正确。",
                    retryable: false
                )
            )
        }

        let resolvedKey = try resolveAPIKey(
            requiresAPIKey: requiresAPIKey,
            secretAccount: secretAccount,
            apiKeyOverride: nil,
            protocolFamily: protocolFamily,
            baseURL: normalizedBaseURL,
            providerId: nil,
            defaultBearerToken: defaultBearerToken
        )

        var request = URLRequest(url: url)
        request.httpMethod = method
        request.timeoutInterval = timeoutInterval

        if let contentType = contentType?.trimmingCharacters(in: .whitespacesAndNewlines),
           !contentType.isEmpty {
            request.setValue(contentType, forHTTPHeaderField: "Content-Type")
        }
        if protocolFamily == .anthropicMessages {
            request.setValue("2023-06-01", forHTTPHeaderField: "anthropic-version")
        }

        // Validate and apply non-sensitive custom headers first, then sensitive headers from SecretStore.
        for (name, value) in customHeaders.sorted(by: { $0.key < $1.key }) {
            try Self.validateCustomHeader(name: name, value: value)
            request.setValue(value, forHTTPHeaderField: name.trimmingCharacters(in: .whitespacesAndNewlines))
        }

        for (name, account) in sensitiveHeaderAccounts.sorted(by: { $0.key < $1.key }) {
            if let secretValue = try secretStore.loadSecret(for: account), !secretValue.isEmpty {
                try Self.validateCustomHeader(name: name, value: secretValue)
                request.setValue(secretValue, forHTTPHeaderField: name.trimmingCharacters(in: .whitespacesAndNewlines))
            } else {
                try Self.validateCustomHeader(name: name, value: "")
            }
        }

        // Inject protocol-managed authentication last so it can never be overwritten.
        if let key = resolvedKey, !key.isEmpty {
            switch protocolFamily {
            case .openAICompatible:
                request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
            case .anthropicMessages:
                request.setValue(key, forHTTPHeaderField: "x-api-key")
            case .geminiRest:
                request.setValue(key, forHTTPHeaderField: "x-goog-api-key")
            }
        }

        if let body {
            request.httpBody = body
        }

        return request
    }

    public func buildURLRequest(
        from spec: HttpRequestSpec,
        apiKey: String?,
        customHeaders: [String: String],
        sensitiveHeaderAccounts: [String: String]
    ) throws -> URLRequest {
        guard let url = URL(string: spec.url) else {
            throw LlmHubError(
                LlmMappedError(
                    category: .modelOrEndpointNotFound,
                    httpStatus: nil,
                    title: "请求 URL 无效",
                    message: "无法解析目标端点地址。",
                    actionableHint: "请检查 Base URL 配置是否正确。",
                    retryable: false
                )
            )
        }

        var request = URLRequest(url: url)
        request.httpMethod = spec.method.rawValue
        request.timeoutInterval = TimeInterval(spec.timeoutSecs)

        for entry in spec.headers {
            request.setValue(entry.value, forHTTPHeaderField: entry.name)
        }

        // Validate and apply non-sensitive custom headers first, then sensitive headers from SecretStore.
        for (name, value) in customHeaders.sorted(by: { $0.key < $1.key }) {
            try Self.validateCustomHeader(name: name, value: value)
            request.setValue(value, forHTTPHeaderField: name.trimmingCharacters(in: .whitespacesAndNewlines))
        }

        for (name, account) in sensitiveHeaderAccounts.sorted(by: { $0.key < $1.key }) {
            if let secretValue = try secretStore.loadSecret(for: account), !secretValue.isEmpty {
                try Self.validateCustomHeader(name: name, value: secretValue)
                request.setValue(secretValue, forHTTPHeaderField: name.trimmingCharacters(in: .whitespacesAndNewlines))
            } else {
                try Self.validateCustomHeader(name: name, value: "")
            }
        }

        // Inject protocol-managed authentication last so it can never be overwritten.
        if let key = apiKey, !key.isEmpty {
            switch spec.authInjection {
            case .none:
                break
            case .bearerAuthorization:
                request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
            case .xApiKey:
                request.setValue(key, forHTTPHeaderField: "x-api-key")
            case .xGoogApiKey:
                request.setValue(key, forHTTPHeaderField: "x-goog-api-key")
            }
        }

        if let bodyJSON = spec.bodyJSON {
            request.httpBody = Data(bodyJSON.utf8)
        }

        return request
    }

    // MARK: - Private Helpers

    private func resolveAPIKey(
        requiresAPIKey: Bool,
        secretAccount: String?,
        apiKeyOverride: String?,
        protocolFamily: ProtocolFamily,
        baseURL: String,
        providerId: String? = nil,
        defaultBearerToken: String? = nil
    ) throws -> String? {
        let candidate: String?
        if let override = apiKeyOverride {
            let trimmed = override.trimmingCharacters(in: .whitespacesAndNewlines)
            // Explicit empty/whitespace override strictly forbids fallback to SecretStore.
            candidate = trimmed.isEmpty ? nil : trimmed
        } else if let account = secretAccount?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !account.isEmpty {
            let loaded = try secretStore.loadSecret(for: account)?.trimmingCharacters(in: .whitespacesAndNewlines)
            candidate = (loaded?.isEmpty == false) ? loaded : nil
        } else {
            candidate = nil
        }

        if requiresAPIKey && candidate == nil {
            throw LlmHubError(missingCredentialsError())
        }

        if candidate == nil,
           !requiresAPIKey,
           protocolFamily == .openAICompatible {
            let normalized = (try? core.normalizeBaseURL(baseURL)) ?? baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
            let isDefaultLocalGateway = Self.isDefaultLocalGatewayEndpoint(normalized)
            if let token = defaultBearerToken?.trimmingCharacters(in: .whitespacesAndNewlines),
               !token.isEmpty {
                if token.lowercased() == "local" {
                    if isDefaultLocalGateway {
                        return token
                    }
                } else {
                    return token
                }
            }
            if isDefaultLocalGateway {
                return "local"
            }
        }

        return candidate
    }

    private func performRequest(
        _ request: URLRequest,
        protocolFamily: ProtocolFamily,
        useShaperSession: Bool = false
    ) async throws -> (Data, HTTPURLResponse) {
        do {
            let targetSession = useShaperSession
                ? shaperSession(for: request.url)
                : session(for: request.url)
            let (data, response) = try await targetSession.data(for: request)
            try Task.checkCancellation()
            guard let http = response as? HTTPURLResponse else {
                throw LlmHubError(
                    core.mapLlmError(
                        protocolFamily: protocolFamily,
                        httpStatus: nil,
                        rawBody: "",
                        transportError: .other
                    )
                )
            }
            return (data, http)
        } catch let hubError as LlmHubError {
            throw hubError
        } catch {
            throw LlmHubError(
                core.mapLlmError(
                    protocolFamily: protocolFamily,
                    httpStatus: nil,
                    rawBody: "",
                    transportError: TransportErrorKind.from(error: error)
                )
            )
        }
    }

    private func missingCredentialsError() -> LlmMappedError {
        LlmMappedError(
            category: .missingCredentials,
            httpStatus: nil,
            title: "尚未配置 API Key",
            message: "当前渠道需要提供 API Key 才能发起请求。",
            actionableHint: "请填入对应服务商密钥或选择在线的本机网关 / Ollama / LM Studio 服务。",
            retryable: false
        )
    }

    private func missingModelError() -> LlmMappedError {
        LlmMappedError(
            category: .badRequestOrUnsupportedModel,
            httpStatus: nil,
            title: "尚未选择模型",
            message: "当前配置未指定模型，无法发起真实推理请求。",
            actionableHint: "请先在 AI 设置中选择或填写模型，再重试。",
            retryable: false
        )
    }

    private static func durationMilliseconds(_ duration: Duration) -> Int {
        let components = duration.components
        let ms = Int(components.seconds) * 1000 + Int(components.attoseconds / 1_000_000_000_000_000)
        return max(1, ms)
    }
}
