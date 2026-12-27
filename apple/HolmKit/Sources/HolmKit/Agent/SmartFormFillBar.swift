import Foundation
import Observation
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

// MARK: - Environment-Injected Smart Form Handler

/// Optional host-provided bridge connecting `HolmFormView` / `SmartFormFillBar` to
/// `HolmAgentSession`, local attachment persistence, and Model Hub navigation.
///
/// When not injected (e.g., previews or standalone rendering), `SmartFormFillBar`
/// quietly falls back to local deterministic field extraction with zero errors.
public struct SmartFormFillHandler: Sendable {
    public let isModelConfigured: @Sendable () -> Bool
    public let fill: @Sendable (
        _ islandId: String,
        _ entity: String,
        _ prompt: String,
        _ currentValues: [String: HolmValue],
        _ imageData: Data?,
        _ onlyEmptyFields: Bool
    ) async -> SmartFormFillOutput
    public let saveAttachment: (@Sendable (_ islandId: String, _ image: ResizedAgentImage) async throws -> String)?
    public let bindAttachment: (@Sendable (
        _ islandId: String,
        _ entity: String,
        _ recordId: String,
        _ fieldName: String,
        _ attachmentId: String
    ) async throws -> Void)?
    public let onOpenModelHub: (@MainActor () -> Void)?

    public init(
        isModelConfigured: @escaping @Sendable () -> Bool,
        fill: @escaping @Sendable (
            _ islandId: String,
            _ entity: String,
            _ prompt: String,
            _ currentValues: [String: HolmValue],
            _ imageData: Data?,
            _ onlyEmptyFields: Bool
        ) async -> SmartFormFillOutput,
        saveAttachment: (@Sendable (_ islandId: String, _ image: ResizedAgentImage) async throws -> String)? = nil,
        bindAttachment: (@Sendable (
            _ islandId: String,
            _ entity: String,
            _ recordId: String,
            _ fieldName: String,
            _ attachmentId: String
        ) async throws -> Void)? = nil,
        onOpenModelHub: (@MainActor () -> Void)? = nil
    ) {
        self.isModelConfigured = isModelConfigured
        self.fill = fill
        self.saveAttachment = saveAttachment
        self.bindAttachment = bindAttachment
        self.onOpenModelHub = onOpenModelHub
    }

    /// Convenience adapter backed directly by `HolmAgentSession` and `HolmEngineClient`.
    public static func from(
        session: HolmAgentSession,
        engine: any HolmEngineClient,
        attachmentsRoot: String?,
        isModelConfigured: @escaping @Sendable () -> Bool,
        onOpenModelHub: (@MainActor () -> Void)? = nil
    ) -> SmartFormFillHandler {
        var saveHandler: (@Sendable (String, ResizedAgentImage) async throws -> String)?
        if let root = attachmentsRoot {
            saveHandler = { _, image in
                let meta = try await engine.saveMediaAttachment(
                    attachmentsRoot: root,
                    mainBytes: image.mainJpegData,
                    thumbBytes: image.thumbJpegData,
                    width: UInt32(clamping: image.width),
                    height: UInt32(clamping: image.height),
                    nowMs: Int64(Date().timeIntervalSince1970 * 1000)
                )
                return meta.attachmentId
            }
        }
        return SmartFormFillHandler(
            isModelConfigured: isModelConfigured,
            fill: { islandId, entity, prompt, currentValues, imageData, onlyEmptyFields in
                let mode: SmartFormModeModel = onlyEmptyFields
                    ? .completeEmpty
                    : (imageData != nil ? .fromImage : .fromText)
                let currentJson = SmartFormFillOutput.encodeValuesJson(currentValues)
                return await session.smartFillForm(
                    islandId: islandId,
                    entity: entity,
                    mode: mode,
                    prompt: prompt,
                    currentValuesJson: currentJson,
                    imageData: imageData,
                    onlyEmptyFields: onlyEmptyFields
                )
            },
            saveAttachment: saveHandler,
            bindAttachment: { islandId, entity, recordId, fieldName, attachmentId in
                try await engine.bindMediaAttachment(
                    islandId: islandId,
                    entity: entity,
                    recordId: recordId,
                    fieldName: fieldName,
                    attachmentId: attachmentId,
                    nowMs: Int64(Date().timeIntervalSince1970 * 1000)
                )
            },
            onOpenModelHub: onOpenModelHub
        )
    }
}

private struct HolmSmartFormFillHandlerKey: EnvironmentKey {
    static let defaultValue: SmartFormFillHandler? = nil
}

public extension EnvironmentValues {
    var holmSmartFormFillHandler: SmartFormFillHandler? {
        get { self[HolmSmartFormFillHandlerKey.self] }
        set { self[HolmSmartFormFillHandlerKey.self] = newValue }
    }
}

public extension View {
    /// Injects a smart form fill handler for all descendant `HolmFormView` instances.
    func holmSmartFormFill(_ handler: SmartFormFillHandler?) -> some View {
        environment(\.holmSmartFormFillHandler, handler)
    }
}

// MARK: - Summary & Pure Helpers

public struct SmartFormFillSummary: Sendable, Equatable {
    public let filledCount: Int
    public let estimatedCount: Int
    public let isOfflineFallback: Bool
    public let strippedImagesNotice: String?

    public init(
        filledCount: Int,
        estimatedCount: Int,
        isOfflineFallback: Bool,
        strippedImagesNotice: String? = nil
    ) {
        self.filledCount = filledCount
        self.estimatedCount = estimatedCount
        self.isOfflineFallback = isOfflineFallback
        self.strippedImagesNotice = strippedImagesNotice
    }
}

public enum SmartFormFieldMath {
    private static let mediaFieldHints: Set<String> = [
        "attachment_id", "attachment", "photo_id", "photo",
        "image_id", "image", "cover_id", "cover",
        "media_id", "media", "picture", "picture_id",
        "图片", "照片", "附件", "封面",
    ]

    public static func isEffectivelyEmpty(_ value: HolmValue?) -> Bool {
        guard let value else { return true }
        switch value {
        case .null:
            return true
        case let .text(str):
            return str.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        case .bool, .int, .float, .timestampMs:
            return false
        }
    }

