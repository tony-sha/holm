import Foundation

// MARK: - Privacy-First Web Search Preferences & Models

/// Supported on-device public web search providers.
/// All requests execute strictly on the Apple client — Rust core crates remain 100% network-free.
public enum WebSearchProviderKind: String, Sendable, Equatable, Codable, CaseIterable, Identifiable {
    /// Zero-Key default public search (DuckDuckGo HTML + Instant Answer fallback).
    case duckDuckGo = "duckduckgo"
    /// Optional user-supplied Tavily Search API key (stored in Keychain / SecretStore).
    case tavily = "tavily"
    /// Optional user-supplied Brave Search API key (stored in Keychain / SecretStore).
    case brave = "brave"

    public var id: String { rawValue }

    public var requiresAPIKey: Bool {
        self != .duckDuckGo
    }

    public var secretAccount: String? {
        switch self {
        case .duckDuckGo: nil
        case .tavily: "holm.web_search.tavily_api_key"
        case .brave: "holm.web_search.brave_api_key"
        }
    }

    public func displayName(isEnglish: Bool) -> String {
        switch self {
        case .duckDuckGo:
            return isEnglish ? "Public Search (No Key Needed)" : "默认公开搜索（免 Key）"
        case .tavily:
            return "Tavily"
        case .brave:
            return "Brave Search"
        }
    }
}

/// Immutable snapshot of current web search preferences read on every request.
public struct AgentWebSearchConfigSnapshot: Sendable, Equatable {
    public let isEnabled: Bool
    public let provider: WebSearchProviderKind
    public let preferModelNativeSearch: Bool

    public init(
        isEnabled: Bool = true,
        provider: WebSearchProviderKind = .duckDuckGo,
        preferModelNativeSearch: Bool = false
    ) {
        self.isEnabled = isEnabled
        self.provider = provider
        self.preferModelNativeSearch = preferModelNativeSearch
    }
}

/// UserDefaults keys for local-only web search preferences (never stored in SQLite or synced).
public enum AgentWebSearchDefaultsKeys {
    public static let enabled = "holm.agent.web_search.enabled"
    public static let provider = "holm.agent.web_search.provider"
    public static let preferNative = "holm.agent.web_search.prefer_native_search"
}

/// Single clean public web search result returned to the agent loop or SmartFormFill.
public struct AgentWebSearchResult: Sendable, Equatable, Codable {
    public let title: String
    public let url: String
    public let snippet: String

    public init(title: String, url: String, snippet: String) {
        self.title = title
        self.url = url
        self.snippet = snippet
    }

    /// Extracts a compact display domain (e.g. `starbucks.com`) for citation notes.
    public var sourceDomain: String? {
        guard let host = URL(string: url)?.host?.lowercased(), !host.isEmpty else {
            return nil
        }
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }
}

/// Structured response for client-side `web_search` tool execution.
public struct AgentWebSearchResponse: Sendable, Equatable, Codable {
    public let ok: Bool
    public let offline: Bool
    public let query: String
    public let provider: String
    public let results: [AgentWebSearchResult]
    public let message: String?

    public init(
        ok: Bool,
        offline: Bool,
        query: String,
        provider: String,
        results: [AgentWebSearchResult] = [],
        message: String? = nil
    ) {
        self.ok = ok
        self.offline = offline
        self.query = query
        self.provider = provider
        self.results = results
        self.message = message
    }

    public func encodedJson() -> String {
        var payload: [String: Any] = [
            "ok": ok,
            "offline": offline,
            "query": query,
            "provider": provider,
            "results": results.map { item in
                [
                    "title": item.title,
                    "url": item.url,
                    "snippet": item.snippet,
                ]
            },
        ]
        if let message, !message.isEmpty {
            payload["message"] = message
        }
        guard let data = try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]),
              let json = String(data: data, encoding: .utf8)
        else {
            return "{\"ok\":false,\"offline\":true,\"results\":[]}"
        }
        return json
    }
}

/// Protocol enabling deterministic unit-test doubles and live on-device search execution.
public protocol AgentWebSearching: Sendable {
    var isEnabled: Bool { get }
    var preferModelNativeSearch: Bool { get }

    func search(query: String, maxResults: Int) async -> AgentWebSearchResponse
}

public extension AgentWebSearching {
    var preferModelNativeSearch: Bool { false }

    func search(query: String) async -> AgentWebSearchResponse {
        await search(query: query, maxResults: AgentWebSearchClient.defaultMaxResults)
    }
}

