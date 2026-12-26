import Foundation
import HolmCoreFFI

// MARK: - Core Bridge Protocol (1:1 with WS-A UniFFI Surface)

public protocol ModelHubCoreClient: Sendable {
    func listPresets() -> [ProviderPresetInfo]
    func sniffApiKey(_ rawKey: String) -> KeySniffResult
    func maskApiKey(_ rawKey: String) -> String
    func normalizeBaseURL(_ rawURL: String) throws -> String
    func buildChatRequest(_ params: ChatRequestParams) throws -> HttpRequestSpec
    func buildProbeRequest(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        modelId: String,
        hasAPIKey: Bool,
        isReasoningModel: Bool?
    ) throws -> HttpRequestSpec
    func buildModelsRequest(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        hasAPIKey: Bool
    ) throws -> HttpRequestSpec
    func parseChatResponse(protocolFamily: ProtocolFamily, rawBody: String) -> Result<String, LlmHubError>
    func parseModelsResponse(
        protocolFamily: ProtocolFamily,
        rawBody: String
    ) -> Result<[DiscoveredModelRaw], LlmHubError>
    func parseOllamaTagsResponse(rawBody: String) -> Result<[DiscoveredModelRaw], LlmHubError>
    func cleanModelName(rawId: String, displayHint: String?) -> CleanedModelName
    func mergeAndFilterModels(
        providerId: String,
        remoteModels: [DiscoveredModelRaw]?,
        selectedModelId: String?,
        searchQuery: String
    ) -> [MergedModelOption]
    func mapLlmError(
        protocolFamily: ProtocolFamily,
        httpStatus: UInt16?,
        rawBody: String,
        transportError: TransportErrorKind
    ) -> LlmMappedError
    func parseOllamaShowCapability(rawBody: String) -> ModelReasoningCapability?
    func shouldStripReasoningOnError(httpStatus: UInt16?, rawBody: String) -> Bool
}

public extension ModelHubCoreClient {
    func parseOllamaShowCapability(rawBody: String) -> ModelReasoningCapability? {
        ModelReasoningMetadataParser.parseOllamaShowCapability(rawBody: rawBody)
    }

    func shouldStripReasoningOnError(httpStatus: UInt16?, rawBody: String) -> Bool {
        ModelReasoningMetadataParser.shouldStripReasoningOnError(httpStatus: httpStatus, rawBody: rawBody)
    }
}

/// Deterministic, 100% vendor-metadata-driven reasoning capability parser (Design v2 Pillar B §3.2.2).
///
/// Strictly inspects provider JSON metadata fields only — NEVER uses model-ID substring guessing
/// or hardcoded model-name allowlists.
public enum ModelReasoningMetadataParser {
    public static func extractReasoningMap(
        protocolFamily: ProtocolFamily,
        rawBody: String
    ) -> [String: ModelReasoningCapability] {
        guard let data = rawBody.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return [:]
        }

        var result: [String: ModelReasoningCapability] = [:]
        switch protocolFamily {
        case .openAICompatible, .anthropicMessages:
            guard let items = json["data"] as? [[String: Any]] else { return [:] }
            for item in items {
                guard let rawId = (item["id"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
                      !rawId.isEmpty else { continue }
                if let cap = extractReasoningCapability(protocolFamily: protocolFamily, item: item) {
                    result[rawId] = cap
                }
            }
        case .geminiRest:
            guard let items = json["models"] as? [[String: Any]] else { return [:] }
            for item in items {
                guard let rawName = item["name"] as? String, !rawName.isEmpty else { continue }
                let cleanId = rawName.hasPrefix("models/")
                    ? String(rawName.dropFirst("models/".count))
                    : rawName
                if let cap = extractReasoningCapability(protocolFamily: .geminiRest, item: item) {
                    result[cleanId] = cap
                }
            }
        }
        return result
    }

    public static func extractReasoningCapability(
        protocolFamily: ProtocolFamily,
        item: [String: Any]
    ) -> ModelReasoningCapability? {
        switch protocolFamily {
        case .openAICompatible:
            return extractOpenAICompatibleCapability(item)
        case .anthropicMessages:
            return extractAnthropicCapability(item)
        case .geminiRest:
            return extractGeminiCapability(item)
        }
    }

    public static func parseOllamaShowCapability(rawBody: String) -> ModelReasoningCapability? {
        guard let data = rawBody.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return nil
        }

        if let levels = extractUniqueStringArray(json["thinking_levels"])
            ?? extractUniqueStringArray(json["supported_thinking_levels"]),
           !levels.isEmpty {
            return ModelReasoningCapability(
                support: .explicitLevels,
                availableLevels: levels,
                defaultLevel: nonEmptyString(json["default_thinking_level"]),
                parameterStyle: .ollamaThink
            )
        }

        if let caps = extractUniqueStringArray(json["capabilities"]),
           caps.contains(where: { $0.lowercased() == "thinking" }) {
            return ModelReasoningCapability(
                support: .booleanToggle,
                availableLevels: [],
                defaultLevel: nil,
                parameterStyle: .ollamaThink
            )
        }

        return nil
    }

    public static func shouldStripReasoningOnError(
        httpStatus: UInt16?,
        rawBody: String
    ) -> Bool {
        guard httpStatus == 400 || httpStatus == 422 else { return false }
        let lower = rawBody.lowercased()
        let directSignals = [
            "reasoning_effort",
            "reasoning",
            "thinkingconfig",
            "thinking_level",
            "thinking_budget",
            "output_config",
            "budget_tokens",
            "unsupported_parameter",
            "unknown field",
            "extra_forbidden",
        ]
        if directSignals.contains(where: { lower.contains($0) }) {
            return true
        }
        if lower.contains("invalid_request_error")
            && (lower.contains("effort") || lower.contains("think")) {
            return true
        }
        return false
    }

    // MARK: - Protocol-Specific Pure Metadata Extractors (Zero Model-ID Inspection)

    private static func extractOpenAICompatibleCapability(_ item: [String: Any]) -> ModelReasoningCapability? {
        let supportedParams = (extractUniqueStringArray(item["supported_parameters"]) ?? [])
            .map { $0.lowercased() }
        let defaultParams = item["default_parameters"] as? [String: Any]
        let defaultLevel = nonEmptyString(item["default_reasoning_effort"])
            ?? nonEmptyString(defaultParams?["reasoning_effort"])
            ?? nonEmptyString((item["reasoning"] as? [String: Any])?["default"])
            ?? nonEmptyString(((item["capabilities"] as? [String: Any])?["effort"] as? [String: Any])?["default"])

        let topLevelArrayKeys = [
            "supported_reasoning_efforts",
            "reasoning_efforts",
            "reasoning_effort_levels",
            "reasoning_levels",
            "supported_reasoning_levels",
            "thinking_levels",
            "effort_levels",
            "supported_effort_levels",
        ]
        for key in topLevelArrayKeys {
            if let levels = extractUniqueStringArray(item[key]), !levels.isEmpty {
                let usesNested = supportedParams.contains("reasoning") && !supportedParams.contains("reasoning_effort")
                return ModelReasoningCapability(
                    support: .explicitLevels,
                    availableLevels: levels,
                    defaultLevel: defaultLevel,
                    parameterStyle: usesNested ? .openAiNestedReasoning : .openAiReasoningEffort
                )
            }
        }

        let capabilities = item["capabilities"] as? [String: Any]
        let capReasoning = capabilities?["reasoning"] as? [String: Any]
        let capEffort = capabilities?["effort"] as? [String: Any]
        let capThinking = capabilities?["thinking"] as? [String: Any]
        let topThinking = item["thinking"] as? [String: Any]
        let topReasoning = item["reasoning"] as? [String: Any]

        let nestedCandidates: [(Any?, Bool)] = [
            (capReasoning?["levels"], false),
            (capEffort?["levels"], false),
            (capabilities?["reasoning_efforts"], false),
            (topThinking?["levels"], false),
            (topReasoning?["levels"], true),
        ]
        for (rawLevels, prefersNested) in nestedCandidates {
            if let levels = extractUniqueStringArray(rawLevels), !levels.isEmpty {
                let usesNested = prefersNested
                    || (supportedParams.contains("reasoning") && !supportedParams.contains("reasoning_effort"))
                return ModelReasoningCapability(
                    support: .explicitLevels,
                    availableLevels: levels,
                    defaultLevel: defaultLevel,
                    parameterStyle: usesNested ? .openAiNestedReasoning : .openAiReasoningEffort
                )
            }
        }

        if supportedParams.contains("reasoning_effort") {
            return ModelReasoningCapability(
                support: .booleanToggle,
                availableLevels: [],
                defaultLevel: defaultLevel,
                parameterStyle: .openAiReasoningEffort
            )
        }
        if supportedParams.contains("reasoning") || supportedParams.contains("include_reasoning") {
            return ModelReasoningCapability(
                support: .booleanToggle,
                availableLevels: [],
                defaultLevel: defaultLevel,
                parameterStyle: .openAiNestedReasoning
            )
        }

        let boolFlags: [Bool?] = [
            item["supports_reasoning"] as? Bool,
            capReasoning?["supported"] as? Bool,
            capThinking?["supported"] as? Bool,
            capEffort?["supported"] as? Bool,
        ]
        if boolFlags.contains(true) {
            return ModelReasoningCapability(
                support: .booleanToggle,
                availableLevels: [],
                defaultLevel: defaultLevel,
                parameterStyle: .openAiReasoningEffort
            )
        }

        return nil
    }

