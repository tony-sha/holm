package app.holm.ui

import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiResolvedArena

/**
 * Pure derivation of [DirectLayoutBlockInfo] from a resolved arena node.
 *
 * Port of the Apple `DirectLayoutBlockInfoFactory` rules so Android and Apple
 * derive identical titles, capabilities and current values. The factory is
 * side-effect free and plain-JVM testable (no Compose runtime required).
 */
object DirectLayoutBlockInfoFactory {
    /**
     * Builds block metadata for a top-level Page child.
     *
     * @param index zero-based ordinal among the page's top-level children.
     * @param totalCount total number of top-level page children.
     */
    fun make(
        node: FfiFlatResolvedNode,
        index: Int,
        totalCount: Int,
        isChinese: Boolean,
    ): DirectLayoutBlockInfo {
        val title = displayTitle(node, isChinese)
        return DirectLayoutBlockInfo(
            id = node.irNodeId,
            displayTitle = title,
            isTopLevelPageChild = true,
            canMoveUp = index > 0,
            canMoveDown = index < totalCount - 1,
            isOnlyPageBlock = totalCount <= 1,
            supportsRename = supportsRename(node.kind),
            supportsGridColumns = gridColumnsSupport(node.kind) != null,
            currentGridColumns = gridColumnsSupport(node.kind),
            supportsChartType = chartTypeSupport(node.kind) != null,
            currentChartType = chartTypeSupport(node.kind),
            currentColumn = LayoutColumnPlacement.fromWire(node.desktopColumn),
        )
    }

    /**
     * Readable title: the node's own title/label/content when present and
     * non-blank, otherwise a localized kind name. The full underlying text is
     * returned so a rename draft never truncates source data.
     */
    fun displayTitle(node: FfiFlatResolvedNode, isChinese: Boolean): String {
        val explicit = explicitText(node.kind)
        if (!explicit.isNullOrBlank()) return explicit
        return kindDisplayName(node.kind, isChinese)
    }

    /**
     * Mirrors Rust `ViewNode::allowed_patch_fields` rename field selection
     * (`title` → `label` → `content`). Returns true when the engine accepts a
     * rename patch for this kind.
     */
    fun supportsRename(kind: FfiFlatNodeKind): Boolean = when (kind) {
        is FfiFlatNodeKind.Page,
        is FfiFlatNodeKind.Section,
        is FfiFlatNodeKind.MetricCard,
        is FfiFlatNodeKind.Chart,
        is FfiFlatNodeKind.RecordRow,
        is FfiFlatNodeKind.EmptyState,
        is FfiFlatNodeKind.Text,
        is FfiFlatNodeKind.ChipItem,
        is FfiFlatNodeKind.Button,
        is FfiFlatNodeKind.IconButton,
        is FfiFlatNodeKind.FieldInput,
        is FfiFlatNodeKind.ProgressBar,
        is FfiFlatNodeKind.SegmentedControl,
        is FfiFlatNodeKind.HeatmapGrid,
        is FfiFlatNodeKind.LiveTimer,
        is FfiFlatNodeKind.Timeline,
        is FfiFlatNodeKind.CoverShelf,
        is FfiFlatNodeKind.StampGrid,
        is FfiFlatNodeKind.RandomPicker,
        is FfiFlatNodeKind.ImagePinboard,
        is FfiFlatNodeKind.Filmstrip,
        is FfiFlatNodeKind.CompareSlider,
        is FfiFlatNodeKind.TactileDial,
        is FfiFlatNodeKind.VisualPlot,
        is FfiFlatNodeKind.PebbleJar,
        is FfiFlatNodeKind.LivingScene,
        is FfiFlatNodeKind.CreativeCanvas,
        is FfiFlatNodeKind.CodeDiff,
        is FfiFlatNodeKind.LogStream,
        is FfiFlatNodeKind.JsonTree,
        is FfiFlatNodeKind.ArtifactCanvas,
        is FfiFlatNodeKind.NodeGraph,
        is FfiFlatNodeKind.IntervalTrack,
        -> true

        is FfiFlatNodeKind.VStack,
        is FfiFlatNodeKind.HStack,
        is FfiFlatNodeKind.MetricGrid,
        is FfiFlatNodeKind.List,
        is FfiFlatNodeKind.ActionChips,
        is FfiFlatNodeKind.SearchBar,
        is FfiFlatNodeKind.Form,
        is FfiFlatNodeKind.ErrorPlaceholder,
        is FfiFlatNodeKind.KanbanBoard,
        is FfiFlatNodeKind.QuadrantBoard,
        is FfiFlatNodeKind.MediaGallery,
        is FfiFlatNodeKind.LayoutFrame,
        -> false
    }