    public static func clampValue(
        _ value: HolmValue,
        props: FieldInputProps
    ) -> HolmValue {
        switch props.fieldType {
        case .integer:
            guard let raw = value.doubleValue, raw.isFinite else { return value }
            var clamped = raw.rounded()
            if let minVal = props.min, clamped < minVal { clamped = minVal.rounded(.up) }
            if let maxVal = props.max, clamped > maxVal { clamped = maxVal.rounded(.down) }
            return .int(Int64(clamped))
        case .number:
            guard let raw = value.doubleValue, raw.isFinite else { return value }
            var clamped = raw
            if let minVal = props.min, clamped < minVal { clamped = minVal }
            if let maxVal = props.max, clamped > maxVal { clamped = maxVal }
            return .float(clamped)
        case let .enumOptions(options):
            guard case let .text(raw) = value else { return value }
            let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            if let exact = options.first(where: { $0.value == trimmed }) {
                return .text(exact.value)
            }
            if let match = options.first(where: {
                $0.value.caseInsensitiveCompare(trimmed) == .orderedSame
                    || $0.label.caseInsensitiveCompare(trimmed) == .orderedSame
            }) {
                return .text(match.value)
            }
            return value
        case .text, .date, .datetime, .toggle:
            return value
        }
    }

    public static func isValidFieldValue(_ value: HolmValue, for props: FieldInputProps) -> Bool {
        switch props.fieldType {
        case let .enumOptions(options):
            guard let str = value.stringValue else { return false }
            return options.contains(where: { $0.value == str })
        case .integer, .number:
            return value.doubleValue?.isFinite == true
        case .date, .datetime:
            return true
        case .toggle:
            if case .bool = value { return true }
            return false
        case .text:
            return !isEffectivelyEmpty(value)
        }
    }

    public static func detectMediaField(in children: [FlatResolvedNode]) -> (nodeId: String, props: FieldInputProps)? {
        for child in children {
            guard case let .fieldInput(fieldProps) = child.kind,
                  fieldProps.fieldType == .text
            else { continue }
            let normalized = fieldProps.field.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            if mediaFieldHints.contains(normalized) {
                return (child.irNodeId, fieldProps)
            }
        }
        return nil
    }
}

private extension FieldInputType {
    var isImplicitControlDefault: Bool {
        switch self {
        case .enumOptions, .date, .datetime, .toggle:
            return true
        case .text, .integer, .number:
            return false
        }
    }
}

// MARK: - Pure Local Deterministic Fallback (No Network, No Clipboard)

public enum SmartFormLocalFallback {
    /// Extracts fields purely locally from natural text without any network or clipboard access.
    public static func extract(
        prompt: String,
        fields: [FieldInputProps],
        currentValues: [String: HolmValue],
        protectedFields: Set<String>,
        systemFields: Set<String> = [],
        now: Date = Date()
    ) -> SmartFormFillOutput {
        let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        var outFields: [String: HolmValue] = [:]
        var outSources: [String: SmartFormFieldSource] = [:]

        for (key, value) in currentValues where !SmartFormFieldMath.isEffectivelyEmpty(value) && !systemFields.contains(key) {
            outSources[key] = .manual
        }

        let visibleFields = fields.filter { !systemFields.contains($0.field) }

        // In complete-empty mode with no explicit prompt text, derive context from existing text values.
        let effectiveText: String
        if !trimmed.isEmpty {
            effectiveText = trimmed
        } else {
            effectiveText = visibleFields.compactMap { field -> String? in
                guard field.fieldType == .text,
                      let val = currentValues[field.field]?.stringValue,
                      !val.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                else { return nil }
                return val
            }.joined(separator: " ")
        }

        guard !effectiveText.isEmpty else {
            return SmartFormFillOutput(
                fields: outFields,
                sources: outSources,
                isOfflineFallback: true
            )
        }

        let lowered = effectiveText.lowercased()

        // 1. Match enum options by value, label, or deterministic keywords (parity with Rust smart_form.rs).
        let keywordRules: [(keywords: [String], canonical: String)] = [
            (["作息", "起床", "睡眠", "安静", "早起", "熬夜"], "rhythm"),
            (["沟通", "对话", "讨论", "反馈", "消息", "开会"], "communication"),
            (["专注", "工作", "打扰", "静音", "深度"], "focus"),
            (["恢复", "独处", "充电", "休息", "放松"], "recharge"),
            (["餐饮", "午饭", "晚饭", "早饭", "咖啡", "奶茶", "外卖"], "餐饮"),
            (["地铁", "打车", "公交", "交通", "高铁", "通勤"], "交通"),
        ]
        for field in visibleFields {
            guard !protectedFields.contains(field.field),
                  case let .enumOptions(options) = field.fieldType
            else { continue }
            if let matched = options.first(where: { opt in
                let labelLower = opt.label.lowercased()
                let valueLower = opt.value.lowercased()
                let ffiLabelLower = field.enumLabels[opt.value]?.lowercased() ?? ""
                return (!labelLower.isEmpty && lowered.contains(labelLower))
                    || (!ffiLabelLower.isEmpty && lowered.contains(ffiLabelLower))
                    || (!valueLower.isEmpty && lowered.contains(valueLower))
            }) {
                outFields[field.field] = .text(matched.value)
                outSources[field.field] = .extracted
            } else if let kwMatch = keywordRules.first(where: { rule in
                rule.keywords.contains(where: { lowered.contains($0) })
                    && options.contains(where: { $0.value == rule.canonical })
            }) {
                outFields[field.field] = .text(kwMatch.canonical)
                outSources[field.field] = .extracted
            }
        }

        // 2. Parse simple Chinese / numeric time hints for date/datetime fields.
        if let parsedDate = parseRelativeDateTime(from: effectiveText, now: now) {
            let ms = Int64(parsedDate.timeIntervalSince1970 * 1000)
            for field in visibleFields {
                guard !protectedFields.contains(field.field) else { continue }
                if field.fieldType == .date || field.fieldType == .datetime {
                    outFields[field.field] = .timestampMs(ms)
                    outSources[field.field] = .extracted
                }
            }
        }

        // 3. Extract unit-annotated numbers matched against field label/name.
        let unitMatches = extractNumbersWithUnits(from: effectiveText)
        var usedNumericIndices = Set<Int>()
        for field in visibleFields {
            guard !protectedFields.contains(field.field),
                  field.fieldType == .integer || field.fieldType == .number
            else { continue }
            let hintText = "\(field.field) \(field.label)".lowercased()
            if let matchIdx = unitMatches.firstIndex(where: { idxItem in
                !idxItem.unit.isEmpty && hintText.contains(idxItem.unit)
            }), !usedNumericIndices.contains(matchIdx) {
                usedNumericIndices.insert(matchIdx)
                let raw: HolmValue = field.fieldType == .integer
                    ? .int(Int64(unitMatches[matchIdx].value.rounded()))
                    : .float(unitMatches[matchIdx].value)
                outFields[field.field] = SmartFormFieldMath.clampValue(raw, props: field)
                outSources[field.field] = .extracted
            }
        }
        // If only a single unmatched number exists and a single empty numeric field exists, map it safely.
        let remainingNumericFields = visibleFields.filter {
            !protectedFields.contains($0.field)
                && outFields[$0.field] == nil
                && ($0.fieldType == .integer || $0.fieldType == .number)
        }
        let unmatchedNumbers = unitMatches.enumerated().filter { !usedNumericIndices.contains($0.offset) }
        if remainingNumericFields.count == 1, unmatchedNumbers.count == 1, let target = remainingNumericFields.first {
            let value = unmatchedNumbers[0].element.value
            let raw: HolmValue = target.fieldType == .integer ? .int(Int64(value.rounded())) : .float(value)
            outFields[target.field] = SmartFormFieldMath.clampValue(raw, props: target)
            outSources[target.field] = .extracted
        }

        // 4. Fill the primary empty text / title field. Title-like fields truncate to 14 Unicode chars.
        if !effectiveText.isEmpty,
           let primaryTextField = visibleFields.first(where: {
               !protectedFields.contains($0.field)
                   && $0.fieldType == .text
                   && SmartFormFieldMath.isEffectivelyEmpty(currentValues[$0.field])
           }) {
            let isTitleLike = primaryTextField.role == .title
                || primaryTextField.field == "title"
                || primaryTextField.field == "name"
            let valueText = isTitleLike
                ? HolmInlineComposerPolicy.deriveAutoTitle(from: effectiveText)
                : effectiveText
            if !valueText.isEmpty {
                outFields[primaryTextField.field] = .text(valueText)
                outSources[primaryTextField.field] = .extracted
            }
        }

        return SmartFormFillOutput(
            fields: outFields,
            sources: outSources,
            isOfflineFallback: true
        )
    }