    private static func extractAnthropicCapability(_ item: [String: Any]) -> ModelReasoningCapability? {
        let capabilities = item["capabilities"] as? [String: Any]
        let capEffort = capabilities?["effort"] as? [String: Any]
        let capThinking = capabilities?["thinking"] as? [String: Any]

        let defaultEffort = nonEmptyString(capEffort?["default"])
            ?? nonEmptyString(capThinking?["default"])
        let budgetMin = extractUInt32(capThinking?["budget_min"])
            ?? extractUInt32(capThinking?["min_budget_tokens"])
            ?? extractUInt32(item["min_budget_tokens"])
        let budgetMax = extractUInt32(capThinking?["budget_max"])
            ?? extractUInt32(capThinking?["max_budget_tokens"])
            ?? extractUInt32(item["max_budget_tokens"])

        if let levels = extractUniqueStringArray(capEffort?["levels"])
            ?? extractUniqueStringArray(capThinking?["levels"])
            ?? extractUniqueStringArray(item["supported_effort_levels"])
            ?? extractUniqueStringArray(item["effort_levels"]),
           !levels.isEmpty {
            return ModelReasoningCapability(
                support: .explicitLevels,
                availableLevels: levels,
                defaultLevel: defaultEffort,
                parameterStyle: .anthropicOutputConfigEffort,
                budgetMin: budgetMin,
                budgetMax: budgetMax
            )
        }

        if (capThinking?["supported"] as? Bool) == true || (item["thinking"] as? Bool) == true {
            return ModelReasoningCapability(
                support: .booleanToggle,
                availableLevels: [],
                defaultLevel: defaultEffort,
                parameterStyle: .anthropicThinking,
                budgetMin: budgetMin,
                budgetMax: budgetMax
            )
        }

        if (capEffort?["supported"] as? Bool) == true {
            return ModelReasoningCapability(
                support: .booleanToggle,
                availableLevels: [],
                defaultLevel: defaultEffort,
                parameterStyle: .anthropicOutputConfigEffort,
                budgetMin: budgetMin,
                budgetMax: budgetMax
            )
        }

        return nil
    }

    private static func extractGeminiCapability(_ item: [String: Any]) -> ModelReasoningCapability? {
        let thinkingObj = item["thinking"] as? [String: Any]
        let budgetObj = item["thinkingBudget"] as? [String: Any]
            ?? thinkingObj?["budget"] as? [String: Any]

        let budgetMin = extractUInt32(budgetObj?["min"])
            ?? extractUInt32(thinkingObj?["budget_min"])
            ?? extractUInt32(thinkingObj?["minBudget"])
            ?? extractUInt32(thinkingObj?["budgetMin"])
        let budgetMax = extractUInt32(budgetObj?["max"])
            ?? extractUInt32(thinkingObj?["budget_max"])
            ?? extractUInt32(thinkingObj?["maxBudget"])
            ?? extractUInt32(thinkingObj?["budgetMax"])

        let defaultLevel = nonEmptyString(item["defaultThinkingLevel"])
            ?? nonEmptyString(thinkingObj?["default"])
            ?? nonEmptyString(thinkingObj?["defaultLevel"])

        if let levels = extractUniqueStringArray(item["supportedThinkingLevels"])
            ?? extractUniqueStringArray(item["thinkingLevels"])
            ?? extractUniqueStringArray(thinkingObj?["levels"]),
           !levels.isEmpty {
            return ModelReasoningCapability(
                support: .explicitLevels,
                availableLevels: levels,
                defaultLevel: defaultLevel,
                parameterStyle: .geminiThinkingLevel,
                budgetMin: budgetMin,
                budgetMax: budgetMax
            )
        }

        let thinkingBool = (item["thinking"] as? Bool) == true
            || (thinkingObj != nil && ((thinkingObj?["supported"] as? Bool) ?? true))
        let hasBudget = budgetObj != nil
            || (item["thinkingBudget"] as? Bool) == true
            || extractUInt32(item["thinkingBudget"]) != nil
            || budgetMin != nil
            || budgetMax != nil

        if thinkingBool || hasBudget {
            return ModelReasoningCapability(
                support: .booleanToggle,
                availableLevels: [],
                defaultLevel: defaultLevel,
                parameterStyle: .geminiThinkingBudget,
                budgetMin: budgetMin,
                budgetMax: budgetMax
            )
        }

        return nil
    }

    private static func extractUniqueStringArray(_ raw: Any?) -> [String]? {
        guard let arr = raw as? [Any] else { return nil }
        var seen = Set<String>()
        var out: [String] = []
        for entry in arr {
            let rawString: String?
            if let str = entry as? String {
                rawString = str
            } else if let obj = entry as? [String: Any] {
                // Some OpenAI-compatible gateways expose levels as `[{"effort": "low"}, ...]`.
                rawString = (obj["effort"] as? String) ?? (obj["level"] as? String)
            } else {
                rawString = nil
            }
            guard let str = rawString else { continue }
            let trimmed = str.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty, seen.insert(trimmed).inserted else { continue }
            out.append(trimmed)
        }
        return out
    }

    private static func nonEmptyString(_ raw: Any?) -> String? {
        guard let str = raw as? String else { return nil }
        let trimmed = str.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private static func extractUInt32(_ raw: Any?) -> UInt32? {
        if let n = raw as? NSNumber {
            // Avoid treating JSON booleans as numbers.
            if CFGetTypeID(n) == CFBooleanGetTypeID() {
                return nil
            }
            let intVal = n.int64Value
            guard intVal >= 0, intVal <= Int64(UInt32.max) else { return nil }
            return UInt32(intVal)
        }
        return nil
    }
}

/// Live entry point backed 100% by the synchronous Rust UniFFI `HolmCoreFFI.hub*` functions,
/// with explicit bidirectional mapping for `FfiProtocolFamily.openAiCompatible <-> ProtocolFamily.openAICompatible`
/// and all Model Hub records/errors.
public struct LiveModelHubCoreClient: ModelHubCoreClient, Sendable {
    public init() {}

    public func listPresets() -> [ProviderPresetInfo] {
        HolmCoreFFI.hubListPresets().map(Self.fromFfiPreset)
    }

    public func sniffApiKey(_ rawKey: String) -> KeySniffResult {
        Self.fromFfiSniffResult(HolmCoreFFI.hubSniffApiKey(rawKey: rawKey))
    }

    public func maskApiKey(_ rawKey: String) -> String {
        HolmCoreFFI.hubMaskApiKey(rawKey: rawKey)
    }

    public func normalizeBaseURL(_ rawURL: String) throws -> String {
        do {
            return try HolmCoreFFI.hubNormalizeBaseUrl(rawUrl: rawURL)
        } catch {
            throw Self.mapCodecError(error, defaultCategory: .modelOrEndpointNotFound)
        }
    }

    public func buildChatRequest(_ params: ChatRequestParams) throws -> HttpRequestSpec {
        let ffiParams = FfiChatRequestParams(
            protocol: Self.toFfiProtocol(params.protocolFamily),
            baseUrl: params.baseURL,
            modelId: params.modelId,
            systemPrompt: params.systemPrompt,
            userPrompt: params.userPrompt,
            temperature: params.temperature,
            maxTokens: params.maxTokens,
            timeoutSecs: params.timeoutSecs,
            hasApiKey: params.hasAPIKey,
            isProbe: params.isProbe,
            isReasoningModel: params.isReasoningModel
        )
        do {
            let spec = try HolmCoreFFI.hubBuildChatRequest(params: ffiParams)
            return Self.fromFfiRequestSpec(spec)
        } catch {
            throw Self.mapCodecError(error, defaultCategory: .badRequestOrUnsupportedModel)
        }
    }

    public func buildProbeRequest(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        modelId: String,
        hasAPIKey: Bool,
        isReasoningModel: Bool?
    ) throws -> HttpRequestSpec {
        do {
            let spec = try HolmCoreFFI.hubBuildProbeRequest(
                protocol: Self.toFfiProtocol(protocolFamily),
                baseUrl: baseURL,
                modelId: modelId,
                hasApiKey: hasAPIKey,
                isReasoningModel: isReasoningModel
            )
            return Self.fromFfiRequestSpec(spec)
        } catch {
            throw Self.mapCodecError(error, defaultCategory: .badRequestOrUnsupportedModel)
        }
    }

    public func buildModelsRequest(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        hasAPIKey: Bool
    ) throws -> HttpRequestSpec {
        do {
            let spec = try HolmCoreFFI.hubBuildModelsRequest(
                protocol: Self.toFfiProtocol(protocolFamily),
                baseUrl: baseURL,
                hasApiKey: hasAPIKey
            )
            return Self.fromFfiRequestSpec(spec)
        } catch {
            throw Self.mapCodecError(error, defaultCategory: .modelOrEndpointNotFound)
        }
    }

    public func parseChatResponse(protocolFamily: ProtocolFamily, rawBody: String) -> Result<String, LlmHubError> {
        switch HolmCoreFFI.hubParseChatResponse(protocol: Self.toFfiProtocol(protocolFamily), rawBody: rawBody) {
        case let .parsed(content):
            return .success(content)
        case let .failed(error):
            return .failure(LlmHubError(Self.fromFfiMappedError(error)))
        }
    }

