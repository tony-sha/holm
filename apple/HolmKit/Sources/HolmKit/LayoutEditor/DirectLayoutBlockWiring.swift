import SwiftUI

// MARK: - Page layout wire mapping

public extension LayoutPageMode {
    /// Maps the IR `PageProps.desktopLayout` wire value to the editor enum.
    ///
    /// `nil`/empty/unknown values resolve to `.singleColumn` (the IR default).
    /// The legacy `split_2col` dialect is treated as the dual-column split mode.
    static func from(desktopLayout raw: String?) -> LayoutPageMode {
        guard let raw = raw?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else {
            return .singleColumn
        }
        switch raw {
        case LayoutPageMode.singleColumn.rawValue:
            return .singleColumn
        case LayoutPageMode.twoColumn.rawValue:
            return .twoColumn
        case LayoutPageMode.split.rawValue, "split_2col":
            return .split
        default:
            return .singleColumn
        }
    }
}

// MARK: - Top-level block info derivation

/// Pure derivation of `DirectLayoutBlockInfo` from a resolved arena node.
///
/// The factory is intentionally side-effect free and unit-testable: every field
/// is derived from the node kind/props plus the block's ordinal position among
/// its page siblings.
public enum DirectLayoutBlockInfoFactory {
    /// Builds block metadata for a top-level Page child.
    /// - Parameters:
    ///   - node: the resolved top-level child node.
    ///   - index: zero-based ordinal among the page's top-level children.
    ///   - totalCount: total number of top-level page children.
    public static func make(
        node: FlatResolvedNode,
        index: Int,
        totalCount: Int,
        isEnglish: Bool = HolmKitL10n.isEnglish()
    ) -> DirectLayoutBlockInfo {
        let title = displayTitle(for: node, isEnglish: isEnglish)
        return DirectLayoutBlockInfo(
            id: node.irNodeId,
            displayTitle: title,
            isTopLevelPageChild: true,
            canMoveUp: index > 0,
            canMoveDown: index < totalCount - 1,
            isOnlyPageBlock: totalCount <= 1,
            supportsRename: supportsRename(node.kind),
            supportsGridColumns: gridColumnsSupport(node.kind) != nil,
            currentGridColumns: gridColumnsSupport(node.kind),
            supportsChartType: chartTypeSupport(node.kind) != nil,
            currentChartType: chartTypeSupport(node.kind),
            currentColumn: LayoutColumnPlacement.from(desktopColumn: node.desktopColumn)
        )
    }

