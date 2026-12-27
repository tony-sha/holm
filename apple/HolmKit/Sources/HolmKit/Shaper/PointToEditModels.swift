import SwiftUI

// MARK: - Breadcrumb & Selection Value Types

/// One ancestor entry on the breadcrumb trail. Distinguishes `renderId` (SwiftUI / hit-test identity,
/// e.g. `"row_today_entry#rec_03"`) from `irNodeId` (the only id ever forwarded to the Shaper).
public struct AncestorBreadcrumbItem: Sendable, Equatable, Hashable, Identifiable {
    public var id: String { renderId }
    public let renderId: String
    public let irNodeId: String
    public let nodeType: String
    public let displayLabel: String
    public let depth: Int

    public init(
        renderId: String,
        irNodeId: String,
        nodeType: String,
        displayLabel: String,
        depth: Int
    ) {
        self.renderId = renderId
        self.irNodeId = irNodeId
        self.nodeType = nodeType
        self.displayLabel = displayLabel
        self.depth = depth
    }
}

/// Anchor metadata reported by one rendered node to its `PointToEditHost`.
///
/// `@unchecked Sendable`: `Anchor<CGRect>` is an immutable opaque token that SwiftUI only resolves on the
/// main actor inside a `GeometryProxy`; every other stored property is a value type. The conformance is
/// required so `AnchorBoundsPreferenceKey.defaultValue` is concurrency-safe under Swift 6.
public struct NodeAnchorMeta: Equatable, @unchecked Sendable {
    public let renderId: String
    public let irNodeId: String
    public let nodeType: String
    public let displayLabel: String
    public let depth: Int
    /// `[rootPage, ..., parent, self]`
    public let ancestorPath: [AncestorBreadcrumbItem]
    public let boundsAnchor: Anchor<CGRect>

    public init(
        renderId: String,
        irNodeId: String,
        nodeType: String,
        displayLabel: String,
        depth: Int,
        ancestorPath: [AncestorBreadcrumbItem],
        boundsAnchor: Anchor<CGRect>
    ) {
        self.renderId = renderId
        self.irNodeId = irNodeId
        self.nodeType = nodeType
        self.displayLabel = displayLabel
        self.depth = depth
        self.ancestorPath = ancestorPath
        self.boundsAnchor = boundsAnchor
    }
}

/// Anchor collection key. **Never** keyed by `irNodeId`: a 500-row list shares one `irNodeId`
/// (`row_today_entry`) while every row owns a distinct `renderId` (`row_today_entry#rec_12`).
public struct AnchorBoundsPreferenceKey: PreferenceKey {
    public static let defaultValue: [String: NodeAnchorMeta] = [:]

    public static func reduce(
        value: inout [String: NodeAnchorMeta],
        nextValue: () -> [String: NodeAnchorMeta]
    ) {
        let incoming = nextValue()
        guard !incoming.isEmpty else { return }
        value.merge(incoming) { _, newest in newest }
    }
}

/// Resolved (host-coordinate-space) rectangles emitted by `PointToEditHost`'s overlay so tap / hover handlers,
/// which have no `GeometryProxy`, can run the pure `PointToEditHitTester`.
struct ResolvedBoundsPreferenceKey: PreferenceKey {
    static let defaultValue: [ResolvedNodeBounds] = []

    static func reduce(value: inout [ResolvedNodeBounds], nextValue: () -> [ResolvedNodeBounds]) {
        let incoming = nextValue()
        guard !incoming.isEmpty else { return }
        value.append(contentsOf: incoming)
    }
}