    public func parseModelsResponse(
        protocolFamily: ProtocolFamily,
        rawBody: String
    ) -> Result<[DiscoveredModelRaw], LlmHubError> {
        switch HolmCoreFFI.hubParseModelsResponse(protocol: Self.toFfiProtocol(protocolFamily), rawBody: rawBody) {
        case let .parsed(models):
            return .success(models.map(Self.fromFfiDiscoveredModel))
        case let .failed(error):
            return .failure(LlmHubError(Self.fromFfiMappedError(error)))
        }
    }

    public func parseOllamaTagsResponse(rawBody: String) -> Result<[DiscoveredModelRaw], LlmHubError> {
        switch HolmCoreFFI.hubParseOllamaTags(rawBody: rawBody) {
        case let .parsed(models):
            return .success(models.map(Self.fromFfiDiscoveredModel))
        case let .failed(error):
            return .failure(LlmHubError(Self.fromFfiMappedError(error)))
        }
    }

    public func cleanModelName(rawId: String, displayHint: String?) -> CleanedModelName {
        let cleaned = HolmCoreFFI.hubCleanModelName(rawId: rawId, displayHint: displayHint)
        return CleanedModelName(displayName: cleaned.displayName, providerTag: cleaned.providerTag)
    }

    public func mergeAndFilterModels(
        providerId: String,
        remoteModels: [DiscoveredModelRaw]?,
        selectedModelId: String?,
        searchQuery: String
    ) -> [MergedModelOption] {
        let ffiRemote = remoteModels?.map(Self.toFfiDiscoveredModel)
        return HolmCoreFFI.hubMergeAndFilterModels(
            providerId: providerId,
            remoteModels: ffiRemote,
            selectedModelId: selectedModelId,
            searchQuery: searchQuery
        ).map(Self.fromFfiNormalizedModel)
    }

    public func mapLlmError(
        protocolFamily: ProtocolFamily,
        httpStatus: UInt16?,
        rawBody: String,
        transportError: TransportErrorKind
    ) -> LlmMappedError {
        let ffiErr = HolmCoreFFI.hubMapLlmError(
            protocol: Self.toFfiProtocol(protocolFamily),
            httpStatus: httpStatus,
            rawBody: rawBody,
            transportKind: Self.toFfiTransportErrorKind(transportError)
        )
        return Self.fromFfiMappedError(ffiErr)
    }

    public func parseOllamaShowCapability(rawBody: String) -> ModelReasoningCapability? {
        HolmCoreFFI.hubParseOllamaShowCapability(rawBody: rawBody).map(ModelHubReasoningFfiMapper.fromFfi)
    }

    public func shouldStripReasoningOnError(httpStatus: UInt16?, rawBody: String) -> Bool {
        HolmCoreFFI.hubShouldStripReasoningOnError(httpStatus: httpStatus, rawBody: rawBody)
    }

    // MARK: - Bidirectional FFI Mapping Helpers

    private static func toFfiProtocol(_ family: ProtocolFamily) -> FfiProtocolFamily {
        switch family {
        case .openAICompatible:
            return .openAiCompatible
        case .anthropicMessages:
            return .anthropicMessages
        case .geminiRest:
            return .geminiGenerateContent
        }
    }

    private static func fromFfiProtocol(_ family: FfiProtocolFamily) -> ProtocolFamily {
        switch family {
        case .openAiCompatible:
            return .openAICompatible
        case .anthropicMessages:
            return .anthropicMessages
        case .geminiGenerateContent:
            return .geminiRest
        }
    }

    private static func fromFfiTier(_ tier: FfiCapabilityTier) -> CapabilityTier {
        switch tier {
        case .fast:
            return .fast
        case .balanced:
            return .balanced
        case .reasoning:
            return .reasoning
        }
    }

    private static func fromFfiLayer(_ layer: FfiProviderLayer) -> ProviderLayer {
        switch layer {
        case .localDiscovered:
            return .localDiscovered
        case .officialPreset:
            return .officialPreset
        case .customGateway:
            return .customGateway
        }
    }

    private static func fromFfiPreset(_ preset: FfiProviderPreset) -> ProviderPresetInfo {
        ProviderPresetInfo(
            providerId: preset.providerId,
            displayName: preset.displayName,
            layer: fromFfiLayer(preset.layer),
            protocolFamily: fromFfiProtocol(preset.protocolFamily),
            defaultBaseURL: preset.defaultBaseUrl,
            requiresAPIKey: preset.requiresApiKey,
            envVarName: preset.envVarName,
            apiKeyHelpURL: preset.apiKeyHelpUrl,
            defaultModelId: preset.defaultModelId,
            curatedModels: preset.curatedModels.map { model in
                CuratedModelInfo(
                    rawId: model.rawId,
                    displayName: model.displayName,
                    tier: fromFfiTier(model.tier),
                    summary: model.summary,
                    isDefault: model.isDefault,
                    isReasoningModel: model.isReasoningModel
                )
            }
        )
    }

    private static func fromFfiSniffResult(_ result: FfiKeySniffResult) -> KeySniffResult {
        let matchKind: KeySniffMatch = switch result.matchKind {
        case .empty:
            .empty
        case let .exact(providerId):
            .exact(providerId: providerId)
        case let .ambiguous(candidateProviderIds):
            .ambiguous(candidateProviderIds: candidateProviderIds)
        case .unknown:
            .unknown
        }
        return KeySniffResult(matchKind: matchKind, maskedPreview: result.maskedPreview)
    }

    private static func fromFfiRequestSpec(_ spec: FfiLlmHttpRequestSpec) -> HttpRequestSpec {
        let method: HttpMethod = switch spec.method {
        case .get:
            .get
        case .post:
            .post
        }
        let authInjection: AuthInjection = switch spec.authInjection {
        case .none:
            .none
        case .bearerAuthorization:
            .bearerAuthorization
        case .xApiKey:
            .xApiKey
        case .xGoogApiKey:
            .xGoogApiKey
        }
        let headers = spec.headers.map { HttpHeaderEntry(name: $0.name, value: $0.value) }
        return HttpRequestSpec(
            method: method,
            url: spec.url,
            headers: headers,
            authInjection: authInjection,
            bodyJSON: spec.bodyJson,
            timeoutSecs: spec.timeoutSecs
        )
    }

    private static func toFfiDiscoveredModel(_ model: DiscoveredModelRaw) -> FfiDiscoveredModelRaw {
        FfiDiscoveredModelRaw(
            rawId: model.rawId,
            displayHint: model.displayHint,
            ownedBy: model.ownedBy,
            parameterSize: model.parameterSize,
            reasoningCapability: model.reasoningCapability.map(ModelHubReasoningFfiMapper.toFfi)
        )
    }

    private static func fromFfiDiscoveredModel(_ model: FfiDiscoveredModelRaw) -> DiscoveredModelRaw {
        DiscoveredModelRaw(
            rawId: model.rawId,
            displayHint: model.displayHint,
            ownedBy: model.ownedBy,
            parameterSize: model.parameterSize,
            reasoningCapability: model.reasoningCapability.map(ModelHubReasoningFfiMapper.fromFfi)
        )
    }

    private static func fromFfiSourceGroup(_ group: FfiModelSourceGroup) -> ModelSourceGroup {
        switch group {
        case .localRunning:
            return .localRunning
        case .curatedRecommended:
            return .curatedRecommended
        case .remoteAvailable:
            return .remoteAvailable
        case .customManual:
            return .customManual
        }
    }

    private static func fromFfiNormalizedModel(_ item: FfiNormalizedModelItem) -> MergedModelOption {
        MergedModelOption(
            rawId: item.rawId,
            displayName: item.displayName,
            providerTag: item.providerTag,
            tier: fromFfiTier(item.tier),
            sourceGroup: fromFfiSourceGroup(item.sourceGroup),
            isRecommended: item.isRecommended,
            subtitle: item.subtitle,
            reasoningCapability: item.reasoningCapability.map(ModelHubReasoningFfiMapper.fromFfi)
        )
    }

    private static func toFfiTransportErrorKind(_ kind: TransportErrorKind) -> FfiTransportErrorKind {
        switch kind {
        case .none:
            return .none
        case .timedOut:
            return .timedOut
        case .cannotConnect:
            return .cannotConnect
        case .networkOffline:
            return .networkOffline
        case .tlsFailure:
            return .tlsFailure
        case .appTransportSecurity:
            return .appTransportSecurity
        case .cancelled:
            return .cancelled
        case .other:
            return .other
        }
    }

    private static func fromFfiErrorCategory(_ category: FfiLlmErrorCategory) -> LlmErrorCategory {
        switch category {
        case .missingCredentials:
            return .missingCredentials
        case .invalidApiKey:
            return .invalidApiKey
        case .permissionDenied:
            return .permissionDenied
        case .insufficientQuota:
            return .insufficientQuota
        case .rateLimited:
            return .rateLimited
        case .modelOrEndpointNotFound:
            return .modelOrEndpointNotFound
        case .badRequestOrUnsupportedModel:
            return .badRequestOrUnsupportedModel
        case .timeout:
            return .timeout
        case .networkUnreachable:
            return .networkUnreachable
        case .tlsError:
            return .tlsError
        case .serverOverloaded:
            return .serverOverloaded
        case .invalidResponse:
            return .invalidResponse
        case .cancelled:
            return .cancelled
        }
    }

