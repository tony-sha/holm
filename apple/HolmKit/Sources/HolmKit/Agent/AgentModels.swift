import Foundation

// MARK: - Conversation & Wire Models

public enum AgentMessageRole: String, Sendable, Equatable, Codable {
    case system
    case user
    case assistant
    case tool
}

public struct AgentToolCall: Sendable, Equatable, Codable {
    public let id: String
    public let name: String
    public let argsJson: String

    public init(id: String, name: String, argsJson: String) {
        self.id = id
        self.name = name
        self.argsJson = argsJson
    }
}

public struct AgentChatMessage: Sendable, Equatable, Codable {
    public let role: AgentMessageRole
    public let contentText: String
    public let toolCalls: [AgentToolCall]
    public let toolCallId: String?
    public let toolName: String?
    public let imageDataUrl: String?

    public init(
        role: AgentMessageRole,
        contentText: String,
        toolCalls: [AgentToolCall] = [],
        toolCallId: String? = nil,
        toolName: String? = nil,
        imageDataUrl: String? = nil
    ) {
        self.role = role
        self.contentText = contentText
        self.toolCalls = toolCalls
        self.toolCallId = toolCallId
        self.toolName = toolName
        self.imageDataUrl = imageDataUrl
    }

    /// Returns a copy with any inline vision `imageDataUrl` stripped for text-only model fallback.
    public func withoutImage() -> AgentChatMessage {
        guard imageDataUrl != nil else { return self }
        return AgentChatMessage(
            role: role,
            contentText: contentText,
            toolCalls: toolCalls,
            toolCallId: toolCallId,
            toolName: toolName,
            imageDataUrl: nil
        )
    }
}

public struct AgentChatRequestParams: Sendable, Equatable {
    public let protocolFamily: ProtocolFamily
    public let baseURL: String
    public let modelId: String
    public let systemPrompt: String
    public let messages: [AgentChatMessage]
    public let toolsJson: String?
    public let stream: Bool
    public let temperature: Double
    public let maxTokens: UInt32?
    public let timeoutSecs: UInt32
    public let hasAPIKey: Bool
    public let isReasoningModel: Bool?
    public let enableNativeWebSearch: Bool
    /// Agent loop and unified Shaper inherit the active model's reasoning level by default;
    /// low-latency utility calls (`smartFillForm`) opt out by passing `false`.
    public let inheritReasoning: Bool

    public init(
        protocolFamily: ProtocolFamily = .openAICompatible,
        baseURL: String = "",
        modelId: String = "",
        systemPrompt: String,
        messages: [AgentChatMessage],
        toolsJson: String? = nil,
        stream: Bool = true,
        temperature: Double = 0.2,
        maxTokens: UInt32? = nil,
        timeoutSecs: UInt32 = 90,
        hasAPIKey: Bool = false,
        isReasoningModel: Bool? = nil,
        enableNativeWebSearch: Bool = false,
        inheritReasoning: Bool = true
    ) {
        self.protocolFamily = protocolFamily
        self.baseURL = baseURL
        self.modelId = modelId
        self.systemPrompt = systemPrompt
        self.messages = messages
        self.toolsJson = toolsJson
        self.stream = stream
        self.temperature = temperature
        self.maxTokens = maxTokens
        self.timeoutSecs = timeoutSecs
        self.hasAPIKey = hasAPIKey
        self.isReasoningModel = isReasoningModel
        self.enableNativeWebSearch = enableNativeWebSearch
        self.inheritReasoning = inheritReasoning
    }
}

public struct AgentChatResponse: Sendable, Equatable {
    public let text: String
    public let toolCalls: [AgentToolCall]
    public let finishReason: String?

    public init(
        text: String,
        toolCalls: [AgentToolCall] = [],
        finishReason: String? = nil
    ) {
        self.text = text
        self.toolCalls = toolCalls
        self.finishReason = finishReason
    }
}

public struct AgentSseChunk: Sendable, Equatable {
    public let textDelta: String
    public let toolCallDeltas: [AgentToolCall]
    public let done: Bool
    public let finishReason: String?

    public init(
        textDelta: String,
        toolCallDeltas: [AgentToolCall] = [],
        done: Bool = false,
        finishReason: String? = nil
    ) {
        self.textDelta = textDelta
        self.toolCallDeltas = toolCallDeltas
        self.done = done
        self.finishReason = finishReason
    }
}

// MARK: - Session Entry Context (v1.0.0 A2)

public enum SessionEntryMode: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case talkBar = "talk_bar"
    case createIsland = "create_island"
    case shapeIsland = "shape_island"
    case shapeNode = "shape_node"
    case recordFocus = "record_focus"

    /// Whether client-side or native `web_search` is permitted in this entry mode (Design v2 §2.2.4).
    public var allowsWebSearch: Bool {
        switch self {
        case .talkBar, .createIsland, .recordFocus:
            return true
        case .shapeIsland, .shapeNode:
            return false
        }
    }

    /// Strict subset of the 26-tool catalog permitted for this entry mode (Design v2 §2.2.4).
    /// `shape_island`, `shape_node`, and `create_island` physically exclude record-write tools
    /// (`add_record`, `update_record`, `delete_record`) to eliminate accidental ledger mutations.
    public func allowedToolNames(for profile: AgentToolProfileModel = .full) -> [String] {
        switch self {
        case .talkBar:
            if profile == .core {
                return [
                    "list_memories", "save_memory", "list_todos", "create_todo",
                    "list_islands", "get_island_schema", "query_records", "aggregate_records",
                    "add_record", "update_record", "set_theme", "patch_island",
                ]
            }
            return [
                "list_memories", "save_memory", "forget_memory",
                "list_todos", "create_todo", "complete_todo", "schedule_reminder",
                "list_islands", "get_island_schema", "query_records", "aggregate_records", "get_recent_activity",
                "add_record", "update_record", "delete_record", "propose_batch_mutation",
                "export_html", "sync_markdown",
                "set_theme", "apply_layout_tweak", "get_ir_guide",
                "patch_island", "create_island", "dry_run_preview",
                "list_revisions", "preview_rollback",
            ]
        case .createIsland:
            return [
                "list_memories", "save_memory", "forget_memory",
                "list_islands", "get_island_schema", "get_ir_guide",
                "create_island", "dry_run_preview",
            ]
        case .shapeIsland:
            return [
                "list_memories", "save_memory", "forget_memory",
                "list_islands", "get_island_schema", "query_records", "aggregate_records",
                "set_theme", "apply_layout_tweak", "get_ir_guide",
                "patch_island", "dry_run_preview", "list_revisions", "preview_rollback",
            ]
        case .shapeNode:
            return [
                "list_memories", "save_memory", "forget_memory",
                "get_island_schema", "query_records", "aggregate_records",
                "set_theme", "apply_layout_tweak", "get_ir_guide",
                "patch_island", "dry_run_preview", "list_revisions", "preview_rollback",
            ]
        case .recordFocus:
            return [
                "list_memories", "create_todo", "schedule_reminder",
                "get_island_schema", "query_records",
                "add_record", "update_record", "delete_record", "propose_batch_mutation",
            ]
        }
    }
}

public struct InjectedMemoryRef: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { memoryId }
    public let memoryId: String
    public let category: String
    public let content: String

    public init(memoryId: String, category: String, content: String) {
        self.memoryId = memoryId
        self.category = category
        self.content = content
    }

    enum CodingKeys: String, CodingKey {
        case memoryId = "memory_id"
        case category
        case content
    }
}

public struct SessionEntryRequestModel: Sendable, Equatable, Codable {
    public let mode: SessionEntryMode
    public let activeIslandId: String?
    public let focusedNodeId: String?
    public let focusedRecordId: String?
    public let focusedEntity: String?
    public let focusedDisplayLabel: String?
    public let includeMemories: Bool
    public let locale: String
    public let nowMs: Int64
    public let tzOffsetSecs: Int32

    public init(
        mode: SessionEntryMode,
        activeIslandId: String? = nil,
        focusedNodeId: String? = nil,
        focusedRecordId: String? = nil,
        focusedEntity: String? = nil,
        focusedDisplayLabel: String? = nil,
        includeMemories: Bool = true,
        locale: String = "zh-Hans",
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) {
        self.mode = mode
        self.activeIslandId = activeIslandId
        self.focusedNodeId = focusedNodeId
        self.focusedRecordId = focusedRecordId
        self.focusedEntity = focusedEntity
        self.focusedDisplayLabel = focusedDisplayLabel
        self.includeMemories = includeMemories
        self.locale = locale
        self.nowMs = nowMs
        self.tzOffsetSecs = tzOffsetSecs
    }
}

