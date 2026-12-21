import Foundation
import HolmCoreFFI

/// Structured error returned by `AgentTransporting` implementations so `HolmAgentSession`
/// can trigger JSON Protocol fallback, image stripping, or clean cancellation.
public struct AgentTransportError: Error, LocalizedError, Sendable, Equatable {
    public let httpStatus: UInt16?
    public let rawBody: String
    public let mapped: LlmMappedError
    public let isCancelled: Bool

    public init(
        httpStatus: UInt16? = nil,
        rawBody: String = "",
        mapped: LlmMappedError,
        isCancelled: Bool = false
    ) {
        self.httpStatus = httpStatus
        self.rawBody = rawBody
        self.mapped = mapped
        self.isCancelled = isCancelled
    }

    public var errorDescription: String? {
        if isCancelled {
            return "已停止"
        }
        return "\(mapped.title)：\(mapped.actionableHint)"
    }
}

/// Transport abstraction powering `HolmAgentSession` (real SSE/HTTP or deterministic test doubles).
public protocol AgentTransporting: Sendable {
    var isConfigured: Bool { get }
    var supportsVision: Bool { get }
    var forceJsonProtocol: Bool { get }

    func send(
        request: AgentChatRequestParams,
        onTextDelta: @escaping @Sendable (String) async -> Void
    ) async throws -> AgentChatResponse

    func systemPrompt() -> String
    func toolSchemasJson(profile: AgentToolProfileModel) -> String
    func compactToolsMenu(profile: AgentToolProfileModel) -> String
    func shouldFallbackToJsonProtocol(httpStatus: UInt16?, rawBody: String) -> Bool
    func shouldStripImagesOnError(httpStatus: UInt16?, rawBody: String) -> Bool
}

public extension AgentTransporting {
    var supportsVision: Bool { true }
    var forceJsonProtocol: Bool { false }

    func systemPrompt() -> String {
        HolmCoreFFI.agentSystemPrompt()
    }

    func toolSchemasJson(profile: AgentToolProfileModel) -> String {
        HolmCoreFFI.agentToolSchemasJson(profile: profile == .core ? .core : .full)
    }

    func compactToolsMenu(profile: AgentToolProfileModel) -> String {
        HolmCoreFFI.agentCompactToolsMenu(profile: profile == .core ? .core : .full)
    }

    func shouldFallbackToJsonProtocol(httpStatus: UInt16?, rawBody: String) -> Bool {
        HolmCoreFFI.hubShouldFallbackToJsonProtocol(httpStatus: httpStatus, rawBody: rawBody)
    }

    func shouldStripImagesOnError(httpStatus: UInt16?, rawBody: String) -> Bool {
        HolmCoreFFI.hubShouldStripImagesOnError(httpStatus: httpStatus, rawBody: rawBody)
    }
}

/// Live `URLSession` SSE & JSON transport backed 100% by pure-Rust `HolmCoreFFI.hub*` codecs.
///
/// Reuses `ActiveProfileSnapshotBox.Snapshot`, `SecretStore`, and `LlmHttpClient`'s header
/// validation and loopback proxy bypass conventions. Supports OpenAI Compatible, Anthropic
/// Messages, and Gemini GenerateContent streaming & non-streaming tool calls.
public struct LiveAgentSseTransport: AgentTransporting, Sendable {
    private let snapshotProvider: @Sendable () -> ActiveProfileSnapshotBox.Snapshot?
    private let secretStore: any SecretStore
    private let core: any ModelHubCoreClient
    private let customSession: URLSession?
    public let supportsVision: Bool
    public let forceJsonProtocol: Bool

    private static let loopbackSession = URLSession(configuration: makeSessionConfig(loopback: true))
    private static let remoteSession = URLSession(configuration: makeSessionConfig(loopback: false))