    private static func fromFfiMappedError(_ error: FfiLlmMappedError) -> LlmMappedError {
        LlmMappedError(
            category: fromFfiErrorCategory(error.category),
            httpStatus: error.httpStatus,
            title: error.title,
            message: error.message,
            actionableHint: error.actionableHint,
            retryable: error.retryable
        )
    }

    private static func mapCodecError(_ error: any Error, defaultCategory: LlmErrorCategory) -> LlmHubError {
        if let hubError = error as? LlmHubError {
            return hubError
        }
        let message: String
        if let ffiError = error as? HolmFfiError {
            switch ffiError {
            case let .InvalidInput(msg),
                 let .Storage(msg),
                 let .NotFound(msg),
                 let .ValidationFailed(msg),
                 let .Runtime(msg),
                 let .Bridge(msg),
                 let .Sync(msg):
                message = msg
            }
        } else {
            message = error.localizedDescription
        }
        if message.contains("Base URL") {
            return LlmHubError(
                LlmMappedError(
                    category: .modelOrEndpointNotFound,
                    httpStatus: nil,
                    title: "Base URL 格式无效",
                    message: message,
                    actionableHint: "请检查 Base URL 是否包含完整协议头与域名（如 https://api.openai.com/v1）。",
                    retryable: false
                )
            )
        }
        if message.contains("模型") {
            return LlmHubError(
                LlmMappedError(
                    category: .badRequestOrUnsupportedModel,
                    httpStatus: nil,
                    title: "未指定模型 ID",
                    message: message,
                    actionableHint: "请先选择或填写有效的模型 ID。",
                    retryable: false
                )
            )
        }
        return LlmHubError(
            LlmMappedError(
                category: defaultCategory,
                httpStatus: nil,
                title: "构造请求失败",
                message: message,
                actionableHint: "请检查接口地址、模型配置与输入内容后重试。",
                retryable: false
            )
        )
    }
}

// MARK: - Pure-Swift Deterministic Reference Implementation

public struct FallbackModelHubCoreClient: ModelHubCoreClient, Sendable {
    public init() {}

    // MARK: Presets

    public func listPresets() -> [ProviderPresetInfo] {
        Self.allPresets
    }

    private static let allPresets: [ProviderPresetInfo] = [
        ProviderPresetInfo(
            providerId: "openai",
            displayName: "OpenAI",
            layer: .officialPreset,
            protocolFamily: .openAICompatible,
            defaultBaseURL: "https://api.openai.com/v1",
            requiresAPIKey: true,
            envVarName: "OPENAI_API_KEY",
            apiKeyHelpURL: "https://platform.openai.com/api-keys",
            defaultModelId: "",
            curatedModels: [
                CuratedModelInfo(
                    rawId: "gpt-4.1-mini",
                    displayName: "GPT-4.1 Mini",
                    tier: .fast,
                    summary: "快速轻量，适合日常对话与高频塑形",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "gpt-4.1",
                    displayName: "GPT-4.1",
                    tier: .balanced,
                    summary: "均衡主力模型，指令遵循能力强",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "o4-mini",
                    displayName: "o4-mini",
                    tier: .reasoning,
                    summary: "高性价比深度推理模型",
                    isDefault: false,
                    isReasoningModel: true
                ),
            ]
        ),
        ProviderPresetInfo(
            providerId: "anthropic",
            displayName: "Anthropic (Claude)",
            layer: .officialPreset,
            protocolFamily: .anthropicMessages,
            defaultBaseURL: "https://api.anthropic.com/v1",
            requiresAPIKey: true,
            envVarName: "ANTHROPIC_API_KEY",
            apiKeyHelpURL: "https://console.anthropic.com/settings/keys",
            defaultModelId: "",
            curatedModels: [
                CuratedModelInfo(
                    rawId: "claude-3-5-haiku-latest",
                    displayName: "Claude 3.5 Haiku",
                    tier: .fast,
                    summary: "极速响应，适合轻量编辑",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "claude-sonnet-4-20250514",
                    displayName: "Claude Sonnet 4",
                    tier: .balanced,
                    summary: "结构化 JSON 输出与代码塑形首选",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "claude-opus-4-20250514",
                    displayName: "Claude Opus 4",
                    tier: .reasoning,
                    summary: "复杂多步规划与深度推理",
                    isDefault: false,
                    isReasoningModel: false
                ),
            ]
        ),
        ProviderPresetInfo(
            providerId: "gemini",
            displayName: "Google (Gemini)",
            layer: .officialPreset,
            protocolFamily: .geminiRest,
            defaultBaseURL: "https://generativelanguage.googleapis.com/v1beta",
            requiresAPIKey: true,
            envVarName: "GEMINI_API_KEY",
            apiKeyHelpURL: "https://aistudio.google.com/apikey",
            defaultModelId: "",
            curatedModels: [
                CuratedModelInfo(
                    rawId: "gemini-2.5-flash",
                    displayName: "Gemini 2.5 Flash",
                    tier: .fast,
                    summary: "高性价比极速多模态主力",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "gemini-2.5-pro",
                    displayName: "Gemini 2.5 Pro",
                    tier: .reasoning,
                    summary: "强推理与长上下文复杂生成",
                    isDefault: false,
                    isReasoningModel: true
                ),
                CuratedModelInfo(
                    rawId: "gemini-2.5-flash-lite",
                    displayName: "Gemini 2.5 Flash Lite",
                    tier: .fast,
                    summary: "超低延迟轻量分支",
                    isDefault: false,
                    isReasoningModel: false
                ),
            ]
        ),
        ProviderPresetInfo(
            providerId: "deepseek",
            displayName: "DeepSeek",
            layer: .officialPreset,
            protocolFamily: .openAICompatible,
            defaultBaseURL: "https://api.deepseek.com/v1",
            requiresAPIKey: true,
            envVarName: "DEEPSEEK_API_KEY",
            apiKeyHelpURL: "https://platform.deepseek.com/api_keys",
            defaultModelId: "",
            curatedModels: [
                CuratedModelInfo(
                    rawId: "deepseek-chat",
                    displayName: "DeepSeek Chat",
                    tier: .balanced,
                    summary: "日常对话与 JSON 塑形高性价比首选",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "deepseek-reasoner",
                    displayName: "DeepSeek Reasoner",
                    tier: .reasoning,
                    summary: "深度思考推理模型",
                    isDefault: false,
                    isReasoningModel: true
                ),
            ]
        ),
        ProviderPresetInfo(
            providerId: "dashscope",
            displayName: "阿里云百炼 (Qwen)",
            layer: .officialPreset,
            protocolFamily: .openAICompatible,
            defaultBaseURL: "https://dashscope.aliyuncs.com/compatible-mode/v1",
            requiresAPIKey: true,
            envVarName: "DASHSCOPE_API_KEY",
            apiKeyHelpURL: "https://bailian.console.aliyun.com/",
            defaultModelId: "",
            curatedModels: [
                CuratedModelInfo(
                    rawId: "qwen-turbo",
                    displayName: "Qwen Turbo",
                    tier: .fast,
                    summary: "极速低成本通义千问模型",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "qwen-plus",
                    displayName: "Qwen Plus",
                    tier: .balanced,
                    summary: "均衡主力模型",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "qwen-max",
                    displayName: "Qwen Max",
                    tier: .reasoning,
                    summary: "复杂任务深度推理主力",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "qwq-plus",
                    displayName: "QwQ Plus",
                    tier: .reasoning,
                    summary: "通义深度推理模型",
                    isDefault: false,
                    isReasoningModel: true
                ),
            ]
        ),
        ProviderPresetInfo(
            providerId: "openrouter",
            displayName: "OpenRouter",
            layer: .officialPreset,
            protocolFamily: .openAICompatible,
            defaultBaseURL: "https://openrouter.ai/api/v1",
            requiresAPIKey: true,
            envVarName: "OPENROUTER_API_KEY",
            apiKeyHelpURL: "https://openrouter.ai/keys",
            defaultModelId: "",
            curatedModels: [
                CuratedModelInfo(
                    rawId: "google/gemini-2.5-flash",
                    displayName: "Gemini 2.5 Flash",
                    tier: .fast,
                    summary: "经由 OpenRouter 路由的极速模型",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "anthropic/claude-sonnet-4",
                    displayName: "Claude Sonnet 4",
                    tier: .balanced,
                    summary: "经由 OpenRouter 路由的均衡主力",
                    isDefault: false,
                    isReasoningModel: false
                ),
                CuratedModelInfo(
                    rawId: "openai/o4-mini",
                    displayName: "o4-mini",
                    tier: .reasoning,
                    summary: "经由 OpenRouter 路由的推理模型",
                    isDefault: false,
                    isReasoningModel: true
                ),
            ]
        ),
        ProviderPresetInfo(
            providerId: "local_gateway",
            displayName: "Local Gateway",
            layer: .localDiscovered,
            protocolFamily: .openAICompatible,
            defaultBaseURL: "http://127.0.0.1:3425/v1",
            requiresAPIKey: false,
            envVarName: nil,
            apiKeyHelpURL: nil,
            defaultModelId: "",
            curatedModels: []
        ),
        ProviderPresetInfo(
            providerId: "ollama",
            displayName: "Ollama（本机）",
            layer: .localDiscovered,
            protocolFamily: .openAICompatible,
            defaultBaseURL: "http://127.0.0.1:11434/v1",
            requiresAPIKey: false,
            envVarName: nil,
            apiKeyHelpURL: nil,
            defaultModelId: "",
            curatedModels: []
        ),
        ProviderPresetInfo(
            providerId: "lm_studio",
            displayName: "LM Studio（本机）",
            layer: .localDiscovered,
            protocolFamily: .openAICompatible,
            defaultBaseURL: "http://127.0.0.1:1234/v1",
            requiresAPIKey: false,
            envVarName: nil,
            apiKeyHelpURL: nil,
            defaultModelId: "",
            curatedModels: []
        ),
        ProviderPresetInfo(
            providerId: "mlx",
            displayName: "MLX（本机）",
            layer: .localDiscovered,
            protocolFamily: .openAICompatible,
            defaultBaseURL: "http://127.0.0.1:8080/v1",
            requiresAPIKey: false,
            envVarName: nil,
            apiKeyHelpURL: nil,
            defaultModelId: "",
            curatedModels: []
        ),
    ]

