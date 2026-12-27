import Foundation

// MARK: - Closed FFI Value Model

/// Closed scalar value type mirroring `holm_runtime::HolmValue` across UniFFI.
public enum HolmValue: Sendable, Equatable, Hashable, Codable {
    case null
    case bool(Bool)
    case int(Int64)
    case float(Double)
    case text(String)
    case timestampMs(Int64)

    public var isNull: Bool {
        if case .null = self { return true }
        return false
    }

    public var boolValue: Bool? {
        if case let .bool(value) = self { return value }
        return nil
    }

    public var intValue: Int64? {
        switch self {
        case let .int(value):
            return value
        case let .float(value):
            return Int64(value)
        case let .text(text):
            return Int64(text)
        default:
            return nil
        }
    }

    public var doubleValue: Double? {
        switch self {
        case let .float(value):
            return value
        case let .int(value):
            return Double(value)
        case let .text(text):
            return Double(text)
        default:
            return nil
        }
    }

    public var stringValue: String? {
        switch self {
        case .null:
            return nil
        case let .bool(value):
            return value ? "true" : "false"
        case let .int(value):
            return String(value)
        case let .float(value):
            return String(value)
        case let .text(value):
            return value
        case let .timestampMs(ms):
            return String(ms)
        }
    }

    public var timestampDate: Date? {
        switch self {
        case let .timestampMs(ms):
            return Date(timeIntervalSince1970: Double(ms) / 1000.0)
        case let .int(ms):
            return Date(timeIntervalSince1970: Double(ms) / 1000.0)
        default:
            return nil
        }
    }
}

// MARK: - Refresh & Design Tokens

/// Static time-dependency policy computed by `holm-expr` for the resolved view.
public enum RefreshPolicy: String, Sendable, Equatable, Hashable, Codable {
    case onMinuteTick
    case onDayBoundary
    case onMutationOnly
}

/// Semantic tone used across design tokens and components.
public enum SemanticTone: String, Sendable, Equatable, Hashable, Codable {
    case neutral
    case accent
    case positive
    case warning
    case critical

    /// Maps a `tone_expr` evaluation string (`"neutral"|"accent"|"positive"|"warning"|"critical"|"danger"`)
    /// into a `SemanticTone`. Both `"critical"` and `"danger"` map to `.critical` (mirroring `holm_ir::Tone::Danger`).
    public static func fromExprString(_ raw: String) -> SemanticTone? {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "neutral": return .neutral
        case "accent": return .accent
        case "positive": return .positive
        case "warning": return .warning
        case "critical", "danger": return .critical
        default: return nil
        }
    }
}

public enum StackAlignment: String, Sendable, Equatable, Hashable, Codable {
    case leading
    case center
    case trailing
    case top
    case bottom
}

public enum TextStyleKind: String, Sendable, Equatable, Hashable, Codable {
    case title
    case headline
    case subheadline
    case body
    case caption
    case footnote
    case mono
}

public enum ButtonVariant: String, Sendable, Equatable, Hashable, Codable {
    case primary
    case secondary
    case destructive
    case ghost
}

public enum ChartType: String, Sendable, Equatable, Hashable, Codable {
    case bar
    case line
    case area
    case pie
    case horizontalBar = "horizontal_bar"
}

public enum FormMode: String, Sendable, Equatable, Hashable, Codable {
    case create
    case edit
}

/// Visual presentation mode for `Form` nodes (Item 99 capture pack).
public enum FormPresentation: String, Sendable, Equatable, Hashable, Codable {
    case compact
    case inlineComposer = "inline_composer"
    case naturalDraft = "natural_draft"
}

/// Explicit control style hint for `FieldInput` nodes.
public enum FieldInputStyle: String, Sendable, Equatable, Hashable, Codable {
    case auto
    case text
    case multiline
    case segmented
    case pills
    case dropdown
}

/// Semantic layout role for `FieldInput` inside `InlineComposer` / `Form`.
public enum FieldInputRole: String, Sendable, Equatable, Hashable, Codable {
    case `default`
    case title
    case body
    case meta
}

/// Interactive cold-start prompt starter card rendered inside `EmptyState` when `unfilteredTotalCount == 0`.
public struct PromptStarterItem: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let badge: String?
    public let title: String
    public let hint: String?
    public let prefillJson: String
    public let targetFormId: String?

    public init(
        id: String,
        badge: String? = nil,
        title: String,
        hint: String? = nil,
        prefillJson: String = "{}",
        targetFormId: String? = nil
    ) {
        self.id = id
        self.badge = badge
        self.title = title
        self.hint = hint
        self.prefillJson = prefillJson
        self.targetFormId = targetFormId
    }

    /// Parses `prefillJson` into typed `HolmValue` pairs (`String`, `Bool`, `Int64`, `Double`).
    public func parsedPrefillValues() -> [String: HolmValue] {
        guard let data = prefillJson.data(using: .utf8),
              let raw = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return [:]
        }
        var result: [String: HolmValue] = [:]
        for (key, value) in raw {
            if let str = value as? String {
                result[key] = .text(str)
            } else if let num = value as? NSNumber {
                if CFGetTypeID(num) == CFBooleanGetTypeID() {
                    result[key] = .bool(num.boolValue)
                } else {
                    let d = num.doubleValue
                    if d.isFinite {
                        let rounded = d.rounded()
                        if rounded == d, abs(d) <= Double(Int64.max) {
                            result[key] = .int(Int64(rounded))
                        } else {
                            result[key] = .float(d)
                        }
                    }
                }
            }
        }
        return result
    }
}

public struct EnumOption: Sendable, Equatable, Hashable, Codable {
    public let value: String
    public let label: String

    public init(value: String, label: String) {
        self.value = value
        self.label = label
    }
}

public enum FieldInputType: Sendable, Equatable, Hashable, Codable {
    case text
    case number
    case integer
    case enumOptions([EnumOption])
    case date
    case datetime
    case toggle
}

// MARK: - Actions, Confirmation, Validation & Outcomes

/// Declarative confirmation gate attached to an action before invoking `executeAction`.
public struct ConfirmSpec: Sendable, Equatable, Hashable, Codable {
    public let title: String
    public let message: String
    public let confirmLabel: String
    public let cancelLabel: String
    public let isDestructive: Bool

    public init(
        title: String,
        message: String,
        confirmLabel: String = "确认",
        cancelLabel: String = "取消",
        isDestructive: Bool = false
    ) {
        self.title = title
        self.message = message
        self.confirmLabel = confirmLabel
        self.cancelLabel = cancelLabel
        self.isDestructive = isDestructive
    }
}

public struct ActionInvocation: Sendable, Equatable, Hashable, Codable {
    public let actionId: String
    public let args: [String: HolmValue]
    public let confirm: ConfirmSpec?

    public init(
        actionId: String,
        args: [String: HolmValue] = [:],
        confirm: ConfirmSpec? = nil
    ) {
        self.actionId = actionId
        self.args = args
        self.confirm = confirm
    }
}

public struct FieldError: Sendable, Equatable, Hashable, Codable {
    public let field: String
    public let message: String

    public init(field: String, message: String) {
        self.field = field
        self.message = message
    }
}

public struct ToastMessage: Sendable, Equatable, Hashable, Codable {
    public let message: String
    public let tone: SemanticTone

    public init(message: String, tone: SemanticTone = .neutral) {
        self.message = message
        self.tone = tone
    }
}

public enum HapticStyle: String, Sendable, Equatable, Hashable, Codable {
    case light
    case medium
    case heavy
    case success
    case warning
    case error
}

public enum NavigationEffect: Sendable, Equatable, Hashable, Codable {
    case push(viewId: String, params: [String: HolmValue])
    case sheet(viewId: String, params: [String: HolmValue])
    case dismiss
}

public struct InsertedRecordRef: Sendable, Equatable, Hashable, Codable {
    public let entityId: String
    public let recordId: String

    public init(entityId: String, recordId: String) {
        self.entityId = entityId
        self.recordId = recordId
    }
}

public struct ActionOutcome: Sendable, Equatable, Codable {
    public let succeeded: Bool
    public let arena: ResolvedArena?
    public let fieldErrors: [FieldError]
    public let navigation: NavigationEffect?
    public let toast: ToastMessage?
    public let haptic: HapticStyle?
    public let viewState: [String: HolmValue]?
    public let mutated: Bool
    public let insertedRecords: [InsertedRecordRef]
    public let hadDelete: Bool
    public let crossIslandNav: CrossIslandNavigationTarget?
    public let crossIslandOutcomes: [CrossIslandStepOutcome]

    public init(
        succeeded: Bool = true,
        arena: ResolvedArena? = nil,
        fieldErrors: [FieldError] = [],
        navigation: NavigationEffect? = nil,
        toast: ToastMessage? = nil,
        haptic: HapticStyle? = nil,
        viewState: [String: HolmValue]? = nil,
        mutated: Bool = false,
        insertedRecords: [InsertedRecordRef] = [],
        hadDelete: Bool = false,
        crossIslandNav: CrossIslandNavigationTarget? = nil,
        crossIslandOutcomes: [CrossIslandStepOutcome] = []
    ) {
        self.succeeded = succeeded
        self.arena = arena
        self.fieldErrors = fieldErrors
        self.navigation = navigation
        self.toast = toast
        self.haptic = haptic
        self.viewState = viewState
        self.mutated = mutated
        self.insertedRecords = insertedRecords
        self.hadDelete = hadDelete
        self.crossIslandNav = crossIslandNav
        self.crossIslandOutcomes = crossIslandOutcomes
    }
}

// MARK: - Chart Payloads

