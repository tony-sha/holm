package app.holm.ui

import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiChartType
import uniffi.holm_ffi.FfiDesktopColumn
import uniffi.holm_ffi.FfiDesktopLayout
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiPageArchetype
import uniffi.holm_ffi.FfiRefreshPolicy
import uniffi.holm_ffi.FfiResolvedArena
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Item 95 Android wiring coverage: wire mappers, [DirectLayoutBlockInfoFactory]
 * derivation, page-layout sync and dual-column packing. Plain JVM only — the
 * UniFFI generated types are ordinary data classes/enums.
 */
class DirectLayoutWiringTest {

    private fun node(
        id: String,
        kind: FfiFlatNodeKind,
        column: FfiDesktopColumn? = null,
    ): FfiFlatResolvedNode = FfiFlatResolvedNode(
        irNodeId = id,
        renderId = "$id-render",
        desktopColumn = column,
        kind = kind,
        childrenIndices = emptyList(),
        diffStatus = null,
        nodeStyle = null,
    )

    private fun arenaWith(pageLayout: FfiDesktopLayout?): FfiResolvedArena {
        return arenaWithPage(pageLayout, archetype = null, layoutExplicit = false)
    }

    private fun arenaWithPage(
        pageLayout: FfiDesktopLayout?,
        archetype: FfiPageArchetype?,
        layoutExplicit: Boolean,
    ): FfiResolvedArena {
        val page = node(
            id = "page_home",
            kind = FfiFlatNodeKind.Page(
                title = "今日",
                subtitle = null,
                desktopLayout = pageLayout,
                toolbarIndices = emptyList(),
                archetype = archetype,
                layoutExplicit = layoutExplicit,
            ),
        )
        return FfiResolvedArena(
            snapshotSeq = 0UL,
            refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
            rootIndex = 0u,
            nodes = listOf(page),
            theme = null,
        )
    }

    private fun arenaWithTitleKind(kind: FfiFlatNodeKind): FfiResolvedArena = FfiResolvedArena(
        snapshotSeq = 0UL,
        refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
        rootIndex = 0u,
        nodes = listOf(node("titled", kind)),
        theme = null,
    )

    // --- wire mapping -------------------------------------------------------

    @Test
    fun pageModeMapsAllDesktopLayoutValues() {
        assertEquals(LayoutPageMode.SINGLE_COLUMN, LayoutPageMode.fromWire(null))
        assertEquals(LayoutPageMode.SINGLE_COLUMN, LayoutPageMode.fromWire(FfiDesktopLayout.SINGLE_COLUMN))
        assertEquals(LayoutPageMode.TWO_COLUMN, LayoutPageMode.fromWire(FfiDesktopLayout.TWO_COLUMN))
        assertEquals(LayoutPageMode.SPLIT, LayoutPageMode.fromWire(FfiDesktopLayout.SPLIT))
    }

    @Test
    fun pageModeMapsRawWireNamesIncludingLegacySplit2Col() {
        assertEquals(LayoutPageMode.SINGLE_COLUMN, LayoutPageMode.fromWireName(null))
        assertEquals(LayoutPageMode.SINGLE_COLUMN, LayoutPageMode.fromWireName("   "))
        assertEquals(LayoutPageMode.SINGLE_COLUMN, LayoutPageMode.fromWireName("unknown_mode"))
        assertEquals(LayoutPageMode.SINGLE_COLUMN, LayoutPageMode.fromWireName("single_column"))
        assertEquals(LayoutPageMode.TWO_COLUMN, LayoutPageMode.fromWireName(" two_column "))
        assertEquals(LayoutPageMode.SPLIT, LayoutPageMode.fromWireName("split"))
        assertEquals(LayoutPageMode.SPLIT, LayoutPageMode.fromWireName("split_2col"))
    }

    @Test
    fun columnPlacementMapsWireValues() {
        assertNull(LayoutColumnPlacement.fromWire(null))
        assertEquals(LayoutColumnPlacement.LEFT, LayoutColumnPlacement.fromWire(FfiDesktopColumn.LEFT))
        assertEquals(LayoutColumnPlacement.RIGHT, LayoutColumnPlacement.fromWire(FfiDesktopColumn.RIGHT))
        assertEquals(LayoutColumnPlacement.FULL, LayoutColumnPlacement.fromWire(FfiDesktopColumn.FULL))
    }