public struct SessionEntryContextPayload: Sendable, Equatable, Codable {
    public let mode: SessionEntryMode
    public let contextEnvelope: String
    public let allowedToolNames: [String]
    public let injectedMemories: [InjectedMemoryRef]
    public let activeIslandName: String?
    public let estimatedTokens: UInt32

    public init(
        mode: SessionEntryMode,
        contextEnvelope: String,
        allowedToolNames: [String],
        injectedMemories: [InjectedMemoryRef] = [],
        activeIslandName: String? = nil,
        estimatedTokens: UInt32 = 0
    ) {
        self.mode = mode
        self.contextEnvelope = contextEnvelope
        self.allowedToolNames = allowedToolNames
        self.injectedMemories = injectedMemories
        self.activeIslandName = activeIslandName
        self.estimatedTokens = estimatedTokens
    }
}

/// Stage 2 wired: `HolmEngineClient` exposes these requirements with default implementations
/// in `HolmEngineClient.swift`, and `LiveHolmEngineClient` conforms via `HolmCoreFFI`.
public protocol HolmSessionEntryContextProviding: Sendable {
    func buildSessionEntryContext(request: SessionEntryRequestModel) async throws -> SessionEntryContextPayload
    func renderAgentSandboxPreview(previewId: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ResolvedArena
}

/// Stage 2 wired: `LiveHolmEngineClient` conforms so Rust receives turn-level
/// `user_turn_text` / `user_turn_has_image` metadata directly.
public protocol HolmAgentTurnContextAwareDispatching: Sendable {
    func dispatchAgentTool(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String,
        userTurnText: String?,
        userTurnHasImage: Bool
    ) async throws -> AgentToolOutputModel
}

// Default Stage-2 entry-context and sandbox-preview implementations live in
// `HolmEngineClient.swift` alongside the protocol requirements.

/// Deterministic client-side filter narrowing tool schemas and compact JSON-protocol menus
/// to the active `SessionEntryMode` subset.
/// Stage 2 wired: `AgentSseTransport` delegates schema/menu narrowing directly to
/// `HolmCoreFFI.agentToolSchemasJsonForMode` and `HolmCoreFFI.agentCompactToolsMenuForMode`.
public enum AgentToolSchemaFilter {
    /// Filters an OpenAI-style JSON array of tool definitions to those whose `function.name`
    /// (or top-level `name`) is present in `allowedNames`.
    public static func filterSchemasJson(_ rawJson: String, allowedNames: Set<String>) -> String {
        guard !allowedNames.isEmpty,
              let data = rawJson.data(using: .utf8),
              let array = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]]
        else {
            return rawJson
        }
        let filtered = array.filter { entry in
            if let fn = entry["function"] as? [String: Any], let name = fn["name"] as? String {
                return allowedNames.contains(name)
            }
            if let name = entry["name"] as? String {
                return allowedNames.contains(name)
            }
            return false
        }
        guard !filtered.isEmpty,
              let outData = try? JSONSerialization.data(withJSONObject: filtered, options: [.sortedKeys]),
              let outStr = String(data: outData, encoding: .utf8)
        else {
            return rawJson
        }
        return outStr
    }

    /// Filters a newline-delimited compact tools menu (e.g. `add_record(...) — ...`) to allowed tool names.
    public static func filterCompactMenu(_ rawMenu: String, allowedNames: Set<String>) -> String {
        guard !allowedNames.isEmpty else { return rawMenu }
        let lines = rawMenu.split(separator: "\n", omittingEmptySubsequences: false)
        let kept = lines.filter { rawLine in
            let trimmed = rawLine.trimmingCharacters(in: .whitespaces)
            guard !trimmed.isEmpty else { return false }
            // Keep section headings or lines whose leading identifier matches an allowed tool.
            let stripped = trimmed.hasPrefix("- ") ? String(trimmed.dropFirst(2)) : trimmed
            guard let parenIdx = stripped.firstIndex(of: "(") else {
                return true
            }
            let toolName = stripped[..<parenIdx].trimmingCharacters(in: .whitespaces)
            return allowedNames.contains(toolName)
        }
        return kept.isEmpty ? rawMenu : kept.joined(separator: "\n")
    }
}

/// Deterministic Arabic & Chinese numeral amount detector mirroring Rust
/// `text_contains_positive_amount_literal` (Design v2 §2.3.1).
/// Used as client-side fallback in `HolmAgentSession` and `smartFillForm` so Chinese
/// amounts like `"打车三十五块"` / `"买咖啡二十八块五"` pass while `"abc"` / `"吃了顿饭"` /
/// `"买了两杯咖啡"` / `"昨天 2026-12-21 喝了杯美式"` are strictly rejected.
public enum HolmAmountTextGuard {
    private static let nonCurrencyClassifiers: Set<Character> = Set(
        "个杯顿份次张本件瓶盒袋碗盘人天周月年小时分钟秒下会些起般直趟遍位名口支根条颗粒把台部辆只头匹家间层楼"
    )
    private static let currencyContextKeywords: [String] = [
        "块", "元", "毛", "角", "分", "钱", "¥", "￥",
        "花了", "付了", "消费", "打车", "午饭", "午餐", "晚餐", "晚饭", "早餐", "早饭",
        "买单", "转账", "转了", "收了", "交了", "充了", "支出", "收入", "买了", "花了",
        "咖啡", "奶茶", "饭", "外卖", "车费", "房租", "水电",
    ]
    private static let chineseDigitChars: Set<Character> = Set(
        "零〇一二两俩三四五六七八九十百千万壹贰叁肆伍陆柒捌玖拾佰仟萬半点"
    )
    private static let positiveChineseDigitChars: Set<Character> = Set(
        "一二两俩三四五六七八九十百千万壹贰叁肆伍陆柒捌玖拾佰仟萬半"
    )

    public static func containsPositiveAmountLiteral(_ rawText: String) -> Bool {
        let trimmed = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }

        // 1. Strip ISO/slash dates (YYYY-MM-DD, YYYY/MM/DD, MM/DD) and times (HH:MM) before Arabic scan.
        let stripped = stripDateAndTimeLiterals(trimmed)

        // 2. Arabic numerals (integer, decimal, leading-dot `.5`, comma-grouped `1,200.50`).
        if containsPositiveArabicAmount(stripped) {
            return true
        }