public struct ChartPoint: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { "\(x)#\(label ?? "")" }
    public let x: String
    public let y: Double
    public let label: String?

    public init(x: String, y: Double, label: String? = nil) {
        self.x = x
        self.y = y
        self.label = label
    }
}

public struct ChartThreshold: Sendable, Equatable, Hashable, Codable {
    public let value: Double
    public let label: String?
    public let tone: SemanticTone

    public init(value: Double, label: String? = nil, tone: SemanticTone = .warning) {
        self.value = value
        self.label = label
        self.tone = tone
    }
}

// MARK: - Flat Arena & 18 Primitive Node Kinds

public struct PageProps: Sendable, Equatable, Hashable, Codable {
    public let title: String
    public let subtitle: String?
    public let desktopLayout: String?
    public let toolbarIndices: [UInt32]
    public let archetype: PageArchetype?
    /// Whether the user explicitly chose `desktopLayout` in the layout editor.
    /// `false` for legacy/seed pages so the archetype default still owns form.
    public let layoutExplicit: Bool

    public init(
        title: String,
        subtitle: String? = nil,
        desktopLayout: String? = nil,
        toolbarIndices: [UInt32] = [],
        archetype: PageArchetype? = nil,
        layoutExplicit: Bool = false
    ) {
        self.title = title
        self.subtitle = subtitle
        self.desktopLayout = desktopLayout
        self.toolbarIndices = toolbarIndices
        self.archetype = archetype
        self.layoutExplicit = layoutExplicit
    }
}

public struct SectionProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let subtitle: String?
    public let collapsible: Bool
    public let aiEditable: Bool
    public let variant: SectionVariant?

    public init(
        title: String? = nil,
        subtitle: String? = nil,
        collapsible: Bool = false,
        aiEditable: Bool = true,
        variant: SectionVariant? = nil
    ) {
        self.title = title
        self.subtitle = subtitle
        self.collapsible = collapsible
        self.aiEditable = aiEditable
        self.variant = variant
    }
}

public struct StackProps: Sendable, Equatable, Hashable, Codable {
    public let spacing: Double?
    public let alignment: StackAlignment

    public init(spacing: Double? = nil, alignment: StackAlignment = .leading) {
        self.spacing = spacing
        self.alignment = alignment
    }
}

public struct MetricGridProps: Sendable, Equatable, Hashable, Codable {
    public let columns: Int

    public init(columns: Int = 2) {
        self.columns = columns
    }
}

public struct MetricCardProps: Sendable, Equatable, Hashable, Codable {
    public let label: String
    public let value: String
    public let subtitle: String?
    public let icon: String?
    public let tone: SemanticTone
    public let variant: MetricCardVariant?
    public let targetRatio: Double?
    public let sparkValues: [Double]

    public init(
        label: String,
        value: String,
        subtitle: String? = nil,
        icon: String? = nil,
        tone: SemanticTone = .neutral,
        variant: MetricCardVariant? = nil,
        targetRatio: Double? = nil,
        sparkValues: [Double] = []
    ) {
        self.label = label
        self.value = value
        self.subtitle = subtitle
        self.icon = icon
        self.tone = tone
        self.variant = variant
        self.targetRatio = targetRatio
        self.sparkValues = sparkValues
    }
}

public struct ChartProps: Sendable, Equatable, Hashable, Codable {
    public let chartType: ChartType
    public let title: String?
    public let xLabel: String?
    public let yLabel: String?
    public let points: [ChartPoint]
    public let thresholdLine: ChartThreshold?
    public let tone: SemanticTone

    public init(
        chartType: ChartType,
        title: String? = nil,
        xLabel: String? = nil,
        yLabel: String? = nil,
        points: [ChartPoint],
        thresholdLine: ChartThreshold? = nil,
        tone: SemanticTone = .accent
    ) {
        self.chartType = chartType
        self.title = title
        self.xLabel = xLabel
        self.yLabel = yLabel
        self.points = points
        self.thresholdLine = thresholdLine
        self.tone = tone
    }
}

/// Goal-progress primitive (`current / target`). `ratio` is pre-computed and clamped by `holm-runtime`;
/// the renderer still defends against `NaN` / out-of-range values.
public struct ProgressBarProps: Sendable, Equatable, Hashable, Codable {
    public let label: String?
    public let current: Double
    public let target: Double
    public let ratio: Double
    public let subtitle: String?
    public let showPercentage: Bool
    public let tone: SemanticTone

    public init(
        label: String? = nil,
        current: Double,
        target: Double,
        ratio: Double,
        subtitle: String? = nil,
        showPercentage: Bool = true,
        tone: SemanticTone = .accent
    ) {
        self.label = label
        self.current = current
        self.target = target
        self.ratio = ratio
        self.subtitle = subtitle
        self.showPercentage = showPercentage
        self.tone = tone
    }

    /// Defensive ratio used by the renderer: non-finite values collapse to `0`, finite values clamp to `0...1`.
    public var safeRatio: Double {
        ratio.isFinite ? min(max(ratio, 0), 1) : 0
    }
}

public struct SegmentedOption: Sendable, Equatable, Hashable, Codable {
    public let value: String
    public let label: String
    public let icon: String?

    public init(value: String, label: String, icon: String? = nil) {
        self.value = value
        self.label = label
        self.icon = icon
    }
}

/// Text / enum state switcher bound to `IslandStore.viewState[stateKey]`.
public struct SegmentedControlProps: Sendable, Equatable, Hashable, Codable {
    public let stateKey: String
    public let label: String?
    public let currentValue: String
    public let options: [SegmentedOption]

    public init(
        stateKey: String,
        label: String? = nil,
        currentValue: String,
        options: [SegmentedOption]
    ) {
        self.stateKey = stateKey
        self.label = label
        self.currentValue = currentValue
        self.options = options
    }
}

public struct ListProps: Sendable, Equatable, Hashable, Codable {
    public let emptyStateIndex: UInt32?
    public let onDeleteActionId: String?
    public let sortable: Bool
    public let sortEntity: String?
    public let sortField: String?
    public let rowRecordIds: [String]
    public let reorderDisabledReason: String?
    public let unfilteredTotalCount: UInt32

    public init(
        emptyStateIndex: UInt32? = nil,
        onDeleteActionId: String? = nil,
        sortable: Bool = false,
        sortEntity: String? = nil,
        sortField: String? = nil,
        rowRecordIds: [String] = [],
        reorderDisabledReason: String? = nil,
        unfilteredTotalCount: UInt32 = 0
    ) {
        self.emptyStateIndex = emptyStateIndex
        self.onDeleteActionId = onDeleteActionId
        self.sortable = sortable
        self.sortEntity = sortEntity
        self.sortField = sortField
        self.rowRecordIds = rowRecordIds
        self.reorderDisabledReason = reorderDisabledReason
        self.unfilteredTotalCount = unfilteredTotalCount
    }
}

public struct RecordRowProps: Sendable, Equatable, Hashable, Codable {
    public let recordKey: String
    public let title: String
    public let subtitle: String?
    public let trailing: String?
    public let badge: String?
    public let badgeTone: SemanticTone?
    public let progress: Double?
    public let icon: String?
    public let onTapAction: ActionInvocation?
    public let onDeleteAction: ActionInvocation?
    public let variant: RecordRowVariant?
    public let cardLayout: MicroAtomNode?
    public let fieldValues: [String: String]

    public init(
        recordKey: String,
        title: String,
        subtitle: String? = nil,
        trailing: String? = nil,
        badge: String? = nil,
        badgeTone: SemanticTone? = nil,
        progress: Double? = nil,
        icon: String? = nil,
        onTapAction: ActionInvocation? = nil,
        onDeleteAction: ActionInvocation? = nil,
        variant: RecordRowVariant? = nil,
        cardLayout: MicroAtomNode? = nil,
        fieldValues: [String: String] = [:]
    ) {
        self.recordKey = recordKey
        self.title = title
        self.subtitle = subtitle
        self.trailing = trailing
        self.badge = badge
        self.badgeTone = badgeTone
        self.progress = progress
        self.icon = icon
        self.onTapAction = onTapAction
        self.onDeleteAction = onDeleteAction
        self.variant = variant
        self.cardLayout = cardLayout
        self.fieldValues = fieldValues
    }
}

public struct EmptyStateProps: Sendable, Equatable, Hashable, Codable {
    public let icon: String?
    public let title: String
    public let message: String
    public let actionLabel: String?
    public let action: ActionInvocation?
    public let starterPrompts: [PromptStarterItem]

    public init(
        icon: String? = nil,
        title: String,
        message: String,
        actionLabel: String? = nil,
        action: ActionInvocation? = nil,
        starterPrompts: [PromptStarterItem] = []
    ) {
        self.icon = icon
        self.title = title
        self.message = message
        self.actionLabel = actionLabel
        self.action = action
        self.starterPrompts = starterPrompts
    }
}

public struct TextProps: Sendable, Equatable, Hashable, Codable {
    public let content: String
    public let style: TextStyleKind
    public let tone: SemanticTone

    public init(
        content: String,
        style: TextStyleKind = .body,
        tone: SemanticTone = .neutral
    ) {
        self.content = content
        self.style = style
        self.tone = tone
    }
}

public struct ActionChipsProps: Sendable, Equatable, Hashable, Codable {
    public let scrollable: Bool
    public let customLabel: String?
    public let customFormNodeIndex: UInt32?

    public init(
        scrollable: Bool = true,
        customLabel: String? = nil,
        customFormNodeIndex: UInt32? = nil
    ) {
        self.scrollable = scrollable
        self.customLabel = customLabel
        self.customFormNodeIndex = customFormNodeIndex
    }
}