    private static func makeSessionConfig(loopback: Bool) -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        if loopback {
            config.connectionProxyDictionary = [:]
        }
        config.waitsForConnectivity = false
        config.timeoutIntervalForRequest = 180
        config.timeoutIntervalForResource = 300
        return config
    }

    public init(
        snapshotProvider: @escaping @Sendable () -> ActiveProfileSnapshotBox.Snapshot?,
        secretStore: any SecretStore,
        core: any ModelHubCoreClient = LiveModelHubCoreClient(),
        session: URLSession? = nil,
        supportsVision: Bool = true,
        forceJsonProtocol: Bool = false
    ) {
        self.snapshotProvider = snapshotProvider
        self.secretStore = secretStore
        self.core = core
        if let session, session !== URLSession.shared {
            self.customSession = session
        } else {
            self.customSession = nil
        }
        self.supportsVision = supportsVision
        self.forceJsonProtocol = forceJsonProtocol
    }

    public var isConfigured: Bool {
        guard let snapshot = snapshotProvider() else { return false }
        let modelId = snapshot.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !modelId.isEmpty else { return false }
        if snapshot.requiresAPIKey {
            let account = snapshot.secretAccount.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !account.isEmpty,
                  let key = try? secretStore.loadSecret(for: account)?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !key.isEmpty
            else {
                return false
            }
        }
        return true
    }

    public func send(
        request params: AgentChatRequestParams,
        onTextDelta: @escaping @Sendable (String) async -> Void
    ) async throws -> AgentChatResponse {
        try Task.checkCancellation()
        guard let snapshot = snapshotProvider() else {
            throw Self.missingModelError()
        }
        let resolvedModelId = params.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? snapshot.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
            : params.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !resolvedModelId.isEmpty else {
            throw Self.missingModelError()
        }

        let resolvedBaseURL = params.baseURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? snapshot.baseURL
            : params.baseURL
        let resolvedProtocol = params.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? snapshot.protocolFamily
            : params.protocolFamily

        let apiKey = try resolveAPIKey(snapshot: snapshot)
        let ffiParams = FfiAgentChatRequestParams(
            protocol: Self.toFfiProtocol(resolvedProtocol),
            baseUrl: resolvedBaseURL,
            modelId: resolvedModelId,
            systemPrompt: params.systemPrompt,
            messages: params.messages.map(Self.toFfiMessage),
            toolsJson: params.toolsJson,
            stream: params.stream,
            temperature: params.temperature,
            maxTokens: params.maxTokens,
            timeoutSecs: params.timeoutSecs,
            hasApiKey: apiKey != nil,
            isReasoningModel: params.isReasoningModel
        )

        let ffiSpec: FfiLlmHttpRequestSpec
        do {
            ffiSpec = try HolmCoreFFI.hubBuildAgentChatRequest(params: ffiParams)
        } catch {
            throw AgentTransportError(
                mapped: LlmMappedError(
                    category: .badRequestOrUnsupportedModel,
                    httpStatus: nil,
                    title: "请求准备失败",
                    message: error.localizedDescription,
                    actionableHint: "请检查模型地址与设置后重试。",
                    retryable: false
                )
            )
        }

        let urlRequest = try buildURLRequest(
            from: ffiSpec,
            apiKey: apiKey,
            customHeaders: snapshot.customHeaders,
            sensitiveHeaderAccounts: snapshot.sensitiveHeaderAccounts,
            stream: params.stream
        )

        let targetSession = session(for: urlRequest.url)

        do {
            if params.stream {
                return try await performStreaming(
                    request: urlRequest,
                    session: targetSession,
                    protocolFamily: resolvedProtocol,
                    onTextDelta: onTextDelta
                )
            } else {
                return try await performNonStreaming(
                    request: urlRequest,
                    session: targetSession,
                    protocolFamily: resolvedProtocol,
                    onTextDelta: onTextDelta
                )
            }
        } catch let error as AgentTransportError {
            throw error
        } catch is CancellationError {
            throw Self.cancelledError()
        } catch let urlError as URLError where urlError.code == .cancelled {
            throw Self.cancelledError()
        } catch {
            let mapped = core.mapLlmError(
                protocolFamily: resolvedProtocol,
                httpStatus: nil,
                rawBody: "",
                transportError: TransportErrorKind.from(error: error)
            )
            throw AgentTransportError(
                mapped: mapped,
                isCancelled: mapped.category == .cancelled
            )
        }
    }

    // MARK: - Streaming & Non-Streaming Execution

    private func performNonStreaming(
        request: URLRequest,
        session: URLSession,
        protocolFamily: ProtocolFamily,
        onTextDelta: @escaping @Sendable (String) async -> Void
    ) async throws -> AgentChatResponse {
        let (data, response) = try await session.data(for: request)
        try Task.checkCancellation()
        guard let http = response as? HTTPURLResponse else {
            throw AgentTransportError(
                mapped: core.mapLlmError(
                    protocolFamily: protocolFamily,
                    httpStatus: nil,
                    rawBody: "",
                    transportError: .other
                )
            )
        }
        let bodyString = String(data: data, encoding: .utf8) ?? ""
        guard (200..<300).contains(http.statusCode) else {
            let status = UInt16(clamping: http.statusCode)
            throw AgentTransportError(
                httpStatus: status,
                rawBody: bodyString,
                mapped: core.mapLlmError(
                    protocolFamily: protocolFamily,
                    httpStatus: status,
                    rawBody: bodyString,
                    transportError: .none
                )
            )
        }
        let parsed = try parseResponse(protocolFamily: protocolFamily, rawBody: bodyString)
        if !parsed.text.isEmpty {
            await onTextDelta(parsed.text)
        }
        return parsed
    }

    private func performStreaming(
        request: URLRequest,
        session: URLSession,
        protocolFamily: ProtocolFamily,
        onTextDelta: @escaping @Sendable (String) async -> Void
    ) async throws -> AgentChatResponse {
        let (bytes, response) = try await session.bytes(for: request)
        try Task.checkCancellation()
        guard let http = response as? HTTPURLResponse else {
            throw AgentTransportError(
                mapped: core.mapLlmError(
                    protocolFamily: protocolFamily,
                    httpStatus: nil,
                    rawBody: "",
                    transportError: .other
                )
            )
        }

        let contentType = (http.value(forHTTPHeaderField: "Content-Type") ?? "").lowercased()
        let isSse = contentType.contains("text/event-stream")

        if !(200..<300).contains(http.statusCode) {
            var errorBody = ""
            for try await line in bytes.lines {
                try Task.checkCancellation()
                errorBody.append(line)
                errorBody.append("\n")
                if errorBody.count > 16_384 { break }
            }
            let status = UInt16(clamping: http.statusCode)
            throw AgentTransportError(
                httpStatus: status,
                rawBody: errorBody,
                mapped: core.mapLlmError(
                    protocolFamily: protocolFamily,
                    httpStatus: status,
                    rawBody: errorBody,
                    transportError: .none
                )
            )
        }

        if !isSse {
            var body = ""
            for try await line in bytes.lines {
                try Task.checkCancellation()
                body.append(line)
                body.append("\n")
            }
            // Some gateways emit SSE without setting text/event-stream header.
            if body.contains("\ndata:") || body.hasPrefix("data:") {
                return try await parseBufferedSse(
                    body,
                    protocolFamily: protocolFamily,
                    onTextDelta: onTextDelta
                )
            }
            let parsed = try parseResponse(protocolFamily: protocolFamily, rawBody: body)
            if !parsed.text.isEmpty {
                await onTextDelta(parsed.text)
            }
            return parsed
        }

        var textBuffer = ""
        var accumulator = ToolCallDeltaAccumulator()
        var finishReason: String?
        let ffiProtocol = Self.toFfiProtocol(protocolFamily)

        for try await rawLine in bytes.lines {
            try Task.checkCancellation()
            let line = rawLine.trimmingCharacters(in: .whitespacesAndNewlines)
            guard line.hasPrefix("data:") else { continue }
            let payload = String(line.dropFirst(5)).trimmingCharacters(in: .whitespaces)
            let chunk = HolmCoreFFI.hubParseAgentSseChunk(protocol: ffiProtocol, dataLine: payload)
            if !chunk.textDelta.isEmpty {
                textBuffer.append(chunk.textDelta)
                await onTextDelta(chunk.textDelta)
            }
            if !chunk.toolCallDeltas.isEmpty {
                accumulator.ingest(chunk.toolCallDeltas.map { AgentToolCall(id: $0.id, name: $0.name, argsJson: $0.argsJson) })
            }
            if let reason = chunk.finishReason {
                finishReason = reason
            }
            if chunk.done {
                break
            }
        }

        return AgentChatResponse(
            text: textBuffer,
            toolCalls: accumulator.finalizedCalls(),
            finishReason: finishReason
        )
    }

    private func parseBufferedSse(
        _ body: String,
        protocolFamily: ProtocolFamily,
        onTextDelta: @escaping @Sendable (String) async -> Void
    ) async throws -> AgentChatResponse {
        var textBuffer = ""
        var accumulator = ToolCallDeltaAccumulator()
        var finishReason: String?
        let ffiProtocol = Self.toFfiProtocol(protocolFamily)

        for rawLine in body.split(whereSeparator: \.isNewline) {
            try Task.checkCancellation()
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            guard line.hasPrefix("data:") else { continue }
            let payload = String(line.dropFirst(5)).trimmingCharacters(in: .whitespaces)
            let chunk = HolmCoreFFI.hubParseAgentSseChunk(protocol: ffiProtocol, dataLine: payload)
            if !chunk.textDelta.isEmpty {
                textBuffer.append(chunk.textDelta)
                await onTextDelta(chunk.textDelta)
            }
            if !chunk.toolCallDeltas.isEmpty {
                accumulator.ingest(chunk.toolCallDeltas.map { AgentToolCall(id: $0.id, name: $0.name, argsJson: $0.argsJson) })
            }
            if let reason = chunk.finishReason {
                finishReason = reason
            }
            if chunk.done { break }
        }
        return AgentChatResponse(
            text: textBuffer,
            toolCalls: accumulator.finalizedCalls(),
            finishReason: finishReason
        )
    }

    private func parseResponse(
        protocolFamily: ProtocolFamily,
        rawBody: String
    ) throws -> AgentChatResponse {
        switch HolmCoreFFI.hubParseAgentChatResponse(
            protocol: Self.toFfiProtocol(protocolFamily),
            rawBody: rawBody
        ) {
        case let .parsed(response):
            return AgentChatResponse(
                text: response.text,
                toolCalls: response.toolCalls.map { AgentToolCall(id: $0.id, name: $0.name, argsJson: $0.argsJson) },
                finishReason: response.finishReason
            )
        case let .failed(err):
            throw AgentTransportError(
                httpStatus: err.httpStatus,
                rawBody: rawBody,
                mapped: LlmMappedError(
                    category: .invalidResponse,
                    httpStatus: err.httpStatus,
                    title: err.title,
                    message: err.message,
                    actionableHint: err.actionableHint,
                    retryable: err.retryable
                )
            )
        }
    }

    // MARK: - Helpers

    private func session(for url: URL?) -> URLSession {
        if let customSession { return customSession }
        return LlmHttpClient.isLoopbackURL(url) ? Self.loopbackSession : Self.remoteSession
    }

    private func resolveAPIKey(snapshot: ActiveProfileSnapshotBox.Snapshot) throws -> String? {
        let account = snapshot.secretAccount.trimmingCharacters(in: .whitespacesAndNewlines)
        var loaded: String?
        if !account.isEmpty {
            let secret = try secretStore.loadSecret(for: account)?.trimmingCharacters(in: .whitespacesAndNewlines)
            if let secret, !secret.isEmpty {
                loaded = secret
            }
        }
        if snapshot.requiresAPIKey && loaded == nil {
            throw AgentTransportError(
                mapped: LlmMappedError(
                    category: .missingCredentials,
                    httpStatus: nil,
                    title: "尚未配置密钥",
                    message: "当前渠道需要提供 API Key 才能发起对话。",
                    actionableHint: "请先在模型设置中填入密钥或切换本地服务。",
                    retryable: false
                )
            )
        }
        if loaded == nil,
           !snapshot.requiresAPIKey,
           snapshot.protocolFamily == .openAICompatible
        {
            if let token = snapshot.defaultBearerToken?.trimmingCharacters(in: .whitespacesAndNewlines),
               !token.isEmpty
            {
                return token
            }
            if LlmHttpClient.isDefaultMagpieEndpoint(snapshot.baseURL) {
                return "magpie"
            }
        }
        return loaded
    }

    private func buildURLRequest(
        from spec: FfiLlmHttpRequestSpec,
        apiKey: String?,
        customHeaders: [String: String],
        sensitiveHeaderAccounts: [String: String],
        stream: Bool
    ) throws -> URLRequest {
        let method: HttpMethod = (spec.method == .get) ? .get : .post
        let auth: AuthInjection = switch spec.authInjection {
        case .none: .none
        case .bearerAuthorization: .bearerAuthorization
        case .xApiKey: .xApiKey
        case .xGoogApiKey: .xGoogApiKey
        }
        let bridged = HttpRequestSpec(
            method: method,
            url: spec.url,
            headers: spec.headers.map { HttpHeaderEntry(name: $0.name, value: $0.value) },
            authInjection: auth,
            bodyJSON: spec.bodyJson,
            timeoutSecs: spec.timeoutSecs
        )
        let helper = LlmHttpClient(
            snapshotProvider: snapshotProvider,
            secretStore: secretStore,
            core: core,
            session: customSession
        )
        var req = try helper.buildURLRequest(
            from: bridged,
            apiKey: apiKey,
            customHeaders: customHeaders,
            sensitiveHeaderAccounts: sensitiveHeaderAccounts
        )
        if stream {
            req.setValue("text/event-stream", forHTTPHeaderField: "Accept")
        }
        return req
    }

    private static func toFfiProtocol(_ family: ProtocolFamily) -> FfiProtocolFamily {
        switch family {
        case .openAICompatible: .openAiCompatible
        case .anthropicMessages: .anthropicMessages
        case .geminiRest: .geminiGenerateContent
        }
    }

    private static func toFfiMessage(_ msg: AgentChatMessage) -> FfiAgentChatMessage {
        let role: FfiAgentMessageRole = switch msg.role {
        case .system: .system
        case .user: .user
        case .assistant: .assistant
        case .tool: .tool
        }
        return FfiAgentChatMessage(
            role: role,
            contentText: msg.contentText,
            toolCalls: msg.toolCalls.map { FfiAgentToolCall(id: $0.id, name: $0.name, argsJson: $0.argsJson) },
            toolCallId: msg.toolCallId,
            toolName: msg.toolName,
            imageDataUrl: msg.imageDataUrl
        )
    }

    private static func missingModelError() -> AgentTransportError {
        AgentTransportError(
            mapped: LlmMappedError(
                category: .badRequestOrUnsupportedModel,
                httpStatus: nil,
                title: "尚未选择模型",
                message: "当前未配置可用模型。",
                actionableHint: "请前往连接模型后再试。",
                retryable: false
            )
        )
    }

    private static func cancelledError() -> AgentTransportError {
        AgentTransportError(
            mapped: LlmMappedError(
                category: .cancelled,
                httpStatus: nil,
                title: "已停止",
                message: "对话已按你的要求停止。",
                actionableHint: "可以继续补充或重新发送。",
                retryable: true
            ),
            isCancelled: true
        )
    }
}