    /**
     * Current column count for grid-like kinds the engine accepts
     * (`metric_grid` / `cover_shelf` / `media_gallery`), otherwise null.
     */
    fun gridColumnsSupport(kind: FfiFlatNodeKind): Int? = when (kind) {
        is FfiFlatNodeKind.MetricGrid -> kind.columns?.toInt()
        is FfiFlatNodeKind.CoverShelf -> kind.columns.toInt()
        is FfiFlatNodeKind.MediaGallery -> kind.columns.toInt()
        else -> null
    }

    /** Current chart presentation for `chart`, otherwise null. */
    fun chartTypeSupport(kind: FfiFlatNodeKind): LayoutChartKind? = when (kind) {
        is FfiFlatNodeKind.Chart -> LayoutChartKind.fromWire(kind.chartType)
        else -> null
    }

    private fun explicitText(kind: FfiFlatNodeKind): String? = when (kind) {
        is FfiFlatNodeKind.Page -> kind.title
        is FfiFlatNodeKind.Section -> kind.title
        is FfiFlatNodeKind.MetricCard -> kind.label
        is FfiFlatNodeKind.Chart -> kind.title
        is FfiFlatNodeKind.RecordRow -> kind.title
        is FfiFlatNodeKind.EmptyState -> kind.title
        is FfiFlatNodeKind.Text -> kind.content
        is FfiFlatNodeKind.ChipItem -> kind.label
        is FfiFlatNodeKind.Button -> kind.label
        is FfiFlatNodeKind.IconButton -> kind.label
        is FfiFlatNodeKind.FieldInput -> kind.label
        is FfiFlatNodeKind.ProgressBar -> kind.label
        is FfiFlatNodeKind.SegmentedControl -> kind.label
        is FfiFlatNodeKind.HeatmapGrid -> kind.title
        is FfiFlatNodeKind.LiveTimer -> kind.title
        is FfiFlatNodeKind.Timeline -> kind.title
        is FfiFlatNodeKind.CoverShelf -> kind.title
        is FfiFlatNodeKind.StampGrid -> kind.title
        is FfiFlatNodeKind.RandomPicker -> kind.title
        is FfiFlatNodeKind.ImagePinboard -> kind.title
        is FfiFlatNodeKind.Filmstrip -> kind.title
        is FfiFlatNodeKind.CompareSlider -> kind.title
        is FfiFlatNodeKind.TactileDial -> kind.label
        is FfiFlatNodeKind.VisualPlot -> kind.title
        is FfiFlatNodeKind.PebbleJar -> kind.title
        is FfiFlatNodeKind.LivingScene -> kind.title
        is FfiFlatNodeKind.CreativeCanvas -> kind.title
        is FfiFlatNodeKind.CodeDiff -> kind.title
        is FfiFlatNodeKind.LogStream -> kind.title
        is FfiFlatNodeKind.JsonTree -> kind.title
        is FfiFlatNodeKind.ArtifactCanvas -> kind.title
        is FfiFlatNodeKind.NodeGraph -> kind.title
        is FfiFlatNodeKind.IntervalTrack -> kind.title

        // Timeline / cover shelf now carry the raw IR title (often a row-title
        // template) so rename prefills the exact current value.
        is FfiFlatNodeKind.VStack,
        is FfiFlatNodeKind.HStack,
        is FfiFlatNodeKind.MetricGrid,
        is FfiFlatNodeKind.List,
        is FfiFlatNodeKind.ActionChips,
        is FfiFlatNodeKind.SearchBar,
        is FfiFlatNodeKind.Form,
        is FfiFlatNodeKind.ErrorPlaceholder,
        is FfiFlatNodeKind.KanbanBoard,
        is FfiFlatNodeKind.QuadrantBoard,
        is FfiFlatNodeKind.MediaGallery,
        is FfiFlatNodeKind.LayoutFrame,
        -> null
    }