        // 3. Chinese numerals with generalized non-currency classifier exclusion.
        return containsPositiveChineseAmount(stripped)
    }

    private static func stripDateAndTimeLiterals(_ text: String) -> String {
        let patterns = [
            #"\b\d{4}[-/]\d{1,2}[-/]\d{1,2}\b"#,
            #"\b\d{1,2}/\d{1,2}\b"#,
            #"\b\d{1,2}:\d{2}(?::\d{2})?\b"#,
        ]
        var result = text
        for pattern in patterns {
            if let rx = try? NSRegularExpression(pattern: pattern, options: []) {
                let range = NSRange(location: 0, length: (result as NSString).length)
                result = rx.stringByReplacingMatches(in: result, options: [], range: range, withTemplate: " ")
            }
        }
        return result
    }

    private static func containsPositiveArabicAmount(_ text: String) -> Bool {
        let pattern = #"(?<!\d)(?:\d{1,3}(?:,\d{3})+(?:\.\d+)?|\d+(?:\.\d+)?|\.\d+)(?!\d)"#
        guard let regex = try? NSRegularExpression(pattern: pattern, options: []) else {
            return false
        }
        let nsText = text as NSString
        let matches = regex.matches(in: text, options: [], range: NSRange(location: 0, length: nsText.length))
        for match in matches {
            let raw = nsText.substring(with: match.range).replacingOccurrences(of: ",", with: "")
            if let value = Double(raw), value.isFinite, value > 0 {
                return true
            }
        }
        return false
    }

    private static func containsPositiveChineseAmount(_ text: String) -> Bool {
        let chars = Array(text)
        let n = chars.count
        var i = 0
        let hasCurrencyContext = currencyContextKeywords.contains { text.contains($0) }

        while i < n {
            if chineseDigitChars.contains(chars[i]) {
                let start = i
                var j = i
                while j < n && chineseDigitChars.contains(chars[j]) {
                    j += 1
                }
                // Check colloquial "块/元/毛/角" decimal extension like "二十八块五" / "五块五" / "三块八毛".
                var extendedEnd = j
                var hasImmediateCurrencyUnit = false
                if j < n && (chars[j] == "块" || chars[j] == "元" || chars[j] == "毛" || chars[j] == "角") {
                    hasImmediateCurrencyUnit = true
                    extendedEnd = j + 1
                    while extendedEnd < n && (chineseDigitChars.contains(chars[extendedEnd]) || chars[extendedEnd] == "毛" || chars[extendedEnd] == "角" || chars[extendedEnd] == "分") {
                        extendedEnd += 1
                    }
                }

                let run = chars[start..<j]
                let hasPositiveDigit = run.contains { positiveChineseDigitChars.contains($0) }
                let runLength = j - start

                // Generalized non-currency classifier exclusion (Design v2 §2.3.1 & P1-7):
                // e.g. "一顿饭", "两杯咖啡", "五个人聚餐", "三天" -> NOT an amount.
                let followedByNonCurrencyClassifier: Bool = {
                    guard !hasImmediateCurrencyUnit, j < n else { return false }
                    if nonCurrencyClassifiers.contains(chars[j]) {
                        return true
                    }
                    // Multi-char classifiers: "小时", "分钟"
                    if j + 1 < n {
                        let two = String(chars[j...j + 1])
                        if two == "小时" || two == "分钟" { return true }
                    }
                    return false
                }()

                if hasPositiveDigit && !followedByNonCurrencyClassifier {
                    // Reject lone "点" or "半" without currency unit (e.g. "半天" already caught, "一点" without currency).
                    let runStr = String(run)
                    let isPurePunctLike = runStr == "点" || runStr == "零" || runStr == "〇"
                    let looksLikeClockTime = !hasImmediateCurrencyUnit && !hasCurrencyContext && (
                        runStr.hasSuffix("点")
                            || (runStr.contains("点") && extendedEnd < n && (chars[extendedEnd] == "半" || chars[extendedEnd] == "钟"))
                    )
                    if !isPurePunctLike && !looksLikeClockTime {
                        if hasImmediateCurrencyUnit {
                            return true
                        }
                        // Standalone numeral phrase (entire input is a Chinese number like "三十五" or "两百")
                        if start == 0 && extendedEnd == n && runLength >= 1 {
                            return true
                        }
                        // Multi-char Chinese numeral (e.g. "三十五", "两百", "一百二十", "一点五") in consumption context
                        if runLength >= 2 && (hasCurrencyContext || runStr.contains("十") || runStr.contains("百") || runStr.contains("千") || runStr.contains("万") || runStr.contains("拾") || runStr.contains("佰") || runStr.contains("点")) {
                            return true
                        }
                    }
                }
                i = max(j, extendedEnd)
            } else {
                i += 1
            }
        }
        return false
    }
}

// MARK: - Run Context

public struct AgentRunContext: Sendable, Equatable {
    public static let defaultContextWindowTokens: Int = 32_000
    public static let compactModelWindowThreshold: Int = 8_192

    public let activeIslandId: String?
    public let focusedNodeId: String?
    public let focusedRecordId: String?
    public let focusedEntity: String?
    public let focusedDisplayLabel: String?
    public let entryMode: SessionEntryMode
    public let injectMemories: Bool
    public let allowedExportRoots: [String]
    public let locale: String
    public let platformUsesFilePicker: Bool
    public let contextWindowTokens: Int
    public let toolProfile: AgentToolProfileModel
    public let supportsVision: Bool
    public let forceJsonProtocol: Bool
    public let stream: Bool
    public let temperature: Double

    public init(
        activeIslandId: String? = nil,
        focusedNodeId: String? = nil,
        focusedRecordId: String? = nil,
        focusedEntity: String? = nil,
        focusedDisplayLabel: String? = nil,
        entryMode: SessionEntryMode = .talkBar,
        injectMemories: Bool = true,
        allowedExportRoots: [String] = [],
        locale: String = "zh-Hans",
        platformUsesFilePicker: Bool? = nil,
        contextWindowTokens: Int = Self.defaultContextWindowTokens,
        toolProfile: AgentToolProfileModel? = nil,
        supportsVision: Bool = true,
        forceJsonProtocol: Bool = false,
        stream: Bool = true,
        temperature: Double = 0.2
    ) {
        self.activeIslandId = activeIslandId
        self.focusedNodeId = focusedNodeId
        self.focusedRecordId = focusedRecordId
        self.focusedEntity = focusedEntity
        self.focusedDisplayLabel = focusedDisplayLabel
        self.entryMode = entryMode
        self.injectMemories = injectMemories
        self.allowedExportRoots = allowedExportRoots
        self.locale = locale
        #if os(iOS)
        self.platformUsesFilePicker = platformUsesFilePicker ?? true
        #else
        self.platformUsesFilePicker = platformUsesFilePicker ?? false
        #endif
        self.contextWindowTokens = max(1_024, contextWindowTokens)
        self.toolProfile = toolProfile ?? (self.contextWindowTokens < Self.compactModelWindowThreshold ? .core : .full)
        self.supportsVision = supportsVision
        self.forceJsonProtocol = forceJsonProtocol
        self.stream = stream
        self.temperature = temperature
    }
}

// MARK: - Rich Event Stream (Zero Technical Jargon)

public enum AgentPreviewKind: String, Sendable, Equatable, Codable {
    case theme
    case layout
    case patch
    case createIsland
    case rollback
}

public struct AgentPreviewProposal: Sendable, Equatable, Codable {
    public let previewId: String
    public let toolName: String
    public let kind: AgentPreviewKind
    public let islandId: String?
    public let summary: String
    public let payloadJson: String
    public let changeLines: [String]
    public let preservedRecordCount: Int

    public init(
        previewId: String,
        toolName: String,
        kind: AgentPreviewKind,
        islandId: String?,
        summary: String,
        payloadJson: String,
        changeLines: [String] = [],
        preservedRecordCount: Int = 0
    ) {
        self.previewId = previewId
        self.toolName = toolName
        self.kind = kind
        self.islandId = islandId
        self.summary = summary
        self.payloadJson = payloadJson
        self.changeLines = changeLines
        self.preservedRecordCount = max(0, preservedRecordCount)
    }

    enum CodingKeys: String, CodingKey {
        case previewId
        case toolName
        case kind
        case islandId
        case summary
        case payloadJson
        case changeLines
        case preservedRecordCount
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        previewId = try c.decode(String.self, forKey: .previewId)
        toolName = try c.decode(String.self, forKey: .toolName)
        kind = try c.decode(AgentPreviewKind.self, forKey: .kind)
        islandId = try c.decodeIfPresent(String.self, forKey: .islandId)
        summary = try c.decode(String.self, forKey: .summary)
        payloadJson = try c.decode(String.self, forKey: .payloadJson)
        changeLines = try c.decodeIfPresent([String].self, forKey: .changeLines) ?? []
        preservedRecordCount = max(0, try c.decodeIfPresent(Int.self, forKey: .preservedRecordCount) ?? 0)
    }

    public static func extractChangeLines(from payloadJson: String) -> [String] {
        guard let data = payloadJson.data(using: .utf8),
              let dict = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let lines = dict["change_lines"] as? [String]
        else {
            return []
        }
        return Array(
            lines
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
                .prefix(5)
        )
    }

    public static func extractPreservedRecordCount(from payloadJson: String) -> Int {
        guard let data = payloadJson.data(using: .utf8),
              let dict = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return 0
        }
        if let n = dict["preserved_record_count"] as? Int {
            return max(0, n)
        }
        if let n = dict["preserved_record_count"] as? NSNumber {
            return max(0, n.intValue)
        }
        return 0
    }
}

/// Inline write-confirmation action card embedded in assistant bubbles (Design v2 §2.3.2).
/// `undoToken` is ephemeral in-memory only and is NEVER persisted to `ui_meta_json`.
public struct AgentWriteActionCard: Sendable, Equatable, Codable, Identifiable {
    public var id: String { "\(toolName)::\(islandId)::\(recordId)" }
    public let toolName: String
    public let islandId: String
    public let islandName: String
    public let entity: String
    public let recordId: String
    public let summaryLabel: String
    public let undoToken: String?
    public var isUndone: Bool