public struct ChipItemProps: Sendable, Equatable, Hashable, Codable {
    public let label: String
    public let icon: String?
    public let selected: Bool
    public let tone: SemanticTone
    public let action: ActionInvocation

    public init(
        label: String,
        icon: String? = nil,
        selected: Bool = false,
        tone: SemanticTone = .accent,
        action: ActionInvocation
    ) {
        self.label = label
        self.icon = icon
        self.selected = selected
        self.tone = tone
        self.action = action
    }
}

public struct ButtonProps: Sendable, Equatable, Hashable, Codable {
    public let label: String
    public let icon: String?
    public let variant: ButtonVariant
    public let shortcut: String?
    public let disabled: Bool
    public let action: ActionInvocation

    public init(
        label: String,
        icon: String? = nil,
        variant: ButtonVariant = .primary,
        shortcut: String? = nil,
        disabled: Bool = false,
        action: ActionInvocation
    ) {
        self.label = label
        self.icon = icon
        self.variant = variant
        self.shortcut = shortcut
        self.disabled = disabled
        self.action = action
    }
}

public struct IconButtonProps: Sendable, Equatable, Hashable, Codable {
    public let icon: String
    public let accessibilityLabel: String
    public let shortcut: String?
    public let disabled: Bool
    public let tone: SemanticTone
    public let action: ActionInvocation

    public init(
        icon: String,
        accessibilityLabel: String,
        shortcut: String? = nil,
        disabled: Bool = false,
        tone: SemanticTone = .accent,
        action: ActionInvocation
    ) {
        self.icon = icon
        self.accessibilityLabel = accessibilityLabel
        self.shortcut = shortcut
        self.disabled = disabled
        self.tone = tone
        self.action = action
    }
}

public struct SearchBarProps: Sendable, Equatable, Hashable, Codable {
    public let stateKey: String
    public let placeholder: String
    public let currentValue: String

    public init(stateKey: String, placeholder: String, currentValue: String = "") {
        self.stateKey = stateKey
        self.placeholder = placeholder
        self.currentValue = currentValue
    }
}

public struct FormProps: Sendable, Equatable, Hashable, Codable {
    public let entity: String
    public let mode: FormMode
    public let recordId: String?
    public let submitActionId: String
    public let submitLabel: String
    public let initialValues: [String: HolmValue]
    public let fieldDefaults: [String: HolmValue]
    public let presentation: FormPresentation
    public let collapsible: Bool
    public let triggerLabel: String?
    public let aiAssistLabel: String?
    public let samplePrompts: [String]
    public let systemFields: [String]

    public init(
        entity: String,
        mode: FormMode,
        recordId: String? = nil,
        submitActionId: String,
        submitLabel: String = "保存",
        initialValues: [String: HolmValue] = [:],
        fieldDefaults: [String: HolmValue] = [:],
        presentation: FormPresentation = .compact,
        collapsible: Bool = false,
        triggerLabel: String? = nil,
        aiAssistLabel: String? = nil,
        samplePrompts: [String] = [],
        systemFields: [String] = []
    ) {
        self.entity = entity
        self.mode = mode
        self.recordId = recordId
        self.submitActionId = submitActionId
        self.submitLabel = submitLabel
        self.initialValues = initialValues
        self.fieldDefaults = fieldDefaults
        self.presentation = presentation
        self.collapsible = collapsible
        self.triggerLabel = triggerLabel
        self.aiAssistLabel = aiAssistLabel
        self.samplePrompts = samplePrompts
        self.systemFields = systemFields
    }
}

public struct FieldInputProps: Sendable, Equatable, Hashable, Codable {
    public let field: String
    public let label: String
    public let placeholder: String?
    public let fieldType: FieldInputType
    public let required: Bool
    public let defaultValue: HolmValue?
    public let min: Double?
    public let max: Double?
    public let enumLabels: [String: String]
    public let inputStyle: FieldInputStyle
    public let role: FieldInputRole

    public init(
        field: String,
        label: String,
        placeholder: String? = nil,
        fieldType: FieldInputType,
        required: Bool = false,
        defaultValue: HolmValue? = nil,
        min: Double? = nil,
        max: Double? = nil,
        enumLabels: [String: String] = [:],
        inputStyle: FieldInputStyle = .auto,
        role: FieldInputRole = .default
    ) {
        self.field = field
        self.label = label
        self.placeholder = placeholder
        self.fieldType = fieldType
        self.required = required
        self.defaultValue = defaultValue
        self.min = min
        self.max = max
        self.enumLabels = enumLabels
        self.inputStyle = inputStyle
        self.role = role
    }

    /// Effective enum rendering style per Item 99 Auto rules:
    /// 2–3 options → `.segmented`, 4–7 options → `.pills`, >= 8 options → `.dropdown`.
    public var effectiveEnumStyle: FieldInputStyle {
        switch inputStyle {
        case .segmented, .pills, .dropdown:
            return inputStyle
        case .auto, .text, .multiline:
            guard case let .enumOptions(options) = fieldType else { return .dropdown }
            switch options.count {
            case 2...3:
                return .segmented
            case 4...7, 1:
                return .pills
            default:
                return .dropdown
            }
        }
    }

    /// Whether a text field should render as an auto-growing multiline editor.
    public var isMultilineText: Bool {
        guard fieldType == .text else { return false }
        return inputStyle == .multiline || role == .body
    }
}

public struct ErrorPlaceholderProps: Sendable, Equatable, Hashable, Codable {
    public let code: String
    public let message: String
    public let suggestedFixPrompt: String

    public init(code: String, message: String, suggestedFixPrompt: String) {
        self.code = code
        self.message = message
        self.suggestedFixPrompt = suggestedFixPrompt
    }
}

public struct CoverShelfProps: Sendable, Equatable, Hashable, Codable {
    /// Raw IR block title (often a row-title template such as `{{item.name}}`).
    /// Projected so the rename dialog prefills the exact current value.
    public let title: String
    public let columns: Int
    public let tone: SemanticTone
    public let isEmpty: Bool
    public let items: [CoverItemModel]

    public init(title: String = "", columns: Int = 3, tone: SemanticTone = .neutral, isEmpty: Bool = false, items: [CoverItemModel]) {
        self.title = title
        self.columns = max(2, min(5, columns))
        self.tone = tone
        self.isEmpty = isEmpty
        self.items = items
    }
}

public struct KanbanBoardProps: Sendable, Equatable, Hashable, Codable {
    public let groupField: String
    public let tone: SemanticTone
    public let columns: [KanbanColumnModel]
    public let items: [KanbanItemModel]
    public let onMove: ActionInvocation

    public init(
        groupField: String,
        tone: SemanticTone = .neutral,
        columns: [KanbanColumnModel],
        items: [KanbanItemModel],
        onMove: ActionInvocation
    ) {
        self.groupField = groupField
        self.tone = tone
        self.columns = columns
        self.items = items
        self.onMove = onMove
    }
}

public struct QuadrantBoardProps: Sendable, Equatable, Hashable, Codable {
    public let label: String
    public let quadrantLabels: [String]
    public let tone: SemanticTone
    public let points: [QuadrantPointModel]

    public init(
        label: String,
        quadrantLabels: [String],
        tone: SemanticTone = .neutral,
        points: [QuadrantPointModel]
    ) {
        self.label = label
        self.quadrantLabels = quadrantLabels
        self.tone = tone
        self.points = points
    }
}

/// Discriminated union of flat resolved UI primitive payloads.
public enum FlatNodeKind: Sendable, Equatable, Hashable, Codable {
    case page(PageProps)
    case section(SectionProps)
    case vStack(StackProps)
    case hStack(StackProps)
    case metricGrid(MetricGridProps)
    case metricCard(MetricCardProps)
    case chart(ChartProps)
    case list(ListProps)
    case recordRow(RecordRowProps)
    case emptyState(EmptyStateProps)
    case text(TextProps)
    case actionChips(ActionChipsProps)
    case chipItem(ChipItemProps)
    case button(ButtonProps)
    case iconButton(IconButtonProps)
    case searchBar(SearchBarProps)
    case form(FormProps)
    case fieldInput(FieldInputProps)
    case errorPlaceholder(ErrorPlaceholderProps)
    case progressBar(ProgressBarProps)
    case segmentedControl(SegmentedControlProps)
    // v0.4.0 creative interactive primitives (9)
    case heatmapGrid(HeatmapGridProps, onDayTap: ActionInvocation?)
    case liveTimer(LiveTimerProps, onComplete: ActionInvocation?)
    case timeline(TimelineProps)
    case coverShelf(CoverShelfProps)
    case kanbanBoard(KanbanBoardProps)
    case quadrantBoard(QuadrantBoardProps)
    case stampGrid(StampGridProps, onStamp: ActionInvocation?)
    case randomPicker(RandomPickerProps, onPick: ActionInvocation?)
    case mediaGallery(MediaGalleryProps, onAdd: ActionInvocation?)
    case imagePinboard(ImagePinboardProps)
    case filmstrip(FilmstripProps)
    case compareSlider(CompareSliderProps)
    case tactileDial(TactileDialProps, onChange: ActionInvocation?)
    case layoutFrame(LayoutFrameProps)
    case visualPlot(VisualPlotProps, onSelect: ActionInvocation?)
    case pebbleJar(PebbleJarProps, onPebbleTap: ActionInvocation?)
    case livingScene(LivingSceneProps)
    case creativeCanvas(CreativeCanvasProps, onSaveSketch: ActionInvocation?, onMoveItem: ActionInvocation?)
    // v1.2.0 developer primitives (3)
    case codeDiff(CodeDiffProps)
    case logStream(LogStreamProps)
    case jsonTree(JsonTreeProps)
    // v1.3.0 universal command primitives (3)
    case artifactCanvas(ArtifactCanvasProps)
    case nodeGraph(NodeGraphProps)
    case intervalTrack(IntervalTrackProps)
}

