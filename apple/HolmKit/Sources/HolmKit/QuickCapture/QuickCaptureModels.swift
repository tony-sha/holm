import Foundation

// MARK: - Quick Capture Core Models (Mirror crates/holm-ffi/src/quick_capture.rs)

/// Shared QuickCapture / Talk constants enforcing v0.4.0 & v0.5.0 UX invariants.
public enum QuickCaptureConstants {
    /// Unified undo toast duration for quick-capture saves across Apple & Android (4.0s).
    public static let undoToastDuration: Duration = .seconds(4.0)
    /// Unified undo toast duration for deterministic layout tweaks (5.0s).
    public static let layoutUndoToastDuration: Duration = .seconds(5.0)
    /// Default timeout before Apple Foundation Models falls back to the deterministic Rust engine.
    public static let defaultOnDeviceAiTimeout: Duration = .milliseconds(1500)
    /// Debounce interval for live preview parsing while typing (IME-safe).
    public static let previewDebounceDuration: Duration = .milliseconds(120)
    /// Maximum Unicode characters sent for quick-capture parsing.
    public static let maxInputCharacters: Int = 1024
    /// Confidence threshold below which the UI gently recommends reviewing fields before saving.
    public static let lowConfidenceThreshold: Double = 0.65
    /// Talk intent confidence threshold below which dual-choice capsules appear instead of direct submit.
    public static let ambiguousIntentThreshold: Double = 0.62
}

/// Origin of a quick-capture field draft.
public enum QuickCaptureSource: String, Sendable, Equatable, Hashable, Codable {
    case deterministic
    case onDeviceAi = "on_device_ai"

    public func badgeTitle(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        switch self {
        case .deterministic:
            return isEnglish ? "Instant Offline" : "离线秒析"
        case .onDeviceAi:
            return isEnglish ? "On-Device AI" : "本机智能"
        }
    }
}

/// Explanation for a single field extracted from natural-language input.
public struct QuickCaptureTokenMatch: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { "\(field)#\(matchedText)" }
    public let field: String
    public let matchedText: String
    public let unitHint: String?
    public let confidence: Double

    public init(
        field: String,
        matchedText: String,
        unitHint: String? = nil,
        confidence: Double
    ) {
        self.field = field
        self.matchedText = matchedText
        self.unitHint = unitHint
        self.confidence = confidence
    }
}

/// Structured draft extracted from a single line of Chinese or English text.
public struct QuickCaptureDraft: Sendable, Equatable {
    public let entity: String
    public let rawInput: String
    public let fields: [String: HolmValue]
    public let fieldLabels: [String: String]
    public let fieldLabelsEn: [String: String]
    public let matchedTokens: [QuickCaptureTokenMatch]
    public let confidence: Double
    public let missingRequired: [String]
    public let warnings: [String]
    public let source: QuickCaptureSource
    public let latencyUs: UInt64

    public init(
        entity: String,
        rawInput: String,
        fields: [String: HolmValue],
        fieldLabels: [String: String] = [:],
        fieldLabelsEn: [String: String] = [:],
        matchedTokens: [QuickCaptureTokenMatch] = [],
        confidence: Double,
        missingRequired: [String] = [],
        warnings: [String] = [],
        source: QuickCaptureSource = .deterministic,
        latencyUs: UInt64 = 0
    ) {
        self.entity = entity
        self.rawInput = rawInput
        self.fields = fields
        self.fieldLabels = fieldLabels
        self.fieldLabelsEn = fieldLabelsEn
        self.matchedTokens = matchedTokens
        self.confidence = confidence
        self.missingRequired = missingRequired
        self.warnings = warnings
        self.source = source
        self.latencyUs = latencyUs
    }

    public var isReadyToSave: Bool {
        missingRequired.isEmpty && !fields.isEmpty
    }

    public var isLowConfidence: Bool {
        confidence < QuickCaptureConstants.lowConfidenceThreshold
    }
}