    public init(
        toolName: String,
        islandId: String,
        islandName: String,
        entity: String,
        recordId: String,
        summaryLabel: String,
        undoToken: String? = nil,
        isUndone: Bool = false
    ) {
        self.toolName = toolName
        self.islandId = islandId
        self.islandName = islandName
        self.entity = entity
        self.recordId = recordId
        self.summaryLabel = summaryLabel
        self.undoToken = undoToken
        self.isUndone = isUndone
    }

    /// Safe persisted form stripping ephemeral `undoToken`.
    public var persistedMeta: PersistedWriteActionMeta {
        PersistedWriteActionMeta(
            toolName: toolName,
            islandId: islandId,
            islandName: islandName,
            entity: entity,
            recordId: recordId,
            summaryLabel: summaryLabel,
            isUndone: isUndone
        )
    }
}

/// Persisted subset of `AgentWriteActionCard` stored under `"write_action"` in `ui_meta_json`.
/// Strictly omits `undo_token` and any binary/attachment payloads.
public struct PersistedWriteActionMeta: Sendable, Equatable, Codable {
    public let toolName: String
    public let islandId: String
    public let islandName: String?
    public let entity: String
    public let recordId: String
    public let summaryLabel: String
    public let isUndone: Bool

    public init(
        toolName: String,
        islandId: String,
        islandName: String? = nil,
        entity: String,
        recordId: String,
        summaryLabel: String,
        isUndone: Bool = false
    ) {
        self.toolName = toolName
        self.islandId = islandId
        self.islandName = islandName
        self.entity = entity
        self.recordId = recordId
        self.summaryLabel = summaryLabel
        self.isUndone = isUndone
    }

    enum CodingKeys: String, CodingKey {
        case toolName = "tool_name"
        case islandId = "island_id"
        case islandName = "island_name"
        case entity
        case recordId = "record_id"
        case summaryLabel = "summary_label"
        case isUndone = "is_undone"
    }

    public func asCard() -> AgentWriteActionCard {
        AgentWriteActionCard(
            toolName: toolName,
            islandId: islandId,
            islandName: islandName ?? islandId,
            entity: entity,
            recordId: recordId,
            summaryLabel: summaryLabel,
            undoToken: nil,
            isUndone: isUndone
        )
    }
}

/// Strict opt-in memory preference suggestion shown below an assistant bubble (Design v2 §2.5.1).
/// Never persisted until the user explicitly taps "记住 / Remember".
public struct AgentMemorySuggestion: Sendable, Equatable, Codable, Identifiable {
    public var id: String { keySlug }
    public let category: OfflineMemoryCategory
    public let keySlug: String
    public let contentZh: String
    public let contentEn: String
    public let reasonZh: String
    public let reasonEn: String

    public init(
        category: OfflineMemoryCategory,
        keySlug: String,
        contentZh: String,
        contentEn: String,
        reasonZh: String = "",
        reasonEn: String = ""
    ) {
        self.category = category
        self.keySlug = keySlug
        self.contentZh = contentZh
        self.contentEn = contentEn
        self.reasonZh = reasonZh
        self.reasonEn = reasonEn
    }

    public init(candidate: OfflineMemoryCandidate) {
        self.init(
            category: candidate.category,
            keySlug: candidate.keySlug,
            contentZh: candidate.contentZh,
            contentEn: candidate.contentEn,
            reasonZh: candidate.reasonZh,
            reasonEn: candidate.reasonEn
        )
    }

    public func localizedContent(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        isEnglish ? contentEn : contentZh
    }

    public var shaperCategory: ShaperMemoryCategory {
        switch category {
        case .styleLayout: return .styleLayout
        case .unitThreshold: return .unitThreshold
        case .favoriteInstruction: return .favoriteInstruction
        }
    }
}

public enum AgentBatchKind: String, Sendable, Equatable, Codable {
    case batchMutation
    case exportHtml
    case syncMarkdown
}

public struct AgentBatchProposal: Sendable, Equatable, Codable {
    public let previewId: String
    public let kind: AgentBatchKind
    public let summary: String
    public let itemCount: Int
    public let payloadJson: String

    public init(
        previewId: String,
        kind: AgentBatchKind,
        summary: String,
        itemCount: Int,
        payloadJson: String
    ) {
        self.previewId = previewId
        self.kind = kind
        self.summary = summary
        self.itemCount = itemCount
        self.payloadJson = payloadJson
    }
}

public struct AgentFieldAdditionProposal: Sendable, Equatable, Codable {
    public let islandId: String?
    public let entity: String?
    public let unknownFields: [String]
    public let originalArgsJson: String
    public let summary: String
    public let payloadJson: String

    public init(
        islandId: String?,
        entity: String?,
        unknownFields: [String],
        originalArgsJson: String,
        summary: String,
        payloadJson: String
    ) {
        self.islandId = islandId
        self.entity = entity
        self.unknownFields = unknownFields
        self.originalArgsJson = originalArgsJson
        self.summary = summary
        self.payloadJson = payloadJson
    }
}

public struct AgentUndoNotice: Sendable, Equatable, Codable {
    public let undoToken: String
    public let label: String
    public let islandId: String?
    public let routedFromOtherIsland: Bool
    public let expiresAfterSecs: TimeInterval

    public init(
        undoToken: String,
        label: String,
        islandId: String?,
        routedFromOtherIsland: Bool = false,
        expiresAfterSecs: TimeInterval = 5.0
    ) {
        self.undoToken = undoToken
        self.label = label
        self.islandId = islandId
        self.routedFromOtherIsland = routedFromOtherIsland
        self.expiresAfterSecs = expiresAfterSecs
    }
}

public enum AgentEndReason: Sendable, Equatable {
    case completed
    case cancelled
    case stalled(message: String)
    case maxTurnsReached(turns: Int, message: String)
    case offlineFallback(message: String)
    case error(message: String)
}

public enum AgentEvent: Sendable, Equatable {
    case agentStart(sessionId: String, turnBudget: Int)
    case turnStart(turnIndex: Int)
    case textDelta(String)
    case toolStart(callId: String, toolName: String, humanStatusLabel: String, argsJson: String?)
    case toolEnd(callId: String, toolName: String, ok: Bool, humanLabel: String, errorCode: String?, errorMessage: String?)
    case previewReady(AgentPreviewProposal)
    case undoAvailable(AgentUndoNotice)
    case writeActionReady(AgentWriteActionCard)
    case memorySuggestionReady(AgentMemorySuggestion)
    case memoriesInjected([InjectedMemoryRef])
    case batchProposalReady(AgentBatchProposal)
    case fieldAdditionProposalReady(AgentFieldAdditionProposal)
    case miniWidgetReady(MiniWidgetPayload)
    case compactionApplied(savedTokens: Int, humanNotice: String)
    case notice(humanMessage: String)
    case turnEnd(turnIndex: Int, toolCallCount: Int)
    case agentEnd(reason: AgentEndReason, finalText: String)
}

// MARK: - Human-Friendly Status Copy (Strictly Zero Raw Function Names / Jargon)

public enum AgentStatusCopy {
    public static func readingContextLabel(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Reading current page context…"
            : "正在读取当前页面信息…"
    }

    public static func buildingPreviewLabel(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Building a live preview…"
            : "正在生成改动预览…"
    }

    public static func verifyingSafetyLabel(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Checking changes safely with your data…"
            : "正在核对改动安全性…"
    }

    public static func confirmingAmountLabel(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Checking the exact amount with you…"
            : "需要和你确认一下具体金额…"
    }

    public static func humanStatusLabel(
        for toolName: String,
        islandName: String? = nil,
        locale: String = "zh-Hans"
    ) -> String {
        // Compatibility facade: the canonical mapping lives in AgentToolSemantics.
        AgentToolSemantics.copy(
            for: AgentToolSemanticSnapshot(
                toolName: toolName,
                phase: .running,
                locale: locale,
                activeIslandName: islandName
            )
        ).main
    }

    public static func humanCompletionLabel(
        for toolName: String,
        ok: Bool,
        routedFromOtherIsland: Bool = false,
        errorCode: String? = nil,
        locale: String = "zh-Hans"
    ) -> String {
        // Compatibility facade: the canonical mapping lives in AgentToolSemantics.
        AgentToolSemantics.copy(
            for: AgentToolSemanticSnapshot(
                toolName: toolName,
                phase: ok ? .succeeded : .failed,
                locale: locale,
                errorCode: errorCode,
                routedFromOtherIsland: routedFromOtherIsland
            )
        ).main
    }

