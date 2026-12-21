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

    public init(
        title: String,
        subtitle: String? = nil,
        desktopLayout: String? = nil,
        toolbarIndices: [UInt32] = []
    ) {
        self.title = title
        self.subtitle = subtitle
        self.desktopLayout = desktopLayout
        self.toolbarIndices = toolbarIndices
    }
}

public struct SectionProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let subtitle: String?
    public let collapsible: Bool
    public let aiEditable: Bool

    public init(
        title: String? = nil,
        subtitle: String? = nil,
        collapsible: Bool = false,
        aiEditable: Bool = true
    ) {
        self.title = title
        self.subtitle = subtitle
        self.collapsible = collapsible
        self.aiEditable = aiEditable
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

    public init(
        label: String,
        value: String,
        subtitle: String? = nil,
        icon: String? = nil,
        tone: SemanticTone = .neutral
    ) {
        self.label = label
        self.value = value
        self.subtitle = subtitle
        self.icon = icon
        self.tone = tone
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

    public init(emptyStateIndex: UInt32? = nil, onDeleteActionId: String? = nil) {
        self.emptyStateIndex = emptyStateIndex
        self.onDeleteActionId = onDeleteActionId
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
        onDeleteAction: ActionInvocation? = nil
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
    }
}

public struct EmptyStateProps: Sendable, Equatable, Hashable, Codable {
    public let icon: String?
    public let title: String
    public let message: String
    public let actionLabel: String?
    public let action: ActionInvocation?

    public init(
        icon: String? = nil,
        title: String,
        message: String,
        actionLabel: String? = nil,
        action: ActionInvocation? = nil
    ) {
        self.icon = icon
        self.title = title
        self.message = message
        self.actionLabel = actionLabel
        self.action = action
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

    public init(scrollable: Bool = true) {
        self.scrollable = scrollable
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

    public init(
        entity: String,
        mode: FormMode,
        recordId: String? = nil,
        submitActionId: String,
        submitLabel: String = "保存",
        initialValues: [String: HolmValue] = [:],
        fieldDefaults: [String: HolmValue] = [:]
    ) {
        self.entity = entity
        self.mode = mode
        self.recordId = recordId
        self.submitActionId = submitActionId
        self.submitLabel = submitLabel
        self.initialValues = initialValues
        self.fieldDefaults = fieldDefaults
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

    public init(
        field: String,
        label: String,
        placeholder: String? = nil,
        fieldType: FieldInputType,
        required: Bool = false,
        defaultValue: HolmValue? = nil,
        min: Double? = nil,
        max: Double? = nil
    ) {
        self.field = field
        self.label = label
        self.placeholder = placeholder
        self.fieldType = fieldType
        self.required = required
        self.defaultValue = defaultValue
        self.min = min
        self.max = max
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
    public let columns: Int
    public let tone: SemanticTone
    public let isEmpty: Bool
    public let items: [CoverItemModel]

    public init(columns: Int = 3, tone: SemanticTone = .neutral, isEmpty: Bool = false, items: [CoverItemModel]) {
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

    public init(
        irNodeId: String,
        renderId: String,
        kind: FlatNodeKind,
        childrenIndices: [UInt32] = [],
        diffStatus: DiffStatus? = nil,
        desktopColumn: DesktopColumn? = nil
    ) {
        self.irNodeId = irNodeId
        self.renderId = renderId
        self.kind = kind
        self.childrenIndices = childrenIndices
        self.diffStatus = diffStatus
        self.desktopColumn = desktopColumn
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