/// Validation outcome returned by the Rust `validate_quick_capture_draft` FFI contract.
public struct QuickCaptureValidationResult: Sendable, Equatable {
    public let entity: String
    public let valid: Bool
    public let sanitizedFields: [String: HolmValue]
    public let fieldErrors: [String: String]
    public let missingRequired: [String]
    public let defaultedFields: [String]

    public init(
        entity: String,
        valid: Bool,
        sanitizedFields: [String: HolmValue],
        fieldErrors: [String: String] = [:],
        missingRequired: [String] = [],
        defaultedFields: [String] = []
    ) {
        self.entity = entity
        self.valid = valid
        self.sanitizedFields = sanitizedFields
        self.fieldErrors = fieldErrors
        self.missingRequired = missingRequired
        self.defaultedFields = defaultedFields
    }
}

/// Memory category mirroring `FfiOfflineMemoryCategory`.
public enum OfflineMemoryCategory: String, Sendable, Equatable, Hashable, Codable {
    case styleLayout = "style_layout"
    case unitThreshold = "unit_threshold"
    case favoriteInstruction = "favorite_instruction"
}

/// Read-only preference suggestion mined on-device from recent records.
/// Never persisted without explicit user confirmation.
public struct OfflineMemoryCandidate: Sendable, Equatable, Identifiable {
    public var id: String { keySlug }
    public let category: OfflineMemoryCategory
    public let keySlug: String
    public let contentZh: String
    public let contentEn: String
    public let reasonZh: String
    public let reasonEn: String
    public let evidenceCount: UInt32
    public let confidence: Double

    public init(
        category: OfflineMemoryCategory,
        keySlug: String,
        contentZh: String,
        contentEn: String,
        reasonZh: String,
        reasonEn: String,
        evidenceCount: UInt32,
        confidence: Double
    ) {
        self.category = category
        self.keySlug = keySlug
        self.contentZh = contentZh
        self.contentEn = contentEn
        self.reasonZh = reasonZh
        self.reasonEn = reasonEn
        self.evidenceCount = evidenceCount
        self.confidence = confidence
    }

    public func localizedContent(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        isEnglish ? contentEn : contentZh
    }

    public func localizedReason(isEnglish: Bool = HolmKitL10n.isEnglish()) -> String {
        isEnglish ? reasonEn : reasonZh
    }
}

/// Minimal field description shared with on-device Foundation Models prompts (zero real records).
public struct QuickCaptureFieldHint: Sendable, Equatable, Hashable {
    public let name: String
    public let typeName: String
    public let required: Bool
    public let enumValues: [String]
    public let displayLabel: String?

    public init(
        name: String,
        typeName: String,
        required: Bool,
        enumValues: [String] = [],
        displayLabel: String? = nil
    ) {
        self.name = name
        self.typeName = typeName
        self.required = required
        self.enumValues = enumValues
        self.displayLabel = displayLabel
    }
}

/// Plain-language undo toast descriptor handed to `IslandStore.showToast` after saving a quick capture.
public struct QuickCaptureUndoToastRequest: Sendable, Equatable {
    public let message: String
    public let actionLabel: String
    public let duration: Duration

    public init(
        message: String,
        actionLabel: String,
        duration: Duration = QuickCaptureConstants.undoToastDuration
    ) {
        self.message = message
        self.actionLabel = actionLabel
        self.duration = duration
    }

    public static func saved(
        summary: String,
        isEnglish: Bool = HolmKitL10n.isEnglish()
    ) -> QuickCaptureUndoToastRequest {
        let message = isEnglish ? "Saved · \(summary)" : "已记录 · \(summary)"
        let undoLabel = isEnglish ? "Undo" : "撤回"
        return QuickCaptureUndoToastRequest(
            message: message,
            actionLabel: undoLabel,
            duration: QuickCaptureConstants.undoToastDuration
        )
    }
}