    public static func stalledMessage(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Tried a few times without finishing. Try rephrasing or adjusting manually."
            : "尝试多次未顺利完成，换种说法或手动微调试试"
    }

    public static func maxTurnsMessage(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Completed several steps. Tap Continue to keep going."
            : "已完成多步处理，如需继续请点击「继续」"
    }

    public static func compactionNotice(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Long conversation — summarized earlier details"
            : "历史较长，已自动整理要点"
    }

    public static func textOnlyImageFallbackNotice(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "This model cannot read images yet. Your photo stays attached locally for saving; add a note or switch to a vision model."
            : "当前模型暂不支持看图，已保留本地图片供保存时挂载，可补充文字或换视觉模型"
    }

    public static func offlineFallbackNotice(locale: String = "zh-Hans") -> String {
        locale.lowercased().hasPrefix("en")
            ? "Offline quick mode is active. Connect a model for deeper answers or estimates."
            : "当前为离线快捷模式，如需深度问答或智能估算可前往连接模型"
    }
}

// MARK: - SmartFormFill Structured Output

public enum SmartFormFieldSource: String, Sendable, Equatable, Codable {
    case manual
    case extracted
    case estimated
}

public struct SmartFormQuickAdjustment: Sendable, Equatable, Codable {
    public let field: String
    public let label: String
    public let value: HolmValue

    public init(field: String, label: String, value: HolmValue) {
        self.field = field
        self.label = label
        self.value = value
    }
}

public struct SmartFormFillOutput: Sendable, Equatable, Codable {
    public let fields: [String: HolmValue]
    public let sources: [String: SmartFormFieldSource]
    public let estimationNotes: [String: String]
    public let quickAdjustments: [SmartFormQuickAdjustment]
    public let diagnostics: [String]
    public let isOfflineFallback: Bool
    public let strippedImagesNotice: String?

    public init(
        fields: [String: HolmValue] = [:],
        sources: [String: SmartFormFieldSource] = [:],
        estimationNotes: [String: String] = [:],
        quickAdjustments: [SmartFormQuickAdjustment] = [],
        diagnostics: [String] = [],
        isOfflineFallback: Bool = false,
        strippedImagesNotice: String? = nil
    ) {
        self.fields = fields
        self.sources = sources
        self.estimationNotes = estimationNotes
        self.quickAdjustments = quickAdjustments
        self.diagnostics = diagnostics
        self.isOfflineFallback = isOfflineFallback
        self.strippedImagesNotice = strippedImagesNotice
    }

    /// Convenience list of field names whose value was estimated (shown with subtle amber dot).
    public var estimatedFieldNames: Set<String> {
        Set(sources.compactMap { $0.value == .estimated ? $0.key : nil })
    }

    /// Convenience list of field names extracted directly from user input.
    public var extractedFieldNames: Set<String> {
        Set(sources.compactMap { $0.value == .extracted ? $0.key : nil })
    }

    /// Decodes the JSON payload returned by Rust `validate_and_merge_smart_form_fill` / `extract_smart_form_offline`.
    public static func decode(
        from model: SmartFormFillResultModel,
        strippedImagesNotice: String? = nil
    ) -> SmartFormFillOutput {
        guard let data = model.resultJson.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return SmartFormFillOutput(
                diagnostics: model.diagnostics,
                isOfflineFallback: model.isOfflineFallback,
                strippedImagesNotice: strippedImagesNotice
            )
        }

        var fields: [String: HolmValue] = [:]
        if let rawFields = json["fields"] as? [String: Any] {
            for (key, value) in rawFields {
                fields[key] = holmValue(from: value)
            }
        }

        var sources: [String: SmartFormFieldSource] = [:]
        if let rawSources = json["sources"] as? [String: String] {
            for (key, raw) in rawSources {
                if let src = SmartFormFieldSource(rawValue: raw) {
                    sources[key] = src
                }
            }
        }

        var estimationNotes: [String: String] = [:]
        if let rawNotes = json["estimation_notes"] as? [String: String] {
            estimationNotes = rawNotes
        }

        var quickAdjustments: [SmartFormQuickAdjustment] = []
        if let rawAdjustments = json["quick_adjustments"] as? [[String: Any]] {
            for item in rawAdjustments {
                guard let field = item["field"] as? String,
                      let label = item["label"] as? String,
                      let rawValue = item["value"]
                else { continue }
                quickAdjustments.append(
                    SmartFormQuickAdjustment(
                        field: field,
                        label: label,
                        value: holmValue(from: rawValue)
                    )
                )
            }
        }

        let decodedDiagnostics = (json["diagnostics"] as? [String]) ?? model.diagnostics
        let offline = (json["is_offline_fallback"] as? Bool) ?? model.isOfflineFallback

        return SmartFormFillOutput(
            fields: fields,
            sources: sources,
            estimationNotes: estimationNotes,
            quickAdjustments: quickAdjustments,
            diagnostics: decodedDiagnostics,
            isOfflineFallback: offline,
            strippedImagesNotice: strippedImagesNotice
        )
    }

    public static func encodeValuesJson(_ values: [String: HolmValue]) -> String {
        var obj: [String: Any] = [:]
        for (key, value) in values {
            switch value {
            case .null:
                obj[key] = NSNull()
            case let .bool(b):
                obj[key] = b
            case let .int(i):
                obj[key] = i
            case let .float(d):
                obj[key] = d
            case let .text(s):
                obj[key] = s
            case let .timestampMs(ms):
                obj[key] = ms
            }
        }
        guard let data = try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys]),
              let str = String(data: data, encoding: .utf8)
        else {
            return "{}"
        }
        return str
    }

    private static func holmValue(from raw: Any) -> HolmValue {
        if raw is NSNull { return .null }
        if let number = raw as? NSNumber {
            if CFGetTypeID(number) == CFBooleanGetTypeID() {
                return .bool(number.boolValue)
            }
            let doubleVal = number.doubleValue
            if doubleVal.rounded(.towardZero) == doubleVal,
               doubleVal >= Double(Int64.min),
               doubleVal <= Double(Int64.max),
               !String(describing: raw).contains(".")
            {
                return .int(number.int64Value)
            }
            return .float(doubleVal)
        }
        if let str = raw as? String {
            return .text(str)
        }
        if let data = try? JSONSerialization.data(withJSONObject: raw),
           let str = String(data: data, encoding: .utf8)
        {
            return .text(str)
        }
        return .text(String(describing: raw))
    }
}

// MARK: - Inline Mini-Widget & Deterministic Pin to Home (IR v1.0, zero WebView, zero base64)

public enum MiniWidgetKind: String, Sendable, Equatable, Hashable, Codable {
    case metricCard = "metric_card"
    case visualPlot = "visual_plot"
    case progressBar = "progress_bar"
}

public struct MiniWidgetPlotPoint: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { "\(x)#\(y)" }
    public let x: String
    public let y: Double
    public let label: String?

    public init(x: String, y: Double, label: String? = nil) {
        self.x = x
        self.y = y
        self.label = label
    }
}

public struct MiniWidgetMetricSnapshot: Sendable, Equatable, Hashable, Codable {
    public let label: String
    public let value: String
    public let subtitle: String?
    public let tone: SemanticTone

    public init(label: String, value: String, subtitle: String? = nil, tone: SemanticTone = .accent) {
        self.label = label
        self.value = value
        self.subtitle = subtitle
        self.tone = tone
    }
}

public struct MiniWidgetPlotSnapshot: Sendable, Equatable, Hashable, Codable {
    public let mark: String
    public let points: [MiniWidgetPlotPoint]
    public let referenceValue: Double?
    public let referenceLabel: String?
    public let yLabel: String?
    public let tone: SemanticTone

    public init(
        mark: String = "bar",
        points: [MiniWidgetPlotPoint],
        referenceValue: Double? = nil,
        referenceLabel: String? = nil,
        yLabel: String? = nil,
        tone: SemanticTone = .accent
    ) {
        self.mark = mark
        self.points = points
        self.referenceValue = referenceValue
        self.referenceLabel = referenceLabel
        self.yLabel = yLabel
        self.tone = tone
    }
}

public struct MiniWidgetProgressSnapshot: Sendable, Equatable, Hashable, Codable {
    public let label: String
    public let current: Double
    public let target: Double
    public let subtitle: String?
    public let tone: SemanticTone

    public var ratio: Double {
        guard target > 0, current.isFinite, target.isFinite else { return 0 }
        return min(max(current / target, 0), 1)
    }