    private struct NumberMatch {
        let value: Double
        let unit: String
    }

    private static func extractNumbersWithUnits(from text: String) -> [NumberMatch] {
        let pattern = #"(-?\d+(?:\.\d+)?)\s*(ml|mg|g|kg|kcal|元|块|分钟|小时|杯|份|次|%)?"#
        guard let regex = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]) else {
            return []
        }
        let nsRange = NSRange(text.startIndex..<text.endIndex, in: text)
        return regex.matches(in: text, range: nsRange).compactMap { match in
            guard let numRange = Range(match.range(at: 1), in: text),
                  let val = Double(text[numRange]),
                  val.isFinite
            else { return nil }
            let unit: String
            if let unitRange = Range(match.range(at: 2), in: text) {
                unit = text[unitRange].lowercased()
            } else {
                unit = ""
            }
            return NumberMatch(value: val, unit: unit)
        }
    }

    private static func parseRelativeDateTime(from text: String, now: Date) -> Date? {
        let calendar = Calendar.current
        var components = calendar.dateComponents([.year, .month, .day, .hour, .minute], from: now)
        var matched = false

        if text.contains("昨天") || text.localizedCaseInsensitiveContains("yesterday") {
            if let yesterday = calendar.date(byAdding: .day, value: -1, to: now) {
                let y = calendar.dateComponents([.year, .month, .day], from: yesterday)
                components.year = y.year
                components.month = y.month
                components.day = y.day
                matched = true
            }
        } else if text.contains("前天") {
            if let day = calendar.date(byAdding: .day, value: -2, to: now) {
                let y = calendar.dateComponents([.year, .month, .day], from: day)
                components.year = y.year
                components.month = y.month
                components.day = y.day
                matched = true
            }
        }

        // Match HH:mm
        if let regex = try? NSRegularExpression(pattern: #"\b([01]?\d|2[0-3]):([0-5]\d)\b"#),
           let m = regex.firstMatch(in: text, range: NSRange(text.startIndex..<text.endIndex, in: text)),
           let hrRange = Range(m.range(at: 1), in: text),
           let minRange = Range(m.range(at: 2), in: text),
           let hour = Int(text[hrRange]),
           let minute = Int(text[minRange]) {
            components.hour = hour
            components.minute = minute
            matched = true
        } else if let regex = try? NSRegularExpression(pattern: #"(早上|上午|中午|下午|晚上)?\s*([一二三四五六七八九十两\d]{1,2})\s*点(半|(\d{1,2})分?)?"#),
                  let m = regex.firstMatch(in: text, range: NSRange(text.startIndex..<text.endIndex, in: text)),
                  let hourRange = Range(m.range(at: 2), in: text),
                  var hour = parseChineseOrArabicHour(String(text[hourRange])) {
            let period = Range(m.range(at: 1), in: text).map { String(text[$0]) } ?? ""
            if (period == "下午" || period == "晚上") && hour < 12 {
                hour += 12
            } else if period == "中午" && hour < 11 {
                hour += 12
            }
            let minute: Int
            if let halfRange = Range(m.range(at: 3), in: text), text[halfRange] == "半" {
                minute = 30
            } else if let minRange = Range(m.range(at: 4), in: text), let parsedMin = Int(text[minRange]) {
                minute = min(59, max(0, parsedMin))
            } else {
                minute = 0
            }
            if hour <= 23 {
                components.hour = hour
                components.minute = minute
                matched = true
            }
        }

        return matched ? calendar.date(from: components) : nil
    }

    private static func parseChineseOrArabicHour(_ raw: String) -> Int? {
        if let num = Int(raw), num >= 0, num <= 23 {
            return num
        }
        let digits: [Character: Int] = [
            "零": 0, "一": 1, "二": 2, "两": 2, "三": 3, "四": 4,
            "五": 5, "六": 6, "七": 7, "八": 8, "九": 9,
        ]
        if raw == "十" { return 10 }
        if raw.hasPrefix("十"), raw.count == 2, let last = raw.last, let ones = digits[last] {
            return 10 + ones
        }
        if raw.hasSuffix("十"), raw.count == 2, let first = raw.first, let tens = digits[first] {
            return tens * 10
        }
        if raw.count == 1, let first = raw.first, let val = digits[first] {
            return val
        }
        return nil
    }
}

// MARK: - Observable Smart Form State (Per Form Instance)

@Observable
@MainActor
public final class SmartFormState {
    public var promptText: String = ""
    public private(set) var fieldSources: [String: SmartFormFieldSource] = [:]
    public private(set) var estimationNotes: [String: String] = [:]
    public private(set) var quickAdjustments: [String: [SmartFormQuickAdjustment]] = [:]
    public private(set) var shimmeringFields: Set<String> = []
    public var expandedEstimateField: String?
    public private(set) var userEditedFields: Set<String> = []

    public private(set) var lastFillSummary: SmartFormFillSummary?
    public private(set) var attachedImage: ResizedAgentImage?
    public private(set) var savedAttachmentId: String?
    public var isFilling: Bool = false
    public var inlineNotice: String?
    public var showModelHubHint: Bool = false

    private var undoDraftSnapshot: [String: HolmValue]?
    private var undoKnownFields: Set<String> = []
    private var undoSourcesSnapshot: [String: SmartFormFieldSource]?
    private var undoNotesSnapshot: [String: String]?
    private var undoAdjustmentsSnapshot: [String: [SmartFormQuickAdjustment]]?
    private var shimmerClearTask: Task<Void, Never>?

    public init() {}

    public var canUndo: Bool {
        undoDraftSnapshot != nil
    }

    public func source(for field: String) -> SmartFormFieldSource? {
        fieldSources[field]
    }

    public func isEstimated(_ field: String) -> Bool {
        fieldSources[field] == .estimated
    }

    public func isShimmering(_ field: String) -> Bool {
        shimmeringFields.contains(field)
    }

    public func estimationNote(for field: String) -> String? {
        estimationNotes[field]
    }

    public func adjustments(for field: String) -> [SmartFormQuickAdjustment] {
        quickAdjustments[field] ?? []
    }

    /// Seeds protected manual fields when opening an existing record for editing.
    public func seedInitialValues(_ initialValues: [String: HolmValue]) {
        for (field, value) in initialValues where !SmartFormFieldMath.isEffectivelyEmpty(value) {
            userEditedFields.insert(field)
            fieldSources[field] = .manual
        }
    }

    /// Silently records a manual user edit and immediately removes any estimated micro-badge.
    public func markFieldManuallyEdited(_ field: String) {
        userEditedFields.insert(field)
        fieldSources[field] = .manual
        estimationNotes.removeValue(forKey: field)
        quickAdjustments.removeValue(forKey: field)
        shimmeringFields.remove(field)
        if expandedEstimateField == field {
            expandedEstimateField = nil
        }
    }

    /// Sets the resized, EXIF-free local image bundle to accompany smart fill and record submission.
    public func setAttachedImage(_ image: ResizedAgentImage) {
        attachedImage = image
        savedAttachmentId = nil
        inlineNotice = nil
    }

    public func removeAttachedImage() {
        attachedImage = nil
        savedAttachmentId = nil
    }

    public func recordSavedAttachmentId(_ id: String) {
        savedAttachmentId = id
    }

    /// Duration of the Item 99 A7 soft-green AI-filled field highlight (1.2 seconds).
    public static let highlightDurationMs: Int = 1200

    /// Returns whether there is at least one filled visible field AND at least one empty visible field.
    /// Strictly `false` when all visible fields are empty (untouched defaults) OR when all visible fields are filled.
    public func shouldShowCompleteEmpty(
        children: [FlatResolvedNode],
        formKey: FormDraftKey,
        draftStore: FormDraftStore
    ) -> Bool {
        var hasAnyFilled = false
        var hasAnyEmpty = false
        for child in children {
            guard case let .fieldInput(props) = child.kind else { continue }
            let val = draftStore.value(for: formKey, field: props.field)
            let isNonEmpty = !SmartFormFieldMath.isEffectivelyEmpty(val)
            let isImplicit = props.fieldType.isImplicitControlDefault
            let isExplicitlyPopulated = userEditedFields.contains(props.field) || fieldSources[props.field] != nil
            let isFilled = isNonEmpty && (!isImplicit || isExplicitlyPopulated)
            if isFilled {
                hasAnyFilled = true
            } else {
                hasAnyEmpty = true
            }
        }
        return hasAnyFilled && hasAnyEmpty
    }

    /// Computes protected fields & payload values to pass into smart fill without clobbering manual input.
    public func prepareFillContext(
        children: [FlatResolvedNode],
        formKey: FormDraftKey,
        draftStore: FormDraftStore,
        onlyEmptyFields: Bool
    ) -> (currentValues: [String: HolmValue], protectedFields: Set<String>) {
        var currentValues: [String: HolmValue] = [:]
        var protectedFields: Set<String> = []

        for child in children {
            guard case let .fieldInput(props) = child.kind else { continue }
            let existing = draftStore.value(for: formKey, field: props.field)
            let nonEmpty = !SmartFormFieldMath.isEffectivelyEmpty(existing)
            let userTouched = userEditedFields.contains(props.field)

            if userTouched && nonEmpty {
                currentValues[props.field] = existing
                protectedFields.insert(props.field)
            } else if nonEmpty && !props.fieldType.isImplicitControlDefault {
                // Non-empty text/numeric fields are always silently protected.
                if onlyEmptyFields || fieldSources[props.field] == .manual || fieldSources[props.field] == nil {
                    currentValues[props.field] = existing
                    protectedFields.insert(props.field)
                }
            }
        }
        return (currentValues, protectedFields)
    }

    /// Applies a validated smart fill result, saving a full undo snapshot and triggering 0.6s shimmer
    /// exclusively on extracted fields (zero green borders, zero blue manual-lock badges).
    public func applyFill(
        output: SmartFormFillOutput,
        children: [FlatResolvedNode],
        formKey: FormDraftKey,
        draftStore: FormDraftStore,
        protectedFields: Set<String>,
        reduceMotion: Bool
    ) {
        var propsByField: [String: (nodeId: String, props: FieldInputProps)] = [:]
        for child in children {
            if case let .fieldInput(props) = child.kind {
                propsByField[props.field] = (child.irNodeId, props)
            }
        }

        // Capture full pre-fill snapshot across current draft and form fields.
        undoDraftSnapshot = draftStore.draft(for: formKey)
        undoKnownFields = Set(propsByField.keys)
        undoSourcesSnapshot = fieldSources
        undoNotesSnapshot = estimationNotes
        undoAdjustmentsSnapshot = quickAdjustments

        var filledCount = 0
        var estimatedCount = 0
        var newShimmer: Set<String> = []

        // Group incoming quick adjustments per field, clamped strictly to min/max.
        var groupedAdjustments: [String: [SmartFormQuickAdjustment]] = [:]
        for adj in output.quickAdjustments {
            guard let info = propsByField[adj.field],
                  !protectedFields.contains(adj.field)
            else { continue }
            let clamped = SmartFormFieldMath.clampValue(adj.value, props: info.props)
            let safeAdj = SmartFormQuickAdjustment(field: adj.field, label: adj.label, value: clamped)
            groupedAdjustments[adj.field, default: []].append(safeAdj)
        }

        for (field, rawValue) in output.fields {
            guard let info = propsByField[field] else { continue }
            // Silently protect manual / pre-existing fields.
            if protectedFields.contains(field) { continue }
            let source = output.sources[field] ?? .extracted
            if source == .manual { continue }

            let clamped = SmartFormFieldMath.clampValue(rawValue, props: info.props)
            if case .enumOptions = info.props.fieldType,
               !SmartFormFieldMath.isValidFieldValue(clamped, for: info.props) {
                continue
            }
            if info.props.fieldType == .integer || info.props.fieldType == .number,
               !SmartFormFieldMath.isValidFieldValue(clamped, for: info.props) {
                continue
            }

            draftStore.setValue(clamped, for: formKey, field: field, nodeId: info.nodeId)
            fieldSources[field] = source
            filledCount += 1
            newShimmer.insert(field)

            if source == .estimated {
                estimatedCount += 1
                if let note = output.estimationNotes[field], !note.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    estimationNotes[field] = note
                }
                if let adjs = groupedAdjustments[field], !adjs.isEmpty {
                    quickAdjustments[field] = adjs
                }
            } else if source == .extracted {
                estimationNotes.removeValue(forKey: field)
                quickAdjustments.removeValue(forKey: field)
            }
        }

        if filledCount == 0 {
            // Clear empty undo snapshot if nothing changed.
            undoDraftSnapshot = nil
            undoSourcesSnapshot = nil
            undoNotesSnapshot = nil
            undoAdjustmentsSnapshot = nil
            lastFillSummary = nil
            inlineNotice = output.strippedImagesNotice
                ?? output.diagnostics.first(where: { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty })
                ?? (HolmKitL10n.isEnglish()
                    ? "No extra empty fields were matched. Try adding a few more details."
                    : "暂时没有匹配到可补全的空项，可以再补充一点细节试试。")
            return
        }

        inlineNotice = nil
        lastFillSummary = SmartFormFillSummary(
            filledCount: filledCount,
            estimatedCount: estimatedCount,
            isOfflineFallback: output.isOfflineFallback,
            strippedImagesNotice: output.strippedImagesNotice
        )

        shimmerClearTask?.cancel()
        if !newShimmer.isEmpty && !reduceMotion {
            shimmeringFields = newShimmer
            shimmerClearTask = Task { @MainActor [weak self] in
                try? await Task.sleep(for: .milliseconds(Self.highlightDurationMs))
                guard !Task.isCancelled, let self else { return }
                withAnimation(.easeOut(duration: 0.30)) {
                    self.shimmeringFields.subtract(newShimmer)
                }
            }
        } else {
            shimmeringFields = []
        }
    }

    /// Unified execution helper shared by `SmartFormFillBar`, `CompactForm`'s on-demand bottom button,
    /// `InlineComposer`'s title/category assistant, and `NaturalDraftCard` preview parsing.
    @discardableResult
    public func executeSmartFill(
        form: FormProps,
        formKey: FormDraftKey,
        children: [FlatResolvedNode],
        context: RenderContext,
        handler: SmartFormFillHandler?,
        promptOverride: String? = nil,
        onlyEmptyFields: Bool,
        ignoreExistingProtectedFields: Bool = false,
        reduceMotion: Bool
    ) async -> SmartFormFillOutput {
        guard !isFilling else {
            return SmartFormFillOutput(isOfflineFallback: true)
        }
        let draftStore = context.store.formDraftStore
        let currentValues: [String: HolmValue]
        let protectedFields: Set<String>
        if ignoreExistingProtectedFields {
            currentValues = [:]
            protectedFields = []
        } else {
            let prep = prepareFillContext(
                children: children,
                formKey: formKey,
                draftStore: draftStore,
                onlyEmptyFields: onlyEmptyFields
            )
            currentValues = prep.currentValues
            protectedFields = prep.protectedFields
        }

        let prompt = (promptOverride ?? promptText).trimmingCharacters(in: .whitespacesAndNewlines)
        let imageBytes = attachedImage?.mainJpegData
        let islandId = context.store.currentIslandId ?? ""
        let fieldPropsList: [FieldInputProps] = children.compactMap {
            if case let .fieldInput(p) = $0.kind { return p }
            return nil
        }

        isFilling = true
        defer { isFilling = false }

        let output: SmartFormFillOutput
        if let handler, !islandId.isEmpty {
            let modelReady = handler.isModelConfigured()
            output = await handler.fill(
                islandId,
                form.entity,
                prompt,
                currentValues,
                imageBytes,
                onlyEmptyFields
            )
            if !modelReady || output.isOfflineFallback {
                if onlyEmptyFields || imageBytes != nil || !modelReady {
                    showModelHubHint = true
                }
            } else {
                showModelHubHint = false
            }
        } else if !islandId.isEmpty,
                  let rustOffline = await context.store.extractSmartFormOffline(
                      entity: form.entity,
                      currentValues: currentValues,
                      rawText: prompt
                  ) {
            output = rustOffline
            showModelHubHint = true
        } else {
            output = SmartFormLocalFallback.extract(
                prompt: prompt,
                fields: fieldPropsList,
                currentValues: currentValues,
                protectedFields: protectedFields,
                systemFields: Set(form.systemFields)
            )
            showModelHubHint = true
        }

        applyFill(
            output: output,
            children: children,
            formKey: formKey,
            draftStore: draftStore,
            protectedFields: protectedFields,
            reduceMotion: reduceMotion
        )
        return output
    }

    /// Applies a clamped quick-adjustment capsule and immediately turns the field into silent manual state.
    public func applyQuickAdjustment(
        _ adjustment: SmartFormQuickAdjustment,
        props: FieldInputProps,
        nodeId: String,
        formKey: FormDraftKey,
        draftStore: FormDraftStore
    ) {
        let clamped = SmartFormFieldMath.clampValue(adjustment.value, props: props)
        draftStore.setValue(clamped, for: formKey, field: adjustment.field, nodeId: nodeId)
        markFieldManuallyEdited(adjustment.field)
    }

    /// Restores the exact pre-fill draft snapshot and provenance metadata.
    public func undoFill(formKey: FormDraftKey, draftStore: FormDraftStore) {
        guard let snapshot = undoDraftSnapshot else { return }
        shimmerClearTask?.cancel()

        // Restore previously present keys and clear any fields newly introduced by the fill.
        for field in undoKnownFields {
            if let oldValue = snapshot[field] {
                draftStore.setValue(oldValue, for: formKey, field: field)
            } else if draftStore.value(for: formKey, field: field) != nil {
                draftStore.setValue(.null, for: formKey, field: field)
            }
        }
        for (field, oldValue) in snapshot {
            draftStore.setValue(oldValue, for: formKey, field: field)
        }

        fieldSources = undoSourcesSnapshot ?? [:]
        estimationNotes = undoNotesSnapshot ?? [:]
        quickAdjustments = undoAdjustmentsSnapshot ?? [:]
        shimmeringFields = []
        expandedEstimateField = nil
        lastFillSummary = nil
        inlineNotice = nil

        undoDraftSnapshot = nil
        undoSourcesSnapshot = nil
        undoNotesSnapshot = nil
        undoAdjustmentsSnapshot = nil
    }

    /// Resets transient fill state after a manual record save succeeds.
    public func resetAfterSubmit() {
        shimmerClearTask?.cancel()
        promptText = ""
        fieldSources = [:]
        estimationNotes = [:]
        quickAdjustments = [:]
        shimmeringFields = []
        expandedEstimateField = nil
        userEditedFields = []
        lastFillSummary = nil
        attachedImage = nil
        savedAttachmentId = nil
        inlineNotice = nil
        showModelHubHint = false
        undoDraftSnapshot = nil
        undoSourcesSnapshot = nil
        undoNotesSnapshot = nil
        undoAdjustmentsSnapshot = nil
    }
}