    /// Readable title for a block: the node's own title/label/content when present,
    /// otherwise a localized kind name. The full underlying text is returned so a
    /// rename draft never truncates source data.
    public static func displayTitle(for node: FlatResolvedNode, isEnglish: Bool) -> String {
        if let explicit = explicitText(node.kind), !explicit.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return explicit
        }
        return kindDisplayName(node.kind, isEnglish: isEnglish)
    }

    /// Mirrors Rust `ViewNode::allowed_patch_fields` rename field selection
    /// (`title` → `label` → `content`). Returns `true` when the engine accepts a
    /// rename patch for this kind.
    public static func supportsRename(_ kind: FlatNodeKind) -> Bool {
        switch kind {
        case .page,
             .section,
             .metricCard,
             .chart,
             .recordRow,
             .emptyState,
             .text,
             .chipItem,
             .button,
             .iconButton,
             .fieldInput,
             .progressBar,
             .segmentedControl,
             .heatmapGrid,
             .liveTimer,
             .timeline,
             .coverShelf,
             .stampGrid,
             .randomPicker,
             .imagePinboard,
             .filmstrip,
             .compareSlider,
             .tactileDial,
             .visualPlot,
             .pebbleJar,
             .livingScene,
             .creativeCanvas,
             .codeDiff,
             .logStream,
             .jsonTree,
             .artifactCanvas,
             .nodeGraph,
             .intervalTrack:
            return true
        case .vStack,
             .hStack,
             .metricGrid,
             .list,
             .actionChips,
             .searchBar,
             .form,
             .errorPlaceholder,
             .kanbanBoard,
             .quadrantBoard,
             .mediaGallery,
             .layoutFrame:
            return false
        }
    }

    /// Returns the current column count for grid-like kinds the engine accepts
    /// (`metric_grid` / `cover_shelf` / `media_gallery`), otherwise `nil`.
    public static func gridColumnsSupport(_ kind: FlatNodeKind) -> Int? {
        switch kind {
        case let .metricGrid(props):
            return props.columns
        case let .coverShelf(props):
            return props.columns
        case let .mediaGallery(props, _):
            return props.columns
        default:
            return nil
        }
    }

    /// Returns the current chart presentation for `.chart`, otherwise `nil`.
    public static func chartTypeSupport(_ kind: FlatNodeKind) -> LayoutChartKind? {
        guard case let .chart(props) = kind else { return nil }
        return LayoutChartKind.from(chartType: props.chartType)
    }

    private static func explicitText(_ kind: FlatNodeKind) -> String? {
        switch kind {
        case let .page(props): return props.title
        case let .section(props): return props.title
        case let .metricCard(props): return props.label
        case let .chart(props): return props.title
        case let .recordRow(props): return props.title
        case let .emptyState(props): return props.title
        case let .text(props): return props.content
        case let .chipItem(props): return props.label
        case let .button(props): return props.label
        case let .iconButton(props): return props.accessibilityLabel
        case let .fieldInput(props): return props.label
        case let .progressBar(props): return props.label
        case let .segmentedControl(props): return props.label
        case let .heatmapGrid(props, _): return props.title
        case let .liveTimer(props, _): return props.title
        case let .timeline(props): return props.title
        case let .coverShelf(props): return props.title
        case let .stampGrid(props, _): return props.title
        case let .randomPicker(props, _): return props.title
        case let .imagePinboard(props): return props.title
        case let .filmstrip(props): return props.title
        case let .compareSlider(props): return props.title
        case let .tactileDial(props, _): return props.label
        case let .visualPlot(props, _): return props.title
        case let .pebbleJar(props, _): return props.title
        case let .livingScene(props): return props.title
        case let .creativeCanvas(props, _, _): return props.title
        case let .codeDiff(props): return props.title
        case let .logStream(props): return props.title
        case let .jsonTree(props): return props.title
        case let .artifactCanvas(props): return props.title
        case let .nodeGraph(props): return props.title
        case let .intervalTrack(props): return props.title
        // Kinds without a renderable title/label/content field. Timeline and
        // cover shelf now carry the raw IR title (often a row-title template)
        // so rename prefills the exact current value.
        case .vStack, .hStack, .metricGrid, .list, .actionChips, .searchBar,
             .form, .errorPlaceholder, .kanbanBoard,
             .quadrantBoard, .mediaGallery, .layoutFrame:
            return nil
        }
    }

    private static func kindDisplayName(_ kind: FlatNodeKind, isEnglish: Bool) -> String {
        switch kind {
        case .page: return isEnglish ? "Page" : "页面"
        case .section: return isEnglish ? "Section" : "分区"
        case .vStack: return isEnglish ? "Vertical stack" : "纵向容器"
        case .hStack: return isEnglish ? "Horizontal stack" : "横向容器"
        case .metricGrid: return isEnglish ? "Metrics grid" : "指标网格"
        case .metricCard: return isEnglish ? "Metric card" : "指标卡片"
        case .chart: return isEnglish ? "Chart" : "图表"
        case .list: return isEnglish ? "List" : "列表"
        case .recordRow: return isEnglish ? "Record row" : "记录行"
        case .emptyState: return isEnglish ? "Empty state" : "空状态"
        case .text: return isEnglish ? "Text" : "文本"
        case .actionChips: return isEnglish ? "Action chips" : "快捷标签组"
        case .chipItem: return isEnglish ? "Chip" : "快捷标签"
        case .button: return isEnglish ? "Button" : "按钮"
        case .iconButton: return isEnglish ? "Icon button" : "图标按钮"
        case .searchBar: return isEnglish ? "Search bar" : "搜索栏"
        case .progressBar: return isEnglish ? "Progress bar" : "进度条"
        case .segmentedControl: return isEnglish ? "Segmented control" : "分段切换器"
        case .form: return isEnglish ? "Form" : "表单"
        case .fieldInput: return isEnglish ? "Input field" : "表单输入项"
        case .errorPlaceholder: return isEnglish ? "Error block" : "异常占位"
        case .heatmapGrid: return isEnglish ? "Heatmap" : "热力图网格"
        case .liveTimer: return isEnglish ? "Live timer" : "实时计时器"
        case .timeline: return isEnglish ? "Timeline" : "时间轴"
        case .coverShelf: return isEnglish ? "Cover shelf" : "封面书架"
        case .kanbanBoard: return isEnglish ? "Kanban board" : "看板"
        case .quadrantBoard: return isEnglish ? "Quadrant board" : "四象限画布"
        case .stampGrid: return isEnglish ? "Stamp grid" : "印章墙"
        case .randomPicker: return isEnglish ? "Random picker" : "随机抽选器"
        case .mediaGallery: return isEnglish ? "Media gallery" : "媒体画廊"
        case .imagePinboard: return isEnglish ? "Pinboard" : "图钉标注板"
        case .filmstrip: return isEnglish ? "Filmstrip" : "时间胶片"
        case .compareSlider: return isEnglish ? "Compare slider" : "前后对比滑块"
        case .tactileDial: return isEnglish ? "Dial" : "刻度旋钮"
        case .layoutFrame: return isEnglish ? "Layout frame" : "布局容器"
        case .visualPlot: return isEnglish ? "Visual plot" : "图形图表"
        case .pebbleJar: return isEnglish ? "Pebble jar" : "弹珠罐"
        case .livingScene: return isEnglish ? "Living scene" : "灵动场景"
        case .creativeCanvas: return isEnglish ? "Creative canvas" : "创意画布"
        case .codeDiff: return isEnglish ? "Code diff" : "代码差异"
        case .logStream: return isEnglish ? "Log stream" : "日志流"
        case .jsonTree: return isEnglish ? "JSON tree" : "结构化树"
        case .artifactCanvas: return isEnglish ? "Visual proof" : "视觉核验画布"
        case .nodeGraph: return isEnglish ? "Topology" : "结构拓扑图"
        case .intervalTrack: return isEnglish ? "Timeline track" : "时间泳道轨"
        }
    }
}