    // MARK: Key Sniff & Mask

    public func sniffApiKey(_ rawKey: String) -> KeySniffResult {
        let trimmed = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return KeySniffResult(matchKind: .empty, maskedPreview: "")
        }
        let preview = maskApiKey(trimmed)
        if trimmed.hasPrefix("sk-ant-") {
            return KeySniffResult(matchKind: .exact(providerId: "anthropic"), maskedPreview: preview)
        }
        if trimmed.hasPrefix("AIza") {
            return KeySniffResult(matchKind: .exact(providerId: "gemini"), maskedPreview: preview)
        }
        if trimmed.hasPrefix("sk-or-") {
            return KeySniffResult(matchKind: .exact(providerId: "openrouter"), maskedPreview: preview)
        }
        if trimmed.hasPrefix("sk-") {
            return KeySniffResult(
                matchKind: .ambiguous(candidateProviderIds: ["openai", "deepseek", "dashscope"]),
                maskedPreview: preview
            )
        }
        return KeySniffResult(matchKind: .unknown, maskedPreview: preview)
    }

    public func maskApiKey(_ rawKey: String) -> String {
        let trimmed = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            return ""
        }
        if trimmed.count < 8 {
            return "***"
        }
        return "\(trimmed.prefix(3))...\(trimmed.suffix(4))"
    }

    // MARK: URL Normalization & Request Building

    public func normalizeBaseURL(_ rawURL: String) throws -> String {
        var trimmed = rawURL.trimmingCharacters(in: .whitespacesAndNewlines)
        while trimmed.hasSuffix("/") {
            trimmed.removeLast()
        }
        guard !trimmed.isEmpty,
              let components = URLComponents(string: trimmed),
              let scheme = components.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              let host = components.host, !host.isEmpty else {
            throw LlmHubError(
                LlmMappedError(
                    category: .modelOrEndpointNotFound,
                    httpStatus: nil,
                    title: "Base URL 格式无效",
                    message: "接口地址必须为合法的 http:// 或 https:// URL。",
                    actionableHint: "请检查 Base URL 是否包含完整协议头与域名（如 https://api.openai.com/v1）。",
                    retryable: false
                )
            )
        }

        // Strip common accidentally pasted dialogue suffixes.
        let suffixes = ["/chat/completions", "/messages"]
        for suffix in suffixes {
            if trimmed.hasSuffix(suffix) {
                trimmed.removeLast(suffix.count)
                break
            }
        }
        if trimmed.hasSuffix(":generateContent") {
            if let modelsRange = trimmed.range(of: "/models/", options: .backwards) {
                trimmed = String(trimmed[..<modelsRange.lowerBound])
            } else {
                trimmed.removeLast(":generateContent".count)
            }
        }
        while trimmed.hasSuffix("/") {
            trimmed.removeLast()
        }
        return trimmed
    }

    public func buildChatRequest(_ params: ChatRequestParams) throws -> HttpRequestSpec {
        let normalized = try normalizeBaseURL(params.baseURL)
        let modelId = params.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !modelId.isEmpty else {
            throw LlmHubError(
                LlmMappedError(
                    category: .badRequestOrUnsupportedModel,
                    httpStatus: nil,
                    title: "未指定模型 ID",
                    message: "模型标识为空。",
                    actionableHint: "请先选择或填写有效的模型 ID。",
                    retryable: false
                )
            )
        }

        let trimmedSystem = params.systemPrompt.trimmingCharacters(in: .whitespacesAndNewlines)

        switch params.protocolFamily {
        case .openAICompatible:
            let useOpenAIReasoning = isOpenAIReasoningModel(
                modelId: modelId,
                explicitFlag: params.isReasoningModel
            )
            var messages: [[String: String]] = []
            if !trimmedSystem.isEmpty {
                messages.append(["role": "system", "content": params.systemPrompt])
            }
            messages.append(["role": "user", "content": params.userPrompt])

            var payload: [String: Any] = [
                "model": modelId,
                "messages": messages,
            ]
            if !useOpenAIReasoning {
                payload["temperature"] = params.temperature
            }
            if params.isProbe {
                if useOpenAIReasoning {
                    payload["max_completion_tokens"] = 256
                } else {
                    payload["max_tokens"] = 16
                }
            } else if let maxTokens = params.maxTokens {
                if useOpenAIReasoning {
                    payload["max_completion_tokens"] = Int(maxTokens)
                } else {
                    payload["max_tokens"] = Int(maxTokens)
                }
            }

            let bodyJSON = try encodeJSONDictionary(payload)
            return HttpRequestSpec(
                method: .post,
                url: "\(normalized)/chat/completions",
                headers: [HttpHeaderEntry(name: "Content-Type", value: "application/json")],
                authInjection: params.hasAPIKey ? .bearerAuthorization : .none,
                bodyJSON: bodyJSON,
                timeoutSecs: params.timeoutSecs
            )

        case .anthropicMessages:
            let maxTokens = params.isProbe ? 16 : Int(params.maxTokens ?? 8192)
            var payload: [String: Any] = [
                "model": modelId,
                "max_tokens": maxTokens,
                "temperature": params.temperature,
                "messages": [
                    ["role": "user", "content": params.userPrompt],
                ],
            ]
            if !trimmedSystem.isEmpty {
                payload["system"] = params.systemPrompt
            }

            let bodyJSON = try encodeJSONDictionary(payload)
            return HttpRequestSpec(
                method: .post,
                url: "\(normalized)/messages",
                headers: [
                    HttpHeaderEntry(name: "Content-Type", value: "application/json"),
                    HttpHeaderEntry(name: "anthropic-version", value: "2023-06-01"),
                ],
                authInjection: params.hasAPIKey ? .xApiKey : .none,
                bodyJSON: bodyJSON,
                timeoutSecs: params.timeoutSecs
            )

        case .geminiRest:
            let strippedModel = modelId.hasPrefix("models/")
                ? String(modelId.dropFirst("models/".count))
                : modelId

            var genConfig: [String: Any] = [
                "temperature": params.temperature,
            ]
            if params.isProbe {
                genConfig["maxOutputTokens"] = 256
            } else if let maxTokens = params.maxTokens {
                genConfig["maxOutputTokens"] = Int(maxTokens)
            }

            var payload: [String: Any] = [
                "contents": [
                    [
                        "role": "user",
                        "parts": [["text": params.userPrompt]],
                    ],
                ],
                "generationConfig": genConfig,
            ]
            if !trimmedSystem.isEmpty {
                payload["systemInstruction"] = [
                    "parts": [["text": params.systemPrompt]],
                ]
            }

            let bodyJSON = try encodeJSONDictionary(payload)
            return HttpRequestSpec(
                method: .post,
                url: "\(normalized)/models/\(strippedModel):generateContent",
                headers: [HttpHeaderEntry(name: "Content-Type", value: "application/json")],
                authInjection: params.hasAPIKey ? .xGoogApiKey : .none,
                bodyJSON: bodyJSON,
                timeoutSecs: params.timeoutSecs
            )
        }
    }

    public func buildProbeRequest(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        modelId: String,
        hasAPIKey: Bool,
        isReasoningModel: Bool?
    ) throws -> HttpRequestSpec {
        try buildChatRequest(
            ChatRequestParams(
                protocolFamily: protocolFamily,
                baseURL: baseURL,
                modelId: modelId,
                systemPrompt: "",
                userPrompt: "Reply with OK",
                temperature: 0.0,
                maxTokens: nil,
                timeoutSecs: 15,
                hasAPIKey: hasAPIKey,
                isProbe: true,
                isReasoningModel: isReasoningModel
            )
        )
    }

    public func buildModelsRequest(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        hasAPIKey: Bool
    ) throws -> HttpRequestSpec {
        let normalized = try normalizeBaseURL(baseURL)
        switch protocolFamily {
        case .openAICompatible:
            return HttpRequestSpec(
                method: .get,
                url: "\(normalized)/models",
                headers: [],
                authInjection: hasAPIKey ? .bearerAuthorization : .none,
                bodyJSON: nil,
                timeoutSecs: 15
            )
        case .anthropicMessages:
            return HttpRequestSpec(
                method: .get,
                url: "\(normalized)/models?limit=1000",
                headers: [HttpHeaderEntry(name: "anthropic-version", value: "2023-06-01")],
                authInjection: hasAPIKey ? .xApiKey : .none,
                bodyJSON: nil,
                timeoutSecs: 15
            )
        case .geminiRest:
            return HttpRequestSpec(
                method: .get,
                url: "\(normalized)/models?pageSize=1000",
                headers: [],
                authInjection: hasAPIKey ? .xGoogApiKey : .none,
                bodyJSON: nil,
                timeoutSecs: 15
            )
        }
    }

    // MARK: Response Parsing

    public func parseChatResponse(protocolFamily: ProtocolFamily, rawBody: String) -> Result<String, LlmHubError> {
        guard let data = rawBody.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return .failure(LlmHubError(invalidResponseError(hint: "响应体不是有效的 JSON 格式，请确认 Base URL 与协议族匹配。")))
        }

        switch protocolFamily {
        case .openAICompatible:
            guard let choices = json["choices"] as? [[String: Any]],
                  let first = choices.first,
                  let message = first["message"] as? [String: Any],
                  let content = message["content"] as? String,
                  !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                return .failure(LlmHubError(invalidResponseError(hint: "模型未返回有效文本内容，请重试或切换模型。")))
            }
            return .success(content)

        case .anthropicMessages:
            let stopReason = json["stop_reason"] as? String
            let blocks = json["content"] as? [[String: Any]] ?? []
            let text = blocks
                .filter { ($0["type"] as? String) == "text" }
                .compactMap { $0["text"] as? String }
                .joined()
                .trimmingCharacters(in: .whitespacesAndNewlines)

            if text.isEmpty {
                if stopReason == "max_tokens" {
                    return .failure(LlmHubError(invalidResponseError(hint: "输出在达到 max_tokens 上限前未产生有效文本，请增加 token 上限或切换模型。")))
                }
                return .failure(LlmHubError(invalidResponseError(hint: "Anthropic 响应中未包含有效文本内容，请检查模型或接口兼容性。")))
            }
            return .success(text)

        case .geminiRest:
            if let candidates = json["candidates"] as? [[String: Any]], let first = candidates.first {
                if let finishReason = first["finishReason"] as? String {
                    let blockedReasons: Set<String> = [
                        "SAFETY",
                        "RECITATION",
                        "PROHIBITED_CONTENT",
                        "BLOCKLIST",
                        "SPII",
                    ]
                    if blockedReasons.contains(finishReason) {
                        return .failure(
                            LlmHubError(
                                invalidResponseError(
                                    title: "模型输出被安全或合规策略拦截",
                                    hint: "Gemini 返回拦截原因（\(finishReason)），请调整输入内容或切换模型。"
                                )
                            )
                        )
                    }
                }

                let content = first["content"] as? [String: Any]
                let parts = content?["parts"] as? [[String: Any]] ?? []
                let text = parts
                    .filter { ($0["thought"] as? Bool) != true }
                    .compactMap { $0["text"] as? String }
                    .joined()
                    .trimmingCharacters(in: .whitespacesAndNewlines)

                if text.isEmpty {
                    if (first["finishReason"] as? String) == "MAX_TOKENS" {
                        return .failure(LlmHubError(invalidResponseError(hint: "Gemini 输出因 token 上限被截断，请提高输出预算或更换模型。")))
                    }
                    return .failure(LlmHubError(invalidResponseError(hint: "Gemini 响应未返回可用文本内容，请重试或切换模型。")))
                }
                return .success(text)
            } else {
                if let feedback = json["promptFeedback"] as? [String: Any],
                   let blockReason = feedback["blockReason"] as? String {
                    return .failure(
                        LlmHubError(
                            invalidResponseError(
                                title: "请求被安全策略拦截",
                                hint: "Gemini promptFeedback 拦截原因：\(blockReason)。"
                            )
                        )
                    )
                }
                return .failure(LlmHubError(invalidResponseError(hint: "Gemini 响应缺少候选输出，请确认接口地址与模型支持 generateContent。")))
            }
        }
    }

    public func parseModelsResponse(
        protocolFamily: ProtocolFamily,
        rawBody: String
    ) -> Result<[DiscoveredModelRaw], LlmHubError> {
        guard let data = rawBody.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return .failure(LlmHubError(invalidResponseError(hint: "模型列表响应不是合法 JSON。")))
        }

        switch protocolFamily {
        case .openAICompatible, .anthropicMessages:
            guard let items = json["data"] as? [[String: Any]] else {
                return .failure(LlmHubError(invalidResponseError(hint: "模型列表响应缺少 data 数组。")))
            }
            let nonChatKeywords = [
                "embedding", "whisper", "tts", "dall-e", "gpt-image", "imagen",
                "moderation", "realtime", "transcribe", "rerank", "sora", "veo",
            ]
            let models = items.compactMap { item -> DiscoveredModelRaw? in
                guard let rawId = item["id"] as? String else { return nil }
                let id = rawId.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !id.isEmpty else { return nil }
                if protocolFamily == .openAICompatible {
                    let lower = id.lowercased()
                    if nonChatKeywords.contains(where: { lower.contains($0) }) {
                        return nil
                    }
                }
                let rawHint = (item["display_name"] as? String) ?? (item["name"] as? String)
                let trimmedHint = rawHint?.trimmingCharacters(in: .whitespacesAndNewlines)
                let displayHint = (trimmedHint?.isEmpty == false) ? trimmedHint : nil
                let rawOwner = (item["owned_by"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
                let ownedBy = (rawOwner?.isEmpty == false) ? rawOwner : nil
                return DiscoveredModelRaw(
                    rawId: id,
                    displayHint: displayHint,
                    ownedBy: ownedBy,
                    parameterSize: nil,
                    reasoningCapability: ModelReasoningMetadataParser.extractReasoningCapability(
                        protocolFamily: protocolFamily,
                        item: item
                    )
                )
            }
            return .success(models)

        case .geminiRest:
            guard let items = json["models"] as? [[String: Any]] else {
                return .failure(LlmHubError(invalidResponseError(hint: "Gemini 模型列表响应缺少 models 数组。")))
            }
            let models = items.compactMap { item -> DiscoveredModelRaw? in
                if let methods = item["supportedGenerationMethods"] as? [String],
                   !methods.contains("generateContent") {
                    return nil
                }
                guard let rawName = item["name"] as? String, !rawName.isEmpty else { return nil }
                let cleanId = rawName.hasPrefix("models/")
                    ? String(rawName.dropFirst("models/".count))
                    : rawName
                return DiscoveredModelRaw(
                    rawId: cleanId,
                    displayHint: item["displayName"] as? String,
                    ownedBy: "google",
                    parameterSize: nil,
                    reasoningCapability: ModelReasoningMetadataParser.extractReasoningCapability(
                        protocolFamily: .geminiRest,
                        item: item
                    )
                )
            }
            return .success(models)
        }
    }

    public func parseOllamaTagsResponse(rawBody: String) -> Result<[DiscoveredModelRaw], LlmHubError> {
        guard let data = rawBody.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let items = json["models"] as? [[String: Any]] else {
            return .failure(LlmHubError(invalidResponseError(hint: "Ollama /api/tags 响应格式无效。")))
        }

        let models = items.compactMap { item -> DiscoveredModelRaw? in
            guard let name = item["name"] as? String, !name.isEmpty else { return nil }
            let details = item["details"] as? [String: Any]
            let paramSize = details?["parameter_size"] as? String
            return DiscoveredModelRaw(
                rawId: name,
                displayHint: nil,
                ownedBy: "ollama",
                parameterSize: paramSize
            )
        }
        return .success(models)
    }

    // MARK: Model Name Cleaning & Merging

    public func cleanModelName(rawId: String, displayHint: String?) -> CleanedModelName {
        if let hint = displayHint?.trimmingCharacters(in: .whitespacesAndNewlines), !hint.isEmpty {
            let tag = extractProviderTag(from: rawId)
            return CleanedModelName(displayName: hint, providerTag: tag)
        }

        var working = rawId.trimmingCharacters(in: .whitespacesAndNewlines)
        var providerTag: String?

        let knownPrefixes = ["models/", "accounts/fireworks/models/"]
        for prefix in knownPrefixes where working.hasPrefix(prefix) {
            working = String(working.dropFirst(prefix.count))
        }
        if working.hasPrefix("publishers/"), let modelsRange = working.range(of: "/models/") {
            working = String(working[modelsRange.upperBound...])
        } else if let slashIndex = working.firstIndex(of: "/") {
            let candidateTag = String(working[..<slashIndex])
            let remainder = String(working[working.index(after: slashIndex)...])
            if !candidateTag.isEmpty && !remainder.isEmpty {
                providerTag = candidateTag
                working = remainder
            }
        }

        working = stripSnapshotSuffix(working)
        let display = prettifyModelTokens(working)
        return CleanedModelName(displayName: display.isEmpty ? rawId : display, providerTag: providerTag)
    }

    public func inferCapabilityTier(rawId: String) -> CapabilityTier {
        let lower = rawId.lowercased()
        let tokens = lower.split { ch in
            ch == "-" || ch == "_" || ch == "/" || ch == ":" || ch == "."
        }.map(String.init)

        let fastTokens: Set<String> = ["mini", "flash", "haiku", "turbo", "lite", "nano", "7b", "8b", "3b", "4b"]
        if tokens.contains(where: { fastTokens.contains($0) }) {
            return .fast
        }

        let reasoningTokens: Set<String> = ["o1", "o3", "o4", "r1", "reasoner", "thinking", "opus", "qwq", "pro"]
        if tokens.contains(where: { reasoningTokens.contains($0) }) {
            return .reasoning
        }

        return .balanced
    }

    public func mergeAndFilterModels(
        providerId: String,
        remoteModels: [DiscoveredModelRaw]?,
        selectedModelId: String?,
        searchQuery: String
    ) -> [MergedModelOption] {
        let preset = Self.allPresets.first(where: { $0.providerId == providerId })
        let curatedById = Dictionary(
            uniqueKeysWithValues: (preset?.curatedModels ?? []).map { ($0.rawId, $0) }
        )

        var options: [MergedModelOption] = []
        var seen = Set<String>()

        if let remoteModels {
            let isLocal = providerId == "local_gateway" || providerId == "ollama" || providerId == "lm_studio" || providerId == "mlx"
            for remote in remoteModels {
                guard seen.insert(remote.rawId).inserted else { continue }
                if let curated = curatedById[remote.rawId] {
                    options.append(
                        MergedModelOption(
                            rawId: remote.rawId,
                            displayName: curated.displayName,
                            providerTag: extractProviderTag(from: remote.rawId),
                            tier: curated.tier,
                            sourceGroup: isLocal ? .localRunning : .curatedRecommended,
                            isRecommended: true,
                            subtitle: curated.summary,
                            reasoningCapability: remote.reasoningCapability
                        )
                    )
                } else {
                    let cleaned = cleanModelName(rawId: remote.rawId, displayHint: remote.displayHint)
                    let subtitle = remote.parameterSize ?? remote.ownedBy
                    options.append(
                        MergedModelOption(
                            rawId: remote.rawId,
                            displayName: cleaned.displayName,
                            providerTag: cleaned.providerTag,
                            tier: inferCapabilityTier(rawId: remote.rawId),
                            sourceGroup: isLocal ? .localRunning : .remoteAvailable,
                            isRecommended: false,
                            subtitle: subtitle,
                            reasoningCapability: remote.reasoningCapability
                        )
                    )
                }
            }

            if !isLocal,
               let selected = selectedModelId?.trimmingCharacters(in: .whitespacesAndNewlines),
               !selected.isEmpty,
               !seen.contains(selected) {
                let cleaned = cleanModelName(rawId: selected, displayHint: nil)
                options.append(
                    MergedModelOption(
                        rawId: selected,
                        displayName: cleaned.displayName,
                        providerTag: cleaned.providerTag,
                        tier: inferCapabilityTier(rawId: selected),
                        sourceGroup: .customManual,
                        isRecommended: false,
                        subtitle: "当前选中模型"
                    )
                )
            }
        } else {
            for curated in preset?.curatedModels ?? [] {
                guard seen.insert(curated.rawId).inserted else { continue }
                options.append(
                    MergedModelOption(
                        rawId: curated.rawId,
                        displayName: curated.displayName,
                        providerTag: extractProviderTag(from: curated.rawId),
                        tier: curated.tier,
                        sourceGroup: .curatedRecommended,
                        isRecommended: true,
                        subtitle: curated.summary
                    )
                )
            }
            if let selected = selectedModelId?.trimmingCharacters(in: .whitespacesAndNewlines),
               !selected.isEmpty,
               !seen.contains(selected) {
                let cleaned = cleanModelName(rawId: selected, displayHint: nil)
                options.append(
                    MergedModelOption(
                        rawId: selected,
                        displayName: cleaned.displayName,
                        providerTag: cleaned.providerTag,
                        tier: inferCapabilityTier(rawId: selected),
                        sourceGroup: .customManual,
                        isRecommended: false,
                        subtitle: "当前选中模型"
                    )
                )
            }
        }

        let queryTokens = searchQuery
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .split(whereSeparator: { $0.isWhitespace })
            .map(String.init)

        let filtered: [MergedModelOption]
        if queryTokens.isEmpty {
            filtered = options
        } else {
            filtered = options.filter { item in
                let haystack = "\(item.rawId) \(item.displayName) \(providerId)".lowercased()
                return queryTokens.allSatisfy { haystack.contains($0) }
            }
        }

        return filtered.sorted { lhs, rhs in
            let lRank = groupOrder(lhs.sourceGroup)
            let rRank = groupOrder(rhs.sourceGroup)
            if lRank != rRank { return lRank < rRank }
            return false
        }
    }

    // MARK: Error Mapping (§4.4.2)

    public func mapLlmError(
        protocolFamily: ProtocolFamily,
        httpStatus: UInt16?,
        rawBody: String,
        transportError: TransportErrorKind
    ) -> LlmMappedError {
        switch transportError {
        case .cancelled:
            return LlmMappedError(
                category: .cancelled,
                httpStatus: httpStatus,
                title: "请求已取消",
                message: "本次模型调用已被取消。",
                actionableHint: "如需继续请重新发起操作。",
                retryable: true
            )
        case .timedOut:
            return LlmMappedError(
                category: .timeout,
                httpStatus: httpStatus,
                title: "连接模型服务超时",
                message: "请求在规定时间内未收到响应。",
                actionableHint: "请检查网络连接、系统代理设置，或确认目标服务响应是否过慢。",
                retryable: true
            )
        case .appTransportSecurity:
            return LlmMappedError(
                category: .tlsError,
                httpStatus: httpStatus,
                title: "明文 HTTP 被系统安全策略拦截",
                message: "Apple ATS 安全策略禁止向公网域名发起未加密 HTTP 请求。",
                actionableHint: "公网端点请改用 https://；本地或局域网服务请确认在局域网地址范围。",
                retryable: false
            )
        case .tlsFailure:
            return LlmMappedError(
                category: .tlsError,
                httpStatus: httpStatus,
                title: "HTTPS 安全握手失败",
                message: "无法建立受信任的 TLS 安全连接。",
                actionableHint: "请检查 Base URL 证书配置或系统代理的 HTTPS 拦截设置。",
                retryable: false
            )
        case .cannotConnect, .networkOffline:
            return LlmMappedError(
                category: .networkUnreachable,
                httpStatus: httpStatus,
                title: "无法连接到服务器",
                message: "网络连接不可达或目标端口拒绝连接。",
                actionableHint: "若是本机模型（Ollama/LM Studio），请确认本地应用已启动；若是云端模型，请检查网络与代理。",
                retryable: true
            )
        case .other:
            if httpStatus == nil {
                return LlmMappedError(
                    category: .networkUnreachable,
                    httpStatus: nil,
                    title: "网络请求失败",
                    message: "发送请求时遇到网络异常。",
                    actionableHint: "请检查网络连接、代理设置与 Base URL 配置后重试。",
                    retryable: true
                )
            }
        case .none:
            break
        }

        let lowerBody = rawBody.lowercased()
        switch httpStatus {
        case 401:
            return LlmMappedError(
                category: .invalidApiKey,
                httpStatus: 401,
                title: "API Key 无效或已过期",
                message: "服务端拒绝了当前鉴权凭证。",
                actionableHint: "请检查密钥是否复制完整（含前缀），或前往服务商控制台重新生成。",
                retryable: false
            )
        case 403:
            return LlmMappedError(
                category: .permissionDenied,
                httpStatus: 403,
                title: "当前密钥无权限访问该模型或地区受限",
                message: "服务端返回权限拒绝。",
                actionableHint: "请核对账号权限、项目白名单或网络出口地区。",
                retryable: false
            )
        case 429:
            let quotaSignals = ["insufficient_quota", "billing", "credit", "balance"]
            if quotaSignals.contains(where: { lowerBody.contains($0) }) {
                return LlmMappedError(
                    category: .insufficientQuota,
                    httpStatus: 429,
                    title: "账户余额或额度已耗尽",
                    message: "当前 API Key 关联账户额度不足。",
                    actionableHint: "请前往对应服务商账单控制台充值或更换其他可用模型。",
                    retryable: false
                )
            }
            return LlmMappedError(
                category: .rateLimited,
                httpStatus: 429,
                title: "请求过于频繁（触发限流）",
                message: "服务商临时限制了当前请求速率。",
                actionableHint: "请稍后重试或切换低并发模型。",
                retryable: true
            )
        case 404:
            return LlmMappedError(
                category: .modelOrEndpointNotFound,
                httpStatus: 404,
                title: "未找到指定模型或接口路径错误",
                message: "服务端未找到请求的模型或接口路径。",
                actionableHint: "请重新选择可用模型，或检查 Model ID 与 Base URL；Holm 不会自动切换模型。",
                retryable: false
            )
        case 408, 504:
            return LlmMappedError(
                category: .timeout,
                httpStatus: httpStatus,
                title: "连接模型服务超时",
                message: "服务端处理请求超时。",
                actionableHint: "请检查网络连接、系统代理设置，或确认目标服务响应是否过慢。",
                retryable: true
            )
        case 400:
            let paramSignals = ["model", "context_length", "max_tokens", "temperature", "max_completion_tokens"]
            if paramSignals.contains(where: { lowerBody.contains($0) }) {
                return LlmMappedError(
                    category: .badRequestOrUnsupportedModel,
                    httpStatus: 400,
                    title: "当前模型不支持该请求参数",
                    message: "服务端拒绝了请求中的模型或参数组合。",
                    actionableHint: "请重新选择可用模型，或确认所选协议族与服务商匹配；Holm 不会自动切换模型。",
                    retryable: false
                )
            }
            return LlmMappedError(
                category: .badRequestOrUnsupportedModel,
                httpStatus: 400,
                title: "请求参数或协议格式不被接受",
                message: "服务端返回 HTTP 400 错误。",
                actionableHint: "请确认 Base URL、Model ID 与所选协议族（\(protocolFamily.displayName)）一致。",
                retryable: false
            )
        case 500, 502, 503, 529:
            return LlmMappedError(
                category: .serverOverloaded,
                httpStatus: httpStatus,
                title: "服务商暂时过载或维护中",
                message: "云端服务返回临时故障。",
                actionableHint: "请稍后重试，或手动重新选择模型；Holm 不会自动切换模型。",
                retryable: true
            )
        default:
            if let status = httpStatus {
                return LlmMappedError(
                    category: .invalidResponse,
                    httpStatus: status,
                    title: "模型接口返回异常（HTTP \(status)）",
                    message: "服务端返回了未预期的错误状态码。",
                    actionableHint: "请检查服务商状态、Base URL 与所选协议族后重试。",
                    retryable: status >= 500
                )
            }
            return LlmMappedError(
                category: .invalidResponse,
                httpStatus: nil,
                title: "模型返回了空内容、被安全策略拦截或格式异常",
                message: "未能成功解析模型响应。",
                actionableHint: "请确认接口地址遵循所选协议族，或重试/切换模型。",
                retryable: false
            )
        }
    }

    public func parseOllamaShowCapability(rawBody: String) -> ModelReasoningCapability? {
        HolmCoreFFI.hubParseOllamaShowCapability(rawBody: rawBody).map(ModelHubReasoningFfiMapper.fromFfi)
    }

    public func shouldStripReasoningOnError(httpStatus: UInt16?, rawBody: String) -> Bool {
        HolmCoreFFI.hubShouldStripReasoningOnError(httpStatus: httpStatus, rawBody: rawBody)
    }

    // MARK: Private Helpers

    private func isOpenAIReasoningModel(modelId: String, explicitFlag: Bool?) -> Bool {
        let lower = modelId.lowercased()
        let tokens = lower.split { ch in
            ch == "-" || ch == "_" || ch == "/" || ch == ":" || ch == "."
        }.map(String.init)
        let nonOpenAIReasoning = tokens.contains("deepseek") || tokens.contains("qwq")
        if nonOpenAIReasoning {
            return false
        }
        let openAIPrefixTokens: Set<String> = ["o1", "o3", "o4"]
        if tokens.contains(where: { openAIPrefixTokens.contains($0) })
            || lower.contains("gpt-5")
            || lower.contains("gpt-6") {
            return true
        }
        if let explicitFlag {
            return explicitFlag
        }
        return false
    }

    private func encodeJSONDictionary(_ dict: [String: Any]) throws -> String {
        let data = try JSONSerialization.data(withJSONObject: dict, options: [.sortedKeys])
        guard let str = String(data: data, encoding: .utf8) else {
            throw LlmHubError(
                LlmMappedError(
                    category: .invalidResponse,
                    httpStatus: nil,
                    title: "构造请求失败",
                    message: "无法序列化 JSON 请求体。",
                    actionableHint: "请检查输入内容是否包含无效字符。",
                    retryable: false
                )
            )
        }
        return str
    }

    private func invalidResponseError(
        title: String = "模型返回了空内容、被安全策略拦截或格式异常",
        hint: String
    ) -> LlmMappedError {
        LlmMappedError(
            category: .invalidResponse,
            httpStatus: 200,
            title: title,
            message: hint,
            actionableHint: hint,
            retryable: false
        )
    }

    private func extractProviderTag(from rawId: String) -> String? {
        guard let slashIndex = rawId.firstIndex(of: "/") else { return nil }
        let prefix = String(rawId[..<slashIndex])
        if prefix == "models" || prefix == "publishers" || prefix == "accounts" {
            return nil
        }
        return prefix.isEmpty ? nil : prefix
    }

    private func stripSnapshotSuffix(_ name: String) -> String {
        var working = name
        if working.hasSuffix("-latest") {
            working = String(working.dropLast("-latest".count))
        }
        if let atIdx = working.firstIndex(of: "@") {
            let suffix = working[working.index(after: atIdx)...]
            if suffix.count == 8, suffix.allSatisfy(\.isNumber) {
                working = String(working[..<atIdx])
            }
        }
        // Strip -YYYY-MM-DD
        if working.count > 11 {
            let tail = String(working.suffix(11))
            let chars = Array(tail)
            if chars[0] == "-",
               chars[1...4].allSatisfy(\.isNumber),
               chars[5] == "-",
               chars[6...7].allSatisfy(\.isNumber),
               chars[8] == "-",
               chars[9...10].allSatisfy(\.isNumber) {
                working = String(working.dropLast(11))
            }
        }
        // Strip -YYYYMMDD
        if working.count > 9 {
            let tail = String(working.suffix(9))
            let chars = Array(tail)
            if chars[0] == "-", chars[1...8].allSatisfy(\.isNumber) {
                working = String(working.dropLast(9))
            }
        }
        return working
    }

    private func prettifyModelTokens(_ name: String) -> String {
        let parts = name.split(separator: "-").map(String.init)
        var out: [String] = []
        var i = 0
        while i < parts.count {
            let token = parts[i]
            let lower = token.lowercased()
            // Merge version pairs like "4" + "1" -> "4.1" or "2" + "5" -> "2.5" if previous wasn't already merged?
            // Actually `gpt-4.1-mini` already has `4.1`. `claude-3-5-haiku` has `3` and `5`.
            switch lower {
            case "gpt":
                if i + 1 < parts.count {
                    out.append("GPT-\(parts[i + 1])")
                    i += 2
                    continue
                }
                out.append("GPT")
            case "o1", "o3", "o4":
                if i + 1 < parts.count, parts[i + 1].lowercased() == "mini" {
                    out.append("\(lower)-mini")
                    i += 2
                    continue
                }
                out.append(lower)
            case "deepseek":
                out.append("DeepSeek")
            case "qwq":
                out.append("QwQ")
            case "claude", "gemini", "qwen", "sonnet", "opus", "haiku", "flash", "lite", "mini", "pro", "plus", "max", "turbo", "chat", "reasoner":
                out.append(lower.prefix(1).uppercased() + lower.dropFirst())
            default:
                if token.allSatisfy({ $0.isNumber || $0 == "." }) {
                    out.append(token)
                } else {
                    out.append(token.prefix(1).uppercased() + token.dropFirst())
                }
            }
            i += 1
        }
        return out.joined(separator: " ")
    }

    private func groupOrder(_ group: ModelSourceGroup) -> Int {
        switch group {
        case .localRunning: return 0
        case .curatedRecommended: return 1
        case .remoteAvailable: return 2
        case .customManual: return 3
        }
    }
}