// MARK: - IR v1.2 / v1.3.0 Universal Command Primitive Models (`ArtifactCanvas`, `NodeGraph`, `IntervalTrack`)

public struct ArtifactCanvasItem: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let label: String
    public let attachmentId: String?
    public let localImagePath: String?
    public let beforeAttachmentId: String?
    public let beforeLocalImagePath: String?
    public let beforeLabel: String?
    public let afterLabel: String?
    public let caption: String?

    public init(
        id: String,
        label: String,
        attachmentId: String? = nil,
        localImagePath: String? = nil,
        beforeAttachmentId: String? = nil,
        beforeLocalImagePath: String? = nil,
        beforeLabel: String? = nil,
        afterLabel: String? = nil,
        caption: String? = nil
    ) {
        self.id = id
        self.label = label
        self.attachmentId = attachmentId
        self.localImagePath = localImagePath
        self.beforeAttachmentId = beforeAttachmentId
        self.beforeLocalImagePath = beforeLocalImagePath
        self.beforeLabel = beforeLabel
        self.afterLabel = afterLabel
        self.caption = caption
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case label
        case attachmentId = "attachment_id"
        case localImagePath = "local_image_path"
        case beforeAttachmentId = "before_attachment_id"
        case beforeLocalImagePath = "before_local_image_path"
        case beforeLabel = "before_label"
        case afterLabel = "after_label"
        case caption
    }
}

public struct ArtifactCheckItem: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let label: String
    public let status: String
    public let detail: String?

    public init(id: String, label: String, status: String = "pending", detail: String? = nil) {
        self.id = id
        self.label = label
        self.status = status
        self.detail = detail
    }
}

public struct ArtifactCanvasProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let mode: String
    public let items: [ArtifactCanvasItem]
    public let checks: [ArtifactCheckItem]
    public let allowPinAnnotations: Bool
    public let emptyMessage: String?

    public init(
        title: String? = nil,
        mode: String = "single",
        items: [ArtifactCanvasItem] = [],
        checks: [ArtifactCheckItem] = [],
        allowPinAnnotations: Bool = true,
        emptyMessage: String? = nil
    ) {
        self.title = title
        self.mode = mode
        self.items = items
        self.checks = checks
        self.allowPinAnnotations = allowPinAnnotations
        self.emptyMessage = emptyMessage
    }
}

public struct NodeGraphNode: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let label: String
    public let subtitle: String?
    public let group: String?
    public let status: String
    public let detail: String?
    public let badges: [String]
    public let layer: UInt32
    public let orderInLayer: UInt32

    public init(
        id: String,
        label: String,
        subtitle: String? = nil,
        group: String? = nil,
        status: String = "idle",
        detail: String? = nil,
        badges: [String] = [],
        layer: UInt32 = 0,
        orderInLayer: UInt32 = 0
    ) {
        self.id = id
        self.label = label
        self.subtitle = subtitle
        self.group = group
        self.status = status
        self.detail = detail
        self.badges = badges
        self.layer = layer
        self.orderInLayer = orderInLayer
    }

    private enum CodingKeys: String, CodingKey {
        case id, label, subtitle, group, status, detail, badges, layer
        case orderInLayer = "order_in_layer"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        label = try c.decode(String.self, forKey: .label)
        subtitle = try? c.decodeIfPresent(String.self, forKey: .subtitle)
        group = try? c.decodeIfPresent(String.self, forKey: .group)
        status = (try? c.decodeIfPresent(String.self, forKey: .status)) ?? "idle"
        detail = try? c.decodeIfPresent(String.self, forKey: .detail)
        badges = (try? c.decodeIfPresent([String].self, forKey: .badges)) ?? []
        layer = (try? c.decodeIfPresent(UInt32.self, forKey: .layer)) ?? 0
        orderInLayer = (try? c.decodeIfPresent(UInt32.self, forKey: .orderInLayer)) ?? 0
    }
}

public struct NodeGraphEdge: Sendable, Equatable, Hashable, Codable {
    public let from: String
    public let to: String
    public let label: String?
    public let style: String

    public init(from: String, to: String, label: String? = nil, style: String = "solid") {
        self.from = from
        self.to = to
        self.label = label
        self.style = style
    }

    private enum CodingKeys: String, CodingKey {
        case from, to, label, style
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        from = try c.decode(String.self, forKey: .from)
        to = try c.decode(String.self, forKey: .to)
        label = try? c.decodeIfPresent(String.self, forKey: .label)
        style = (try? c.decodeIfPresent(String.self, forKey: .style)) ?? "solid"
    }
}

public struct NodeGraphProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let layout: String
    public let direction: String
    public let nodes: [NodeGraphNode]
    public let edges: [NodeGraphEdge]
    public let layerCount: UInt32
    public let selectable: Bool
    public let emptyMessage: String?

    public init(
        title: String? = nil,
        layout: String = "dag",
        direction: String = "lr",
        nodes: [NodeGraphNode] = [],
        edges: [NodeGraphEdge] = [],
        layerCount: UInt32 = 1,
        selectable: Bool = false,
        emptyMessage: String? = nil
    ) {
        self.title = title
        self.layout = layout
        self.direction = direction
        self.nodes = nodes
        self.edges = edges
        self.layerCount = max(1, layerCount)
        self.selectable = selectable
        self.emptyMessage = emptyMessage
    }
}

public struct IntervalTrackEntry: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let parentId: String?
    public let lane: String?
    public let label: String
    public let startMs: UInt64
    public let durationMs: UInt64
    public let status: String
    public let metricBadge: String?
    public let detail: String?
    public let depth: UInt32
    public let hasChildren: Bool

    public init(
        id: String,
        parentId: String? = nil,
        lane: String? = nil,
        label: String,
        startMs: UInt64,
        durationMs: UInt64,
        status: String = "ok",
        metricBadge: String? = nil,
        detail: String? = nil,
        depth: UInt32 = 0,
        hasChildren: Bool = false
    ) {
        self.id = id
        self.parentId = parentId
        self.lane = lane
        self.label = label
        self.startMs = startMs
        self.durationMs = durationMs
        self.status = status
        self.metricBadge = metricBadge
        self.detail = detail
        self.depth = depth
        self.hasChildren = hasChildren
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case parentId = "parent_id"
        case lane, label
        case startMs = "start_ms"
        case durationMs = "duration_ms"
        case status
        case metricBadge = "metric_badge"
        case detail, depth
        case hasChildren = "has_children"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        parentId = try? c.decodeIfPresent(String.self, forKey: .parentId)
        lane = try? c.decodeIfPresent(String.self, forKey: .lane)
        label = try c.decode(String.self, forKey: .label)
        startMs = try c.decode(UInt64.self, forKey: .startMs)
        durationMs = try c.decode(UInt64.self, forKey: .durationMs)
        status = (try? c.decodeIfPresent(String.self, forKey: .status)) ?? "ok"
        metricBadge = try? c.decodeIfPresent(String.self, forKey: .metricBadge)
        detail = try? c.decodeIfPresent(String.self, forKey: .detail)
        depth = (try? c.decodeIfPresent(UInt32.self, forKey: .depth)) ?? 0
        hasChildren = (try? c.decodeIfPresent(Bool.self, forKey: .hasChildren)) ?? false
    }
}

public struct IntervalTrackProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let mode: String
    public let totalMs: UInt64
    public let unitLabel: String?
    public let intervals: [IntervalTrackEntry]
    public let emptyMessage: String?

    public init(
        title: String? = nil,
        mode: String = "waterfall",
        totalMs: UInt64 = 1,
        unitLabel: String? = nil,
        intervals: [IntervalTrackEntry] = [],
        emptyMessage: String? = nil
    ) {
        self.title = title
        self.mode = mode
        self.totalMs = max(1, totalMs)
        self.unitLabel = unitLabel
        self.intervals = intervals
        self.emptyMessage = emptyMessage
    }
}

// MARK: - IR v1.1 / v1.2.0 Developer Primitive Models (`CodeDiff`, `LogStream`, `JsonTree`)

public enum DiffLineKind: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case context
    case added
    case removed
    case hunkHeader = "hunk_header"
    case fileHeader = "file_header"
}

public struct DiffLine: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { "\(kind.rawValue):\(oldLine.map(String.init) ?? "-"):\(newLine.map(String.init) ?? "-"):\(text)" }
    public let kind: DiffLineKind
    public let oldLine: UInt32?
    public let newLine: UInt32?
    public let text: String

    public init(kind: DiffLineKind, oldLine: UInt32? = nil, newLine: UInt32? = nil, text: String) {
        self.kind = kind
        self.oldLine = oldLine
        self.newLine = newLine
        self.text = text
    }
}