// MARK: - Column / chart wire mapping helpers

public extension LayoutColumnPlacement {
    static func from(desktopColumn: DesktopColumn?) -> LayoutColumnPlacement? {
        guard let desktopColumn else { return nil }
        switch desktopColumn {
        case .left: return .left
        case .right: return .right
        case .full: return .full
        }
    }
}

public extension LayoutChartKind {
    static func from(chartType: ChartType) -> LayoutChartKind {
        switch chartType {
        case .bar: return .bar
        case .horizontalBar: return .horizontalBar
        case .line: return .line
        case .area: return .area
        case .pie: return .pie
        }
    }
}

// MARK: - Page render-branch decision

/// Which top-level composition `HolmPageView` should use for a page.
public enum HolmPageRenderBranch: Sendable, Equatable {
    /// Plain top-to-bottom stack of every top-level child (explicit single column).
    case singleStack
    /// The island's authored archetype composition (dual/split wide design).
    case archetypeComposition
    /// The semantic `DesktopLayoutPlanner` segments (no archetype).
    case plannerSegments
}

/// Pure resolver for the Item 95 page-branch rule, extracted so the exact
/// single-vs-dual decision is unit-testable without SwiftUI introspection.
public enum DirectLayoutPageBranch {
    /// Resolves the effective page composition on Apple.
    ///
    /// Truth table (P2-3 revision after independent review):
    /// 1. A legacy/seed page with an archetype and no explicit editor marker
    ///    (`layoutExplicit == false`) keeps its authored archetype composition;
    ///    the selector represents this with the UI-only "Default" choice.
    /// 2. Every explicit editor choice is mode-driven: `.singleColumn` is the
    ///    plain stack (even with an archetype), while `.twoColumn`/`.split`
    ///    use the `DesktopLayoutPlanner` segments. Explicit dual/split never
    ///    falls back to the archetype composition.
    /// 3. Pages without an archetype are mode-driven in every state (the
    ///    original three-state selector behavior).
    public static func resolve(
        mode: LayoutPageMode,
        hasArchetype: Bool,
        layoutExplicit: Bool
    ) -> HolmPageRenderBranch {
        if !layoutExplicit && hasArchetype {
            return .archetypeComposition
        }
        switch mode {
        case .singleColumn:
            return .singleStack
        case .twoColumn, .split:
            return .plannerSegments
        }
    }
}