    @Test
    fun chartKindMapsAllWireTypes() {
        assertEquals(LayoutChartKind.BAR, LayoutChartKind.fromWire(FfiChartType.BAR))
        assertEquals(LayoutChartKind.HORIZONTAL_BAR, LayoutChartKind.fromWire(FfiChartType.HORIZONTAL_BAR))
        assertEquals(LayoutChartKind.LINE, LayoutChartKind.fromWire(FfiChartType.LINE))
        assertEquals(LayoutChartKind.AREA, LayoutChartKind.fromWire(FfiChartType.AREA))
        assertEquals(LayoutChartKind.PIE, LayoutChartKind.fromWire(FfiChartType.PIE))
    }

    // --- movement / ordinal rules -------------------------------------------

    @Test
    fun movementFlagsFollowOrdinalAndCount() {
        val kinds = List(6) { FfiFlatNodeKind.Section(null, null) }
        val first = DirectLayoutBlockInfoFactory.make(node("n0", kinds[0]), 0, 6, true)
        assertFalse(first.canMoveUp)
        assertTrue(first.canMoveDown)
        assertFalse(first.isOnlyPageBlock)

        val middle = DirectLayoutBlockInfoFactory.make(node("n2", kinds[2]), 2, 6, true)
        assertTrue(middle.canMoveUp)
        assertTrue(middle.canMoveDown)

        val last = DirectLayoutBlockInfoFactory.make(node("n5", kinds[5]), 5, 6, true)
        assertTrue(last.canMoveUp)
        assertFalse(last.canMoveDown)
    }

    @Test
    fun soleBlockIsGuardedAndAlwaysTopLevel() {
        val info = DirectLayoutBlockInfoFactory.make(
            node("only", FfiFlatNodeKind.List(false, emptyList(), false, null, null, emptyList(), null, 0u)),
            index = 0,
            totalCount = 1,
            isChinese = true,
        )
        assertTrue(info.isTopLevelPageChild)
        assertTrue(info.isOnlyPageBlock)
        assertFalse(info.canMoveUp)
        assertFalse(info.canMoveDown)
        assertEquals("only", info.id)
    }

    // --- capability derivation ----------------------------------------------

    @Test
    fun gridColumnsDerivedForMetricGridCoverShelfAndMediaGallery() {
        val metric = DirectLayoutBlockInfoFactory.make(
            node("metrics", FfiFlatNodeKind.MetricGrid(2.toUByte())), 0, 3, true,
        )
        assertTrue(metric.supportsGridColumns)
        assertEquals(2, metric.currentGridColumns)

        val cover = DirectLayoutBlockInfoFactory.make(
            node("covers", FfiFlatNodeKind.CoverShelf(3.toUByte(), null, false, emptyList(), "")), 1, 3, true,
        )
        assertEquals(3, cover.currentGridColumns)

        val media = DirectLayoutBlockInfoFactory.make(
            node("media", FfiFlatNodeKind.MediaGallery(4.toUByte(), false, emptyList(), null)), 2, 3, true,
        )
        assertEquals(4, media.currentGridColumns)

        val section = DirectLayoutBlockInfoFactory.make(
            node("sec", FfiFlatNodeKind.Section("标题", null)), 0, 1, true,
        )
        assertFalse(section.supportsGridColumns)
        assertNull(section.currentGridColumns)
    }

    @Test
    fun chartTypeDerivedOnlyForChartKind() {
        val chart = DirectLayoutBlockInfoFactory.make(
            node(
                "trend",
                FfiFlatNodeKind.Chart(
                    chartType = FfiChartType.HORIZONTAL_BAR,
                    title = "趋势",
                    yLabel = null,
                    thresholdLine = null,
                    tone = null,
                    points = emptyList(),
                ),
            ),
            0,
            1,
            true,
        )
        assertTrue(chart.supportsChartType)
        assertEquals(LayoutChartKind.HORIZONTAL_BAR, chart.currentChartType)

        val plot = DirectLayoutBlockInfoFactory.make(
            node(
                "plot",
                FfiFlatNodeKind.VisualPlot(
                    mark = "line",
                    title = null,
                    yLabel = null,
                    tone = null,
                    crossFilterKey = null,
                    points = emptyList(),
                    bandRanges = emptyList(),
                    referenceLines = emptyList(),
                    annotations = emptyList(),
                    onSelect = null,
                ),
            ),
            0,
            1,
            true,
        )
        assertFalse(plot.supportsChartType)
        assertNull(plot.currentChartType)
    }