public struct CodeDiffProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let filePath: String?
    public let language: String
    public let viewMode: String
    public let lines: [DiffLine]
    public let additions: UInt32
    public let deletions: UInt32
    public let totalLines: UInt32
    public let truncated: Bool
    public let rawDiff: String
    public let emptyMessage: String?

    public init(
        title: String? = nil,
        filePath: String? = nil,
        language: String = "plain",
        viewMode: String = "unified",
        lines: [DiffLine] = [],
        additions: UInt32 = 0,
        deletions: UInt32 = 0,
        totalLines: UInt32 = 0,
        truncated: Bool = false,
        rawDiff: String = "",
        emptyMessage: String? = nil
    ) {
        self.title = title
        self.filePath = filePath
        self.language = language
        self.viewMode = viewMode
        self.lines = lines
        self.additions = additions
        self.deletions = deletions
        self.totalLines = totalLines
        self.truncated = truncated
        self.rawDiff = rawDiff
        self.emptyMessage = emptyMessage
    }
}

public enum LogLevelKind: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case debug
    case info
    case warn
    case error
    case success
}

public struct LogStreamEntry: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let timestamp: String?
    public let level: LogLevelKind
    public let group: String?
    public let message: String
    public let detail: String?

    public init(
        id: String,
        timestamp: String? = nil,
        level: LogLevelKind = .info,
        group: String? = nil,
        message: String,
        detail: String? = nil
    ) {
        self.id = id
        self.timestamp = timestamp
        self.level = level
        self.group = group
        self.message = message
        self.detail = detail
    }
}

public struct LogStreamProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let entries: [LogStreamEntry]
    public let defaultCollapsed: Bool
    public let showLevelFilter: Bool
    public let infoCount: UInt32
    public let warnCount: UInt32
    public let errorCount: UInt32
    public let successCount: UInt32
    public let truncated: Bool
    public let rawLog: String
    public let emptyMessage: String?

    public init(
        title: String? = nil,
        entries: [LogStreamEntry] = [],
        defaultCollapsed: Bool = false,
        showLevelFilter: Bool = true,
        infoCount: UInt32 = 0,
        warnCount: UInt32 = 0,
        errorCount: UInt32 = 0,
        successCount: UInt32 = 0,
        truncated: Bool = false,
        rawLog: String = "",
        emptyMessage: String? = nil
    ) {
        self.title = title
        self.entries = entries
        self.defaultCollapsed = defaultCollapsed
        self.showLevelFilter = showLevelFilter
        self.infoCount = infoCount
        self.warnCount = warnCount
        self.errorCount = errorCount
        self.successCount = successCount
        self.truncated = truncated
        self.rawLog = rawLog
        self.emptyMessage = emptyMessage
    }
}

public enum JsonValueKind: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case object
    case array
    case string
    case number
    case bool
    case null
}

public struct JsonTreeNode: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: UInt32
    public let parentId: UInt32?
    public let depth: UInt32
    public let path: String
    public let key: String?
    public let valueKind: JsonValueKind
    public let valueText: String
    public let childCount: UInt32

    public init(
        id: UInt32,
        parentId: UInt32? = nil,
        depth: UInt32 = 0,
        path: String,
        key: String? = nil,
        valueKind: JsonValueKind,
        valueText: String,
        childCount: UInt32 = 0
    ) {
        self.id = id
        self.parentId = parentId
        self.depth = depth
        self.path = path
        self.key = key
        self.valueKind = valueKind
        self.valueText = valueText
        self.childCount = childCount
    }
}

public struct JsonTreeProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let nodes: [JsonTreeNode]
    public let initialExpandDepth: UInt32
    public let searchable: Bool
    public let rootSummary: String
    public let rawJson: String
    public let parseError: String?
    public let truncated: Bool
    public let emptyMessage: String?

    public init(
        title: String? = nil,
        nodes: [JsonTreeNode] = [],
        initialExpandDepth: UInt32 = 2,
        searchable: Bool = true,
        rootSummary: String = "",
        rawJson: String = "",
        parseError: String? = nil,
        truncated: Bool = false,
        emptyMessage: String? = nil
    ) {
        self.title = title
        self.nodes = nodes
        self.initialExpandDepth = initialExpandDepth
        self.searchable = searchable
        self.rootSummary = rootSummary
        self.rawJson = rawJson
        self.parseError = parseError
        self.truncated = truncated
        self.emptyMessage = emptyMessage
    }
}

// MARK: - IR v1.0 Orthogonal Layout, Style, MicroAtoms & VisualPlot Models

public let holmMaxMicroAtomDepth: Int = 3
public let holmMaxMicroAtomChildren: Int = 6
public let holmMaxMicroAtomNodes: Int = 16
public let holmMaxToneExprBytes: Int = 256
public let holmMaxPebbles: Int = 60

public enum PageArchetype: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case heroCockpit = "hero_cockpit"
    case editorialMagazine = "editorial_magazine"
    case artifactCard = "artifact_card"
    case journeyPath = "journey_path"
    case workbenchSplit = "workbench_split"
}

public enum NodeSurface: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case inherit
    case card
    case tinted
    case translucent
    case outlined
    case inverted
}

public enum NodeEmphasis: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case subtle
    case `default`
    case elevated
    case hero
}

public enum NodeShape: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case themeDefault = "theme_default"
    case sharp
    case rounded
    case pill
    case chamfer
}

public enum NodeSpan: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case one = "1"
    case two = "2"
    case full
}

public enum NodePattern: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case none
    case dots
    case grid
    case diagonal
    case paperGrain = "paper_grain"
    case linenWeave = "linen_weave"
    case halftoneSoft = "halftone_soft"
    case terrazzoSubtle = "terrazzo_subtle"
}

public enum NodeMotion: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case none
    case spring
    case float
    case pulse
}

public struct NodeStyle: Sendable, Equatable, Hashable, Codable {
    public let surface: NodeSurface
    public let emphasis: NodeEmphasis
    public let shape: NodeShape
    public let span: NodeSpan
    public let rowSpan: UInt8?
    public let pattern: NodePattern
    public let motion: NodeMotion

    public init(
        surface: NodeSurface = .inherit,
        emphasis: NodeEmphasis = .default,
        shape: NodeShape = .themeDefault,
        span: NodeSpan = .one,
        rowSpan: UInt8? = nil,
        pattern: NodePattern = .none,
        motion: NodeMotion = .none
    ) {
        self.surface = surface
        self.emphasis = emphasis
        self.shape = shape
        self.span = span
        self.rowSpan = rowSpan.map { min(max($0, 1), 2) }
        self.pattern = pattern
        self.motion = motion
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.surface = try c.decodeIfPresent(NodeSurface.self, forKey: .surface) ?? .inherit
        self.emphasis = try c.decodeIfPresent(NodeEmphasis.self, forKey: .emphasis) ?? .default
        self.shape = try c.decodeIfPresent(NodeShape.self, forKey: .shape) ?? .themeDefault
        self.span = try c.decodeIfPresent(NodeSpan.self, forKey: .span) ?? .one
        let rawRowSpan = try c.decodeIfPresent(UInt8.self, forKey: .rowSpan)
        self.rowSpan = rawRowSpan.map { min(max($0, 1), 2) }
        self.pattern = try c.decodeIfPresent(NodePattern.self, forKey: .pattern) ?? .none
        self.motion = try c.decodeIfPresent(NodeMotion.self, forKey: .motion) ?? .none
    }

    public var isDefault: Bool {
        surface == .inherit
            && emphasis == .default
            && shape == .themeDefault
            && span == .one
            && (rowSpan ?? 1) == 1
            && pattern == .none
            && motion == .none
    }
}

public enum CrossFilterSpec: Sendable, Equatable, Hashable, Codable {
    case source(channel: String, valueField: String)
    case target(channel: String, matchField: String)

    private enum CodingKeys: String, CodingKey {
        case role
        case channel
        case valueField = "value_field"
        case matchField = "match_field"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let role = try c.decode(String.self, forKey: .role)
        let channel = try c.decode(String.self, forKey: .channel)
        switch role {
        case "source":
            self = .source(channel: channel, valueField: try c.decode(String.self, forKey: .valueField))
        case "target":
            self = .target(channel: channel, matchField: try c.decode(String.self, forKey: .matchField))
        default:
            throw DecodingError.dataCorruptedError(
                forKey: .role,
                in: c,
                debugDescription: "Unknown CrossFilterSpec role: \(role)"
            )
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .source(channel, valueField):
            try c.encode("source", forKey: .role)
            try c.encode(channel, forKey: .channel)
            try c.encode(valueField, forKey: .valueField)
        case let .target(channel, matchField):
            try c.encode("target", forKey: .role)
            try c.encode(channel, forKey: .channel)
            try c.encode(matchField, forKey: .matchField)
        }
    }
}

public enum MetricCardVariant: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case tile
    case hero
    case gauge
    case ring
    case spark
    case ticker
}

public enum RecordRowVariant: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case list
    case ticket
    case card
    case bubble
    case compact
}

public enum SectionVariant: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case card
    case bare
    case notebook
    case terminal
}

public enum MicroMeterKind: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case bar
    case ring
    case dots
}

public enum MicroThumbAspect: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case square
    case portrait
    case landscape
}

public enum SparkMark: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case line
    case bar
    case area
}