/// A locked selection. Persisted by `PointToEditController` per `viewId`; independent of whether the
/// node's anchor is currently realized by a lazy container.
public struct PointToEditSelection: Sendable, Equatable, Hashable, Identifiable {
    public var id: String { "\(viewId)|\(renderId)" }
    public let viewId: String
    public let renderId: String
    public let irNodeId: String
    public let nodeType: String
    public let displayLabel: String
    /// `[rootPage, ..., parent, self]` of the *focused* node.
    public let ancestorPath: [AncestorBreadcrumbItem]
    /// Full path of the originally tapped node. The breadcrumb renders this so that after ascending to a
    /// parent container the user can still step back down to the tapped leaf.
    public let breadcrumbPath: [AncestorBreadcrumbItem]

    public init(
        viewId: String,
        renderId: String,
        irNodeId: String,
        nodeType: String,
        displayLabel: String,
        ancestorPath: [AncestorBreadcrumbItem],
        breadcrumbPath: [AncestorBreadcrumbItem]? = nil
    ) {
        self.viewId = viewId
        self.renderId = renderId
        self.irNodeId = irNodeId
        self.nodeType = nodeType
        self.displayLabel = displayLabel
        self.ancestorPath = ancestorPath
        self.breadcrumbPath = breadcrumbPath ?? ancestorPath
    }

    public init(viewId: String, bounds: ResolvedNodeBounds) {
        self.init(
            viewId: viewId,
            renderId: bounds.renderId,
            irNodeId: bounds.irNodeId,
            nodeType: bounds.nodeType,
            displayLabel: bounds.displayLabel,
            ancestorPath: bounds.ancestorPath
        )
    }

    /// Re-targets the selection at any node on its breadcrumb path (ancestor or the original leaf).
    /// Returns `nil` when `renderId` is not on the path.
    public func focusing(on renderId: String) -> PointToEditSelection? {
        guard let index = breadcrumbPath.firstIndex(where: { $0.renderId == renderId }) else { return nil }
        let item = breadcrumbPath[index]
        return PointToEditSelection(
            viewId: viewId,
            renderId: item.renderId,
            irNodeId: item.irNodeId,
            nodeType: item.nodeType,
            displayLabel: item.displayLabel,
            ancestorPath: Array(breadcrumbPath[...index]),
            breadcrumbPath: breadcrumbPath
        )
    }

    /// Direct parent container of the focused node, if any.
    public var parent: PointToEditSelection? {
        guard ancestorPath.count >= 2 else { return nil }
        return focusing(on: ancestorPath[ancestorPath.count - 2].renderId)
    }
}

// MARK: - Node Kind Labels

extension FlatNodeKind {
    /// Snake-case IR primitive name (matches `ViewNodeKind::type_name()` in `holm-ir`).
    public var primitiveTypeName: String {
        switch self {
        case .page: "page"
        case .section: "section"
        case .vStack: "v_stack"
        case .hStack: "h_stack"
        case .metricGrid: "metric_grid"
        case .metricCard: "metric_card"
        case .chart: "chart"
        case .list: "list"
        case .recordRow: "record_row"
        case .emptyState: "empty_state"
        case .text: "text"
        case .actionChips: "action_chips"
        case .chipItem: "chip_item"
        case .button: "button"
        case .iconButton: "icon_button"
        case .searchBar: "search_bar"
        case .form: "form"
        case .fieldInput: "field_input"
        case .errorPlaceholder: "error_placeholder"
        case .progressBar: "progress_bar"
        case .segmentedControl: "segmented_control"
        case .heatmapGrid: "heatmap_grid"
        case .liveTimer: "live_timer"
        case .timeline: "timeline"
        case .coverShelf: "cover_shelf"
        case .kanbanBoard: "kanban_board"
        case .quadrantBoard: "quadrant_board"
        case .stampGrid: "stamp_grid"
        case .randomPicker: "random_picker"
        case .mediaGallery: "media_gallery"
        case .imagePinboard: "image_pinboard"
        case .filmstrip: "filmstrip"
        case .compareSlider: "compare_slider"
        case .tactileDial: "tactile_dial"
        case .layoutFrame: "layout_frame"
        case .visualPlot: "visual_plot"
        case .pebbleJar: "pebble_jar"
        case .livingScene: "living_scene"
        case .creativeCanvas: "creative_canvas"
        case .codeDiff: "code_diff"
        case .logStream: "log_stream"
        case .jsonTree: "json_tree"
        case .artifactCanvas: "artifact_canvas"
        case .nodeGraph: "node_graph"
        case .intervalTrack: "interval_track"
        }
    }