// MARK: - Reasoning FFI Mapper (Apple <-> Rust Pillar B)

enum ModelHubReasoningFfiMapper {
    static func toFfi(_ cap: ModelReasoningCapability) -> FfiModelReasoningCapability {
        FfiModelReasoningCapability(
            support: toFfiSupport(cap.support),
            availableLevels: cap.availableLevels,
            defaultLevel: cap.defaultLevel,
            parameterStyle: toFfiStyle(cap.parameterStyle),
            budgetMin: cap.budgetMin,
            budgetMax: cap.budgetMax
        )
    }

    static func fromFfi(_ cap: FfiModelReasoningCapability) -> ModelReasoningCapability {
        ModelReasoningCapability(
            support: fromFfiSupport(cap.support),
            availableLevels: cap.availableLevels,
            defaultLevel: cap.defaultLevel,
            parameterStyle: fromFfiStyle(cap.parameterStyle),
            budgetMin: cap.budgetMin,
            budgetMax: cap.budgetMax
        )
    }

    static func toFfiSupport(_ support: ReasoningCapabilitySupport) -> FfiReasoningCapabilitySupport {
        switch support {
        case .explicitLevels: return .explicitLevels
        case .booleanToggle: return .booleanToggle
        case .unsupportedOrOmitted: return .unsupportedOrOmitted
        }
    }