// MARK: - Ambient Color Helpers (WCAG AA >= 4.5:1 Light & Dark)

enum SmartFormAmberPalette {
    static func ink(for colorScheme: ColorScheme) -> Color {
        colorScheme == .dark
            ? Color(red: 0.99, green: 0.80, blue: 0.38)
            : Color(red: 0.56, green: 0.30, blue: 0.02)
    }

    static func fill(for colorScheme: ColorScheme) -> Color {
        Color(red: 0.96, green: 0.62, blue: 0.04).opacity(colorScheme == .dark ? 0.20 : 0.13)
    }

    static func border(for colorScheme: ColorScheme) -> Color {
        Color(red: 0.96, green: 0.62, blue: 0.04).opacity(colorScheme == .dark ? 0.42 : 0.35)
    }
}

// MARK: - Smart Form Fill Bar (Mounted at Top of HolmFormView)

public struct SmartFormFillBar: View {
    public let form: FormProps
    public let formKey: FormDraftKey
    public let children: [FlatResolvedNode]
    public let context: RenderContext
    @Bindable public var state: SmartFormState

    @Environment(\.holmSmartFormFillHandler) private var handler
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var selectedPhotoItem: PhotosPickerItem?
    @State private var isFileImporterPresented = false
    @State private var isDropTargeted = false