    private fun kindDisplayName(kind: FfiFlatNodeKind, isChinese: Boolean): String = when (kind) {
        is FfiFlatNodeKind.Page -> if (isChinese) "页面" else "Page"
        is FfiFlatNodeKind.Section -> if (isChinese) "分区" else "Section"
        is FfiFlatNodeKind.VStack -> if (isChinese) "纵向容器" else "Vertical stack"
        is FfiFlatNodeKind.HStack -> if (isChinese) "横向容器" else "Horizontal stack"
        is FfiFlatNodeKind.MetricGrid -> if (isChinese) "指标网格" else "Metrics grid"
        is FfiFlatNodeKind.MetricCard -> if (isChinese) "指标卡片" else "Metric card"
        is FfiFlatNodeKind.Chart -> if (isChinese) "图表" else "Chart"
        is FfiFlatNodeKind.List -> if (isChinese) "列表" else "List"
        is FfiFlatNodeKind.RecordRow -> if (isChinese) "记录行" else "Record row"
        is FfiFlatNodeKind.EmptyState -> if (isChinese) "空状态" else "Empty state"
        is FfiFlatNodeKind.Text -> if (isChinese) "文本" else "Text"
        is FfiFlatNodeKind.ActionChips -> if (isChinese) "快捷标签组" else "Action chips"
        is FfiFlatNodeKind.ChipItem -> if (isChinese) "快捷标签" else "Chip"
        is FfiFlatNodeKind.Button -> if (isChinese) "按钮" else "Button"
        is FfiFlatNodeKind.IconButton -> if (isChinese) "图标按钮" else "Icon button"
        is FfiFlatNodeKind.SearchBar -> if (isChinese) "搜索栏" else "Search bar"
        is FfiFlatNodeKind.ProgressBar -> if (isChinese) "进度条" else "Progress bar"
        is FfiFlatNodeKind.SegmentedControl -> if (isChinese) "分段切换器" else "Segmented control"
        is FfiFlatNodeKind.Form -> if (isChinese) "表单" else "Form"
        is FfiFlatNodeKind.FieldInput -> if (isChinese) "表单输入项" else "Input field"
        is FfiFlatNodeKind.ErrorPlaceholder -> if (isChinese) "异常占位" else "Error block"
        is FfiFlatNodeKind.HeatmapGrid -> if (isChinese) "热力图网格" else "Heatmap"
        is FfiFlatNodeKind.LiveTimer -> if (isChinese) "实时计时器" else "Live timer"
        is FfiFlatNodeKind.Timeline -> if (isChinese) "时间轴" else "Timeline"
        is FfiFlatNodeKind.CoverShelf -> if (isChinese) "封面书架" else "Cover shelf"
        is FfiFlatNodeKind.KanbanBoard -> if (isChinese) "看板" else "Kanban board"
        is FfiFlatNodeKind.QuadrantBoard -> if (isChinese) "四象限画布" else "Quadrant board"
        is FfiFlatNodeKind.StampGrid -> if (isChinese) "印章墙" else "Stamp grid"
        is FfiFlatNodeKind.RandomPicker -> if (isChinese) "随机抽选器" else "Random picker"
        is FfiFlatNodeKind.MediaGallery -> if (isChinese) "媒体画廊" else "Media gallery"
        is FfiFlatNodeKind.ImagePinboard -> if (isChinese) "图钉标注板" else "Pinboard"
        is FfiFlatNodeKind.Filmstrip -> if (isChinese) "时间胶片" else "Filmstrip"
        is FfiFlatNodeKind.CompareSlider -> if (isChinese) "前后对比滑块" else "Compare slider"
        is FfiFlatNodeKind.TactileDial -> if (isChinese) "刻度旋钮" else "Dial"
        is FfiFlatNodeKind.LayoutFrame -> if (isChinese) "布局容器" else "Layout frame"
        is FfiFlatNodeKind.VisualPlot -> if (isChinese) "图形图表" else "Visual plot"
        is FfiFlatNodeKind.PebbleJar -> if (isChinese) "弹珠罐" else "Pebble jar"
        is FfiFlatNodeKind.LivingScene -> if (isChinese) "灵动场景" else "Living scene"
        is FfiFlatNodeKind.CreativeCanvas -> if (isChinese) "创意画布" else "Creative canvas"
        is FfiFlatNodeKind.CodeDiff -> if (isChinese) "代码差异" else "Code diff"
        is FfiFlatNodeKind.LogStream -> if (isChinese) "日志流" else "Log stream"
        is FfiFlatNodeKind.JsonTree -> if (isChinese) "结构化树" else "JSON tree"
        is FfiFlatNodeKind.ArtifactCanvas -> if (isChinese) "视觉核验画布" else "Visual proof"
        is FfiFlatNodeKind.NodeGraph -> if (isChinese) "结构拓扑图" else "Topology"
        is FfiFlatNodeKind.IntervalTrack -> if (isChinese) "时间泳道轨" else "Timeline track"
    }
}