    public init(
        label: String,
        current: Double,
        target: Double,
        subtitle: String? = nil,
        tone: SemanticTone = .accent
    ) {
        self.label = label
        self.current = current
        self.target = target
        self.subtitle = subtitle
        self.tone = tone
    }
}

/// Declarative inline mini-widget payload matching Rust `holm_agent_bridge::pin_widget::MiniWidgetPayload`.
/// Persisted in `agent_messages.ui_meta_json` (`< 65_536 B`, strictly zero base64 or `attachment_id`).
public struct MiniWidgetPayload: Sendable, Equatable, Hashable, Codable, Identifiable {
    public static let maxUiMetaBytes: Int = 65_536
    public static let maxRoutineWidgetBytes: Int = 8_192

    public var id: String { "\(targetIslandId)::\(widgetKind.rawValue)::\(title)" }
    public let widgetKind: MiniWidgetKind
    public let targetIslandId: String
    public let title: String
    public let suggestedQueryId: String?
    public let suggestedQueryJson: String?
    public let previewNodeJson: String
    public let pinNodeJson: String

    public init(
        widgetKind: MiniWidgetKind,
        targetIslandId: String,
        title: String,
        suggestedQueryId: String? = nil,
        suggestedQueryJson: String? = nil,
        previewNodeJson: String,
        pinNodeJson: String
    ) {
        self.widgetKind = widgetKind
        self.targetIslandId = targetIslandId
        self.title = title
        self.suggestedQueryId = suggestedQueryId
        self.suggestedQueryJson = suggestedQueryJson
        self.previewNodeJson = previewNodeJson
        self.pinNodeJson = pinNodeJson
    }

    enum CodingKeys: String, CodingKey {
        case widgetKind = "widget_kind"
        case targetIslandId = "target_island_id"
        case title
        case suggestedQueryId = "suggested_query_id"
        case suggestedQuery = "suggested_query"
        case previewNode = "preview_node"
        case pinNode = "pin_node"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        widgetKind = try container.decode(MiniWidgetKind.self, forKey: .widgetKind)
        targetIslandId = try container.decode(String.self, forKey: .targetIslandId)
        title = try container.decode(String.self, forKey: .title)
        suggestedQueryId = try container.decodeIfPresent(String.self, forKey: .suggestedQueryId)
        if let rawQuery = try container.decodeIfPresent(RawJsonValue.self, forKey: .suggestedQuery) {
            suggestedQueryJson = rawQuery.canonicalJsonString()
        } else {
            suggestedQueryJson = nil
        }
        let rawPreview = try container.decode(RawJsonValue.self, forKey: .previewNode)
        previewNodeJson = rawPreview.canonicalJsonString() ?? "{}"
        let rawPin = try container.decode(RawJsonValue.self, forKey: .pinNode)
        pinNodeJson = rawPin.canonicalJsonString() ?? "{}"
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(widgetKind, forKey: .widgetKind)
        try container.encode(targetIslandId, forKey: .targetIslandId)
        try container.encode(title, forKey: .title)
        try container.encodeIfPresent(suggestedQueryId, forKey: .suggestedQueryId)
        if let suggestedQueryJson, let raw = RawJsonValue.parse(suggestedQueryJson) {
            try container.encode(raw, forKey: .suggestedQuery)
        }
        try container.encode(RawJsonValue.parse(previewNodeJson) ?? .object([:]), forKey: .previewNode)
        try container.encode(RawJsonValue.parse(pinNodeJson) ?? .object([:]), forKey: .pinNode)
    }

    /// Strict safety validation: enforces UTF-8 byte cap and forbids base64, data URLs, and attachment IDs.
    public func isSafe(maxBytes: Int = MiniWidgetPayload.maxUiMetaBytes) -> Bool {
        guard !targetIslandId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              let encoded = canonicalJson()
        else {
            return false
        }
        return Self.isSafeJsonString(encoded, maxBytes: maxBytes)
    }

    public static func isSafeJsonString(_ json: String, maxBytes: Int = MiniWidgetPayload.maxUiMetaBytes) -> Bool {
        guard json.utf8.count < maxBytes else { return false }
        let lower = json.lowercased()
        if lower.contains("data:image/") || lower.contains(";base64,") || lower.contains("base64,") {
            return false
        }
        if lower.contains("\"attachment_id\"")
            || lower.contains("\"base_attachment_id\"")
            || lower.contains("\"cover_attachment_id\"")
        {
            return false
        }
        return true
    }

    public func canonicalJson() -> String? {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(self),
              let str = String(data: data, encoding: .utf8)
        else {
            return nil
        }
        return str
    }

    public static func decodeSafe(from json: String, maxBytes: Int = MiniWidgetPayload.maxUiMetaBytes) -> MiniWidgetPayload? {
        guard isSafeJsonString(json, maxBytes: maxBytes),
              let data = json.data(using: .utf8),
              let payload = try? JSONDecoder().decode(MiniWidgetPayload.self, from: data),
              payload.isSafe(maxBytes: maxBytes)
        else {
            return nil
        }
        return payload
    }

    /// Extracts scalar metric display data from `previewNodeJson` for zero-WebView rendering.
    public var metricSnapshot: MiniWidgetMetricSnapshot {
        let dict = Self.jsonDict(previewNodeJson) ?? [:]
        let label = (dict["label"] as? String) ?? title
        let value: String = {
            if let s = dict["value"] as? String, !s.isEmpty { return s }
            if let n = dict["value"] as? NSNumber {
                return Self.formatCompactNumber(n.doubleValue)
            }
            if let s = dict["display_value"] as? String, !s.isEmpty { return s }
            return "—"
        }()
        let subtitle = dict["subtitle"] as? String
        let tone = Self.parseTone(dict["tone"] as? String)
        return MiniWidgetMetricSnapshot(label: label, value: value, subtitle: subtitle, tone: tone)
    }

    /// Extracts scalar plot points from `previewNodeJson` for pure SwiftUI `Canvas` rendering.
    public var plotSnapshot: MiniWidgetPlotSnapshot {
        let dict = Self.jsonDict(previewNodeJson) ?? [:]
        let mark = (dict["mark"] as? String) ?? "bar"
        let yLabel = dict["y_label"] as? String
        let tone = Self.parseTone(dict["tone"] as? String)

        var points: [MiniWidgetPlotPoint] = []
        if let rawPoints = dict["points"] as? [[String: Any]] {
            for (idx, item) in rawPoints.prefix(32).enumerated() {
                let x = (item["x"] as? String)
                    ?? (item["label"] as? String)
                    ?? "\(idx + 1)"
                let y: Double = {
                    if let n = item["y"] as? NSNumber { return n.doubleValue }
                    if let n = item["value"] as? NSNumber { return n.doubleValue }
                    return 0
                }()
                guard y.isFinite else { continue }
                points.append(MiniWidgetPlotPoint(x: x, y: y, label: item["label"] as? String))
            }
        }

        var refValue: Double?
        var refLabel: String?
        if let refs = dict["reference_lines"] as? [[String: Any]], let first = refs.first {
            if let v = first["value"] as? NSNumber, v.doubleValue.isFinite {
                refValue = v.doubleValue
            }
            refLabel = first["label"] as? String
        }

        return MiniWidgetPlotSnapshot(
            mark: mark,
            points: points,
            referenceValue: refValue,
            referenceLabel: refLabel,
            yLabel: yLabel,
            tone: tone
        )
    }

    /// Extracts scalar progress bar state from `previewNodeJson`.
    public var progressSnapshot: MiniWidgetProgressSnapshot {
        let dict = Self.jsonDict(previewNodeJson) ?? [:]
        let label = (dict["label"] as? String) ?? title
        let current = (dict["current"] as? NSNumber)?.doubleValue
            ?? (dict["value"] as? NSNumber)?.doubleValue
            ?? 0
        let target = max(0, (dict["target"] as? NSNumber)?.doubleValue ?? 100)
        let subtitle = dict["subtitle"] as? String
        let tone = Self.parseTone(dict["tone"] as? String)
        return MiniWidgetProgressSnapshot(
            label: label,
            current: current.isFinite ? current : 0,
            target: target.isFinite ? target : 100,
            subtitle: subtitle,
            tone: tone
        )
    }

