import CryptoKit
import Foundation
import Synchronization

/// Protocol for transcribing in-memory WAV audio clips through the user's configured AI endpoint.
public protocol CloudVoiceTranscribing: Sendable {
    func transcribe(wavData: Data, languageCode: String?) async throws -> String
    func discoverTranscriptionModels(forceRefresh: Bool) async throws -> [String]
}

public extension CloudVoiceTranscribing {
    func transcribe(wavData: Data) async throws -> String {
        try await transcribe(wavData: wavData, languageCode: nil)
    }

    func discoverTranscriptionModels() async throws -> [String] {
        try await discoverTranscriptionModels(forceRefresh: false)
    }
}

/// Typed, bilingual errors surfaced when cloud voice transcription cannot complete.
public enum CloudVoiceTranscriptionError: Error, Sendable, Equatable, LocalizedError {
    case notConfigured
    case missingAPIKey
    case invalidEndpoint(String)
    case invalidModelId(String)
    case unsupportedProtocol(ProtocolFamily)
    case noTranscriptionModelAvailable
    case emptyTranscript
    case httpError(statusCode: Int, detail: String)
    case networkError(String)
    case invalidResponse

    public var errorDescription: String? {
        localizedMessage(isEnglish: HolmKitL10n.isEnglish())
    }

    public func localizedMessage(isEnglish: Bool) -> String {
        switch self {
        case .notConfigured:
            return isEnglish
                ? "No active AI endpoint is configured. Connect a model in AI Settings, or switch to On-Device Dictation in AI Settings → Voice Transcription."
                : "尚未配置可用的 AI 模型端点。请先在「AI 设置」连接模型，或在「AI 设置 → 语音转写」切换为系统端侧听写。"
        case .missingAPIKey:
            return isEnglish
                ? "API key is missing for your active AI endpoint. Add it in AI Settings to use voice transcription."
                : "当前模型端点尚未填写 API Key，无法进行语音转写。请前往「AI 设置」补全密钥。"
        case .invalidEndpoint:
            return isEnglish
                ? "The configured AI endpoint URL is invalid. Check your Base URL in AI Settings."
                : "当前 AI 模型端点地址无效，请在「AI 设置」检查 Base URL。"
        case .invalidModelId:
            return isEnglish
                ? "The configured transcription model name is invalid. Check your model settings."
                : "转写模型名称格式无效，请检查「AI 设置 → 语音转写」中的模型配置。"
        case .unsupportedProtocol(.anthropicMessages):
            return isEnglish
                ? "Anthropic endpoints do not provide audio transcription. Switch to an OpenAI-compatible, local gateway, or Gemini endpoint, or switch to On-Device Dictation in AI Settings → Voice Transcription."
                : "当前活跃渠道为 Anthropic，不支持音频转写接口。请切换至 OpenAI 兼容 / 本机网关 / Gemini 渠道，或在「AI 设置 → 语音转写」切换为系统端侧听写。"
        case .unsupportedProtocol:
            return isEnglish
                ? "The active endpoint protocol does not support audio transcription."
                : "当前模型端点协议暂不支持语音转写。"
        case .noTranscriptionModelAvailable:
            return isEnglish
                ? "No transcription model was found on this endpoint. Specify a transcription model in AI Settings → Voice Transcription, or switch to On-Device Dictation."
                : "当前模型端点未发现可用的语音转写模型。请在「AI 设置 → 语音转写」手动指定转写模型，或切换为系统端侧听写。"
        case .emptyTranscript:
            return isEnglish
                ? "No clear speech was detected. Please try speaking again."
                : "未识别到清晰语音，请再试一次。"
        case let .httpError(statusCode, detail):
            if statusCode == 401 || statusCode == 403 {
                return isEnglish
                    ? "Authentication failed for voice transcription (HTTP \(statusCode)). Check your API key in AI Settings."
                    : "语音转写鉴权失败（HTTP \(statusCode)），请检查「AI 设置」中的密钥配置。"
            }
            if statusCode == 404 {
                return isEnglish
                    ? "Transcription endpoint or model not found (HTTP 404). Check AI Settings → Voice Transcription."
                    : "未找到语音转写接口或模型（HTTP 404），请检查「AI 设置 → 语音转写」配置。"
            }
            if statusCode == 429 {
                return isEnglish
                    ? "Rate limited by your AI endpoint (HTTP 429). Please wait a moment and try again."
                    : "语音转写请求过于频繁或额度不足（HTTP 429），请稍后再试。"
            }
            let suffix = detail.isEmpty ? "" : "（\(detail)）"
            let enSuffix = detail.isEmpty ? "" : " (\(detail))"
            return isEnglish
                ? "Voice transcription failed (HTTP \(statusCode))\(enSuffix)."
                : "语音转写失败（HTTP \(statusCode)）\(suffix)。"
        case .networkError:
            return isEnglish
                ? "Could not reach your AI endpoint for voice transcription. Check your connection or local service."
                : "无法连接当前 AI 模型端点进行语音转写，请检查网络或本地服务状态。"
        case .invalidResponse:
            return isEnglish
                ? "Received an unexpected transcription response from the AI endpoint."
                : "模型端点返回的语音转写响应格式异常，请稍后重试。"
        }
    }
}