    static func fromFfiSupport(_ support: FfiReasoningCapabilitySupport) -> ReasoningCapabilitySupport {
        switch support {
        case .explicitLevels: return .explicitLevels
        case .booleanToggle: return .booleanToggle
        case .unsupportedOrOmitted: return .unsupportedOrOmitted
        }
    }

    static func toFfiStyle(_ style: ReasoningParameterStyle) -> FfiReasoningParameterStyle {
        switch style {
        case .none: return .none
        case .openAiReasoningEffort: return .openAiReasoningEffort
        case .openAiNestedReasoning: return .openAiNestedReasoning
        case .anthropicOutputConfigEffort: return .anthropicOutputConfigEffort
        case .anthropicThinking: return .anthropicThinking
        case .geminiThinkingLevel: return .geminiThinkingLevel
        case .geminiThinkingBudget: return .geminiThinkingBudget
        case .ollamaThink: return .ollamaThink
        }
    }

    static func fromFfiStyle(_ style: FfiReasoningParameterStyle) -> ReasoningParameterStyle {
        switch style {
        case .none: return .none
        case .openAiReasoningEffort: return .openAiReasoningEffort
        case .openAiNestedReasoning: return .openAiNestedReasoning
        case .anthropicOutputConfigEffort: return .anthropicOutputConfigEffort
        case .anthropicThinking: return .anthropicThinking
        case .geminiThinkingLevel: return .geminiThinkingLevel
        case .geminiThinkingBudget: return .geminiThinkingBudget
        case .ollamaThink: return .ollamaThink
        }
    }
}