    /// Builds a scalar `MiniWidgetPayload` from an `aggregate_records` tool response JSON if numeric data exists.
    public static func fromAggregateResult(
        islandId: String,
        payloadJson: String,
        title: String? = nil,
        locale: String = "zh-Hans"
    ) -> MiniWidgetPayload? {
        guard !islandId.isEmpty,
              let dict = jsonDict(payloadJson)
        else {
            return nil
        }

        let isEn = locale.lowercased().hasPrefix("en")
        let metricName = (dict["metric"] as? String)
            ?? (dict["field"] as? String)
            ?? (dict["op"] as? String)
            ?? ""
        let resolvedTitle = title?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false
            ? title!
            : (metricName.isEmpty
                ? (isEn ? "Summary" : "汇总统计")
                : (isEn ? "\(metricName) Summary" : "\(metricName)汇总"))

        // Case 1: grouped buckets -> visual_plot
        if let buckets = dict["buckets"] as? [[String: Any]] ?? dict["groups"] as? [[String: Any]],
           !buckets.isEmpty
        {
            var points: [[String: Any]] = []
            for item in buckets.prefix(16) {
                let x = (item["key"] as? String)
                    ?? (item["label"] as? String)
                    ?? (item["bucket"] as? String)
                    ?? ""
                guard !x.isEmpty,
                      let v = (item["value"] as? NSNumber) ?? (item["count"] as? NSNumber),
                      v.doubleValue.isFinite
                else { continue }
                points.append(["x": x, "y": v.doubleValue])
            }
            if !points.isEmpty {
                let nodeId = "pin_plot_\(stableShortId(islandId + resolvedTitle))"
                let previewObj: [String: Any] = [
                    "id": nodeId,
                    "type": "visual_plot",
                    "mark": "bar",
                    "title": resolvedTitle,
                    "tone": "accent",
                    "data": "queries.summary",
                    "x": "key",
                    "y": "value",
                ]
                let pinObj: [String: Any] = [
                    "id": nodeId,
                    "type": "visual_plot",
                    "mark": "bar",
                    "title": resolvedTitle,
                    "tone": "accent",
                    "data": "queries.summary",
                    "x": "key",
                    "y": "value",
                ]
                guard let previewJson = serializeDict(previewObj),
                      let pinJson = serializeDict(pinObj)
                else { return nil }
                let payload = MiniWidgetPayload(
                    widgetKind: .visualPlot,
                    targetIslandId: islandId,
                    title: resolvedTitle,
                    previewNodeJson: previewJson,
                    pinNodeJson: pinJson
                )
                return payload.isSafe() ? payload : nil
            }
        }

        // Case 2: scalar aggregate value -> metric_card
        if let num = (dict["value"] as? NSNumber) ?? (dict["result"] as? NSNumber) ?? (dict["total"] as? NSNumber),
           num.doubleValue.isFinite
        {
            let formatted = formatCompactNumber(num.doubleValue)
            let count = (dict["count"] as? NSNumber)?.intValue
            let subtitle: String? = count.map { isEn ? "Based on \($0) records" : "基于 \($0) 条记录" }
            let nodeId = "pin_metric_\(stableShortId(islandId + resolvedTitle))"
            var previewObj: [String: Any] = [
                "id": nodeId,
                "type": "metric_card",
                "label": resolvedTitle,
                "value": formatted,
                "tone": "accent",
            ]
            if let subtitle { previewObj["subtitle"] = subtitle }
            var pinObj: [String: Any] = [
                "id": nodeId,
                "type": "metric_card",
                "label": resolvedTitle,
                "value": formatted,
                "tone": "accent",
            ]
            if let subtitle { pinObj["subtitle"] = subtitle }
            guard let previewJson = serializeDict(previewObj),
                  let pinJson = serializeDict(pinObj)
            else { return nil }
            let payload = MiniWidgetPayload(
                widgetKind: .metricCard,
                targetIslandId: islandId,
                title: resolvedTitle,
                previewNodeJson: previewJson,
                pinNodeJson: pinJson
            )
            return payload.isSafe() ? payload : nil
        }

        return nil
    }

    private static func jsonDict(_ raw: String) -> [String: Any]? {
        guard let data = raw.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return nil }
        return obj
    }

    private static func serializeDict(_ dict: [String: Any]) -> String? {
        guard let data = try? JSONSerialization.data(withJSONObject: dict, options: [.sortedKeys]),
              let str = String(data: data, encoding: .utf8)
        else { return nil }
        return str
    }

    private static func parseTone(_ raw: String?) -> SemanticTone {
        switch raw?.lowercased() {
        case "positive": return .positive
        case "warning": return .warning
        case "danger", "critical": return .critical
        case "neutral": return .neutral
        default: return .accent
        }
    }

    static func formatCompactNumber(_ value: Double) -> String {
        guard value.isFinite else { return "—" }
        if value.rounded() == value && abs(value) < 1_000_000_000 {
            return String(Int64(value))
        }
        return String(format: "%.1f", value)
    }

    static func stableShortId(_ seed: String) -> String {
        var hash: UInt64 = 14_695_981_039_346_656_037
        for byte in seed.utf8 {
            hash ^= UInt64(byte)
            hash &*= 1_099_511_628_211
        }
        return String(format: "%08x", UInt32(truncatingIfNeeded: hash))
    }
}

/// Deterministic patch bundle error for Pin-to-Home preparation.
public enum MiniWidgetPinError: Error, LocalizedError, Sendable, Equatable {
    case unsafePayload
    case islandMismatch(expected: String, actual: String)
    case encodingFailed

    public var errorDescription: String? {
        switch self {
        case .unsafePayload:
            return HolmKitL10n.isEnglish()
                ? "This card could not be prepared for pinning right now."
                : "这张卡片暂时无法钉到首页，请换一个问答重试。"
        case .islandMismatch:
            return HolmKitL10n.isEnglish()
                ? "Please switch to the matching island before pinning this card."
                : "请先切换到对应的小岛，再将这张卡片钉到首页。"
        case .encodingFailed:
            return HolmKitL10n.isEnglish()
                ? "Could not prepare the home page preview."
                : "暂时无法生成首页预览，请稍后再试。"
        }
    }
}

/// Deterministic sandbox preview output generated by `preparePinMiniWidget`.
/// Always uses `ui.insert_node` (`PatchOp::UiInsertNode`) — never `UiAddNode` — and zero silent writes.
public struct PinMiniWidgetSandboxPreview: Sendable, Equatable {
    public let previewId: String
    public let islandId: String
    public let summary: String
    public let patchBundleJson: String
    public let operationNames: [String]

    public init(
        previewId: String,
        islandId: String,
        summary: String,
        patchBundleJson: String,
        operationNames: [String]
    ) {
        self.previewId = previewId
        self.islandId = islandId
        self.summary = summary
        self.patchBundleJson = patchBundleJson
        self.operationNames = operationNames
    }

    public func asAgentPreviewProposal() -> AgentPreviewProposal {
        AgentPreviewProposal(
            previewId: previewId,
            toolName: "pin_mini_widget",
            kind: .patch,
            islandId: islandId,
            summary: summary,
            payloadJson: patchBundleJson
        )
    }
}

/// Deterministic builder matching Rust `holm_agent_bridge::pin_widget::prepare_pin_mini_widget`.
public enum MiniWidgetPinBuilder {
    public static func preparePinMiniWidget(
        islandId: String,
        payload: MiniWidgetPayload,
        locale: String = "zh-Hans"
    ) throws -> PinMiniWidgetSandboxPreview {
        let trimmedIsland = islandId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedIsland.isEmpty, payload.isSafe() else {
            throw MiniWidgetPinError.unsafePayload
        }
        guard payload.targetIslandId == trimmedIsland else {
            throw MiniWidgetPinError.islandMismatch(
                expected: payload.targetIslandId,
                actual: trimmedIsland
            )
        }
        guard let pinNodeData = payload.pinNodeJson.data(using: .utf8),
              let pinNodeObj = try? JSONSerialization.jsonObject(with: pinNodeData) as? [String: Any]
        else {
            throw MiniWidgetPinError.encodingFailed
        }

        var ops: [[String: Any]] = []
        var opNames: [String] = []

        if let queryId = payload.suggestedQueryId,
           !queryId.isEmpty,
           let queryJson = payload.suggestedQueryJson,
           let queryData = queryJson.data(using: .utf8),
           let queryObj = try? JSONSerialization.jsonObject(with: queryData) as? [String: Any]
        {
            ops.append([
                "op": "query.upsert",
                "query_id": queryId,
                "spec": queryObj,
            ])
            opNames.append("query.upsert")
        }

        ops.append([
            "op": "ui.insert_node",
            "view_id": "home",
            "parent_id": "home",
            "anchor": ["position": "append"],
            "node": pinNodeObj,
        ])
        opNames.append("ui.insert_node")

        let isEn = locale.lowercased().hasPrefix("en")
        let summary = isEn
            ? "Pin “\(payload.title)” to the top of this island's home page. You can roll back anytime."
            : "将「\(payload.title)」钉到首页顶部，确认后生效，可随时撤回。"

        let previewId = "pin_\(MiniWidgetPayload.stableShortId("\(trimmedIsland)::\(payload.title)::\(payload.pinNodeJson)"))"
        let bundleObj: [String: Any] = [
            "preview_id": previewId,
            "island_id": trimmedIsland,
            "summary": summary,
            "patch_bundle": [
                "summary": summary,
                "ops": ops,
            ],
        ]

        guard let bundleData = try? JSONSerialization.data(withJSONObject: bundleObj, options: [.sortedKeys]),
              let bundleJson = String(data: bundleData, encoding: .utf8),
              MiniWidgetPayload.isSafeJsonString(bundleJson)
        else {
            throw MiniWidgetPinError.encodingFailed
        }

        return PinMiniWidgetSandboxPreview(
            previewId: previewId,
            islandId: trimmedIsland,
            summary: summary,
            patchBundleJson: bundleJson,
            operationNames: opNames
        )
    }
}