// MARK: - Privacy Query Sanitizer

/// Scrubs sensitive patterns and enforces strict length/whitespace limits before any outbound search.
public enum AgentWebSearchSanitizer {
    public static let maxQueryCharacters: Int = 120

    private static let sensitivePatterns: [String] = [
        // Bearer tokens & common API keys (sk-..., ghp_..., etc.)
        #"(?i)\bBearer\s+[A-Za-z0-9._\-]+\b"#,
        #"\bsk-(?:proj-)?[A-Za-z0-9_\-]{10,}\b"#,
        #"\b(?:tvly|BSA|AIza)[A-Za-z0-9_\-]{10,}\b"#,
        // 64-hex attachment IDs and 32+ hex hashes/tokens
        #"\b[0-9a-fA-F]{32,}\b"#,
        // Email addresses
        #"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}"#,
        // International phone numbers (+XX ... with 8–15 digits) BEFORE card numbers so no `+` leaks
        #"\+\d{1,3}[\s\-]?(?:\d[\s\-]?){7,14}\d"#,
        // Bank / payment card numbers (13–19 digits with optional spaces or hyphens)
        #"(?<!\d)(?:\d[\s\-]?){13,19}(?!\d)"#,
        // Mainland China 11-digit mobile numbers
        #"(?<!\d)1[3-9]\d{9}(?!\d)"#,
    ]