/// Bounded micro-atom card layout tree (depth `<= 3`, direct children `<= 6`, total nodes `<= 16`).
public indirect enum MicroAtomNode: Sendable, Equatable, Hashable, Codable {
    case row(spacing: UInt8? = nil, children: [MicroAtomNode])
    case col(spacing: UInt8? = nil, children: [MicroAtomNode])
    case microText(value: String, style: TextStyleKind? = nil, maxLines: UInt8? = nil, toneExpr: String? = nil)
    case microBadge(label: String, icon: String? = nil, toneExpr: String? = nil)
    case microMeter(current: String, target: String, kind: MicroMeterKind? = nil, toneExpr: String? = nil)
    case microThumb(field: String, aspect: MicroThumbAspect? = nil)
    case microSpark(data: String, mark: SparkMark? = nil, toneExpr: String? = nil)
    case microSpacer(weight: UInt8? = nil)

    public var depth: Int {
        switch self {
        case let .row(_, children), let .col(_, children):
            return 1 + (children.map(\.depth).max() ?? 0)
        case .microText, .microBadge, .microMeter, .microThumb, .microSpark, .microSpacer:
            return 1
        }
    }

    public var totalNodeCount: Int {
        switch self {
        case let .row(_, children), let .col(_, children):
            return 1 + children.reduce(0) { $0 + $1.totalNodeCount }
        case .microText, .microBadge, .microMeter, .microThumb, .microSpark, .microSpacer:
            return 1
        }
    }

    public var maxChildCount: Int {
        switch self {
        case let .row(_, children), let .col(_, children):
            return max(children.count, children.map(\.maxChildCount).max() ?? 0)
        case .microText, .microBadge, .microMeter, .microThumb, .microSpark, .microSpacer:
            return 0
        }
    }

    public var isWithinBounds: Bool {
        depth <= holmMaxMicroAtomDepth
            && maxChildCount <= holmMaxMicroAtomChildren
            && totalNodeCount <= holmMaxMicroAtomNodes
    }

    private enum CodingKeys: String, CodingKey {
        case atom, spacing, children, value, style
        case maxLines = "max_lines"
        case toneExpr = "tone_expr"
        case label, icon, current, target, kind, field, aspect, data, mark, weight
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let atom = try c.decode(String.self, forKey: .atom)
        switch atom {
        case "row":
            self = .row(
                spacing: try c.decodeIfPresent(UInt8.self, forKey: .spacing),
                children: try c.decodeIfPresent([MicroAtomNode].self, forKey: .children) ?? []
            )
        case "col":
            self = .col(
                spacing: try c.decodeIfPresent(UInt8.self, forKey: .spacing),
                children: try c.decodeIfPresent([MicroAtomNode].self, forKey: .children) ?? []
            )
        case "micro_text":
            self = .microText(
                value: try c.decode(String.self, forKey: .value),
                style: try c.decodeIfPresent(TextStyleKind.self, forKey: .style),
                maxLines: try c.decodeIfPresent(UInt8.self, forKey: .maxLines),
                toneExpr: try c.decodeIfPresent(String.self, forKey: .toneExpr)
            )
        case "micro_badge":
            self = .microBadge(
                label: try c.decode(String.self, forKey: .label),
                icon: try c.decodeIfPresent(String.self, forKey: .icon),
                toneExpr: try c.decodeIfPresent(String.self, forKey: .toneExpr)
            )
        case "micro_meter":
            self = .microMeter(
                current: try c.decode(String.self, forKey: .current),
                target: try c.decode(String.self, forKey: .target),
                kind: try c.decodeIfPresent(MicroMeterKind.self, forKey: .kind),
                toneExpr: try c.decodeIfPresent(String.self, forKey: .toneExpr)
            )
        case "micro_thumb":
            self = .microThumb(
                field: try c.decode(String.self, forKey: .field),
                aspect: try c.decodeIfPresent(MicroThumbAspect.self, forKey: .aspect)
            )
        case "micro_spark":
            self = .microSpark(
                data: try c.decode(String.self, forKey: .data),
                mark: try c.decodeIfPresent(SparkMark.self, forKey: .mark),
                toneExpr: try c.decodeIfPresent(String.self, forKey: .toneExpr)
            )
        case "micro_spacer":
            self = .microSpacer(weight: try c.decodeIfPresent(UInt8.self, forKey: .weight))
        default:
            throw DecodingError.dataCorruptedError(
                forKey: .atom,
                in: c,
                debugDescription: "Unknown MicroAtomNode atom: \(atom)"
            )
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .row(spacing, children):
            try c.encode("row", forKey: .atom)
            try c.encodeIfPresent(spacing, forKey: .spacing)
            try c.encode(children, forKey: .children)
        case let .col(spacing, children):
            try c.encode("col", forKey: .atom)
            try c.encodeIfPresent(spacing, forKey: .spacing)
            try c.encode(children, forKey: .children)
        case let .microText(value, style, maxLines, toneExpr):
            try c.encode("micro_text", forKey: .atom)
            try c.encode(value, forKey: .value)
            try c.encodeIfPresent(style, forKey: .style)
            try c.encodeIfPresent(maxLines, forKey: .maxLines)
            try c.encodeIfPresent(toneExpr, forKey: .toneExpr)
        case let .microBadge(label, icon, toneExpr):
            try c.encode("micro_badge", forKey: .atom)
            try c.encode(label, forKey: .label)
            try c.encodeIfPresent(icon, forKey: .icon)
            try c.encodeIfPresent(toneExpr, forKey: .toneExpr)
        case let .microMeter(current, target, kind, toneExpr):
            try c.encode("micro_meter", forKey: .atom)
            try c.encode(current, forKey: .current)
            try c.encode(target, forKey: .target)
            try c.encodeIfPresent(kind, forKey: .kind)
            try c.encodeIfPresent(toneExpr, forKey: .toneExpr)
        case let .microThumb(field, aspect):
            try c.encode("micro_thumb", forKey: .atom)
            try c.encode(field, forKey: .field)
            try c.encodeIfPresent(aspect, forKey: .aspect)
        case let .microSpark(data, mark, toneExpr):
            try c.encode("micro_spark", forKey: .atom)
            try c.encode(data, forKey: .data)
            try c.encodeIfPresent(mark, forKey: .mark)
            try c.encodeIfPresent(toneExpr, forKey: .toneExpr)
        case let .microSpacer(weight):
            try c.encode("micro_spacer", forKey: .atom)
            try c.encodeIfPresent(weight, forKey: .weight)
        }
    }
}

public enum LayoutFrameKind: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case bentoGrid = "bento_grid"
    case tabs
    case carousel
    case viewLens = "view_lens"
}

public struct FrameTabSpec: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let label: String
    public let icon: String?

    public init(id: String, label: String, icon: String? = nil) {
        self.id = id
        self.label = label
        self.icon = icon
    }
}

public enum ViewLensMode: String, CaseIterable, Sendable, Equatable, Hashable, Codable, Identifiable {
    case kanban
    case quadrant
    case shelf
    case timeline
    case list

    public var id: String { rawValue }

    public var localizedLabel: String {
        if HolmKitL10n.isEnglish() {
            switch self {
            case .kanban: return "Board"
            case .quadrant: return "Quadrant"
            case .shelf: return "Shelf"
            case .timeline: return "Timeline"
            case .list: return "List"
            }
        }
        switch self {
        case .kanban: return "看板"
        case .quadrant: return "四象限"
        case .shelf: return "书架"
        case .timeline: return "时间轴"
        case .list: return "列表"
        }
    }

    public var systemImage: String {
        switch self {
        case .kanban: return "rectangle.split.3x1"
        case .quadrant: return "square.grid.2x2"
        case .shelf: return "books.vertical"
        case .timeline: return "clock.arrow.circlepath"
        case .list: return "list.bullet"
        }
    }
}

public struct ViewLensSpec: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let label: String
    public let icon: String?
    public let mode: ViewLensMode
    public let groupField: String?
    public let xField: String?
    public let yField: String?
    public let coverField: String?
    public let dateField: String?
    public let title: String?
    public let subtitle: String?
    public let badge: String?

    public init(
        id: String,
        label: String,
        icon: String? = nil,
        mode: ViewLensMode,
        groupField: String? = nil,
        xField: String? = nil,
        yField: String? = nil,
        coverField: String? = nil,
        dateField: String? = nil,
        title: String? = nil,
        subtitle: String? = nil,
        badge: String? = nil
    ) {
        self.id = id
        self.label = label
        self.icon = icon
        self.mode = mode
        self.groupField = groupField
        self.xField = xField
        self.yField = yField
        self.coverField = coverField
        self.dateField = dateField
        self.title = title
        self.subtitle = subtitle
        self.badge = badge
    }
}

/// Shared single-query row projection consumed by `ViewLensView` across all 5 lenses.
public struct ViewLensItem: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let title: String
    public let subtitle: String?
    public let badge: String?
    public let badgeTone: SemanticTone?
    public let group: String
    public let dateLabel: String?
    public let xNorm: Double?
    public let yNorm: Double?
    public let coverAttachmentId: String?
    public let icon: String?
    public let onTap: ActionInvocation?

    public init(
        id: String,
        title: String,
        subtitle: String? = nil,
        badge: String? = nil,
        badgeTone: SemanticTone? = nil,
        group: String = "默认",
        dateLabel: String? = nil,
        xNorm: Double? = nil,
        yNorm: Double? = nil,
        coverAttachmentId: String? = nil,
        icon: String? = nil,
        onTap: ActionInvocation? = nil
    ) {
        self.id = id
        self.title = title
        self.subtitle = subtitle
        self.badge = badge
        self.badgeTone = badgeTone
        self.group = group
        self.dateLabel = dateLabel
        self.xNorm = xNorm
        self.yNorm = yNorm
        self.coverAttachmentId = coverAttachmentId
        self.icon = icon
        self.onTap = onTap
    }
}

public enum PlotMark: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case bar
    case line
    case area
    case point
    case arc
    case lollipop
    case band
}

public struct PlotReferenceLine: Sendable, Equatable, Hashable, Codable {
    public let value: Double
    public let label: String?
    public let tone: SemanticTone?
    public let dashed: Bool

    public init(value: Double, label: String? = nil, tone: SemanticTone? = nil, dashed: Bool = true) {
        self.value = value
        self.label = label
        self.tone = tone
        self.dashed = dashed
    }
}