/// Lightweight JSON container allowing `MiniWidgetPayload` to round-trip arbitrary IR subtrees cleanly.
public enum RawJsonValue: Sendable, Equatable, Hashable, Codable {
    case null
    case bool(Bool)
    case int(Int64)
    case double(Double)
    case string(String)
    case array([RawJsonValue])
    case object([String: RawJsonValue])

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let b = try? container.decode(Bool.self) {
            self = .bool(b)
        } else if let i = try? container.decode(Int64.self) {
            self = .int(i)
        } else if let d = try? container.decode(Double.self) {
            self = .double(d)
        } else if let s = try? container.decode(String.self) {
            self = .string(s)
        } else if let arr = try? container.decode([RawJsonValue].self) {
            self = .array(arr)
        } else if let obj = try? container.decode([String: RawJsonValue].self) {
            self = .object(obj)
        } else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "Unsupported JSON value")
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .null: try container.encodeNil()
        case let .bool(b): try container.encode(b)
        case let .int(i): try container.encode(i)
        case let .double(d): try container.encode(d)
        case let .string(s): try container.encode(s)
        case let .array(arr): try container.encode(arr)
        case let .object(obj): try container.encode(obj)
        }
    }

    public func canonicalJsonString() -> String? {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(self),
              let str = String(data: data, encoding: .utf8)
        else { return nil }
        return str
    }

    public static func parse(_ json: String) -> RawJsonValue? {
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(RawJsonValue.self, from: data)
    }
}

// MARK: - Safe Persisted UI Metadata (Strictly Zero Raw Bytes / Base64)

public struct AgentUiMeta: Sendable, Equatable, Codable {
    public let attachmentIds: [String]?
    public let previewId: String?
    public let undoToken: String?
    public let routedIslandId: String?
    public let focusedNodeId: String?
    public let focusedRecordId: String?
    public let kind: String?
    public let miniWidget: MiniWidgetPayload?
    public let writeAction: PersistedWriteActionMeta?

    public init(
        attachmentIds: [String]? = nil,
        previewId: String? = nil,
        undoToken: String? = nil,
        routedIslandId: String? = nil,
        focusedNodeId: String? = nil,
        focusedRecordId: String? = nil,
        kind: String? = nil,
        miniWidget: MiniWidgetPayload? = nil,
        writeAction: PersistedWriteActionMeta? = nil
    ) {
        let validIds = attachmentIds?.filter { LocalMediaProcessor.isValidAttachmentId($0) }
        self.attachmentIds = (validIds?.isEmpty == false) ? validIds : nil
        self.previewId = previewId
        self.undoToken = undoToken
        self.routedIslandId = routedIslandId
        self.focusedNodeId = focusedNodeId
        self.focusedRecordId = focusedRecordId
        self.kind = kind
        self.miniWidget = (miniWidget?.isSafe() == true) ? miniWidget : nil
        self.writeAction = writeAction
    }

    enum CodingKeys: String, CodingKey {
        case attachmentIds
        case previewId
        case undoToken
        case routedIslandId
        case focusedNodeId
        case focusedRecordId
        case kind
        case miniWidget = "mini_widget"
        case writeAction = "write_action"
    }

    enum LegacyCodingKeys: String, CodingKey {
        case miniWidget
        case writeAction
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let legacy = try decoder.container(keyedBy: LegacyCodingKeys.self)
        attachmentIds = try c.decodeIfPresent([String].self, forKey: .attachmentIds)
        previewId = try c.decodeIfPresent(String.self, forKey: .previewId)
        undoToken = try c.decodeIfPresent(String.self, forKey: .undoToken)
        routedIslandId = try c.decodeIfPresent(String.self, forKey: .routedIslandId)
        focusedNodeId = try c.decodeIfPresent(String.self, forKey: .focusedNodeId)
        focusedRecordId = try c.decodeIfPresent(String.self, forKey: .focusedRecordId)
        kind = try c.decodeIfPresent(String.self, forKey: .kind)
        miniWidget = try c.decodeIfPresent(MiniWidgetPayload.self, forKey: .miniWidget)
            ?? legacy.decodeIfPresent(MiniWidgetPayload.self, forKey: .miniWidget)
        writeAction = try c.decodeIfPresent(PersistedWriteActionMeta.self, forKey: .writeAction)
            ?? legacy.decodeIfPresent(PersistedWriteActionMeta.self, forKey: .writeAction)
    }

    /// Serializes only safe reference metadata; guarantees `< 65_536 B`, zero base64 or `data:` image URLs.
    public func sanitizedJson() -> String? {
        guard attachmentIds != nil
            || previewId != nil
            || undoToken != nil
            || routedIslandId != nil
            || focusedNodeId != nil
            || focusedRecordId != nil
            || kind != nil
            || miniWidget != nil
            || writeAction != nil
        else {
            return nil
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(self),
              data.count < MiniWidgetPayload.maxUiMetaBytes,
              let str = String(data: data, encoding: .utf8)
        else {
            return nil
        }
        let lower = str.lowercased()
        if lower.contains("data:image") || lower.contains("base64,") {
            return nil
        }
        return str
    }

    /// Non-destructive JSON Object key-value merger (Design v2 §2.3.2 & P2-4):
    /// preserves existing keys (such as `"mini_widget"`) while writing/updating `"write_action"`
    /// (never persisting `undo_token` or attachment bytes) and gracefully handling `nil`/non-object input.
    public static func mergingJson(
        existing: String?,
        writeAction: PersistedWriteActionMeta? = nil,
        miniWidget: MiniWidgetPayload? = nil
    ) -> String? {
        var root: [String: Any] = [:]
        if let existing,
           existing.utf8.count < MiniWidgetPayload.maxUiMetaBytes,
           let data = existing.data(using: .utf8),
           let parsed = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        {
            root = parsed
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        if let miniWidget, miniWidget.isSafe(),
           let widgetData = try? encoder.encode(miniWidget),
           let widgetObj = try? JSONSerialization.jsonObject(with: widgetData)
        {
            root["mini_widget"] = widgetObj
        }
        if let writeAction,
           let actionData = try? encoder.encode(writeAction),
           let actionObj = try? JSONSerialization.jsonObject(with: actionData)
        {
            root["write_action"] = actionObj
        }
        // Explicitly strip any ephemeral undo_token before persisting.
        root.removeValue(forKey: "undo_token")
        guard !root.isEmpty,
              let outData = try? JSONSerialization.data(withJSONObject: root, options: [.sortedKeys]),
              outData.count < MiniWidgetPayload.maxUiMetaBytes,
              let outStr = String(data: outData, encoding: .utf8)
        else {
            return nil
        }
        let lower = outStr.lowercased()
        if lower.contains("data:image") || lower.contains("base64,") {
            return nil
        }
        return outStr
    }

    public static func decode(from json: String?) -> AgentUiMeta? {
        guard let json,
              json.utf8.count < MiniWidgetPayload.maxUiMetaBytes,
              let data = json.data(using: .utf8)
        else {
            return nil
        }
        return try? JSONDecoder().decode(AgentUiMeta.self, from: data)
    }
}