    @Test
    fun currentColumnComesFromNodeDesktopColumn() {
        val left = DirectLayoutBlockInfoFactory.make(
            node("a", FfiFlatNodeKind.Section(null, null), FfiDesktopColumn.LEFT), 0, 2, true,
        )
        assertEquals(LayoutColumnPlacement.LEFT, left.currentColumn)

        val auto = DirectLayoutBlockInfoFactory.make(
            node("b", FfiFlatNodeKind.Section(null, null), null), 1, 2, true,
        )
        assertNull(auto.currentColumn)
    }

    @Test
    fun renameSupportMatchesEnginePatchFieldSet() {
        assertTrue(DirectLayoutBlockInfoFactory.supportsRename(FfiFlatNodeKind.Section(null, null)))
        assertTrue(DirectLayoutBlockInfoFactory.supportsRename(FfiFlatNodeKind.Timeline("date", null, false, emptyList(), "")))
        assertTrue(
            DirectLayoutBlockInfoFactory.supportsRename(
                FfiFlatNodeKind.IconButton("edit", "编辑", null, false, FfiActionBinding("edit", emptyMap(), null)),
            ),
        )
        assertFalse(DirectLayoutBlockInfoFactory.supportsRename(FfiFlatNodeKind.MetricGrid(null)))
        assertFalse(DirectLayoutBlockInfoFactory.supportsRename(FfiFlatNodeKind.List(false, emptyList(), false, null, null, emptyList(), null, 0u)))
        assertFalse(DirectLayoutBlockInfoFactory.supportsRename(FfiFlatNodeKind.MediaGallery(2u, false, emptyList(), null)))
        assertFalse(DirectLayoutBlockInfoFactory.supportsRename(FfiFlatNodeKind.ActionChips(null, null)))
    }

    // --- display titles -----------------------------------------------------

    @Test
    fun displayTitlePrefersExplicitTextThenLocalizedKindName() {
        val titled = DirectLayoutBlockInfoFactory.make(
            node("sec", FfiFlatNodeKind.Section("快捷打卡", null)), 0, 1, true,
        )
        assertEquals("快捷打卡", titled.displayTitle)

        val blankTitle = DirectLayoutBlockInfoFactory.make(
            node("sec", FfiFlatNodeKind.Section("   ", null)), 0, 1, true,
        )
        assertEquals("分区", blankTitle.displayTitle)

        val gridZh = DirectLayoutBlockInfoFactory.make(
            node("grid", FfiFlatNodeKind.MetricGrid(2u)), 0, 1, true,
        )
        assertEquals("指标网格", gridZh.displayTitle)

        val gridEn = DirectLayoutBlockInfoFactory.make(
            node("grid", FfiFlatNodeKind.MetricGrid(2u)), 0, 1, false,
        )
        assertEquals("Metrics grid", gridEn.displayTitle)

        val sectionEn = DirectLayoutBlockInfoFactory.make(
            node("sec", FfiFlatNodeKind.Section(null, null)), 0, 1, false,
        )
        assertEquals("Section", sectionEn.displayTitle)

        // Timeline / cover shelf without a projected title keep the localized fallback.
        val timelineZh = DirectLayoutBlockInfoFactory.make(
            node("tl", FfiFlatNodeKind.Timeline("date", null, false, emptyList(), "")), 0, 1, true,
        )
        assertEquals("时间轴", timelineZh.displayTitle)
        val shelfEn = DirectLayoutBlockInfoFactory.make(
            node("cs", FfiFlatNodeKind.CoverShelf(2u, null, false, emptyList(), "")), 0, 1, false,
        )
        assertEquals("Cover shelf", shelfEn.displayTitle)
    }