/**
 * Reads the authoritative page layout out of a resolved arena.
 * Missing arena/root/page/wire value resolves to [LayoutPageMode.SINGLE_COLUMN].
 */
object DirectLayoutPageSync {
    fun pageMode(arena: FfiResolvedArena?): LayoutPageMode {
        if (arena == null) return LayoutPageMode.SINGLE_COLUMN
        val root = arena.nodes.getOrNull(arena.rootIndex.toInt())
            ?: return LayoutPageMode.SINGLE_COLUMN
        val page = root.kind as? FfiFlatNodeKind.Page
            ?: return LayoutPageMode.SINGLE_COLUMN
        return LayoutPageMode.fromWire(page.desktopLayout)
    }

    /**
     * Returns the root Page's explicit-layout marker, defaulting to `false`
     * for a missing arena/root/page or older bindings without the field.
     */
    fun layoutExplicit(arena: FfiResolvedArena?): Boolean {
        if (arena == null) return false
        val root = arena.nodes.getOrNull(arena.rootIndex.toInt()) ?: return false
        return (root.kind as? FfiFlatNodeKind.Page)?.layoutExplicit ?: false
    }

    /** Returns whether the root Page carries an authored archetype. */
    fun hasArchetype(arena: FfiResolvedArena?): Boolean {
        if (arena == null) return false
        val root = arena.nodes.getOrNull(arena.rootIndex.toInt()) ?: return false
        return (root.kind as? FfiFlatNodeKind.Page)?.archetype != null
    }
}

/**
 * Android effective page-composition branch.
 *
 * Android has NO archetype renderer (the archetype composition exists only on
 * Apple), so the branch is deliberately platform-specialized and driven purely
 * by the persisted [mode]: [LayoutPageMode.SINGLE_COLUMN] always renders the
 * plain stack — including legacy/seed `weekend_handoff` pages that carry an
 * archetype and `single_column` without the explicit marker — while
 * [LayoutPageMode.TWO_COLUMN]/[LayoutPageMode.SPLIT] use the
 * [DirectLayoutDualPlanner]. This is intentionally NOT a semantic mirror of
 * Apple's `DirectLayoutPageBranch`, which preserves the archetype composition
 * for legacy non-explicit archetype pages and exposes a UI-only "Default"
 * selector choice. The [hasArchetype]/[layoutExplicit] parameters are kept in
 * the signature for call-site parity but intentionally do not change the
 * Android result.
 */