    public init(
        form: FormProps,
        formKey: FormDraftKey,
        children: [FlatResolvedNode],
        context: RenderContext,
        state: SmartFormState
    ) {
        self.form = form
        self.formKey = formKey
        self.children = children
        self.context = context
        self.state = state
    }

    private var isEn: Bool { HolmKitL10n.isEnglish() }

    private var canTriggerFill: Bool {
        !state.isFilling && (!state.promptText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || state.attachedImage != nil)
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let cornerRadius = usesCustomTheme ? theme.radiusSM : DesignTokens.Radius.sm
        let barFill = usesCustomTheme
            ? theme.subtleColor
            : CapturePackPalette.softGreenFill(for: colorScheme)
        let barBorder: Color = {
            if isDropTargeted { return CapturePackPalette.softGreenBorder(for: colorScheme) }
            return usesCustomTheme ? theme.borderColor : CapturePackPalette.softGreenBorder(for: colorScheme).opacity(0.45)
        }()

        VStack(alignment: .leading, spacing: 6) {
            // Strictly single-line AI / receipt bar (Item 99 A7: top second-row complete-empty pill removed;
            // on-demand "✨ 补全剩余空项" now lives on the left of CompactForm's bottom action bar).
            HStack(spacing: 6) {
                Image(systemName: "sparkles")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(CapturePackPalette.softGreenInk(for: colorScheme))
                    .padding(.leading, 2)

                TextField(
                    isEn ? "Describe or attach a screenshot to auto-fill…" : "一句话描述，或拖入截图自动填表…",
                    text: $state.promptText
                )
                .textFieldStyle(.plain)
                .font(.subheadline)
                .submitLabel(.done)
                .onSubmit {
                    guard canTriggerFill else { return }
                    Task { await runFill(onlyEmptyFields: false) }
                }

                imagePickerButton

                Button {
                    Task { await runFill(onlyEmptyFields: false) }
                } label: {
                    if state.isFilling {
                        ProgressView()
                            .controlSize(.small)
                            .frame(width: 40, height: 22)
                    } else {
                        Text(isEn ? "Fill" : "填表")
                            .font(.caption.weight(.semibold))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                    }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .tint(CapturePackPalette.softGreenInk(for: colorScheme))
                .disabled(!canTriggerFill)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(barFill, in: RoundedRectangle(cornerRadius: cornerRadius))
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius)
                    .strokeBorder(barBorder, lineWidth: isDropTargeted ? 1.5 : 1)
            )
            #if os(macOS)
            .onDrop(of: [.image, .fileURL], isTargeted: $isDropTargeted) { providers in
                handleDrop(providers: providers)
            }
            #endif
            .fileImporter(
                isPresented: $isFileImporterPresented,
                allowedContentTypes: [.jpeg, .png, .webP, .heic, .image],
                allowsMultipleSelection: false
            ) { result in
                handleFileImport(result)
            }

            // Quiet post-fill summary strip with 1-click undo.
            if let summary = state.lastFillSummary {
                summaryStrip(summary)
                    .transition(.opacity)
            } else if let notice = state.inlineNotice, !notice.isEmpty {
                HStack(spacing: 6) {
                    Image(systemName: "info.circle")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                    Text(notice)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 4)
                .transition(.opacity)
            }

            // Gentle 1-step Model Hub guidance when no model is configured (zero red error box).
            if state.showModelHubHint {
                modelHubHintCard
                    .transition(.opacity)
            }
        }
        .holmMotionAnimation(.easeInOut(duration: 0.18), value: state.lastFillSummary)
        .holmMotionAnimation(.easeInOut(duration: 0.18), value: state.showModelHubHint)
    }