    @Test
    fun renamePrefillProjectsRealTimelineAndShelfTitleVerbatim() {
        // P2-1: the rename draft must be the exact IR title (often a row
        // template), never a type-generic localized name.
        val timelineTitle = "第 {{item.day_num}} 天 · {{item.verdict}}"
        val timeline = DirectLayoutBlockInfoFactory.make(
            node(
                "trl_timeline",
                FfiFlatNodeKind.Timeline("day_num", null, false, emptyList(), timelineTitle),
            ),
            0,
            1,
            true,
        )
        assertEquals(timelineTitle, timeline.displayTitle)

        val shelfTitle = "{{item.item_name}} · {{item.action}}"
        val shelf = DirectLayoutBlockInfoFactory.make(
            node(
                "oa_cover_shelf",
                FfiFlatNodeKind.CoverShelf(3u, null, false, emptyList(), shelfTitle),
            ),
            0,
            1,
            false,
        )
        assertEquals(shelfTitle, shelf.displayTitle)
    }

    @Test
    fun blankTimelineTitleStillFallsBackToLocalizedName() {
        val timeline = DirectLayoutBlockInfoFactory.make(
            node("tl", FfiFlatNodeKind.Timeline("date", null, false, emptyList(), "   ")), 0, 1, false,
        )
        assertEquals("Timeline", timeline.displayTitle)
    }

    // --- page sync ----------------------------------------------------------

    @Test
    fun pageSyncReadsRootPageDesktopLayout() {
        assertEquals(LayoutPageMode.TWO_COLUMN, DirectLayoutPageSync.pageMode(arenaWith(FfiDesktopLayout.TWO_COLUMN)))
        assertEquals(LayoutPageMode.SPLIT, DirectLayoutPageSync.pageMode(arenaWith(FfiDesktopLayout.SPLIT)))
        assertEquals(LayoutPageMode.SINGLE_COLUMN, DirectLayoutPageSync.pageMode(arenaWith(null)))
        assertEquals(LayoutPageMode.SINGLE_COLUMN, DirectLayoutPageSync.pageMode(null))
    }

    @Test
    fun pageSyncDefaultsToSingleWhenRootIsNotPage() {
        val nonPage = node("root", FfiFlatNodeKind.VStack(null, null))
        val arena = FfiResolvedArena(
            snapshotSeq = 0UL,
            refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
            rootIndex = 0u,
            nodes = listOf(nonPage),
            theme = null,
        )
        assertEquals(LayoutPageMode.SINGLE_COLUMN, DirectLayoutPageSync.pageMode(arena))
    }

    @Test
    fun layoutExplicitSyncReadsRootMarkerAndDefaultsFalse() {
        assertFalse(DirectLayoutPageSync.layoutExplicit(null))
        assertFalse(DirectLayoutPageSync.layoutExplicit(arenaWith(FfiDesktopLayout.SINGLE_COLUMN)))
        val explicit = arenaWithPage(
            FfiDesktopLayout.SINGLE_COLUMN,
            FfiPageArchetype.ARTIFACT_CARD,
            layoutExplicit = true,
        )
        assertTrue(DirectLayoutPageSync.layoutExplicit(explicit))
    }

    @Test
    fun branchResolverIsAndroidModeDrivenRegardlessOfArchetypeOrMarker() {
        // Android has no archetype renderer: single_column is always the plain
        // stack, no matter the archetype or explicit marker.
        assertEquals(
            HolmPageRenderBranch.SINGLE_STACK,
            DirectLayoutPageBranch.resolve(LayoutPageMode.SINGLE_COLUMN, hasArchetype = true, layoutExplicit = false),
        )
        assertEquals(
            HolmPageRenderBranch.SINGLE_STACK,
            DirectLayoutPageBranch.resolve(LayoutPageMode.SINGLE_COLUMN, hasArchetype = true, layoutExplicit = true),
        )
        assertEquals(
            HolmPageRenderBranch.SINGLE_STACK,
            DirectLayoutPageBranch.resolve(LayoutPageMode.SINGLE_COLUMN, hasArchetype = false, layoutExplicit = false),
        )
        // two_column/split always use the dual planner, archetype or not.
        assertEquals(
            HolmPageRenderBranch.PLANNER_SEGMENTS,
            DirectLayoutPageBranch.resolve(LayoutPageMode.TWO_COLUMN, hasArchetype = true, layoutExplicit = false),
        )
        assertEquals(
            HolmPageRenderBranch.PLANNER_SEGMENTS,
            DirectLayoutPageBranch.resolve(LayoutPageMode.TWO_COLUMN, hasArchetype = true, layoutExplicit = true),
        )
        assertEquals(
            HolmPageRenderBranch.PLANNER_SEGMENTS,
            DirectLayoutPageBranch.resolve(LayoutPageMode.SPLIT, hasArchetype = false, layoutExplicit = true),
        )
        assertEquals(
            HolmPageRenderBranch.PLANNER_SEGMENTS,
            DirectLayoutPageBranch.resolve(LayoutPageMode.SPLIT, hasArchetype = true, layoutExplicit = false),
        )
    }