/// Clean seam decoupling QuickCapture UI & `OnDeviceLightAiProvider` from `HolmEngineClient`
/// until Integrator wires the generated UniFFI bindings.
public protocol QuickCaptureEngineProtocol: Sendable {
    func parseQuickCapture(
        islandId: String,
        entity: String,
        inputText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureDraft

    func validateQuickCaptureDraft(
        islandId: String,
        entity: String,
        draftFields: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureValidationResult
}

/// Bilingual plain-language UI copy (zero technical jargon).
public enum QuickCaptureCopy {
    public static func placeholder(isEnglish: Bool) -> String {
        isEnglish
            ? "Quick log, e.g. P0 Verify cask binary or Eval run 64ms"
            : "快速记一条，如：P0 核验安装包 或 压测 P95 64ms"
    }

    /// Generates an example placeholder tailored to the active island's fields and name.
    public static func placeholder(
        for fieldHints: [QuickCaptureFieldHint],
        islandName: String? = nil,
        isEnglish: Bool
    ) -> String {
        let keys = Set(fieldHints.map { $0.name.lowercased() })
        let title = (islandName ?? "").lowercased()
        if keys.contains("mg") || keys.contains("caffeine_mg") || keys.contains("drink") || title.contains("咖啡") || title.contains("caffeine") {
            return isEnglish
                ? "Quick log, e.g. Iced latte 120mg"
                : "快速记一笔，如：冰美式 120mg"
        }
        if keys.contains("amount") || keys.contains("price") || keys.contains("cost") || title.contains("记账") || title.contains("ledger") || title.contains("budget") {
            return isEnglish
                ? "Quick log, e.g. Lunch $12 food"
                : "快速记一笔，如：午餐 38 元 餐饮"
        }
        if keys.contains("habit") || keys.contains("duration_min") || keys.contains("distance_km") || title.contains("健身") || title.contains("习惯") || title.contains("habit") || title.contains("fitness") {
            return isEnglish
                ? "Quick log, e.g. Strength training 30 min"
                : "快速记一笔，如：力量训练 30 分钟"
        }
        if keys.contains("pages") || keys.contains("book") || title.contains("读书") || title.contains("reading") {
            return isEnglish
                ? "Quick log, e.g. Dune 40 pages 5 stars"
                : "快速记一笔，如：三体 40 页 5 分"
        }
        if !fieldHints.isEmpty {
            let sampleLabels = fieldHints
                .filter { hint in
                    let k = hint.name.lowercased()
                    return !k.hasSuffix("_at") && k != "date" && k != "photo" && k != "cover" && k != "image"
                }
                .prefix(3)
                .map { hint in
                    let lbl = hint.displayLabel?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    return lbl.isEmpty ? friendlyFieldLabel(hint.name, isEnglish: isEnglish) : lbl
                }
            if !sampleLabels.isEmpty {
                let joined = sampleLabels.joined(separator: isEnglish ? ", " : "、")
                return isEnglish
                    ? "Quick log, e.g. \(joined)"
                    : "快速记一笔，如：\(joined)"
            }
        }
        return placeholder(isEnglish: isEnglish)
    }

    /// Friendly localized fallback dictionary ensuring raw snake_case keys are never displayed.
    public static func friendlyFieldLabel(_ key: String, isEnglish: Bool) -> String {
        switch key.lowercased() {
        case "checked_at", "checkin_at": return isEnglish ? "Check-in Time" : "打卡时间"
        case "spent_at", "paid_at": return isEnglish ? "Spent At" : "消费时间"
        case "taken_at", "drank_at": return isEnglish ? "Time" : "饮用时间"
        case "logged_at", "recorded_at", "created_at", "updated_at", "date", "day":
            return isEnglish ? "Time" : "时间"
        case "duration_min", "duration_minutes", "minutes", "duration":
            return isEnglish ? "Duration (min)" : "时长(分钟)"
        case "amount", "price", "cost", "fee", "money", "total":
            return isEnglish ? "Amount" : "金额"
        case "mg", "caffeine_mg": return isEnglish ? "Caffeine (mg)" : "咖啡因(mg)"
        case "ml", "volume_ml", "size_ml": return isEnglish ? "Volume (ml)" : "容量(ml)"
        case "habit": return isEnglish ? "Habit" : "习惯"
        case "drink": return isEnglish ? "Drink" : "饮品"
        case "title", "item", "activity": return isEnglish ? "Title" : "标题"
        case "name": return isEnglish ? "Name" : "名称"
        case "category": return isEnglish ? "Category" : "分类"
        case "kind", "type": return isEnglish ? "Type" : "类型"
        case "status", "state": return isEnglish ? "Status" : "状态"
        case "rating", "stars": return isEnglish ? "Rating" : "评分"
        case "mood_score": return isEnglish ? "Mood" : "心情分"
        case "progress": return isEnglish ? "Progress" : "进度"
        case "pages", "page": return isEnglish ? "Pages" : "页数"
        case "distance_km", "km": return isEnglish ? "Distance (km)" : "距离(km)"
        case "note", "notes", "memo", "remark": return isEnglish ? "Note" : "备注"
        default:
            if isEnglish && key.contains("_") && !key.contains(" ") {
                return key
                    .split(separator: "_")
                    .map { part in
                        guard let first = part.first else { return "" }
                        return String(first).uppercased() + part.dropFirst().lowercased()
                    }
                    .joined(separator: " ")
            }
            return key.replacingOccurrences(of: "_", with: " ")
        }
    }

    /// Detects a likely better-matching local island when the input looks out of place.
    public static func suggestAlternativeIsland(
        input: String,
        currentIslandId: String,
        warnings: [String],
        islands: [IslandSummary]
    ) -> IslandSummary? {
        let lower = input.lowercased()
        let moneyOrDining = ["火锅", "烧烤", "午饭", "午餐", "晚饭", "晚餐", "早饭", "早餐", "夜宵", "外卖", "元", "块", "¥", "$", "rmb", "cny", "usd", "lunch", "dinner", "hotpot", "spent", "paid"]
        let isMoneyHint = moneyOrDining.contains { lower.contains($0) }
            || warnings.contains { $0.contains("餐饮") || $0.contains("消费") }
        guard isMoneyHint else { return nil }
        return islands.first { island in
            guard island.islandId != currentIslandId else { return false }
            let hay = "\(island.islandId) \(island.name) \(island.description ?? "")".lowercased()
            return hay.contains("记账") || hay.contains("账本") || hay.contains("budget") || hay.contains("ledger") || hay.contains("expense") || hay.contains("finance")
        }
    }

    public static func saveButton(isEnglish: Bool) -> String {
        isEnglish ? "Save" : "记下"
    }

    public static func missingHint(fields: [String], isEnglish: Bool) -> String {
        let joined = fields.joined(separator: isEnglish ? ", " : "、")
        return isEnglish ? "Still needs: \(joined)" : "还差必填项：\(joined)"
    }

    public static func lowConfidenceHint(isEnglish: Bool) -> String {
        isEnglish ? "Please double-check before saving" : "识别不太确定，建议确认后保存"
    }

    public static func offlineBadge(isEnglish: Bool) -> String {
        isEnglish ? "0 Key · Offline" : "零密钥 · 离线"
    }

    public static func editFullForm(isEnglish: Bool) -> String {
        isEnglish ? "Review in Form" : "去表单细改"
    }
}

// MARK: - v0.5.0 Talk to Your Island (Log · Ask · Shape)

/// Refined engine protocol exposing v0.5.0 Talk classification and local QA without breaking
/// existing `QuickCaptureEngineProtocol` conformances.
public protocol TalkEngineProtocol: QuickCaptureEngineProtocol {
    func classifyTalkIntent(
        islandId: String,
        rawInput: String,
        lockedMode: TalkMode?
    ) async throws -> TalkIntentResult

    func answerLocalDataQuestion(
        islandId: String,
        rawQuestion: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> LocalQaAnswer
}

extension HolmEngineService: TalkEngineProtocol {}

/// Strictly sanitized aggregate payload permitted to leave device only when the user
/// explicitly triggers "润色回答" / "Polish Answer".
/// Contains zero raw notes, record bodies, `_id`, or 64-hex attachment IDs.
public struct TalkPolishPayload: Sendable, Equatable, Codable {
    public let metricSummary: String
    public let timeWindowLabel: String
    public let matchedCount: UInt32
    public let primaryValue: Double?
    public let unit: String?
    public let breakdown: [QaBreakdownItem]
    public let locale: String

    enum CodingKeys: String, CodingKey {
        case metricSummary = "metric_summary"
        case timeWindowLabel = "time_window_label"
        case matchedCount = "matched_count"
        case primaryValue = "primary_value"
        case unit
        case breakdown
        case locale
    }

    public init(
        metricSummary: String,
        timeWindowLabel: String,
        matchedCount: UInt32,
        primaryValue: Double?,
        unit: String?,
        breakdown: [QaBreakdownItem],
        locale: String
    ) {
        self.metricSummary = metricSummary
        self.timeWindowLabel = timeWindowLabel
        self.matchedCount = matchedCount
        self.primaryValue = primaryValue
        self.unit = unit
        self.breakdown = breakdown
        self.locale = locale
    }

    public static func sanitized(from answer: LocalQaAnswer, isEnglish: Bool) -> TalkPolishPayload {
        let safePrimary = answer.primaryValue.flatMap { $0.isFinite ? $0 : nil }
        let safeUnit = answer.unit.flatMap { sanitizeToken($0) }
        let safeBreakdown: [QaBreakdownItem] = answer.breakdown.prefix(5).compactMap { item in
            guard item.value.isFinite, let label = sanitizeToken(item.label) else {
                return nil
            }
            return QaBreakdownItem(label: label, value: item.value, count: item.count)
        }
        return TalkPolishPayload(
            metricSummary: sanitizeToken(answer.sourceQuerySummary) ?? (isEnglish ? "Local summary" : "本机统计"),
            timeWindowLabel: sanitizeToken(answer.timeWindowLabel) ?? (isEnglish ? "All time" : "全部时间"),
            matchedCount: answer.matchedCount,
            primaryValue: safePrimary,
            unit: safeUnit,
            breakdown: safeBreakdown,
            locale: isEnglish ? "en" : "zh-Hans"
        )
    }

    public func jsonString() -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(self),
              let string = String(data: data, encoding: .utf8) else {
            return "{}"
        }
        return string
    }

    static func sanitizeToken(_ raw: String) -> String? {
        let cleaned = raw
            .replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleaned.isEmpty else { return nil }
        if cleaned.contains("_id") || contains64HexToken(cleaned) {
            return nil
        }
        return String(cleaned.prefix(24))
    }

    static func contains64HexToken(_ text: String) -> Bool {
        var run = 0
        for scalar in text.unicodeScalars {
            let v = scalar.value
            let isHex = (v >= 48 && v <= 57) || (v >= 65 && v <= 70) || (v >= 97 && v <= 102)
            if isHex {
                run += 1
                if run >= 64 { return true }
            } else {
                run = 0
            }
        }
        return false
    }
}

/// Pure helpers for Talk mode locking and safety checks (directly unit-testable).
public enum TalkIntentGuards {
    /// Returns `true` when submitting `input` under `result` must NOT write directly to storage.
    public static func blocksDirectWrite(result: TalkIntentResult) -> Bool {
        if result.mode != .log {
            return true
        }
        if !result.locked && result.confidence == .ambiguous {
            return true
        }
        return false
    }

    /// Returns `true` when the dual-choice capsule should be surfaced instead of auto-executing.
    public static func shouldShowAmbiguousChoices(result: TalkIntentResult) -> Bool {
        !result.locked && (result.confidence == .ambiguous || result.score < QuickCaptureConstants.ambiguousIntentThreshold)
    }

    /// Computes next locked mode when user taps one of the `[ 记 | 问 | 塑 ]` chips.
    public static func toggledLock(current: TalkMode?, tapped: TalkMode) -> TalkMode? {
        current == tapped ? nil : tapped
    }

    /// Guards against committing a stale debounced LOG draft after the input changed (Review-P1-1).
    public static func canCommitLogDraft(
        draftRawInput: String?,
        submittedText: String,
        latestIntent: TalkIntentResult?
    ) -> Bool {
        let trimmed = submittedText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty,
              draftRawInput?.trimmingCharacters(in: .whitespacesAndNewlines) == trimmed else {
            return false
        }
        if let latestIntent, blocksDirectWrite(result: latestIntent) {
            return false
        }
        return true
    }

    /// Fail-closed fallback when `classifyTalkIntent` throws: never returns `.log` (P1-2).
    public static func safeFallbackIntentOnError() -> TalkIntentResult {
        TalkIntentResult(
            mode: .ask,
            confidence: .ambiguous,
            score: 0.0,
            reasonZh: "暂时无法识别意图，已安全暂停写入，请手动选择「记一笔」或「仅统计查询」。",
            reasonEn: "Could not confirm your intent right now — nothing was saved. Please pick Log or Ask.",
            locked: false
        )
    }
}

/// Plain-language bilingual UI copy for the unified Talk entry bar (zero technical jargon).
public enum TalkCopy {
    public static func chipTitle(_ mode: TalkMode, isEnglish: Bool) -> String {
        switch mode {
        case .log: return isEnglish ? "Log" : "记"
        case .ask: return isEnglish ? "Ask" : "问"
        case .shape: return isEnglish ? "Shape" : "塑"
        }
    }

    public static func placeholder(
        lockedMode: TalkMode?,
        fieldHints: [QuickCaptureFieldHint],
        islandName: String?,
        isEnglish: Bool
    ) -> String {
        switch lockedMode {
        case .ask:
            return isEnglish
                ? "Ask this workspace, e.g. Which P0 tasks are still queued?"
                : "问问当前工作台，如：还有哪些 P0 任务待处理？"
        case .shape:
            return isEnglish
                ? "Shape this island, e.g. Add a pie chart"
                : "调整小岛，如：加一个饼图或换成复古掌机主题"
        case .log:
            return QuickCaptureCopy.placeholder(for: fieldHints, islandName: islandName, isEnglish: isEnglish)
        case nil:
            return isEnglish
                ? "Say anything: \"P0 Fix diff line numbers\" / \"Show P95 trend\" / \"Add a log stream\""
                : "输入一句话：如「P0 修分栏行号」/「看最近 P95 趋势」/「加一个日志流面板」"
        }
    }

    public static func submitTitle(mode: TalkMode, isEnglish: Bool) -> String {
        switch mode {
        case .log: return QuickCaptureCopy.saveButton(isEnglish: isEnglish)
        case .ask: return isEnglish ? "Ask" : "查统计"
        case .shape: return isEnglish ? "Preview" : "实时预览"
        }
    }

    public static func saveAsRecordChoice(isEnglish: Bool) -> String {
        isEnglish ? "Save as Entry" : "作为记录保存"
    }

    public static func queryOnlyChoice(isEnglish: Bool) -> String {
        isEnglish ? "Query Only" : "仅查询统计"
    }

    public static func localOnlyBadge(isEnglish: Bool) -> String {
        isEnglish ? "Local Only" : "本机统计"
    }

    public static func polishAnswerButton(isEnglish: Bool) -> String {
        isEnglish ? "Polish Answer" : "润色回答"
    }

    public static func instantPreviewBadge(isEnglish: Bool) -> String {
        isEnglish ? "Instant Preview" : "0秒预览"
    }

    public static func lockedBadge(mode: TalkMode, isEnglish: Bool) -> String {
        let label = chipTitle(mode, isEnglish: isEnglish)
        return isEnglish ? "Locked: \(label)" : "已锁定：\(label)"
    }
}