// MARK: - Page layout sync

/// Reads the authoritative page layout out of a resolved arena.
public enum DirectLayoutPageSync {
    /// Returns the root Page's `desktopLayout`, defaulting to `.singleColumn`
    /// when the arena/root/page or the wire value is missing.
    public static func pageMode(from arena: ResolvedArena?) -> LayoutPageMode {
        guard let arena, let root = arena.rootNode, case let .page(props) = root.kind else {
            return .singleColumn
        }
        return LayoutPageMode.from(desktopLayout: props.desktopLayout)
    }

    /// Returns the root Page's explicit-layout marker, defaulting to `false`
    /// for missing arenas/root/page or older documents without the marker.
    public static func layoutExplicit(from arena: ResolvedArena?) -> Bool {
        guard let arena, let root = arena.rootNode, case let .page(props) = root.kind else {
            return false
        }
        return props.layoutExplicit
    }

    /// Returns whether the root Page carries an authored archetype, defaulting
    /// to `false` for missing arenas/root/page.
    public static func hasArchetype(from arena: ResolvedArena?) -> Bool {
        guard let arena, let root = arena.rootNode, case let .page(props) = root.kind else {
            return false
        }
        return props.archetype != nil
    }
}

// MARK: - Editing scope environment bridge

/// Lightweight bridge carrying the layout-editor state and engine through the
/// render tree without touching `RenderContext` (which is also being edited by
/// the parallel Item 94 work).
public struct DirectLayoutEditingScope: Sendable {
    public let state: DirectLayoutEditorState
    public let islandId: String
    public let viewId: String
    public let engine: DirectLayoutEditingEngine

    public init(
        state: DirectLayoutEditorState,
        islandId: String,
        viewId: String,
        engine: DirectLayoutEditingEngine
    ) {
        self.state = state
        self.islandId = islandId
        self.viewId = viewId
        self.engine = engine
    }
}

private struct DirectLayoutEditingScopeKey: EnvironmentKey {
    static let defaultValue: DirectLayoutEditingScope? = nil
}

public extension EnvironmentValues {
    var directLayoutEditingScope: DirectLayoutEditingScope? {
        get { self[DirectLayoutEditingScopeKey.self] }
        set { self[DirectLayoutEditingScopeKey.self] = newValue }
    }
}

// MARK: - Uniform top-level block wrapper

/// Wraps one top-level Page child with the direct-layout overlay whenever an
/// editing scope is present in the environment.
///
/// With no scope (browse-only hosts, ghost previews, unit tests) it renders the
/// content verbatim with zero chrome. With a scope it still renders verbatim
/// when `state.isEditing == false`; the overlay menu appears only in edit mode.
public struct DirectLayoutPageBlock<Content: View>: View {
    private let node: FlatResolvedNode
    private let index: Int
    private let totalCount: Int
    @ViewBuilder private let content: () -> Content

    @Environment(\.directLayoutEditingScope) private var scope

    public init(
        node: FlatResolvedNode,
        index: Int,
        totalCount: Int,
        @ViewBuilder content: @escaping () -> Content
    ) {
        self.node = node
        self.index = index
        self.totalCount = totalCount
        self.content = content
    }

    public var body: some View {
        if let scope {
            let info = DirectLayoutBlockInfoFactory.make(
                node: node,
                index: index,
                totalCount: totalCount
            )
            DirectLayoutBlockOverlay(
                state: scope.state,
                block: info,
                islandId: scope.islandId,
                viewId: scope.viewId,
                engine: scope.engine,
                content: content
            )
        } else {
            content()
        }
    }
}