/// BYOK cloud/local-gateway voice transcriber supporting OpenAI-compatible `/audio/transcriptions`
/// (with `?kind=transcription` and `/v1/models` deterministic discovery) and Gemini REST `inlineData`.
///
/// Security & privacy guarantees:
/// - Always normalizes and validates `http`/`https` base URLs through `ModelHubCoreClient.normalizeBaseURL`.
/// - Builds every request through `LlmHttpClient.buildAuthorizedURLRequest` so `Bearer local` is
///   strictly confined to loopback `:3425` and custom headers can never override protocol auth.
/// - Uses dedicated `URLSessionConfiguration.ephemeral` (`urlCache = nil`, cookies disabled) so
///   recorded audio and responses never touch `Cache.db` or disk.
/// - Never falls back to sending audio to a text-only chat model.
public final class LiveCloudVoiceTranscriber: CloudVoiceTranscribing, Sendable {
    private struct CachedDiscovery: Sendable {
        let models: [String]
        let fetchedAt: Date
    }

    public static let discoveryCacheTTLSeconds: TimeInterval = 300

    private static let excludedHeuristicKeywords: [String] = [
        "diarize",
        "realtime",
        "tts",
        "speech",
        "embedding",
        "translate",
        "moderation",
    ]

    private static let positiveHeuristicKeywords: [String] = [
        "transcribe",
        "whisper",
        "sensevoice",
        "paraformer",
    ]

    private static let preferredRankingOrder: [String] = [
        "gpt-4o-mini-transcribe",
        "gpt-4o-transcribe",
        "whisper-large-v3-turbo",
        "whisper-large-v3",
        "whisper-1",
    ]

    private static let defaultLoopbackEphemeralSession = URLSession(
        configuration: makeEphemeralSessionConfiguration(loopback: true)
    )

    private static let defaultRemoteEphemeralSession = URLSession(
        configuration: makeEphemeralSessionConfiguration(loopback: false)
    )

    private let snapshotProvider: @Sendable () -> ActiveProfileSnapshotBox.Snapshot?
    private let configBox: VoiceTranscriptionConfigBox
    private let secretStore: any SecretStore
    private let httpClient: LlmHttpClient
    private let core: any ModelHubCoreClient
    private let customSession: URLSession?
    private let nowProvider: @Sendable () -> Date
    private let discoveryCache = Mutex<[String: CachedDiscovery]>([:])

