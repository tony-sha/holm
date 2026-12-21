import Foundation

// MARK: - Quick Capture Core Models (Mirror crates/holm-ffi/src/quick_capture.rs)

/// Shared WS-E constants enforcing v0.4.0 UX invariants.
public enum QuickCaptureConstants {
    /// Unified undo toast duration for quick-capture saves across Apple & Android (4.0s).
    public static let undoToastDuration: Duration = .seconds(4.0)
    /// Default timeout before Apple Foundation Models falls back to the deterministic Rust engine.
    public static let defaultOnDeviceAiTimeout: Duration = .milliseconds(1500)
    /// Debounce interval for live preview parsing while typing (IME-safe).
    public static let previewDebounceDuration: Duration = .milliseconds(120)
    /// Maximum Unicode characters sent for quick-capture parsing.
    public static let maxInputCharacters: Int = 1024
    /// Confidence threshold below which the UI gently recommends reviewing fields before saving.
    public static let lowConfidenceThreshold: Double = 0.65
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
            ? "Quick log, e.g. Iced latte 120mg or Lunch $12"
            : "快速记一笔，如：冰美式 32 元 或 跑步 5 公里"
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
