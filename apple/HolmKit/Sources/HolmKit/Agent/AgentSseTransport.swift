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
    func toolSchemasJson(profile: AgentToolProfileModel, mode: SessionEntryMode) -> String
    func compactToolsMenu(profile: AgentToolProfileModel) -> String
    func compactToolsMenu(profile: AgentToolProfileModel, mode: SessionEntryMode) -> String
    func shouldFallbackToJsonProtocol(httpStatus: UInt16?, rawBody: String) -> Bool
    func shouldStripImagesOnError(httpStatus: UInt16?, rawBody: String) -> Bool
    func shouldStripReasoningOnError(httpStatus: UInt16?, rawBody: String) -> Bool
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

    func toolSchemasJson(profile: AgentToolProfileModel, mode: SessionEntryMode) -> String {
        HolmCoreFFI.agentToolSchemasJsonForMode(
            profile: profile == .core ? .core : .full,
            mode: LiveHolmEngineClient.toFfiSessionEntryMode(mode)
        )
    }

    func compactToolsMenu(profile: AgentToolProfileModel) -> String {
        HolmCoreFFI.agentCompactToolsMenu(profile: profile == .core ? .core : .full)
    }

    func compactToolsMenu(profile: AgentToolProfileModel, mode: SessionEntryMode) -> String {
        HolmCoreFFI.agentCompactToolsMenuForMode(
            profile: profile == .core ? .core : .full,
            mode: LiveHolmEngineClient.toFfiSessionEntryMode(mode)
        )
    }

    func shouldFallbackToJsonProtocol(httpStatus: UInt16?, rawBody: String) -> Bool {
        HolmCoreFFI.hubShouldFallbackToJsonProtocol(httpStatus: httpStatus, rawBody: rawBody)
    }

    func shouldStripImagesOnError(httpStatus: UInt16?, rawBody: String) -> Bool {
        HolmCoreFFI.hubShouldStripImagesOnError(httpStatus: httpStatus, rawBody: rawBody)
    }

    func shouldStripReasoningOnError(httpStatus: UInt16?, rawBody: String) -> Bool {
        HolmCoreFFI.hubShouldStripReasoningOnError(httpStatus: httpStatus, rawBody: rawBody)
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
    private let onReasoningFallbackReset: (@Sendable (_ profileId: String, _ modelId: String) async -> Void)?
    private let onReasoningFallbackNotice: (@Sendable (_ message: String) async -> Void)?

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
        forceJsonProtocol: Bool = false,
        onReasoningFallbackReset: (@Sendable (_ profileId: String, _ modelId: String) async -> Void)? = nil,
        onReasoningFallbackNotice: (@Sendable (_ message: String) async -> Void)? = nil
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
        self.onReasoningFallbackReset = onReasoningFallbackReset
        self.onReasoningFallbackNotice = onReasoningFallbackNotice
    }

    public static func reasoningFallbackNoticeText(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        if isEnglish {
            return "This model doesn't support the selected thinking level. Switched back to provider default and continued."
        }
        return "该模型暂不支持所选思考深度，已自动切换为厂商默认设置并继续处理。"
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

        let apiKey = try resolveAPIKey(
            snapshot: snapshot,
            resolvedBaseURL: resolvedBaseURL,
            resolvedProtocol: resolvedProtocol
        )
        let snapshotModel = snapshot.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        let shouldInheritSnapshotReasoning = params.inheritReasoning && resolvedModelId == snapshotModel
        let activeReasoningEffort: String? = shouldInheritSnapshotReasoning
            ? snapshot.reasoningEffort?.trimmingCharacters(in: .whitespacesAndNewlines)
            : nil
        let effectiveReasoningEffort = (activeReasoningEffort?.isEmpty == false) ? activeReasoningEffort : nil
        let effectiveReasoningStyle = snapshot.reasoningStyle
        let effectiveWireEffort = effectiveReasoningEffort.map {
            Self.resolvedReasoningWireValue(
                raw: $0,
                style: effectiveReasoningStyle,
                budgetMin: snapshot.reasoningBudgetMin,
                budgetMax: snapshot.reasoningBudgetMax
            )
        }

        func buildRequest(reasoningEffort: String?, reasoningStyle: ReasoningParameterStyle?) throws -> URLRequest {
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
                isReasoningModel: params.isReasoningModel,
                reasoningEffort: reasoningEffort,
                reasoningStyle: reasoningStyle.map(ModelHubReasoningFfiMapper.toFfiStyle)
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
            var request = try buildURLRequest(
                from: ffiSpec,
                apiKey: apiKey,
                customHeaders: snapshot.customHeaders,
                sensitiveHeaderAccounts: snapshot.sensitiveHeaderAccounts,
                stream: params.stream
            )
            if params.enableNativeWebSearch {
                request = Self.applyingNativeWebSearchIfPossible(
                    to: request,
                    protocolFamily: resolvedProtocol
                )
            }
            return request
        }

        let baseRequest = try buildRequest(reasoningEffort: nil, reasoningStyle: nil)
        let outgoingRequest: URLRequest
        if let wireEffort = effectiveWireEffort {
            outgoingRequest = try buildRequest(
                reasoningEffort: wireEffort,
                reasoningStyle: effectiveReasoningStyle
            )
        } else {
            outgoingRequest = baseRequest
        }

        let targetSession = session(for: outgoingRequest.url)

        do {
            return try await executeRequest(
                outgoingRequest,
                session: targetSession,
                protocolFamily: resolvedProtocol,
                stream: params.stream,
                onTextDelta: onTextDelta
            )
        } catch let error as AgentTransportError {
            if effectiveReasoningEffort != nil,
               core.shouldStripReasoningOnError(httpStatus: error.httpStatus, rawBody: error.rawBody) {
                await onReasoningFallbackReset?(snapshot.profileId, resolvedModelId)
                await onReasoningFallbackNotice?(Self.reasoningFallbackNoticeText())
                return try await executeRequest(
                    baseRequest,
                    session: targetSession,
                    protocolFamily: resolvedProtocol,
                    stream: params.stream,
                    onTextDelta: onTextDelta
                )
            }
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

    private func executeRequest(
        _ request: URLRequest,
        session: URLSession,
        protocolFamily: ProtocolFamily,
        stream: Bool,
        onTextDelta: @escaping @Sendable (String) async -> Void
    ) async throws -> AgentChatResponse {
        do {
            if stream {
                return try await performStreaming(
                    request: request,
                    session: session,
                    protocolFamily: protocolFamily,
                    onTextDelta: onTextDelta
                )
            } else {
                return try await performNonStreaming(
                    request: request,
                    session: session,
                    protocolFamily: protocolFamily,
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
                protocolFamily: protocolFamily,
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

    private func resolveAPIKey(
        snapshot: ActiveProfileSnapshotBox.Snapshot,
        resolvedBaseURL: String,
        resolvedProtocol: ProtocolFamily
    ) throws -> String? {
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
                    actionableHint: "请先在 AI 设置中填入密钥或切换本地服务。",
                    retryable: false
                )
            )
        }
        if loaded == nil,
           !snapshot.requiresAPIKey,
           resolvedProtocol == .openAICompatible
        {
            let normalized = (try? core.normalizeBaseURL(resolvedBaseURL))
                ?? resolvedBaseURL.trimmingCharacters(in: .whitespacesAndNewlines)
            let isDefaultLocalGateway = LlmHttpClient.isDefaultLocalGatewayEndpoint(normalized)
            if let token = snapshot.defaultBearerToken?.trimmingCharacters(in: .whitespacesAndNewlines),
               !token.isEmpty
            {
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

    /// Normalizes vendor-dynamic reasoning input for the Rust wire serializer.
    /// Rust owns the actual protocol serialization; this only resolves budget-based
    /// boolean toggles (`AnthropicThinking` / `GeminiThinkingBudget`) into the numeric
    /// wire budget when the vendor exposed `budget_min..budget_max`.
    static func resolvedReasoningWireValue(
        raw: String,
        style: ReasoningParameterStyle,
        budgetMin: UInt32?,
        budgetMax: UInt32?
    ) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed == ModelReasoningCapability.booleanOnToken else {
            return trimmed
        }
        switch style {
        case .anthropicThinking:
            if let minBudget = budgetMin {
                return String(max(1024, Int(minBudget)))
            }
            return trimmed
        case .geminiThinkingBudget:
            if let minBudget = budgetMin, let maxBudget = budgetMax, maxBudget >= minBudget {
                return String((UInt64(minBudget) + UInt64(maxBudget)) / 2)
            }
            return trimmed
        default:
            return trimmed
        }
    }

    /// Serializes provider-dynamic reasoning effort / thinking configuration onto outgoing agent requests
    /// strictly following Design v2 Pillar B §3.4.2 (including Anthropic temperature/max_tokens constraints
    /// and Gemini `thinkingLevel` vs `thinkingBudget` mutual exclusion).
    static func applyingReasoningEffortIfNeeded(
        to request: URLRequest,
        protocolFamily: ProtocolFamily,
        reasoningEffort: String?,
        reasoningStyle: ReasoningParameterStyle,
        budgetMin: UInt32? = nil,
        budgetMax: UInt32? = nil
    ) -> URLRequest {
        guard let raw = reasoningEffort?.trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty,
              reasoningStyle != .none,
              let body = request.httpBody,
              var json = try? JSONSerialization.jsonObject(with: body) as? [String: Any]
        else {
            return request
        }

        var modified = false

        switch reasoningStyle {
        case .none:
            break

        case .openAiReasoningEffort:
            guard protocolFamily == .openAICompatible else { break }
            if raw == ModelReasoningCapability.booleanOnToken {
                json["reasoning_effort"] = "medium"
                modified = true
            } else if raw == ModelReasoningCapability.booleanOffToken {
                json["reasoning_effort"] = "none"
                modified = true
            } else {
                json["reasoning_effort"] = raw
                modified = true
            }

        case .openAiNestedReasoning:
            guard protocolFamily == .openAICompatible else { break }
            if raw == ModelReasoningCapability.booleanOnToken {
                json["reasoning"] = ["enabled": true]
                modified = true
            } else if raw == ModelReasoningCapability.booleanOffToken {
                json["reasoning"] = ["enabled": false]
                modified = true
            } else {
                json["reasoning"] = ["effort": raw]
                modified = true
            }

        case .ollamaThink:
            guard protocolFamily == .openAICompatible else { break }
            if raw == ModelReasoningCapability.booleanOnToken {
                json["think"] = true
                modified = true
            } else if raw == ModelReasoningCapability.booleanOffToken {
                json["think"] = false
                modified = true
            } else {
                json["reasoning_effort"] = raw
                modified = true
            }

        case .anthropicOutputConfigEffort:
            guard protocolFamily == .anthropicMessages else { break }
            if raw == ModelReasoningCapability.booleanOnToken {
                applyAnthropicThinkingEnabled(to: &json, budgetMin: budgetMin, explicitBudget: nil)
                modified = true
            } else if raw == ModelReasoningCapability.booleanOffToken {
                json["thinking"] = ["type": "disabled"]
                modified = true
            } else {
                var outputConfig = (json["output_config"] as? [String: Any]) ?? [:]
                outputConfig["effort"] = raw
                json["output_config"] = outputConfig
                modified = true
            }

        case .anthropicThinking:
            guard protocolFamily == .anthropicMessages else { break }
            if raw == ModelReasoningCapability.booleanOnToken {
                applyAnthropicThinkingEnabled(to: &json, budgetMin: budgetMin, explicitBudget: nil)
                modified = true
            } else if raw == ModelReasoningCapability.booleanOffToken {
                json["thinking"] = ["type": "disabled"]
                modified = true
            } else if let numericBudget = Int(raw), numericBudget > 0 {
                applyAnthropicThinkingEnabled(to: &json, budgetMin: budgetMin, explicitBudget: numericBudget)
                modified = true
            }

        case .geminiThinkingLevel:
            guard protocolFamily == .geminiRest else { break }
            guard raw != ModelReasoningCapability.booleanOnToken,
                  raw != ModelReasoningCapability.booleanOffToken else { break }
            var genConfig = (json["generationConfig"] as? [String: Any]) ?? [:]
            var thinkingConfig = (genConfig["thinkingConfig"] as? [String: Any]) ?? [:]
            // Strict Gemini mutual exclusion: never emit `thinkingBudget` alongside `thinkingLevel`.
            thinkingConfig.removeValue(forKey: "thinkingBudget")
            thinkingConfig["thinkingLevel"] = raw
            genConfig["thinkingConfig"] = thinkingConfig
            json["generationConfig"] = genConfig
            modified = true

        case .geminiThinkingBudget:
            guard protocolFamily == .geminiRest else { break }
            var genConfig = (json["generationConfig"] as? [String: Any]) ?? [:]
            var thinkingConfig = (genConfig["thinkingConfig"] as? [String: Any]) ?? [:]
            // Strict Gemini mutual exclusion: never emit `thinkingLevel` alongside `thinkingBudget`.
            thinkingConfig.removeValue(forKey: "thinkingLevel")
            if raw == ModelReasoningCapability.booleanOffToken {
                thinkingConfig["thinkingBudget"] = 0
                genConfig["thinkingConfig"] = thinkingConfig
                json["generationConfig"] = genConfig
                modified = true
            } else if raw == ModelReasoningCapability.booleanOnToken {
                if let bMin = budgetMin, let bMax = budgetMax, bMax >= bMin {
                    let midpoint = Int((UInt64(bMin) + UInt64(bMax)) / 2)
                    thinkingConfig["thinkingBudget"] = midpoint
                    genConfig["thinkingConfig"] = thinkingConfig
                    json["generationConfig"] = genConfig
                    modified = true
                }
            } else if let numericBudget = Int(raw), numericBudget >= 0 {
                thinkingConfig["thinkingBudget"] = numericBudget
                genConfig["thinkingConfig"] = thinkingConfig
                json["generationConfig"] = genConfig
                modified = true
            }
        }

        guard modified,
              let updated = try? JSONSerialization.data(withJSONObject: json, options: [.sortedKeys])
        else {
            return request
        }
        var copy = request
        copy.httpBody = updated
        return copy
    }

    private static func applyAnthropicThinkingEnabled(
        to json: inout [String: Any],
        budgetMin: UInt32?,
        explicitBudget: Int?
    ) {
        let budget = max(1024, explicitBudget ?? Int(budgetMin ?? 2048))
        json["thinking"] = [
            "type": "enabled",
            "budget_tokens": budget,
        ]
        // Anthropic hard constraint #1: non-1.0 temperature causes HTTP 400 when thinking is enabled.
        if let tempNumber = json["temperature"] as? NSNumber {
            if abs(tempNumber.doubleValue - 1.0) > 0.0001 {
                json.removeValue(forKey: "temperature")
            }
        }
        // Anthropic hard constraint #2: max_tokens must strictly exceed budget_tokens.
        let currentMaxTokens = (json["max_tokens"] as? NSNumber)?.intValue ?? 0
        if currentMaxTokens <= budget {
            json["max_tokens"] = budget + 2048
        }
    }

    /// Injects provider-native search hints into outgoing JSON bodies only when explicitly requested
    /// by the user's "Prefer model built-in search" setting.
    static func applyingNativeWebSearchIfPossible(
        to request: URLRequest,
        protocolFamily: ProtocolFamily
    ) -> URLRequest {
        guard let body = request.httpBody,
              var json = try? JSONSerialization.jsonObject(with: body) as? [String: Any]
        else {
            return request
        }
        var modified = false
        switch protocolFamily {
        case .geminiRest:
            var tools = (json["tools"] as? [[String: Any]]) ?? []
            let alreadyHasSearch = tools.contains { $0["google_search"] != nil }
            if !alreadyHasSearch {
                tools.append(["google_search": [String: Any]()])
                json["tools"] = tools
                modified = true
            }
        case .anthropicMessages:
            var tools = (json["tools"] as? [[String: Any]]) ?? []
            let alreadyHasSearch = tools.contains { ($0["type"] as? String)?.hasPrefix("web_search") == true }
            if !alreadyHasSearch {
                tools.append([
                    "type": "web_search_20250305",
                    "name": "web_search",
                    "max_uses": 3,
                ])
                json["tools"] = tools
                modified = true
            }
        case .openAICompatible:
            if json["web_search_options"] == nil {
                json["web_search_options"] = ["search_context_size": "low"]
                modified = true
            }
        }
        guard modified, let updated = try? JSONSerialization.data(withJSONObject: json) else {
            return request
        }
        var copy = request
        copy.httpBody = updated
        return copy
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