    // MARK: - Subviews

    @ViewBuilder
    private var imagePickerButton: some View {
        let photoLibraryTitle = isEn ? "Photo Library" : "从相册选择图片"
        let chooseFileTitle = isEn ? "Choose Image File…" : "从文件选择图片…"
        let attachLabel = isEn ? "Attach photo to fill" : "贴图识字填表"
        Menu {
            PhotosPicker(
                selection: $selectedPhotoItem,
                matching: .images,
                photoLibrary: .shared()
            ) {
                Label(photoLibraryTitle, systemImage: "photo.on.rectangle")
            }

            Button {
                isFileImporterPresented = true
            } label: {
                Label(chooseFileTitle, systemImage: "folder")
            }
        } label: {
            ZStack(alignment: .topTrailing) {
                Image(systemName: state.attachedImage == nil ? "camera" : "camera.fill")
                    .font(.subheadline)
                    .foregroundStyle(state.attachedImage == nil ? Color.secondary : context.accentColor)
                    .frame(width: 26, height: 26)
                if state.attachedImage != nil {
                    Circle()
                        .fill(context.accentColor)
                        .frame(width: 6, height: 6)
                        .offset(x: 1, y: 1)
                }
            }
        }
        #if os(macOS)
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        #endif
        .fixedSize()
        .disabled(state.isFilling)
        .accessibilityLabel(attachLabel)
        .onChange(of: selectedPhotoItem) { _, newItem in
            guard let newItem else { return }
            Task { @MainActor in
                defer { selectedPhotoItem = nil }
                do {
                    guard let data = try await newItem.loadTransferable(type: Data.self) else {
                        state.inlineNotice = isEn
                            ? "Could not read this photo. Please try another image."
                            : "暂时无法读取这张图片，请换一张试试。"
                        return
                    }
                    ingestRawImageData(data)
                } catch {
                    state.inlineNotice = isEn
                        ? "Could not read this photo. Please try another image."
                        : "暂时无法读取这张图片，请换一张试试。"
                }
            }
        }
    }