    /// Human-readable Chinese label shown on the highlight capsule and breadcrumb.
    public var selectionDisplayLabel: String {
        func pick(_ candidates: String?..., fallback: String) -> String {
            for candidate in candidates {
                if let candidate, !candidate.trimmingCharacters(in: .whitespaces).isEmpty {
                    return candidate
                }
            }
            return fallback
        }

        switch self {
        case let .page(props): return pick(props.title, fallback: "页面")
        case let .section(props): return pick(props.title, fallback: "分区")
        case .vStack: return "纵向容器"
        case .hStack: return "横向容器"
        case .metricGrid: return "指标网格"
        case let .metricCard(props): return pick(props.label, fallback: "指标卡片")
        case let .chart(props): return pick(props.title, fallback: "图表")
        case .list: return "列表"
        case let .recordRow(props): return pick(props.title, fallback: "记录行")
        case let .emptyState(props): return pick(props.title, fallback: "空状态")
        case let .text(props): return pick(String(props.content.prefix(16)), fallback: "文本")
        case .actionChips: return "快捷标签组"
        case let .chipItem(props): return pick(props.label, fallback: "标签")
        case let .button(props): return pick(props.label, fallback: "按钮")
        case let .iconButton(props): return pick(props.accessibilityLabel, fallback: "图标按钮")
        case let .searchBar(props): return pick(props.placeholder, fallback: "搜索框")
        case .form: return "表单"
        case let .fieldInput(props): return pick(props.label, fallback: "输入项")
        case .errorPlaceholder: return "降级占位"
        case let .progressBar(props): return pick(props.label, fallback: "进度条")
        case let .segmentedControl(props): return pick(props.label, fallback: "分段切换器")
        case let .heatmapGrid(props, _): return pick(props.title, fallback: "热力图")
        case let .liveTimer(props, _): return pick(props.title, fallback: "计时器")
        case .timeline: return "时间轴"
        case .coverShelf: return "封面书架"
        case .kanbanBoard: return "泳道看板"
        case let .quadrantBoard(props): return pick(props.label, fallback: "四象限")
        case let .stampGrid(props, _): return pick(props.title, fallback: "印章墙")
        case let .randomPicker(props, _): return pick(props.title, fallback: "随机抽签")
        case .mediaGallery: return "媒体画廊"
        case let .imagePinboard(props): return pick(props.title, fallback: "图钉标注板")
        case let .filmstrip(props): return pick(props.title, fallback: "时间胶片")
        case let .compareSlider(props): return pick(props.title, fallback: "前后对比")
        case let .tactileDial(props, _): return pick(props.label, fallback: "刻度旋钮")
        case .layoutFrame: return "布局容器"
        case let .visualPlot(props, _): return pick(props.title, fallback: "图形图表")
        case let .pebbleJar(props, _): return pick(props.title, fallback: "弹珠罐")
        case let .livingScene(props): return pick(props.title, fallback: "灵动场景")
        case let .creativeCanvas(props, _, _): return pick(props.title, fallback: "创意画布")
        case let .codeDiff(props): return pick(props.title, fallback: "代码差异")
        case let .logStream(props): return pick(props.title, fallback: "日志流")
        case let .jsonTree(props): return pick(props.title, fallback: "结构化树")
        case let .artifactCanvas(props): return pick(props.title, fallback: "视觉核验画布")
        case let .nodeGraph(props): return pick(props.title, fallback: "结构拓扑图")
        case let .intervalTrack(props): return pick(props.title, fallback: "时间泳道轨")
        }
    }
}