enum class HolmPageRenderBranch { SINGLE_STACK, PLANNER_SEGMENTS }

object DirectLayoutPageBranch {
    fun resolve(
        mode: LayoutPageMode,
        hasArchetype: Boolean,
        layoutExplicit: Boolean,
    ): HolmPageRenderBranch =
        when (mode) {
            LayoutPageMode.SINGLE_COLUMN -> HolmPageRenderBranch.SINGLE_STACK
            LayoutPageMode.TWO_COLUMN,
            LayoutPageMode.SPLIT -> HolmPageRenderBranch.PLANNER_SEGMENTS
        }

    /**
     * The Rust engine rejects per-block column placement in single-column
     * mode, so the placement menu is offered only in the effective dual/split
     * planner branch. This is width-independent: a legacy `single_column` +
     * archetype page gets `false` on both wide and narrow viewports.
     */
    fun columnPlacementEnabled(branch: HolmPageRenderBranch): Boolean =
        branch == HolmPageRenderBranch.PLANNER_SEGMENTS
}

/**
 * A dual-column row plan. [Full] spans both columns; [Pair] holds up to two
 * side-by-side blocks (a null slot is rendered as an empty weighted spacer).
 */
sealed interface DirectLayoutDualRow {
    data class Full(val node: FfiFlatResolvedNode) : DirectLayoutDualRow
    data class Pair(val left: FfiFlatResolvedNode?, val right: FfiFlatResolvedNode?) : DirectLayoutDualRow
}

/**
 * Pure order-preserving packing of top-level page children into wide dual
 * rows. Explicit `desktopColumn` hints are honoured; auto (null) blocks fill
 * the left slot then the right slot. `FULL` blocks flush the current pair and
 * occupy their own full-width row, after which packing restarts at the left.
 */
object DirectLayoutDualPlanner {
    fun plan(nodes: List<FfiFlatResolvedNode>): List<DirectLayoutDualRow> {
        val rows = mutableListOf<DirectLayoutDualRow>()
        var left: FfiFlatResolvedNode? = null
        var right: FfiFlatResolvedNode? = null

        fun flush() {
            if (left != null || right != null) {
                rows.add(DirectLayoutDualRow.Pair(left, right))
            }
            left = null
            right = null
        }

        fun placeLeft(node: FfiFlatResolvedNode) {
            if (left != null) flush()
            left = node
            if (right != null) flush()
        }

        fun placeRight(node: FfiFlatResolvedNode) {
            if (right != null) flush()
            right = node
            if (left != null) flush()
        }

        for (node in nodes) {
            when (node.desktopColumn) {
                uniffi.holm_ffi.FfiDesktopColumn.FULL -> {
                    flush()
                    rows.add(DirectLayoutDualRow.Full(node))
                }
                uniffi.holm_ffi.FfiDesktopColumn.LEFT -> placeLeft(node)
                uniffi.holm_ffi.FfiDesktopColumn.RIGHT -> placeRight(node)
                null -> when {
                    left == null -> {
                        left = node
                        if (right != null) flush()
                    }
                    right == null -> {
                        right = node
                        flush()
                    }
                    else -> {
                        flush()
                        left = node
                    }
                }
            }
        }
        flush()
        return rows
    }
}

/**
 * Editing scope carried through the recursive renderer without threading new
 * parameters through every [RenderNode] call site. Null means the renderer is
 * hosted without layout editing (browse/previews) and mounts zero chrome.
 */
data class DirectLayoutEditingContext(
    val isEditing: Boolean,
    val isChinese: Boolean,
    val onAction: (DirectLayoutTweakAction) -> Unit,
    val onGuardError: (String) -> Unit,
)