    @ViewBuilder
    private func summaryStrip(_ summary: SmartFormFillSummary) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 8) {
                Text(summaryText(summary))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)

                Spacer(minLength: 0)

                if summary.isOfflineFallback, let openHub = handler?.onOpenModelHub {
                    Button {
                        openHub()
                    } label: {
                        Text(isEn ? "Connect model" : "连接模型")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(context.accentColor)
                    }
                    .buttonStyle(.plain)
                }

                if state.canUndo {
                    Button {
                        HolmReducedMotion.perform(.easeOut(duration: 0.16), reduceMotion: reduceMotion) {
                            state.undoFill(formKey: formKey, draftStore: context.store.formDraftStore)
                        }
                    } label: {
                        Text(isEn ? "Undo fill" : "撤销填充")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(context.accentColor)
                    }
                    .buttonStyle(.plain)
                }
            }

            if let stripped = summary.strippedImagesNotice, !stripped.isEmpty {
                Text(stripped)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 4)
    }

    private func summaryText(_ summary: SmartFormFillSummary) -> String {
        if summary.isOfflineFallback {
            return isEn
                ? "Quick-filled \(summary.filledCount) offline · please review before saving"
                : "离线填充 \(summary.filledCount) 项，请核对后保存"
        }
        if summary.estimatedCount > 0 {
            return isEn
                ? "Filled \(summary.filledCount) (\(summary.estimatedCount) estimated) · review before saving"
                : "已填好 \(summary.filledCount) 项，其中 \(summary.estimatedCount) 项为估算，请核对后保存"
        }
        return isEn
            ? "Filled \(summary.filledCount) · please review before saving"
            : "已填好 \(summary.filledCount) 项，请核对后保存"
    }

    private var modelHubHintCard: some View {
        HStack(alignment: .center, spacing: 8) {
            Image(systemName: "sparkles")
                .font(.caption)
                .foregroundStyle(SmartFormAmberPalette.ink(for: colorScheme))

            Text(
                isEn
                    ? "Using quick local fill. Connect a model for smart estimates and photo reading."
                    : "当前未连接模型，已切换为本地快速填表。连接模型后支持常识估算与识图。"
            )
            .font(.caption)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)

            Spacer(minLength: 4)

            if let openHub = handler?.onOpenModelHub {
                Button {
                    openHub()
                } label: {
                    Text(isEn ? "Connect" : "去连接")
                        .font(.caption.weight(.medium))
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .foregroundStyle(context.accentColor)
                        .background(context.accentColor.opacity(0.10), in: Capsule())
                }
                .buttonStyle(.plain)
            }

            Button {
                state.showModelHubHint = false
            } label: {
                Image(systemName: "xmark")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isEn ? "Dismiss" : "关闭提示")
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(SmartFormAmberPalette.fill(for: colorScheme).opacity(0.65), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(SmartFormAmberPalette.border(for: colorScheme).opacity(0.75), lineWidth: 1)
        )
    }

    // MARK: - Actions

    @MainActor
    private func runFill(onlyEmptyFields: Bool) async {
        _ = await state.executeSmartFill(
            form: form,
            formKey: formKey,
            children: children,
            context: context,
            handler: handler,
            onlyEmptyFields: onlyEmptyFields,
            reduceMotion: reduceMotion
        )
    }

    @MainActor
    private func ingestRawImageData(_ rawData: Data) {
        do {
            let resized = try AgentImageResizer.resize(rawData: rawData, includeVisionDataURL: true)
            state.setAttachedImage(resized)
            if let handler, !handler.isModelConfigured() {
                state.showModelHubHint = true
            }
        } catch {
            state.inlineNotice = error.localizedDescription
        }
    }

    private func handleFileImport(_ result: Result<[URL], Error>) {
        guard case let .success(urls) = result, let url = urls.first else { return }
        let didStart = url.startAccessingSecurityScopedResource()
        defer {
            if didStart { url.stopAccessingSecurityScopedResource() }
        }
        do {
            let values = try url.resourceValues(forKeys: [.fileSizeKey])
            if let size = values.fileSize, size > AgentImageResizer.maxRawInputBytes {
                state.inlineNotice = AgentImageResizerError.emptyOrTooLarge(
                    actualBytes: size,
                    maxBytes: AgentImageResizer.maxRawInputBytes
                ).localizedDescription
                return
            }
            let raw = try Data(contentsOf: url, options: [.mappedIfSafe])
            ingestRawImageData(raw)
        } catch {
            state.inlineNotice = isEn
                ? "Could not read this file. Please choose an image."
                : "暂时无法读取这个文件，请选择常见图片格式。"
        }
    }

    #if os(macOS)
    private func handleDrop(providers: [NSItemProvider]) -> Bool {
        if let imageProvider = providers.first(where: { $0.hasItemConformingToTypeIdentifier(UTType.image.identifier) }) {
            imageProvider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in
                guard let data else { return }
                Task { @MainActor in
                    ingestRawImageData(data)
                }
            }
            return true
        }
        if let urlProvider = providers.first(where: { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }) {
            urlProvider.loadDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier) { data, _ in
                guard let data,
                      let url = URL(dataRepresentation: data, relativeTo: nil)
                else { return }
                Task { @MainActor in
                    handleFileImport(.success([url]))
                }
            }
            return true
        }
        return false
    }
    #endif
}