public enum PlotAnnotation: Sendable, Equatable, Hashable, Codable {
    case peak(label: String? = nil, tone: SemanticTone? = nil)
    case trough(label: String? = nil, tone: SemanticTone? = nil)
    case anomaly(zThreshold: Double? = nil, label: String? = nil, tone: SemanticTone? = nil)
    case pointIndex(index: Int, label: String, tone: SemanticTone? = nil)
}

public struct PlotBandRange: Sendable, Equatable, Hashable, Codable {
    public let low: Double
    public let high: Double

    public init(low: Double, high: Double) {
        self.low = low
        self.high = high
    }
}

/// Full props for IR v1.0 `LayoutFrame` (`bento_grid` / `tabs` / `carousel` / `view_lens`).
public struct LayoutFrameProps: Sendable, Equatable, Hashable, Codable {
    public let frameKind: String
    public let columns: UInt8?
    public let stateKey: String?
    public let data: String?
    public let snap: Bool?
    public let tabs: [FrameTabSpec]
    public let lenses: [ViewLensSpec]
    public let lensItems: [ViewLensItem]
    public let cardLayout: MicroAtomNode?

    public init(
        frameKind: String,
        columns: UInt8? = nil,
        stateKey: String? = nil,
        data: String? = nil,
        snap: Bool? = nil,
        tabs: [FrameTabSpec] = [],
        lenses: [ViewLensSpec] = [],
        lensItems: [ViewLensItem] = [],
        cardLayout: MicroAtomNode? = nil
    ) {
        self.frameKind = frameKind
        self.columns = columns
        self.stateKey = stateKey
        self.data = data
        self.snap = snap
        self.tabs = tabs
        self.lenses = lenses
        self.lensItems = lensItems
        self.cardLayout = cardLayout
    }

    public var resolvedKind: LayoutFrameKind {
        LayoutFrameKind(rawValue: frameKind) ?? .bentoGrid
    }
}

/// Full props for IR v1.0 `VisualPlot` (Canvas grammar-of-graphics chart with bands, rules, annotations & cross-filter).
public struct VisualPlotProps: Sendable, Equatable, Hashable, Codable {
    public let mark: String
    public let title: String?
    public let yLabel: String?
    public let tone: SemanticTone?
    public let crossFilterKey: String?
    public let points: [ChartPoint]
    public let bandRanges: [PlotBandRange]
    public let referenceLines: [PlotReferenceLine]
    public let annotations: [PlotAnnotation]

    public init(
        mark: String,
        title: String? = nil,
        yLabel: String? = nil,
        tone: SemanticTone? = nil,
        crossFilterKey: String? = nil,
        points: [ChartPoint] = [],
        bandRanges: [PlotBandRange] = [],
        referenceLines: [PlotReferenceLine] = [],
        annotations: [PlotAnnotation] = []
    ) {
        self.mark = mark
        self.title = title
        self.yLabel = yLabel
        self.tone = tone
        self.crossFilterKey = crossFilterKey
        self.points = points
        self.bandRanges = bandRanges
        self.referenceLines = referenceLines
        self.annotations = annotations
    }

    public var resolvedMark: PlotMark {
        PlotMark(rawValue: mark) ?? .bar
    }
}

/// Full props for IR v1.0 `PebbleJar` (WS-C delegates rendering; WS-B ships default placeholder).
public struct SettledPebbleModel: Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let label: String
    public let x: Double
    public let y: Double
    public let radius: Double
    public let rotation: Double
    public let tone: SemanticTone

    public init(
        recordId: String,
        label: String,
        x: Double,
        y: Double,
        radius: Double,
        rotation: Double,
        tone: SemanticTone
    ) {
        self.recordId = recordId
        self.label = label
        self.x = x
        self.y = y
        self.radius = radius
        self.rotation = rotation
        self.tone = tone
    }
}

public struct ResolvedLiveVectorFrameModel: Sendable, Equatable, Hashable, Codable {
    public let preset: String
    public let value: Double
    public let maxValue: Double
    public let ratio: Double
    public let stage: Int
    public let tone: SemanticTone

    public init(
        preset: String,
        value: Double,
        maxValue: Double,
        ratio: Double,
        stage: Int,
        tone: SemanticTone
    ) {
        self.preset = preset
        self.value = value
        self.maxValue = maxValue
        self.ratio = ratio
        self.stage = stage
        self.tone = tone
    }
}

public struct ResolvedDioramaStateModel: Sendable, Equatable, Hashable, Codable {
    public let dayPhase: String
    public let weather: String
    public let flourishLevel: Int
    public let beaconLit: Bool

    public init(
        dayPhase: String,
        weather: String,
        flourishLevel: Int,
        beaconLit: Bool
    ) {
        self.dayPhase = dayPhase
        self.weather = weather
        self.flourishLevel = flourishLevel
        self.beaconLit = beaconLit
    }
}

public struct PebbleJarProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let jarShape: String
    public let shakeEnabled: Bool
    public let overflowCount: UInt32
    public let pebbles: [SettledPebbleModel]

    public init(
        title: String?,
        jarShape: String,
        shakeEnabled: Bool,
        overflowCount: UInt32,
        pebbles: [SettledPebbleModel] = []
    ) {
        self.title = title
        self.jarShape = jarShape
        self.shakeEnabled = shakeEnabled
        self.overflowCount = overflowCount
        self.pebbles = pebbles
    }
}

/// Full props for IR v1.0 `LivingScene` (carries real resolved vector/diorama state).
public struct LivingSceneProps: Sendable, Equatable, Hashable, Codable {
    public let sceneKind: String
    public let title: String?
    public let caption: String?
    public let tone: SemanticTone?
    public let vectorFrame: ResolvedLiveVectorFrameModel?
    public let dioramaState: ResolvedDioramaStateModel?

    public init(
        sceneKind: String,
        title: String?,
        caption: String?,
        tone: SemanticTone?,
        vectorFrame: ResolvedLiveVectorFrameModel? = nil,
        dioramaState: ResolvedDioramaStateModel? = nil
    ) {
        self.sceneKind = sceneKind
        self.title = title
        self.caption = caption
        self.tone = tone
        self.vectorFrame = vectorFrame
        self.dioramaState = dioramaState
    }
}

/// Full props for IR v1.0 `CreativeCanvas` (WS-C delegates rendering; WS-B ships default placeholder).
public struct CreativeCanvasProps: Sendable, Equatable, Hashable, Codable {
    public let canvasKind: String
    public let title: String?
    public let baseAttachmentId: String?

    public init(canvasKind: String, title: String?, baseAttachmentId: String?) {
        self.canvasKind = canvasKind
        self.title = title
        self.baseAttachmentId = baseAttachmentId
    }
}

/// Strictly local read-only proactive agent routine (SQLite v8).
public struct AgentRoutineModel: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let routineId: String
    public let islandId: String?
    public let title: String
    public let promptText: String
    public let triggerKind: String
    public let triggerJson: String
    public let cooldownBucket: String
    public let lastFiredKey: String?
    public let enabled: Bool
    public let readOnly: Bool
    public let createdAt: Int64
    public let updatedAt: Int64

    public var id: String { routineId }

    public init(
        routineId: String,
        islandId: String?,
        title: String,
        promptText: String,
        triggerKind: String,
        triggerJson: String,
        cooldownBucket: String,
        lastFiredKey: String?,
        enabled: Bool,
        readOnly: Bool,
        createdAt: Int64,
        updatedAt: Int64
    ) {
        self.routineId = routineId
        self.islandId = islandId
        self.title = title
        self.promptText = promptText
        self.triggerKind = triggerKind
        self.triggerJson = triggerJson
        self.cooldownBucket = cooldownBucket
        self.lastFiredKey = lastFiredKey
        self.enabled = enabled
        self.readOnly = readOnly
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }
}

/// Input payload for creating or updating a local read-only agent routine.
public struct UpsertAgentRoutineInput: Sendable, Equatable, Hashable, Codable {
    public let routineId: String
    public let islandId: String?
    public let title: String
    public let promptText: String
    public let triggerKind: String
    public let triggerJson: String
    public let cooldownBucket: String
    public let enabled: Bool

    public init(
        routineId: String,
        islandId: String?,
        title: String,
        promptText: String,
        triggerKind: String,
        triggerJson: String,
        cooldownBucket: String,
        enabled: Bool
    ) {
        self.routineId = routineId
        self.islandId = islandId
        self.title = title
        self.promptText = promptText
        self.triggerKind = triggerKind
        self.triggerJson = triggerJson
        self.cooldownBucket = cooldownBucket
        self.enabled = enabled
    }
}

/// Strictly local proactive agent routine run inbox item (SQLite v8).
public struct AgentRoutineRunModel: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let runId: String
    public let routineId: String
    public let islandId: String?
    public let dedupKey: String
    public let status: String
    public let title: String
    public let summaryMarkdown: String
    public let widgetJson: String?
    public let engineMode: String
    public let createdAt: Int64

    public var id: String { runId }

    public init(
        runId: String,
        routineId: String,
        islandId: String?,
        dedupKey: String,
        status: String,
        title: String,
        summaryMarkdown: String,
        widgetJson: String?,
        engineMode: String,
        createdAt: Int64
    ) {
        self.runId = runId
        self.routineId = routineId
        self.islandId = islandId
        self.dedupKey = dedupKey
        self.status = status
        self.title = title
        self.summaryMarkdown = summaryMarkdown
        self.widgetJson = widgetJson
        self.engineMode = engineMode
        self.createdAt = createdAt
    }
}