    /// Keeps only the first line (dropping multi-line private notes), scrubs 64-hex IDs, emails,
    /// phone numbers, card numbers, and truncates to `<= 120` chars.
    public static func sanitize(_ rawQuery: String) -> String {
        let firstLine = rawQuery
            .components(separatedBy: CharacterSet.newlines)
            .first ?? ""
        var cleaned = firstLine
            .replacingOccurrences(of: "\t", with: " ")

        for pattern in sensitivePatterns {
            if let regex = try? NSRegularExpression(pattern: pattern, options: []) {
                let fullRange = NSRange(cleaned.startIndex..<cleaned.endIndex, in: cleaned)
                cleaned = regex.stringByReplacingMatches(
                    in: cleaned,
                    options: [],
                    range: fullRange,
                    withTemplate: " "
                )
            }
        }

        // Collapse whitespace and trim control characters.
        let collapsed = cleaned
            .components(separatedBy: .whitespacesAndNewlines)
            .filter { !$0.isEmpty }
            .joined(separator: " ")
            .trimmingCharacters(in: .controlCharacters.union(.whitespacesAndNewlines))

        if collapsed.count <= maxQueryCharacters {
            return collapsed
        }
        return String(collapsed.prefix(maxQueryCharacters)).trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

// MARK: - Compact Schema & Menu Injection (Design v2 §5.3 Token Budget)

/// Injects the compact `web_search` tool definition (`<= 40` ASCII char description, +56 tokens)
/// only when on-device web search is enabled.
public enum AgentWebSearchSchema {
    public static let toolName = "web_search"
    public static let compactMenuLine = "- web_search(query,max_results?)"

    /// Compact OpenAI-style function tool schema (212 chars, description "Public web search").
    public static let toolSchemaJson = #"{"type":"function","function":{"name":"web_search","description":"Public web search","parameters":{"type":"object","properties":{"query":{"type":"string"},"max_results":{"type":"integer"}},"required":["query"]}}}"#

    /// Appends `web_search` to an existing JSON array of tool schemas if not already present.
    public static func injectToolSchema(into baseSchemasJson: String) -> String {
        guard let baseData = baseSchemasJson.data(using: .utf8),
              var array = try? JSONSerialization.jsonObject(with: baseData) as? [[String: Any]],
              let wsData = toolSchemaJson.data(using: .utf8),
              let wsObj = try? JSONSerialization.jsonObject(with: wsData) as? [String: Any]
        else {
            return baseSchemasJson
        }
        let alreadyPresent = array.contains { item in
            if let fn = item["function"] as? [String: Any], (fn["name"] as? String) == toolName {
                return true
            }
            return (item["name"] as? String) == toolName
        }
        if alreadyPresent {
            return baseSchemasJson
        }
        array.append(wsObj)
        guard let mergedData = try? JSONSerialization.data(withJSONObject: array, options: []),
              let merged = String(data: mergedData, encoding: .utf8)
        else {
            return baseSchemasJson
        }
        return merged
    }

    /// Appends `- web_search(query,max_results?)` to the compact JSON Protocol tool menu if absent.
    public static func injectCompactMenu(into baseMenu: String) -> String {
        if baseMenu.contains("web_search(") {
            return baseMenu
        }
        let trimmed = baseMenu.trimmingCharacters(in: .newlines)
        return trimmed.isEmpty ? compactMenuLine : "\(trimmed)\n\(compactMenuLine)"
    }
}

// MARK: - On-Device Privacy-First Web Search Client

/// Convenience alias for callers referring to the service by either name.
public typealias AgentWebSearchService = AgentWebSearchClient

/// Privacy-first client-side web search executor for Holm Apple.
///
/// Guarantees:
/// - Sends ONLY scrubbed short queries (`<= 120` chars, zero island records / memories / 64-hex IDs).
/// - Zero-Key out of the box via DuckDuckGo HTML + Instant Answer fallback; optional Tavily / Brave API keys.
/// - 6-second hard timeout; silently degrades to `{ ok: false, offline: true }` when disabled or offline.
public struct AgentWebSearchClient: AgentWebSearching, Sendable {
    public static let defaultMaxResults: Int = 5
    public static let maxAllowedResults: Int = 5
    public static let maxTotalCharacters: Int = 2_400
    public static let defaultTimeoutSeconds: TimeInterval = 6.0

    public static let offlineFallbackMessageZh = "当前无法联网，请基于已有信息回答或提示用户确认。"
    public static let disabledMessageZh = "联网搜索已关闭，请基于已有信息回答或提示用户确认。"

    private let configProvider: @Sendable () -> AgentWebSearchConfigSnapshot
    private let secretStore: (any SecretStore)?
    private let session: URLSession

    private static let sharedEphemeralSession: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.waitsForConnectivity = false
        config.timeoutIntervalForRequest = defaultTimeoutSeconds
        config.timeoutIntervalForResource = defaultTimeoutSeconds
        config.httpCookieAcceptPolicy = .never
        config.httpShouldSetCookies = false
        config.urlCache = nil
        return URLSession(configuration: config)
    }()

    public init(
        configProvider: @escaping @Sendable () -> AgentWebSearchConfigSnapshot = { AgentWebSearchConfigSnapshot() },
        secretStore: (any SecretStore)? = nil,
        session: URLSession? = nil
    ) {
        self.configProvider = configProvider
        self.secretStore = secretStore
        self.session = session ?? Self.sharedEphemeralSession
    }

    public var isEnabled: Bool {
        configProvider().isEnabled
    }

    public var preferModelNativeSearch: Bool {
        let cfg = configProvider()
        return cfg.isEnabled && cfg.preferModelNativeSearch
    }

    public func search(query: String, maxResults: Int = defaultMaxResults) async -> AgentWebSearchResponse {
        let config = configProvider()
        let sanitized = AgentWebSearchSanitizer.sanitize(query)

        guard config.isEnabled else {
            return AgentWebSearchResponse(
                ok: false,
                offline: true,
                query: sanitized,
                provider: "disabled",
                results: [],
                message: Self.disabledMessageZh
            )
        }

        guard !sanitized.isEmpty else {
            return AgentWebSearchResponse(
                ok: false,
                offline: false,
                query: "",
                provider: config.provider.rawValue,
                results: [],
                message: "搜索词为空，请提供简短关键词。"
            )
        }

        let clampedLimit = min(max(maxResults, 1), Self.maxAllowedResults)

        do {
            try Task.checkCancellation()
            switch config.provider {
            case .tavily:
                if let key = loadAPIKey(for: .tavily) {
                    let items = try await searchTavily(query: sanitized, apiKey: key, maxResults: clampedLimit)
                    return finalizeResponse(query: sanitized, provider: "tavily", results: items)
                }
                let items = try await searchDuckDuckGo(query: sanitized, maxResults: clampedLimit)
                return finalizeResponse(query: sanitized, provider: "duckduckgo", results: items)

            case .brave:
                if let key = loadAPIKey(for: .brave) {
                    let items = try await searchBrave(query: sanitized, apiKey: key, maxResults: clampedLimit)
                    return finalizeResponse(query: sanitized, provider: "brave", results: items)
                }
                let items = try await searchDuckDuckGo(query: sanitized, maxResults: clampedLimit)
                return finalizeResponse(query: sanitized, provider: "duckduckgo", results: items)

            case .duckDuckGo:
                let items = try await searchDuckDuckGo(query: sanitized, maxResults: clampedLimit)
                return finalizeResponse(query: sanitized, provider: "duckduckgo", results: items)
            }
        } catch is CancellationError {
            return AgentWebSearchResponse(
                ok: false,
                offline: true,
                query: sanitized,
                provider: config.provider.rawValue,
                results: [],
                message: Self.offlineFallbackMessageZh
            )
        } catch {
            return AgentWebSearchResponse(
                ok: false,
                offline: true,
                query: sanitized,
                provider: config.provider.rawValue,
                results: [],
                message: Self.offlineFallbackMessageZh
            )
        }
    }

    // MARK: - SmartFormFill Search Query Detection

    /// Extracts a short, privacy-safe public lookup query when a SmartFormFill prompt mentions
    /// drinks/nutrition facts (e.g. caffeine/calories of a branded beverage) or foreign currencies.
    /// Returns `nil` when local knowledge / parsing is sufficient (avoids unnecessary requests).
    public static func smartFormSearchQuery(
        islandId: String,
        entity: String,
        prompt: String
    ) -> String? {
        let trimmed = AgentWebSearchSanitizer.sanitize(prompt)
        guard trimmed.count >= 2 else { return nil }
        let lower = trimmed.lowercased()

        // 1. Foreign currency / live FX rate lookup (e.g. daily_ledger "$12.5" / "500日元" / "20 EUR")
        let fxKeywords = [
            "usd", "eur", "jpy", "gbp", "hkd", "krw", "cad", "aud", "sgd", "chf",
            "美元", "美金", "欧元", "日元", "英镑", "港币", "韩元", "汇率",
            "$", "€", "£",
        ]
        if fxKeywords.contains(where: { lower.contains($0) }) {
            let shortTerm = String(trimmed.prefix(64))
            return AgentWebSearchSanitizer.sanitize("\(shortTerm) 人民币汇率")
        }

        // 2. Branded drink / caffeine / calories lookup
        let caffeineOrNutritionKeywords = [
            "咖啡因", "热量", "卡路里", "大卡", "拿铁", "美式", "奶茶", "果茶", "抹茶", "冷萃", "馥芮白",
            "瑞幸", "星巴克", "霸王茶姬", "喜茶", "奈雪", "蜜雪", "库迪", "manner", "seesaw", "arabica",
            "starbucks", "luckin", "latte", "americano", "espresso", "matcha", "cold brew", "caffeine", "calorie", "kcal",
        ]
        let isCaffeineIsland = islandId == "caffeine_tracker" || entity.lowercased().contains("caffeine") || entity.lowercased().contains("intake")
        if caffeineOrNutritionKeywords.contains(where: { lower.contains($0) }) {
            // Skip if the user already gave an explicit mg value (e.g. "150mg" / "120 毫克").
            let hasExplicitMg = lower.range(of: #"\d+\s*(?:mg|毫克)"#, options: .regularExpression) != nil
            if hasExplicitMg && !lower.contains("热量") && !lower.contains("卡路里") && !lower.contains("kcal") {
                return nil
            }
            let suffix = isCaffeineIsland ? " 咖啡因 mg" : " 营养 咖啡因 热量"
            let base = String(trimmed.prefix(64))
            return AgentWebSearchSanitizer.sanitize("\(base)\(suffix)")
        }

        return nil
    }

    // MARK: - Provider Implementations

    private func loadAPIKey(for provider: WebSearchProviderKind) -> String? {
        guard let account = provider.secretAccount,
              let secret = try? secretStore?.loadSecret(for: account)?
                  .trimmingCharacters(in: .whitespacesAndNewlines),
              !secret.isEmpty
        else {
            return nil
        }
        return secret
    }

    private func searchDuckDuckGo(query: String, maxResults: Int) async throws -> [AgentWebSearchResult] {
        // Primary: DuckDuckGo lightweight HTML search endpoint (no API key required).
        if var components = URLComponents(string: "https://html.duckduckgo.com/html/") {
            components.queryItems = [URLQueryItem(name: "q", value: query)]
            if let url = components.url {
                var request = URLRequest(url: url, timeoutInterval: Self.defaultTimeoutSeconds)
                request.httpMethod = "GET"
                request.setValue(
                    "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_0) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15",
                    forHTTPHeaderField: "User-Agent"
                )
                request.setValue("text/html,application/xhtml+xml", forHTTPHeaderField: "Accept")
                if let (data, response) = try? await session.data(for: request),
                   let http = response as? HTTPURLResponse,
                   (200..<300).contains(http.statusCode),
                   let html = String(data: data, encoding: .utf8)
                {
                    let parsed = Self.parseDuckDuckGoHtml(html, maxResults: maxResults)
                    if !parsed.isEmpty {
                        return parsed
                    }
                }
            }
        }

        try Task.checkCancellation()

        // Fallback: DuckDuckGo Instant Answer JSON API.
        guard var instantComponents = URLComponents(string: "https://api.duckduckgo.com/") else {
            return []
        }
        instantComponents.queryItems = [
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "format", value: "json"),
            URLQueryItem(name: "no_html", value: "1"),
            URLQueryItem(name: "skip_disambig", value: "1"),
        ]
        guard let instantURL = instantComponents.url else { return [] }
        var instantReq = URLRequest(url: instantURL, timeoutInterval: Self.defaultTimeoutSeconds)
        instantReq.httpMethod = "GET"
        instantReq.setValue("application/json", forHTTPHeaderField: "Accept")

        let (data, response) = try await session.data(for: instantReq)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        return Self.parseDuckDuckGoInstantAnswerJson(data, maxResults: maxResults)
    }

    private func searchTavily(query: String, apiKey: String, maxResults: Int) async throws -> [AgentWebSearchResult] {
        guard let url = URL(string: "https://api.tavily.com/search") else {
            throw URLError(.badURL)
        }
        var request = URLRequest(url: url, timeoutInterval: Self.defaultTimeoutSeconds)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        let body: [String: Any] = [
            "api_key": apiKey,
            "query": query,
            "max_results": maxResults,
            "search_depth": "basic",
            "include_answer": false,
        ]
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        return Self.parseTavilyJson(data, maxResults: maxResults)
    }

    private func searchBrave(query: String, apiKey: String, maxResults: Int) async throws -> [AgentWebSearchResult] {
        guard var components = URLComponents(string: "https://api.search.brave.com/res/v1/web/search") else {
            throw URLError(.badURL)
        }
        components.queryItems = [
            URLQueryItem(name: "q", value: query),
            URLQueryItem(name: "count", value: String(maxResults)),
        ]
        guard let url = components.url else { throw URLError(.badURL) }
        var request = URLRequest(url: url, timeoutInterval: Self.defaultTimeoutSeconds)
        request.httpMethod = "GET"
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue(apiKey, forHTTPHeaderField: "X-Subscription-Token")
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        return Self.parseBraveJson(data, maxResults: maxResults)
    }

    private func finalizeResponse(
        query: String,
        provider: String,
        results: [AgentWebSearchResult]
    ) -> AgentWebSearchResponse {
        let capped = Self.capResults(results, maxResults: Self.maxAllowedResults, maxChars: Self.maxTotalCharacters)
        if capped.isEmpty {
            return AgentWebSearchResponse(
                ok: false,
                offline: false,
                query: query,
                provider: provider,
                results: [],
                message: "未查到直接匹配的公开信息，请基于已有信息回答或提示用户确认。"
            )
        }
        return AgentWebSearchResponse(
            ok: true,
            offline: false,
            query: query,
            provider: provider,
            results: capped,
            message: nil
        )
    }

    // MARK: - Deterministic Parsers (Public for Unit Tests)

    /// Strips `<script>` / `<style>` blocks and parses DuckDuckGo HTML result items into clean triples.
    public static func parseDuckDuckGoHtml(_ html: String, maxResults: Int = defaultMaxResults) -> [AgentWebSearchResult] {
        var stripped = html
        let stripBlocks = [
            #"(?is)<script\b[^>]*>.*?</script>"#,
            #"(?is)<style\b[^>]*>.*?</style>"#,
            #"(?is)<noscript\b[^>]*>.*?</noscript>"#,
        ]
        for pattern in stripBlocks {
            if let regex = try? NSRegularExpression(pattern: pattern, options: []) {
                let range = NSRange(stripped.startIndex..<stripped.endIndex, in: stripped)
                stripped = regex.stringByReplacingMatches(in: stripped, options: [], range: range, withTemplate: " ")
            }
        }

        // Match each anchor with class containing `result__a`
        let linkPattern = #"(?is)<a\b[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#
        let snippetPattern = #"(?is)<(?:a|div|span)\b[^>]*class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</(?:a|div|span)>"#

        guard let linkRegex = try? NSRegularExpression(pattern: linkPattern, options: []),
              let snippetRegex = try? NSRegularExpression(pattern: snippetPattern, options: [])
        else {
            return []
        }

        let nsText = stripped as NSString
        let fullRange = NSRange(location: 0, length: nsText.length)
        let linkMatches = linkRegex.matches(in: stripped, options: [], range: fullRange)
        let snippetMatches = snippetRegex.matches(in: stripped, options: [], range: fullRange)

        var results: [AgentWebSearchResult] = []
        let limit = min(max(maxResults, 1), maxAllowedResults)

        for (idx, match) in linkMatches.enumerated() {
            if results.count >= limit { break }
            guard match.numberOfRanges >= 3 else { continue }
            let rawHref = decodeHtmlEntities(nsText.substring(with: match.range(at: 1)))
            let resolvedUrl = unwrapDuckDuckGoRedirect(rawHref)
            let rawTitle = cleanHtmlText(nsText.substring(with: match.range(at: 2)))
            guard !rawTitle.isEmpty, !resolvedUrl.isEmpty else { continue }

            // Find the closest snippet appearing after this anchor (or aligned by index).
            var snippet = ""
            let nextAnchorStart = (idx + 1 < linkMatches.count) ? linkMatches[idx + 1].range.location : nsText.length
            if let matchedSnippet = snippetMatches.first(where: {
                $0.range.location >= match.range.location && $0.range.location < nextAnchorStart
            }), matchedSnippet.numberOfRanges >= 2 {
                snippet = cleanHtmlText(nsText.substring(with: matchedSnippet.range(at: 1)))
            } else if idx < snippetMatches.count, snippetMatches[idx].numberOfRanges >= 2 {
                snippet = cleanHtmlText(nsText.substring(with: snippetMatches[idx].range(at: 1)))
            }

            results.append(AgentWebSearchResult(title: rawTitle, url: resolvedUrl, snippet: snippet))
        }

        return capResults(results, maxResults: limit, maxChars: maxTotalCharacters)
    }

    /// Parses DuckDuckGo Instant Answer JSON into clean `{ title, url, snippet }` results.
    public static func parseDuckDuckGoInstantAnswerJson(
        _ data: Data,
        maxResults: Int = defaultMaxResults
    ) -> [AgentWebSearchResult] {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return []
        }
        let limit = min(max(maxResults, 1), maxAllowedResults)
        var results: [AgentWebSearchResult] = []

        let abstractText = cleanHtmlText((root["AbstractText"] as? String) ?? "")
        let abstractURL = ((root["AbstractURL"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let heading = cleanHtmlText((root["Heading"] as? String) ?? "")
        if !abstractText.isEmpty {
            results.append(
                AgentWebSearchResult(
                    title: heading.isEmpty ? "Summary" : heading,
                    url: abstractURL.isEmpty ? "https://duckduckgo.com" : abstractURL,
                    snippet: abstractText
                )
            )
        }

        if let related = root["RelatedTopics"] as? [[String: Any]] {
            for item in related {
                if results.count >= limit { break }
                if let text = item["Text"] as? String, !text.isEmpty {
                    let clean = cleanHtmlText(text)
                    let url = ((item["FirstURL"] as? String) ?? "https://duckduckgo.com")
                        .trimmingCharacters(in: .whitespacesAndNewlines)
                    let title = clean.components(separatedBy: " - ").first ?? String(clean.prefix(48))
                    results.append(AgentWebSearchResult(title: title, url: url, snippet: clean))
                } else if let nested = item["Topics"] as? [[String: Any]] {
                    for sub in nested {
                        if results.count >= limit { break }
                        if let text = sub["Text"] as? String, !text.isEmpty {
                            let clean = cleanHtmlText(text)
                            let url = ((sub["FirstURL"] as? String) ?? "https://duckduckgo.com")
                                .trimmingCharacters(in: .whitespacesAndNewlines)
                            let title = clean.components(separatedBy: " - ").first ?? String(clean.prefix(48))
                            results.append(AgentWebSearchResult(title: title, url: url, snippet: clean))
                        }
                    }
                }
            }
        }

        return capResults(results, maxResults: limit, maxChars: maxTotalCharacters)
    }

    /// Parses Tavily Search JSON response into clean `{ title, url, snippet }` results.
    public static func parseTavilyJson(_ data: Data, maxResults: Int = defaultMaxResults) -> [AgentWebSearchResult] {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let items = root["results"] as? [[String: Any]]
        else {
            return []
        }
        let limit = min(max(maxResults, 1), maxAllowedResults)
        let parsed = items.prefix(limit).compactMap { item -> AgentWebSearchResult? in
            let title = cleanHtmlText((item["title"] as? String) ?? "")
            let url = ((item["url"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let snippet = cleanHtmlText((item["content"] as? String) ?? "")
            guard !title.isEmpty, !url.isEmpty else { return nil }
            return AgentWebSearchResult(title: title, url: url, snippet: snippet)
        }
        return capResults(parsed, maxResults: limit, maxChars: maxTotalCharacters)
    }

    /// Parses Brave Search JSON response into clean `{ title, url, snippet }` results.
    public static func parseBraveJson(_ data: Data, maxResults: Int = defaultMaxResults) -> [AgentWebSearchResult] {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let web = root["web"] as? [String: Any],
              let items = web["results"] as? [[String: Any]]
        else {
            return []
        }
        let limit = min(max(maxResults, 1), maxAllowedResults)
        let parsed = items.prefix(limit).compactMap { item -> AgentWebSearchResult? in
            let title = cleanHtmlText((item["title"] as? String) ?? "")
            let url = ((item["url"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let snippet = cleanHtmlText((item["description"] as? String) ?? "")
            guard !title.isEmpty, !url.isEmpty else { return nil }
            return AgentWebSearchResult(title: title, url: url, snippet: snippet)
        }
        return capResults(parsed, maxResults: limit, maxChars: maxTotalCharacters)
    }

    // MARK: - HTML & Budget Utilities

    public static func capResults(
        _ results: [AgentWebSearchResult],
        maxResults: Int = maxAllowedResults,
        maxChars: Int = maxTotalCharacters
    ) -> [AgentWebSearchResult] {
        let limit = min(max(maxResults, 1), maxAllowedResults)
        var remaining = max(maxChars, 120)
        var output: [AgentWebSearchResult] = []
        for item in results.prefix(limit) {
            let cleanTitle = String(item.title.prefix(140))
            let cleanUrl = String(item.url.prefix(300))
            let budgetForSnippet = max(0, remaining - cleanTitle.count)
            if budgetForSnippet == 0 && !output.isEmpty {
                break
            }
            let cleanSnippet = String(item.snippet.prefix(min(420, budgetForSnippet)))
            output.append(AgentWebSearchResult(title: cleanTitle, url: cleanUrl, snippet: cleanSnippet))
            remaining -= (cleanTitle.count + cleanSnippet.count)
            if remaining <= 40 {
                break
            }
        }
        return output
    }

    private static func unwrapDuckDuckGoRedirect(_ href: String) -> String {
        let trimmed = href.trimmingCharacters(in: .whitespacesAndNewlines)
        let normalized = trimmed.hasPrefix("//") ? "https:\(trimmed)" : trimmed
        if let components = URLComponents(string: normalized),
           let uddg = components.queryItems?.first(where: { $0.name == "uddg" })?.value,
           !uddg.isEmpty
        {
            return uddg
        }
        return normalized
    }

    private static func cleanHtmlText(_ raw: String) -> String {
        var text = raw
        if let tagRegex = try? NSRegularExpression(pattern: #"(?s)<[^>]+>"#, options: []) {
            let range = NSRange(text.startIndex..<text.endIndex, in: text)
            text = tagRegex.stringByReplacingMatches(in: text, options: [], range: range, withTemplate: " ")
        }
        text = decodeHtmlEntities(text)
        return text
            .components(separatedBy: .whitespacesAndNewlines)
            .filter { !$0.isEmpty }
            .joined(separator: " ")
            .trimmingCharacters(in: .controlCharacters.union(.whitespacesAndNewlines))
    }

    private static func decodeHtmlEntities(_ raw: String) -> String {
        raw
            .replacingOccurrences(of: "&amp;", with: "&")
            .replacingOccurrences(of: "&lt;", with: "<")
            .replacingOccurrences(of: "&gt;", with: ">")
            .replacingOccurrences(of: "&quot;", with: "\"")
            .replacingOccurrences(of: "&#39;", with: "'")
            .replacingOccurrences(of: "&#x27;", with: "'")
            .replacingOccurrences(of: "&nbsp;", with: " ")
    }
}
