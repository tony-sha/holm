import CoreGraphics
import Foundation
import Testing
@testable import HolmKit

@Suite("DesktopLayoutPlanner Dual-Column & Segment Tests")
struct DesktopLayoutPlannerTests {
    private static let fixedNowMs: Int64 = 1_800_000_000_000
    private static let tzOffsetSecs: Int32 = 8 * 3600

    @Test("Plans all 3 real seed islands into balanced semantic left/right columns on wide macOS")
    func testThreeRealSeedIslandsDualColumn() async throws {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.installBundledSeedsIfEmpty()

        // 1. caffeine_tracker: left = [today_metrics, scene_liquid_cup, sec_trend_chart], right = [sec_quick_add, sec_decay_plot, sec_today_list]
        let cafArena = try await client.loadIslandSnapshot(
            islandId: "caffeine_tracker",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let cafRoot = try #require(cafArena.rootNode)
        guard case let .page(cafPage) = cafRoot.kind else {
            Issue.record("Expected Page root")
            return
        }
        let cafSegments = DesktopLayoutPlanner.plan(
            pageNode: cafRoot,
            props: cafPage,
            arena: cafArena,
            availableWidth: 900,
            isMacOS: true
        )
        #expect(cafSegments.count == 1)
        if case let .twoColumn(left, right) = cafSegments.first {
            #expect(left.map(\.irNodeId) == ["today_metrics", "scene_liquid_cup", "sec_trend_chart"])
            #expect(right.map(\.irNodeId) == ["sec_quick_add", "sec_decay_plot", "sec_today_list"])
        } else {
            Issue.record("Expected single twoColumn segment for caffeine_tracker")
        }

        // 2. daily_ledger: left holds ledger_metrics + scene_budget_orb + sec_spend_plot; right holds natural_draft/search/chips/breakdown/transactions
        let ledArena = try await client.loadIslandSnapshot(
            islandId: "daily_ledger",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let ledRoot = try #require(ledArena.rootNode)
        guard case let .page(ledPage) = ledRoot.kind else {
            Issue.record("Expected Page root")
            return
        }
        let ledSegments = DesktopLayoutPlanner.plan(
            pageNode: ledRoot,
            props: ledPage,
            arena: ledArena,
            availableWidth: 820,
            isMacOS: true
        )
        #expect(ledSegments.count == 1)
        if case let .twoColumn(left, right) = ledSegments.first {
            #expect(left.map(\.irNodeId) == ["ledger_metrics", "scene_budget_orb", "sec_spend_plot"])
            #expect(right.map(\.irNodeId) == ["ledger_natural_draft", "ledger_search_bar", "kind_filter_chips", "sec_category_breakdown", "sec_transactions"])
        } else {
            Issue.record("Expected balanced twoColumn segment for daily_ledger")
        }

        // 3. habit_pulse: left = [habit_metrics, sec_habit_jar, sec_habit_timer, sec_habit_trend], right = [habit_selector_chips, btn_toggle_today, sec_checkin_history]
        let habArena = try await client.loadIslandSnapshot(
            islandId: "habit_pulse",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let habRoot = try #require(habArena.rootNode)
        guard case let .page(habPage) = habRoot.kind else {
            Issue.record("Expected Page root")
            return
        }
        let habSegments = DesktopLayoutPlanner.plan(
            pageNode: habRoot,
            props: habPage,
            arena: habArena,
            availableWidth: 1000,
            isMacOS: true
        )
        #expect(habSegments.count == 1)
        if case let .twoColumn(left, right) = habSegments.first {
            #expect(left.map(\.irNodeId) == ["habit_metrics", "sec_habit_jar", "sec_habit_timer", "sec_habit_trend"])
            #expect(right.map(\.irNodeId) == ["habit_selector_chips", "btn_toggle_today", "sec_checkin_history"])
        } else {
            Issue.record("Expected balanced twoColumn segment for habit_pulse")
        }
    }

    @Test("Preserves order around .full segments and assigns pure MetricGrid sections to left")
    func testFullSpanSegmentationAndPureMetricContainer() throws {
        // Nodes:
        // 0: page [1, 2, 3, 4, 5]
        // 1: sec_pure_metrics (contains 6: metricGrid -> 7: metricCard) -> left
        // 2: list_a -> right
        // 3: full_banner (desktopColumn = .full) -> fullWidth
        // 4: chart_b -> left
        // 5: search_b -> right
        let nodes: [FlatResolvedNode] = [
            FlatResolvedNode(
                irNodeId: "page",
                renderId: "page",
                kind: .page(PageProps(title: "Test", desktopLayout: "split_2col")),
                childrenIndices: [1, 2, 3, 4, 5]
            ),
            FlatResolvedNode(
                irNodeId: "sec_pure_metrics",
                renderId: "sec_pure_metrics",
                kind: .section(SectionProps(title: "指标")),
                childrenIndices: [6]
            ),
            FlatResolvedNode(
                irNodeId: "list_a",
                renderId: "list_a",
                kind: .list(ListProps())
            ),
            FlatResolvedNode(
                irNodeId: "full_banner",
                renderId: "full_banner",
                kind: .section(SectionProps(title: "通栏提示")),
                desktopColumn: .full
            ),
            FlatResolvedNode(
                irNodeId: "chart_b",
                renderId: "chart_b",
                kind: .chart(ChartProps(chartType: .bar, points: []))
            ),
            FlatResolvedNode(
                irNodeId: "search_b",
                renderId: "search_b",
                kind: .searchBar(SearchBarProps(stateKey: "q", placeholder: "搜索"))
            ),
            FlatResolvedNode(
                irNodeId: "grid_inner",
                renderId: "grid_inner",
                kind: .metricGrid(MetricGridProps(columns: 2)),
                childrenIndices: [7]
            ),
            FlatResolvedNode(
                irNodeId: "card_inner",
                renderId: "card_inner",
                kind: .metricCard(MetricCardProps(label: "总量", value: "42"))
            ),
        ]
        let arena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: nodes)
        let root = try #require(arena.rootNode)
        guard case let .page(pageProps) = root.kind else {
            Issue.record("Expected Page root")
            return
        }

        let segments = DesktopLayoutPlanner.plan(
            pageNode: root,
            props: pageProps,
            arena: arena,
            availableWidth: 960,
            isMacOS: true
        )

        #expect(segments.count == 3)
        if case let .twoColumn(left0, right0) = segments[0] {
            #expect(left0.map(\.irNodeId) == ["sec_pure_metrics"])
            #expect(right0.map(\.irNodeId) == ["list_a"])
        } else {
            Issue.record("Expected segment 0 to be twoColumn")
        }
        if case let .fullWidth(mid) = segments[1] {
            #expect(mid.irNodeId == "full_banner")
        } else {
            Issue.record("Expected segment 1 to be fullWidth")
        }
        if case let .twoColumn(left2, right2) = segments[2] {
            #expect(left2.map(\.irNodeId) == ["chart_b"])
            #expect(right2.map(\.irNodeId) == ["search_b"])
        } else {
            Issue.record("Expected segment 2 to be twoColumn")
        }
    }

    @Test("Collapses single-side empty segments, narrow viewports, and iOS into fullWidth in original order")
    func testSingleSideEmptyAndNarrowAndIOSFallbacks() throws {
        let nodes: [FlatResolvedNode] = [
            FlatResolvedNode(
                irNodeId: "page",
                renderId: "page",
                kind: .page(PageProps(title: "Single", desktopLayout: "two_column")),
                childrenIndices: [1, 2]
            ),
            FlatResolvedNode(
                irNodeId: "search_1",
                renderId: "search_1",
                kind: .searchBar(SearchBarProps(stateKey: "s", placeholder: "搜索"))
            ),
            FlatResolvedNode(
                irNodeId: "list_1",
                renderId: "list_1",
                kind: .list(ListProps())
            ),
        ]
        let arena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: nodes)
        let root = try #require(arena.rootNode)
        guard case let .page(pageProps) = root.kind else {
            Issue.record("Expected Page root")
            return
        }

        // Only right-classified items -> left would be empty -> must collapse to fullWidth preserving order
        let collapsed = DesktopLayoutPlanner.plan(
            pageNode: root,
            props: pageProps,
            arena: arena,
            availableWidth: 1000,
            isMacOS: true
        )
        #expect(collapsed.count == 2)
        if case let .fullWidth(n0) = collapsed[0], case let .fullWidth(n1) = collapsed[1] {
            #expect(n0.irNodeId == "search_1")
            #expect(n1.irNodeId == "list_1")
        } else {
            Issue.record("Expected fullWidth collapse when one column is empty")
        }

        // Balanced nodes: verify narrow (< 820) and iOS stay single column, wide macOS goes dual column
        let balancedNodes: [FlatResolvedNode] = [
            FlatResolvedNode(
                irNodeId: "page",
                renderId: "page",
                kind: .page(PageProps(title: "Balanced", desktopLayout: "split")),
                childrenIndices: [1, 2]
            ),
            FlatResolvedNode(irNodeId: "c_left", renderId: "c_left", kind: .chart(ChartProps(chartType: .line, points: []))),
            FlatResolvedNode(irNodeId: "c_right", renderId: "c_right", kind: .list(ListProps())),
        ]
        let balancedArena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: balancedNodes)
        let bRoot = try #require(balancedArena.rootNode)
        guard case let .page(bPage) = bRoot.kind else {
            Issue.record("Expected Page root")
            return
        }

        let narrowSegments = DesktopLayoutPlanner.plan(pageNode: bRoot, props: bPage, arena: balancedArena, availableWidth: 819, isMacOS: true)
        #expect(narrowSegments.count == 2)
        #expect(narrowSegments.allSatisfy { if case .fullWidth = $0 { return true }; return false })

        let iosSegments = DesktopLayoutPlanner.plan(pageNode: bRoot, props: bPage, arena: balancedArena, availableWidth: 1200, isMacOS: false)
        #expect(iosSegments.count == 2)
        #expect(iosSegments.allSatisfy { if case .fullWidth = $0 { return true }; return false })

        let macWideSegments = DesktopLayoutPlanner.plan(pageNode: bRoot, props: bPage, arena: balancedArena, availableWidth: 820, isMacOS: true)
        #expect(macWideSegments.count == 1)
        if case let .twoColumn(left, right) = macWideSegments[0] {
            #expect(left.map(\.irNodeId) == ["c_left"])
            #expect(right.map(\.irNodeId) == ["c_right"])
        } else {
            Issue.record("Expected twoColumn at 820pt on macOS")
        }
    }
}