    @Test
    fun weekendHandoffLegacySingleColumnWithArchetypeIsStackAndPlacementDisabled() {
        // The weekend_handoff seed ships single_column + artifact_card with no
        // layout_explicit marker. On Android its effective branch must be the
        // plain stack and the Rust-rejected column-placement menu must be
        // disabled. The gate is width-independent, so this covers both the
        // wide (>=820dp) and narrow viewport paths.
        val arena = arenaWithPage(
            FfiDesktopLayout.SINGLE_COLUMN,
            FfiPageArchetype.ARTIFACT_CARD,
            layoutExplicit = false,
        )
        val mode = DirectLayoutPageSync.pageMode(arena)
        assertEquals(LayoutPageMode.SINGLE_COLUMN, mode)
        assertTrue(DirectLayoutPageSync.hasArchetype(arena))
        assertFalse(DirectLayoutPageSync.layoutExplicit(arena))
        val branch = DirectLayoutPageBranch.resolve(
            mode = mode,
            hasArchetype = true,
            layoutExplicit = false,
        )
        assertEquals(HolmPageRenderBranch.SINGLE_STACK, branch)
        assertFalse(DirectLayoutPageBranch.columnPlacementEnabled(branch))
    }

    @Test
    fun dualAndSplitPlannerBranchesAllowColumnPlacement() {
        // Wide dual/split pages route through DirectLayoutDualPlanner and the
        // placement submenu stays enabled (the planner branch is what Rust
        // accepts column patches for).
        listOf(
            LayoutPageMode.TWO_COLUMN,
            LayoutPageMode.SPLIT,
        ).forEach { mode ->
            val branch = DirectLayoutPageBranch.resolve(
                mode = mode,
                hasArchetype = true,
                layoutExplicit = false,
            )
            assertEquals(HolmPageRenderBranch.PLANNER_SEGMENTS, branch)
            assertTrue(DirectLayoutPageBranch.columnPlacementEnabled(branch))
        }
    }

    // --- dual planner -------------------------------------------------------

    @Test
    fun dualPlannerPairsAutoBlocksInOrder() {
        val nodes = List(6) { node("n$it", FfiFlatNodeKind.Section(null, null)) }
        val rows = DirectLayoutDualPlanner.plan(nodes)
        assertEquals(3, rows.size)
        assertEquals(DirectLayoutDualRow.Pair(nodes[0], nodes[1]), rows[0])
        assertEquals(DirectLayoutDualRow.Pair(nodes[2], nodes[3]), rows[1])
        assertEquals(DirectLayoutDualRow.Pair(nodes[4], nodes[5]), rows[2])
    }

    @Test
    fun dualPlannerFullBlockSpansOwnRowAndFlushesPair() {
        val a = node("a", FfiFlatNodeKind.Section(null, null))
        val full = node("full", FfiFlatNodeKind.Section(null, null), FfiDesktopColumn.FULL)
        val b = node("b", FfiFlatNodeKind.Section(null, null))
        val rows = DirectLayoutDualPlanner.plan(listOf(a, full, b))
        assertEquals(3, rows.size)
        assertEquals(DirectLayoutDualRow.Pair(a, null), rows[0])
        assertEquals(DirectLayoutDualRow.Full(full), rows[1])
        assertEquals(DirectLayoutDualRow.Pair(b, null), rows[2])
    }

    @Test
    fun dualPlannerHonoursExplicitSides() {
        val left = node("l", FfiFlatNodeKind.Section(null, null), FfiDesktopColumn.LEFT)
        val right = node("r", FfiFlatNodeKind.Section(null, null), FfiDesktopColumn.RIGHT)
        val rows = DirectLayoutDualPlanner.plan(listOf(left, right))
        assertEquals(1, rows.size)
        assertEquals(DirectLayoutDualRow.Pair(left, right), rows[0])
    }
}