// MARK: - Bottom Attachment Preview Strip

/// Displays the EXIF-stripped local image queued to be attached when the user saves the form.
public struct SmartFormAttachmentStrip: View {
    public let image: ResizedAgentImage
    public let onRemove: () -> Void

    @Environment(\.colorScheme) private var colorScheme

    public init(image: ResizedAgentImage, onRemove: @escaping () -> Void) {
        self.image = image
        self.onRemove = onRemove
    }

    private var isEn: Bool { HolmKitL10n.isEnglish() }

    public var body: some View {
        HStack(spacing: 10) {
            if let thumb = LocalMediaCache.decodeImage(from: image.thumbJpegData) {
                thumb
                    .resizable()
                    .scaledToFill()
                    .frame(width: 44, height: 44)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
            } else {
                RoundedRectangle(cornerRadius: 6)
                    .fill(Color.primary.opacity(0.08))
                    .frame(width: 44, height: 44)
                    .overlay(Image(systemName: "photo").foregroundStyle(.secondary))
            }

            VStack(alignment: .leading, spacing: 2) {
                Text(isEn ? "Photo attached" : "已附带本地图片")
                    .font(.caption.weight(.medium))
                Text(
                    isEn
                        ? "\(image.width)×\(image.height) · location metadata stripped · attaches on save"
                        : "\(image.width)×\(image.height) · 已去除位置信息，保存时一并挂载"
                )
                .font(.caption2)
                .foregroundStyle(.secondary)
            }

            Spacer(minLength: 0)

            Button(action: onRemove) {
                Image(systemName: "xmark.circle.fill")
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isEn ? "Remove photo" : "移除图片")
        }
        .padding(8)
        .background(
            DesignTokens.surfaceBackground.opacity(colorScheme == .dark ? 0.55 : 0.8),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }
}

// MARK: - Subtle Amber "✦ 估算" Micro-Badge & Expandable Rationale

public struct SmartFormEstimateBadge: View {
    public let isExpanded: Bool
    public let onTap: () -> Void

    @Environment(\.colorScheme) private var colorScheme

    public init(isExpanded: Bool, onTap: @escaping () -> Void) {
        self.isExpanded = isExpanded
        self.onTap = onTap
    }

    private var isEn: Bool { HolmKitL10n.isEnglish() }

    public var body: some View {
        Button(action: onTap) {
            HStack(spacing: 3) {
                Text("✦")
                    .font(.caption2.weight(.bold))
                Text(isEn ? "Estimate" : "估算")
                    .font(.caption2.weight(.medium))
                Image(systemName: isExpanded ? "chevron.up" : "chevron.down")
                    .font(.system(size: 8, weight: .semibold))
            }
            .foregroundStyle(SmartFormAmberPalette.ink(for: colorScheme))
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(SmartFormAmberPalette.fill(for: colorScheme), in: Capsule())
            .overlay(
                Capsule()
                    .strokeBorder(SmartFormAmberPalette.border(for: colorScheme), lineWidth: 0.75)
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(isEn ? "Estimated value details" : "查看估算依据")
    }
}

public struct SmartFormEstimatePopover: View {
    public let note: String?
    public let adjustments: [SmartFormQuickAdjustment]
    public let onSelectAdjustment: (SmartFormQuickAdjustment) -> Void

    @Environment(\.colorScheme) private var colorScheme

    public init(
        note: String?,
        adjustments: [SmartFormQuickAdjustment],
        onSelectAdjustment: @escaping (SmartFormQuickAdjustment) -> Void
    ) {
        self.note = note
        self.adjustments = adjustments
        self.onSelectAdjustment = onSelectAdjustment
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let note, !note.isEmpty {
                Text(note)
                    .font(.caption)
                    .foregroundStyle(SmartFormAmberPalette.ink(for: colorScheme))
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if !adjustments.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(Array(adjustments.enumerated()), id: \.offset) { _, adj in
                            Button {
                                onSelectAdjustment(adj)
                            } label: {
                                Text(adj.label)
                                    .font(.caption2.weight(.medium))
                                    .foregroundStyle(SmartFormAmberPalette.ink(for: colorScheme))
                                    .padding(.horizontal, 9)
                                    .padding(.vertical, 4)
                                    .background(SmartFormAmberPalette.fill(for: colorScheme), in: Capsule())
                                    .overlay(
                                        Capsule()
                                            .strokeBorder(SmartFormAmberPalette.border(for: colorScheme), lineWidth: 0.75)
                                    )
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 2)
                    .padding(.vertical, 2)
                }
            }
        }
        .padding(.top, 2)
    }
}