/// Multi-island Today Space pin record (SQLite v8).
public struct TodaySpacePinModel: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let islandId: String
    public let sortOrder: Int64
    public let tileSpan: String
    public let showLiveVector: Bool
    public let pinnedAt: Int64

    public var id: String { islandId }

    public init(
        islandId: String,
        sortOrder: Int64,
        tileSpan: String,
        showLiveVector: Bool,
        pinnedAt: Int64
    ) {
        self.islandId = islandId
        self.sortOrder = sortOrder
        self.tileSpan = tileSpan
        self.showLiveVector = showLiveVector
        self.pinnedAt = pinnedAt
    }
}

public enum DiffStatus: String, Sendable, Equatable, Hashable, Codable {
    case added
    case modified
    case moved
    case removed
}

/// Explicit or semantic column hint for wide desktop dual-column layouts.
public enum DesktopColumn: String, Sendable, Equatable, Hashable, Codable {
    case left
    case right
    case full
}

/// Single node inside `ResolvedArena`, separating `irNodeId` (for Shaper/Diff) from `renderId` (for SwiftUI `.id()`).
public struct FlatResolvedNode: Sendable, Equatable, Hashable, Codable {
    public let irNodeId: String
    public let renderId: String
    public let kind: FlatNodeKind
    public let childrenIndices: [UInt32]
    public let diffStatus: DiffStatus?
    public let desktopColumn: DesktopColumn?
    public let nodeStyle: NodeStyle?
    public let toneExpr: String?
    public let crossFilter: CrossFilterSpec?

    public init(
        irNodeId: String,
        renderId: String,
        kind: FlatNodeKind,
        childrenIndices: [UInt32] = [],
        diffStatus: DiffStatus? = nil,
        desktopColumn: DesktopColumn? = nil,
        nodeStyle: NodeStyle? = nil,
        toneExpr: String? = nil,
        crossFilter: CrossFilterSpec? = nil
    ) {
        self.irNodeId = irNodeId
        self.renderId = renderId
        self.kind = kind
        self.childrenIndices = childrenIndices
        self.diffStatus = diffStatus
        self.desktopColumn = desktopColumn
        self.nodeStyle = nodeStyle
        self.toneExpr = toneExpr
        self.crossFilter = crossFilter
    }
}

/// Flat snapshot payload for macOS Menu Bar Extra micro-view.
public struct MenuBarSnapshot: Sendable, Equatable, Codable {
    public let islandId: String
    public let islandName: String
    public let accent: String
    public let sfSymbol: String
    public let pillIcon: String?
    public let pillText: String
    public let arena: ResolvedArena

    public init(
        islandId: String,
        islandName: String,
        accent: String,
        sfSymbol: String,
        pillIcon: String? = nil,
        pillText: String,
        arena: ResolvedArena
    ) {
        self.islandId = islandId
        self.islandName = islandName
        self.accent = accent
        self.sfSymbol = sfSymbol
        self.pillIcon = pillIcon
        self.pillText = pillText
        self.arena = arena
    }

    public var refreshPolicy: RefreshPolicy {
        arena.refreshPolicy
    }
}

/// Flat arena snapshot produced by `holm-runtime` and consumed by SwiftUI without recursion across FFI.
public struct ResolvedArena: Sendable, Equatable, Codable {
    public let snapshotSeq: UInt64
    public let refreshPolicy: RefreshPolicy
    public let rootIndex: UInt32
    public let nodes: [FlatResolvedNode]
    public let theme: HolmThemeSpec?

    public init(
        snapshotSeq: UInt64,
        refreshPolicy: RefreshPolicy,
        rootIndex: UInt32,
        nodes: [FlatResolvedNode],
        theme: HolmThemeSpec? = nil
    ) {
        self.snapshotSeq = snapshotSeq
        self.refreshPolicy = refreshPolicy
        self.rootIndex = rootIndex
        self.nodes = nodes
        self.theme = theme
    }

    public var rootNode: FlatResolvedNode? {
        node(at: rootIndex)
    }

    public func node(at index: UInt32) -> FlatResolvedNode? {
        let intIndex = Int(index)
        guard nodes.indices.contains(intIndex) else { return nil }
        return nodes[intIndex]
    }

    public func children(of node: FlatResolvedNode) -> [FlatResolvedNode] {
        node.childrenIndices.compactMap { self.node(at: $0) }
    }

    public func withSnapshotSeq(_ seq: UInt64) -> ResolvedArena {
        ResolvedArena(
            snapshotSeq: seq,
            refreshPolicy: refreshPolicy,
            rootIndex: rootIndex,
            nodes: nodes,
            theme: theme
        )
    }
}

/// Deterministic policy selecting which theme renders in the island detail canvas during Shaper sandbox preview.
public enum HolmThemePreviewPolicy {
    public static func resolveDisplayTheme(
        activeTheme: HolmThemeSpec,
        previewTheme: HolmThemeSpec?,
        isPreviewVisible: Bool,
        isComparingOriginal: Bool
    ) -> HolmThemeSpec {
        guard isPreviewVisible, !isComparingOriginal else {
            return activeTheme
        }
        return previewTheme ?? activeTheme
    }
}

// MARK: - Shaper Step Loop, Diagnostics & Time Machine

/// Privacy-redacted diagnostic emitted by `holm-validator` or Patch applier.
public struct DiagnosticError: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { "\(gate):\(errorCode):\(path)" }
    public let gate: String
    public let path: String
    public let entity: String?
    public let fieldName: String?
    public let fieldType: String?
    public let errorCode: String
    public let message: String

    public init(
        gate: String,
        path: String,
        entity: String? = nil,
        fieldName: String? = nil,
        fieldType: String? = nil,
        errorCode: String,
        message: String
    ) {
        self.gate = gate
        self.path = path
        self.entity = entity
        self.fieldName = fieldName
        self.fieldType = fieldType
        self.errorCode = errorCode
        self.message = message
    }
}

public enum ChangeKind: String, Sendable, Equatable, Hashable, Codable {
    case added
    case modified
    case removed
    case schemaChanged
}

public struct ChangeSummaryItem: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let kind: ChangeKind
    public let title: String
    public let detail: String
    public let targetIrNodeId: String?

    public init(
        id: String,
        kind: ChangeKind,
        title: String,
        detail: String,
        targetIrNodeId: String? = nil
    ) {
        self.id = id
        self.kind = kind
        self.title = title
        self.detail = detail
        self.targetIrNodeId = targetIrNodeId
    }
}

/// Synchronous Step Loop state returned by `holm-agent-bridge` across UniFFI.
/// Aggregated deterministic change counts returned by Rust `count_diff_summary`.
public struct DiffSummaryCounts: Sendable, Equatable, Hashable, Codable {
    public let added: UInt32
    public let modified: UInt32
    public let moved: UInt32
    public let removed: UInt32
    public let schemaChanged: UInt32

    public static let zero = DiffSummaryCounts()

    public init(
        added: UInt32 = 0,
        modified: UInt32 = 0,
        moved: UInt32 = 0,
        removed: UInt32 = 0,
        schemaChanged: UInt32 = 0
    ) {
        self.added = added
        self.modified = modified
        self.moved = moved
        self.removed = removed
        self.schemaChanged = schemaChanged
    }
}

/// Clickable alternative prompt suggested when a user request falls outside Holm's offline sandbox.
public struct UnsupportedAlternative: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { "\(label)#\(prompt)" }
    public let label: String
    public let prompt: String

    public init(label: String, prompt: String) {
        self.label = label
        self.prompt = prompt
    }
}

public enum ShapeStep: Sendable, Equatable, Codable {
    case needLlm(
        sessionId: String,
        attempt: UInt8,
        stageLabel: String,
        systemPrompt: String,
        userPrompt: String
    )
    case readyForPreview(
        sessionId: String,
        summary: String,
        changeItems: [ChangeSummaryItem],
        diffCounts: DiffSummaryCounts,
        previewArena: ResolvedArena,
        degradationNote: String? = nil
    )
    case unsupportedCapability(
        reason: String,
        alternatives: [UnsupportedAlternative]
    )
    case failed(
        message: String,
        diagnostics: [DiagnosticError]
    )
}

public struct IslandSummary: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { islandId }
    public let islandId: String
    public let name: String
    public let icon: String
    public let accent: String
    public let headRevId: String
    public let schemaRev: Int64
    public let recordCount: Int
    public let updatedAtMs: Int64
    public let description: String?

    public init(
        islandId: String,
        name: String,
        icon: String,
        accent: String,
        headRevId: String,
        schemaRev: Int64,
        recordCount: Int,
        updatedAtMs: Int64,
        description: String? = nil
    ) {
        self.islandId = islandId
        self.name = name
        self.icon = icon
        self.accent = accent
        self.headRevId = headRevId
        self.schemaRev = schemaRev
        self.recordCount = recordCount
        self.updatedAtMs = updatedAtMs
        self.description = description
    }
}

public struct RevisionInfo: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { revId }
    public let revId: String
    public let islandId: String?
    public let parentRevId: String?
    public let schemaRev: Int64
    public let summary: String
    public let createdAtMs: Int64
    public let isHead: Bool

    public init(
        revId: String,
        islandId: String? = nil,
        parentRevId: String? = nil,
        schemaRev: Int64,
        summary: String,
        createdAtMs: Int64,
        isHead: Bool
    ) {
        self.revId = revId
        self.islandId = islandId
        self.parentRevId = parentRevId
        self.schemaRev = schemaRev
        self.summary = summary
        self.createdAtMs = createdAtMs
        self.isHead = isHead
    }
}