    public static func makeEphemeralSessionConfiguration(loopback: Bool) -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        config.urlCache = nil
        config.httpCookieAcceptPolicy = .never
        config.httpShouldSetCookies = false
        config.waitsForConnectivity = false
        config.timeoutIntervalForRequest = 30
        config.timeoutIntervalForResource = 60
        if loopback {
            config.connectionProxyDictionary = [:]
        }
        return config
    }

    public init(
        snapshotProvider: @escaping @Sendable () -> ActiveProfileSnapshotBox.Snapshot?,
        configBox: VoiceTranscriptionConfigBox,
        secretStore: any SecretStore,
        httpClient: LlmHttpClient? = nil,
        core: any ModelHubCoreClient = LiveModelHubCoreClient(),
        session: URLSession? = nil,
        nowProvider: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.snapshotProvider = snapshotProvider
        self.configBox = configBox
        self.secretStore = secretStore
        self.core = core
        self.httpClient = httpClient ?? LlmHttpClient(
            snapshotProvider: snapshotProvider,
            secretStore: secretStore,
            core: core,
            session: session
        )
        if let session, session !== URLSession.shared {
            self.customSession = session
        } else {
            self.customSession = nil
        }
        self.nowProvider = nowProvider
    }

    internal func session(for url: URL?) -> URLSession {
        if let customSession {
            return customSession
        }
        return LlmHttpClient.isLoopbackURL(url)
            ? Self.defaultLoopbackEphemeralSession
            : Self.defaultRemoteEphemeralSession
    }

    public func invalidateDiscoveryCache() {
        discoveryCache.withLock { $0.removeAll() }
    }

    // MARK: - CloudVoiceTranscribing

    public func transcribe(wavData: Data, languageCode: String? = nil) async throws -> String {
        try Task.checkCancellation()
        guard let snapshot = snapshotProvider() else {
            throw CloudVoiceTranscriptionError.notConfigured
        }

        switch snapshot.protocolFamily {
        case .anthropicMessages:
            throw CloudVoiceTranscriptionError.unsupportedProtocol(.anthropicMessages)

        case .openAICompatible:
            let normalizedBaseURL = try normalizeAndValidateBaseURL(snapshot.baseURL)
            let modelId = try await resolveOpenAITranscriptionModelId(
                snapshot: snapshot,
                normalizedBaseURL: normalizedBaseURL
            )
            return try await transcribeOpenAICompatible(
                snapshot: snapshot,
                normalizedBaseURL: normalizedBaseURL,
                modelId: modelId,
                wavData: wavData,
                languageCode: languageCode
            )

        case .geminiRest:
            let normalizedBaseURL = try normalizeAndValidateBaseURL(snapshot.baseURL)
            let rawModel = configBox.current().preferredModelId(forNormalizedBaseURL: normalizedBaseURL)
                ?? snapshot.modelId
            let cleanModel = try Self.sanitizeGeminiModelId(rawModel)
            return try await transcribeGeminiREST(
                snapshot: snapshot,
                normalizedBaseURL: normalizedBaseURL,
                cleanModelId: cleanModel,
                wavData: wavData,
                languageCode: languageCode
            )
        }
    }

    public func discoverTranscriptionModels(forceRefresh: Bool = false) async throws -> [String] {
        try Task.checkCancellation()
        guard let snapshot = snapshotProvider() else {
            throw CloudVoiceTranscriptionError.notConfigured
        }

        switch snapshot.protocolFamily {
        case .anthropicMessages:
            throw CloudVoiceTranscriptionError.unsupportedProtocol(.anthropicMessages)

        case .geminiRest:
            let clean = try Self.sanitizeGeminiModelId(snapshot.modelId)
            return [clean]

        case .openAICompatible:
            let normalizedBaseURL = try normalizeAndValidateBaseURL(snapshot.baseURL)
            return try await discoverOpenAITranscriptionModels(
                snapshot: snapshot,
                normalizedBaseURL: normalizedBaseURL,
                forceRefresh: forceRefresh
            )
        }
    }

    // MARK: - OpenAI-Compatible Discovery & Multipart Transcription

    private func resolveOpenAITranscriptionModelId(
        snapshot: ActiveProfileSnapshotBox.Snapshot,
        normalizedBaseURL: String
    ) async throws -> String {
        if let preferred = configBox.current().preferredModelId(forNormalizedBaseURL: normalizedBaseURL) {
            return preferred
        }
        let discovered = try await discoverOpenAITranscriptionModels(
            snapshot: snapshot,
            normalizedBaseURL: normalizedBaseURL,
            forceRefresh: false
        )
        guard let first = discovered.first, !first.isEmpty else {
            throw CloudVoiceTranscriptionError.noTranscriptionModelAvailable
        }
        return first
    }

    private func discoverOpenAITranscriptionModels(
        snapshot: ActiveProfileSnapshotBox.Snapshot,
        normalizedBaseURL: String,
        forceRefresh: Bool
    ) async throws -> [String] {
        let fingerprint = secretFingerprint(for: snapshot)
        let cacheKey = "\(normalizedBaseURL)|\(fingerprint)"
        let now = nowProvider()

        if !forceRefresh {
            let cached: [String]? = discoveryCache.withLock { map in
                guard let entry = map[cacheKey],
                      !entry.models.isEmpty,
                      now.timeIntervalSince(entry.fetchedAt) < Self.discoveryCacheTTLSeconds
                else {
                    return nil
                }
                return entry.models
            }
            if let cached {
                return cached
            }
        }

        // Step 1: Query `?kind=transcription` first via URLComponents.
        let kindURL = try buildEndpointURL(
            normalizedBaseURL: normalizedBaseURL,
            appendingPath: "/models",
            queryItems: [URLQueryItem(name: "kind", value: "transcription")]
        )
        let kindRequest = try buildRequest(
            url: kindURL,
            method: "GET",
            body: nil,
            contentType: nil,
            snapshot: snapshot,
            normalizedBaseURL: normalizedBaseURL
        )

        var firstPassModels: [String] = []
        do {
            let (data, http) = try await performDataRequest(kindRequest)
            if (200..<300).contains(http.statusCode) {
                firstPassModels = Self.filterAndRankTranscriptionModels(from: data)
            } else if http.statusCode == 401 || http.statusCode == 403 {
                throw CloudVoiceTranscriptionError.httpError(
                    statusCode: http.statusCode,
                    detail: Self.sanitizedErrorDetail(from: data)
                )
            }
        } catch let error as CloudVoiceTranscriptionError {
            if case let .httpError(code, _) = error, code == 401 || code == 403 {
                throw error
            }
            if case .missingAPIKey = error {
                throw error
            }
            // Otherwise fall through to standard `/models` endpoint.
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            // Fall through to standard `/models` endpoint only if transport wasn't cancelled.
            if (error as? URLError)?.code == .cancelled {
                throw CancellationError()
            }
        }

        if !firstPassModels.isEmpty {
            discoveryCache.withLock { map in
                map[cacheKey] = CachedDiscovery(models: firstPassModels, fetchedAt: nowProvider())
            }
            return firstPassModels
        }

        // Step 2: Fallback to standard `GET <normalizedBaseURL>/models` and deterministically filter & rank.
        let modelsURL = try buildEndpointURL(
            normalizedBaseURL: normalizedBaseURL,
            appendingPath: "/models"
        )
        let modelsRequest = try buildRequest(
            url: modelsURL,
            method: "GET",
            body: nil,
            contentType: nil,
            snapshot: snapshot,
            normalizedBaseURL: normalizedBaseURL
        )
        let (data, http) = try await performDataRequest(modelsRequest)
        guard (200..<300).contains(http.statusCode) else {
            throw CloudVoiceTranscriptionError.httpError(
                statusCode: http.statusCode,
                detail: Self.sanitizedErrorDetail(from: data)
            )
        }

        let ranked = Self.filterAndRankTranscriptionModels(from: data)
        // Never cache empty results or errors.
        if !ranked.isEmpty {
            discoveryCache.withLock { map in
                map[cacheKey] = CachedDiscovery(models: ranked, fetchedAt: nowProvider())
            }
        }
        return ranked
    }

    private func transcribeOpenAICompatible(
        snapshot: ActiveProfileSnapshotBox.Snapshot,
        normalizedBaseURL: String,
        modelId: String,
        wavData: Data,
        languageCode: String?
    ) async throws -> String {
        let url = try buildEndpointURL(
            normalizedBaseURL: normalizedBaseURL,
            appendingPath: "/audio/transcriptions"
        )
        let boundary = "HolmVoice-\(UUID().uuidString)"
        let multipartBody = Self.buildMultipartWAVBody(
            boundary: boundary,
            modelId: modelId,
            wavData: wavData,
            languageCode: languageCode
        )
        let request = try buildRequest(
            url: url,
            method: "POST",
            body: multipartBody,
            contentType: "multipart/form-data; boundary=\(boundary)",
            snapshot: snapshot,
            normalizedBaseURL: normalizedBaseURL
        )

        let (data, http) = try await performDataRequest(request)
        guard (200..<300).contains(http.statusCode) else {
            throw CloudVoiceTranscriptionError.httpError(
                statusCode: http.statusCode,
                detail: Self.sanitizedErrorDetail(from: data)
            )
        }

        return try Self.parseOpenAITranscriptionResponse(data)
    }

    // MARK: - Gemini REST Inline Audio Transcription

    private func transcribeGeminiREST(
        snapshot: ActiveProfileSnapshotBox.Snapshot,
        normalizedBaseURL: String,
        cleanModelId: String,
        wavData: Data,
        languageCode: String?
    ) async throws -> String {
        let url = try buildEndpointURL(
            normalizedBaseURL: normalizedBaseURL,
            appendingPath: "/models/\(cleanModelId):generateContent"
        )

        let instruction: String
        if let lang = languageCode?.trimmingCharacters(in: .whitespacesAndNewlines), !lang.isEmpty {
            instruction = "Transcribe the spoken audio verbatim (primary language hint: \(lang)). Output only the transcript text with no commentary or formatting."
        } else {
            instruction = "Transcribe the spoken audio verbatim in its original language. Output only the transcript text with no commentary, timestamps, or formatting."
        }

        let payload: [String: Any] = [
            "contents": [
                [
                    "role": "user",
                    "parts": [
                        ["text": instruction],
                        [
                            "inlineData": [
                                "mimeType": "audio/wav",
                                "data": wavData.base64EncodedString(),
                            ],
                        ],
                    ],
                ],
            ],
            "generationConfig": [
                "temperature": 0,
            ],
        ]

        let bodyData = try JSONSerialization.data(withJSONObject: payload, options: [])
        let request = try buildRequest(
            url: url,
            method: "POST",
            body: bodyData,
            contentType: "application/json",
            snapshot: snapshot,
            normalizedBaseURL: normalizedBaseURL
        )

        let (data, http) = try await performDataRequest(request)
        guard (200..<300).contains(http.statusCode) else {
            throw CloudVoiceTranscriptionError.httpError(
                statusCode: http.statusCode,
                detail: Self.sanitizedErrorDetail(from: data)
            )
        }

        return try Self.parseGeminiTranscriptionResponse(data)
    }

    // MARK: - Pure Static Parsers & Builders (Unit-Tested)

    /// Parses `GET /models?kind=transcription` payload through the unified transcription filter and ranker.
    ///
    /// Standard OpenAI-compatible gateways (DeepSeek, Ollama, LM Studio, OpenAI, Groq, SiliconFlow)
    /// ignore unknown query parameters and return their full unfiltered `/v1/models` list with HTTP 200,
    /// so every HTTP 200 response must pass through `filterAndRankTranscriptionModels(from:)`.
    public static func parseExplicitTranscriptionKindModels(from data: Data) -> [String] {
        filterAndRankTranscriptionModels(from: data)
    }

    /// Filters and deterministically ranks transcription models from a raw `/v1/models` JSON response.
    ///
    /// - Tier 1: explicit `kind == "transcription"` or `native_endpoints` containing `/audio/transcriptions`.
    /// - Tier 2: heuristic ID match (`transcribe`/`whisper`/`sensevoice`/`paraformer`) excluding
    ///   `diarize`/`realtime`/`tts`/`speech`/`embedding`/`translate`/`moderation`, skipped whenever
    ///   the entry explicitly declares a non-empty `kind` other than `"transcription"`.
    public static func filterAndRankTranscriptionModels(from data: Data) -> [String] {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let items = root["data"] as? [[String: Any]]
        else {
            return []
        }

        var tier1: [String] = []
        var tier2: [String] = []
        var tier1Set = Set<String>()
        var tier2Set = Set<String>()

        for item in items {
            guard let rawId = item["id"] as? String else { continue }
            let id = rawId.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !id.isEmpty else { continue }

            let kind = (item["kind"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            let nativeEndpoints = (item["native_endpoints"] as? [String]) ?? []
            let hasExplicitEndpoint = nativeEndpoints.contains { endpoint in
                let lower = endpoint.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                return lower == "/v1/audio/transcriptions"
                    || lower == "/audio/transcriptions"
                    || lower.hasSuffix("/audio/transcriptions")
            }

            if kind == "transcription" || hasExplicitEndpoint {
                if tier1Set.insert(id).inserted {
                    tier1.append(id)
                }
                continue
            }

            // Skip Tier-2 heuristic when an entry explicitly declares a non-empty non-transcription kind.
            if let kind, !kind.isEmpty {
                continue
            }

            let lower = id.lowercased()
            let hasExcluded = excludedHeuristicKeywords.contains { lower.contains($0) }
            guard !hasExcluded else { continue }

            let hasPositive = positiveHeuristicKeywords.contains { lower.contains($0) }
            if hasPositive, !tier1Set.contains(id), tier2Set.insert(id).inserted {
                tier2.append(id)
            }
        }

        tier2.removeAll { tier1Set.contains($0) }
        tier1.sort(by: compareModelPriority)
        tier2.sort(by: compareModelPriority)
        return tier1 + tier2
    }

    private static func compareModelPriority(_ lhs: String, _ rhs: String) -> Bool {
        let lr = priorityRank(for: lhs)
        let rr = priorityRank(for: rhs)
        if lr != rr { return lr < rr }
        return lhs.localizedStandardCompare(rhs) == .orderedAscending
    }

    private static func priorityRank(for modelId: String) -> Int {
        let lower = modelId.lowercased()
        let baseName = lower.split(separator: "/").last.map(String.init) ?? lower
        if let exactIdx = preferredRankingOrder.firstIndex(of: baseName) {
            return exactIdx
        }
        return preferredRankingOrder.count
    }

    /// Strips leading `"models/"` and rejects path-traversal or URL-delimiter characters.
    public static func sanitizeGeminiModelId(_ rawModelId: String) throws -> String {
        var cleaned = rawModelId.trimmingCharacters(in: .whitespacesAndNewlines)
        while cleaned.hasPrefix("models/") {
            cleaned.removeFirst("models/".count)
        }
        cleaned = cleaned.trimmingCharacters(in: .whitespacesAndNewlines)
        let hasIllegalChars = cleaned.isEmpty
            || cleaned.contains("/")
            || cleaned.contains("?")
            || cleaned.contains("#")
            || cleaned.contains("..")
            || cleaned.rangeOfCharacter(from: .whitespacesAndNewlines) != nil
        guard !hasIllegalChars else {
            throw CloudVoiceTranscriptionError.invalidModelId(rawModelId)
        }
        return cleaned
    }

    /// Builds RFC 7578 `multipart/form-data` payload for OpenAI-compatible `/audio/transcriptions`.
    public static func buildMultipartWAVBody(
        boundary: String,
        modelId: String,
        wavData: Data,
        languageCode: String? = nil
    ) -> Data {
        var body = Data()
        let crlf = "\r\n"

        func appendField(name: String, value: String) {
            body.append(Data("--\(boundary)\(crlf)".utf8))
            body.append(Data("Content-Disposition: form-data; name=\"\(name)\"\(crlf)\(crlf)".utf8))
            body.append(Data("\(value)\(crlf)".utf8))
        }

        appendField(name: "model", value: modelId)
        appendField(name: "response_format", value: "json")
        if let lang = languageCode?.trimmingCharacters(in: .whitespacesAndNewlines), !lang.isEmpty {
            appendField(name: "language", value: lang)
        }

        body.append(Data("--\(boundary)\(crlf)".utf8))
        body.append(Data("Content-Disposition: form-data; name=\"file\"; filename=\"voice.wav\"\(crlf)".utf8))
        body.append(Data("Content-Type: audio/wav\(crlf)\(crlf)".utf8))
        body.append(wavData)
        body.append(Data(crlf.utf8))
        body.append(Data("--\(boundary)--\(crlf)".utf8))
        return body
    }

    public static func parseOpenAITranscriptionResponse(_ data: Data) throws -> String {
        if let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let text = obj["text"] as? String {
            let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else {
                throw CloudVoiceTranscriptionError.emptyTranscript
            }
            return trimmed
        }

        // Plain-text fallback when a compatible gateway ignores response_format=json.
        if let rawText = String(data: data, encoding: .utf8) {
            let trimmed = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty {
                throw CloudVoiceTranscriptionError.emptyTranscript
            }
            if !trimmed.hasPrefix("{") && !trimmed.hasPrefix("[") {
                return trimmed
            }
        }
        throw CloudVoiceTranscriptionError.invalidResponse
    }

    /// Parses Gemini `generateContent` JSON, strictly skipping all `thought == true` reasoning parts.
    public static func parseGeminiTranscriptionResponse(_ data: Data) throws -> String {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let candidates = root["candidates"] as? [[String: Any]],
              let first = candidates.first
        else {
            throw CloudVoiceTranscriptionError.invalidResponse
        }

        if let finishReason = (first["finishReason"] as? String)?.uppercased(),
           finishReason == "SAFETY" || finishReason == "RECITATION" || finishReason == "BLOCKLIST" {
            throw CloudVoiceTranscriptionError.invalidResponse
        }

        guard let content = first["content"] as? [String: Any],
              let parts = content["parts"] as? [[String: Any]]
        else {
            throw CloudVoiceTranscriptionError.invalidResponse
        }

        let visibleTexts = parts.compactMap { part -> String? in
            if (part["thought"] as? Bool) == true {
                return nil
            }
            return part["text"] as? String
        }
        let joined = visibleTexts.joined().trimmingCharacters(in: .whitespacesAndNewlines)
        guard !joined.isEmpty else {
            throw CloudVoiceTranscriptionError.emptyTranscript
        }
        return joined
    }

    // MARK: - Internal Request & Security Helpers

    private func normalizeAndValidateBaseURL(_ rawBaseURL: String) throws -> String {
        let normalized: String
        do {
            normalized = try core.normalizeBaseURL(rawBaseURL)
        } catch {
            throw CloudVoiceTranscriptionError.invalidEndpoint(rawBaseURL)
        }
        guard let url = URL(string: normalized),
              let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              let host = url.host, !host.isEmpty
        else {
            throw CloudVoiceTranscriptionError.invalidEndpoint(rawBaseURL)
        }
        return normalized
    }

    private func buildEndpointURL(
        normalizedBaseURL: String,
        appendingPath suffix: String,
        queryItems: [URLQueryItem]? = nil
    ) throws -> URL {
        guard var components = URLComponents(string: normalizedBaseURL) else {
            throw CloudVoiceTranscriptionError.invalidEndpoint(normalizedBaseURL)
        }
        let basePath = components.path.hasSuffix("/")
            ? String(components.path.dropLast())
            : components.path
        let cleanSuffix = suffix.hasPrefix("/") ? suffix : "/\(suffix)"
        components.path = basePath + cleanSuffix
        if let queryItems, !queryItems.isEmpty {
            components.queryItems = queryItems
        } else {
            components.queryItems = nil
        }
        guard let url = components.url,
              let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https"
        else {
            throw CloudVoiceTranscriptionError.invalidEndpoint(normalizedBaseURL)
        }
        return url
    }

    private func buildRequest(
        url: URL,
        method: String,
        body: Data?,
        contentType: String?,
        snapshot: ActiveProfileSnapshotBox.Snapshot,
        normalizedBaseURL: String
    ) throws -> URLRequest {
        do {
            return try httpClient.buildAuthorizedURLRequest(
                url: url,
                method: method,
                body: body,
                contentType: contentType,
                protocolFamily: snapshot.protocolFamily,
                normalizedBaseURL: normalizedBaseURL,
                requiresAPIKey: snapshot.requiresAPIKey,
                secretAccount: snapshot.secretAccount,
                customHeaders: snapshot.customHeaders,
                sensitiveHeaderAccounts: snapshot.sensitiveHeaderAccounts,
                defaultBearerToken: snapshot.defaultBearerToken,
                timeoutInterval: 30
            )
        } catch let hubError as LlmHubError {
            if hubError.mapped.category == .missingCredentials {
                throw CloudVoiceTranscriptionError.missingAPIKey
            }
            throw CloudVoiceTranscriptionError.invalidEndpoint(hubError.mapped.message)
        }
    }

    private func performDataRequest(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        try Task.checkCancellation()
        let targetSession = session(for: request.url)
        do {
            let (data, response) = try await targetSession.data(for: request)
            try Task.checkCancellation()
            guard let http = response as? HTTPURLResponse else {
                throw CloudVoiceTranscriptionError.invalidResponse
            }
            return (data, http)
        } catch is CancellationError {
            throw CancellationError()
        } catch let urlError as URLError where urlError.code == .cancelled {
            throw CancellationError()
        } catch let error as CloudVoiceTranscriptionError {
            throw error
        } catch {
            throw CloudVoiceTranscriptionError.networkError(error.localizedDescription)
        }
    }

    private func secretFingerprint(for snapshot: ActiveProfileSnapshotBox.Snapshot) -> String {
        var material = ""
        if !snapshot.secretAccount.isEmpty,
           let secret = try? secretStore.loadSecret(for: snapshot.secretAccount),
           !secret.isEmpty {
            material += "k:\(secret);"
        }
        for (name, account) in snapshot.sensitiveHeaderAccounts.sorted(by: { $0.key < $1.key }) {
            if let val = try? secretStore.loadSecret(for: account), !val.isEmpty {
                material += "h:\(name)=\(val);"
            }
        }
        guard !material.isEmpty else { return "none" }
        let digest = SHA256.hash(data: Data(material.utf8))
        return digest.prefix(8).map { String(format: "%02x", $0) }.joined()
    }

    private static func sanitizedErrorDetail(from data: Data) -> String {
        var raw = ""
        if let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            if let err = obj["error"] as? [String: Any], let msg = err["message"] as? String {
                raw = msg
            } else if let msg = obj["message"] as? String {
                raw = msg
            }
        }
        if raw.isEmpty, let text = String(data: data, encoding: .utf8) {
            raw = text
        }
        // Strip bearer tokens or sk-/AIza-like credentials if echoed by a gateway, and bound length.
        let flattened = raw
            .replacingOccurrences(of: "\r", with: " ")
            .replacingOccurrences(of: "\n", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !flattened.isEmpty else { return "" }
        let redacted = flattened.replacingOccurrences(
            of: #"(?i)(bearer\s+[A-Za-z0-9._\-]+|sk-[A-Za-z0-9_\-]{8,}|AIza[0-9A-Za-z_\-]{12,})"#,
            with: "[redacted]",
            options: .regularExpression
        )
        if redacted.count <= 160 {
            return redacted
        }
        return String(redacted.prefix(160)) + "…"
    }
}
