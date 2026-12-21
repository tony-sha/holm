import Foundation
import SwiftUI
import Testing
@testable import HolmKit

#if os(macOS)
import AppKit
#endif

// MARK: - Fixtures

@MainActor
private func makeStore(_ client: some HolmEngineClient = SpyEngineClient()) -> IslandStore {
    IslandStore(engine: HolmEngineService(client: client))
}

private func singleNodeArena(_ kind: FlatNodeKind, irNodeId: String = "n", seq: UInt64 = 1) -> ResolvedArena {
    ResolvedArena(
        snapshotSeq: seq,
        refreshPolicy: .onMutationOnly,
        rootIndex: 0,
        nodes: [FlatResolvedNode(irNodeId: irNodeId, renderId: irNodeId, kind: kind)]
    )
}

@MainActor
private func renderContext(
    _ arena: ResolvedArena,
    store: IslandStore,
    preview: Bool = false,
    selecting: Bool = false
) -> RenderContext {
    RenderContext(
        arena: arena,
        store: store,
        viewId: "home",
        isPreviewMode: preview,
        isSelectionMode: selecting
    )
}

private let segmentOptions = [
    SegmentedOption(value: "pie", label: "饼图"),
    SegmentedOption(value: "bar", label: "条形"),
    SegmentedOption(value: "area", label: "面积"),
]

// MARK: - Models & contracts

// MARK: - ProgressBar

// MARK: - Chart

// MARK: - SegmentedControl

// MARK: - Full-tree rendering (macOS hosting)

#if os(macOS)

@MainActor
func mountForRendering<V: View>(_ view: V, size: CGSize) -> (NSWindow, NSHostingView<V>) {
    let hosting = NSHostingView(rootView: view)
    hosting.frame = NSRect(origin: .zero, size: size)
    let window = NSWindow(
        contentRect: NSRect(origin: .zero, size: size),
        styleMask: [.titled],
        backing: .buffered,
        defer: false
    )
    window.isReleasedWhenClosed = false
    window.animationBehavior = .none
    window.contentView = hosting
    window.orderFrontRegardless()
    hosting.layoutSubtreeIfNeeded()
    return (window, hosting)
}

@MainActor
private func spinRenderingRunLoop() {
    // Keep the blocking run-loop spin short so unrelated MainActor timing tests are not starved.
    RunLoop.main.run(until: Date().addingTimeInterval(0.01))
}

@MainActor
func pumpRunLoop(_ seconds: Double = 0.1) async {
    try? await Task.sleep(for: .seconds(seconds))
    await Task.yield()
    spinRenderingRunLoop()
}

@MainActor
private final class AnchorProbe {
    var anchors: [String: NodeAnchorMeta] = [:]
}

#endif


@Suite("WS-B primitive rendering, models and contracts", .serialized)
@MainActor
struct WSBConsolidatedPrimitiveTests {
    @Test("ChartType exposes five snake_case shapes")
    func chartTypeRawValues() {
        #expect(ChartType.bar.rawValue == "bar")
        #expect(ChartType.line.rawValue == "line")
        #expect(ChartType.area.rawValue == "area")
        #expect(ChartType.pie.rawValue == "pie")
        #expect(ChartType.horizontalBar.rawValue == "horizontal_bar")
        #expect(ChartType(rawValue: "horizontal_bar") == .horizontalBar)
    }

    @Test("FlatNodeKind round-trips the new cases through Codable")
    func codableRoundTrip() throws {
        let kinds: [FlatNodeKind] = [
            .progressBar(ProgressBarProps(label: "饮水", current: 1200, target: 2000, ratio: 0.6, subtitle: "还差 800ml", tone: .positive)),
            .segmentedControl(SegmentedControlProps(stateKey: "mode", label: "视图", currentValue: "pie", options: segmentOptions)),
            .chart(ChartProps(chartType: .horizontalBar, points: [ChartPoint(x: "餐饮", y: 12), ChartPoint(x: "餐饮", y: 8)])),
        ]
        for kind in kinds {
            let data = try JSONEncoder().encode(kind)
            #expect(try JSONDecoder().decode(FlatNodeKind.self, from: data) == kind)
        }
    }

    @Test("ProgressBarProps.safeRatio collapses NaN/Inf to 0 and clamps to 0...1")
    func safeRatio() {
        func ratio(_ value: Double) -> Double {
            ProgressBarProps(current: 0, target: 1, ratio: value).safeRatio
        }
        #expect(ratio(.nan) == 0)
        #expect(ratio(.infinity) == 0)
        #expect(ratio(-.infinity) == 0)
        #expect(ratio(-0.4) == 0)
        #expect(ratio(0.37) == 0.37)
        #expect(ratio(1) == 1)
        #expect(ratio(3.5) == 1)
    }

    @Test("Static helpers: clamp, NaN protection, percent text and the fixed 8pt track")
    func helpers() {
        #expect(HolmProgressBarView.safeRatio(.nan) == 0)
        #expect(HolmProgressBarView.safeRatio(.infinity) == 0)
        #expect(HolmProgressBarView.safeRatio(-1) == 0)
        #expect(HolmProgressBarView.safeRatio(2) == 1)
        #expect(HolmProgressBarView.percentText(ratio: 0.456) == "46%")
        #expect(HolmProgressBarView.percentText(ratio: .nan) == "0%")
        #expect(HolmProgressBarView.percentText(ratio: 9) == "100%")
        #expect(HolmProgressBarView.trackHeight == 8)
    }

    @Test("Mock habit island resolves a finite in-range ProgressBar")
    func mockHabitProgressBar() async throws {
        let engine = PreviewMockEngineClient()
        let arena = try await engine.loadIslandSnapshot(
            islandId: "habit_pulse",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Int64(Date().timeIntervalSince1970 * 1000),
            tzOffsetSecs: Int32(TimeZone.current.secondsFromGMT())
        )
        let bars = arena.nodes.compactMap { node -> ProgressBarProps? in
            if case let .progressBar(props) = node.kind { return props }
            return nil
        }
        #expect(bars.count == 1)
        let bar = try #require(bars.first)
        #expect(bar.ratio.isFinite)
        #expect((0...1).contains(bar.ratio))
        #expect(bar.target > 0)
    }

    #if os(macOS)
    @Test("NaN / out-of-range ratios render without crashing and the card is not inflated by GeometryReader")
    func rendersAndKeepsCompactHeight() async {
        let store = makeStore()
        for ratio in [Double.nan, .infinity, -3, 0, 0.5, 1, 7] {
            let kind = FlatNodeKind.progressBar(ProgressBarProps(
                label: "喝水", current: 1, target: 2, ratio: ratio, subtitle: "还差一点", tone: .accent
            ))
            let arena = singleNodeArena(kind)
            let view = ArenaNodeView(node: arena.nodes[0], context: renderContext(arena, store: store))
                .frame(width: 320)
            let (window, hosting) = mountForRendering(view, size: CGSize(width: 320, height: 900))
            defer { window.orderOut(nil) }
            await pumpRunLoop(0.05)
            // label row + 8pt track + subtitle + padding: far below the proposed 900pt.
            #expect(hosting.fittingSize.height < 200)
            #expect(hosting.fittingSize.height > 20)
        }
    }
    #endif

    private let allTypes: [ChartType] = [.bar, .line, .area, .pie, .horizontalBar]

    @Test("Heights: 180 cartesian, 220 pie, horizontal bar scales with rows between 160 and 320")
    func heights() {
        #expect(HolmChartView.chartHeight(for: .bar, pointCount: 50) == 180)
        #expect(HolmChartView.chartHeight(for: .line, pointCount: 0) == 180)
        #expect(HolmChartView.chartHeight(for: .area, pointCount: 7) == 180)
        #expect(HolmChartView.chartHeight(for: .pie, pointCount: 3) == 220)
        #expect(HolmChartView.chartHeight(for: .horizontalBar, pointCount: 2) == 160)
        #expect(HolmChartView.chartHeight(for: .horizontalBar, pointCount: 6) == 204)
        #expect(HolmChartView.chartHeight(for: .horizontalBar, pointCount: 100) == 320)
    }

    @Test("Pie keeps only strictly positive finite sectors and preserves original indices for duplicate labels")
    func pieSlices() {
        let points = [
            ChartPoint(x: "餐饮", y: 30),
            ChartPoint(x: "餐饮", y: 20), // duplicate x on purpose
            ChartPoint(x: "交通", y: 0),
            ChartPoint(x: "居家", y: -5),
            ChartPoint(x: "娱乐", y: .nan),
            ChartPoint(x: "其他", y: 10),
        ]
        let slices = HolmChartView.pieSlices(points)
        #expect(slices.map(\.index) == [0, 1, 5])
        #expect(slices.map(\.point.x) == ["餐饮", "餐饮", "其他"])
    }

    @Test("Every shape falls back to an empty-state message on empty data; pie also on all-zero data")
    func emptyFallbacks() {
        for type in allTypes {
            let empty = ChartProps(chartType: type, points: [])
            #expect(HolmChartView.emptyMessage(for: empty) == "暂无数据")
        }
        let zeros = ChartProps(chartType: .pie, points: [ChartPoint(x: "a", y: 0), ChartPoint(x: "b", y: 0)])
        #expect(HolmChartView.emptyMessage(for: zeros) == "暂无可占比的数据")
        // Zero values are legitimate for the other shapes.
        let zeroBars = ChartProps(chartType: .horizontalBar, points: [ChartPoint(x: "a", y: 0)])
        #expect(HolmChartView.emptyMessage(for: zeroBars) == nil)
        let data = ChartProps(chartType: .pie, points: [ChartPoint(x: "a", y: 3)])
        #expect(HolmChartView.emptyMessage(for: data) == nil)
    }

    @Test("Mock ledger island renders a pie by default and a horizontal bar when the segmented state flips")
    func mockLedgerChartModeFollowsViewState() async throws {
        let engine = PreviewMockEngineClient()
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tz = Int32(TimeZone.current.secondsFromGMT())

        func chartAndSegment(_ viewState: [String: HolmValue]) async throws -> (ChartProps, SegmentedControlProps) {
            let arena = try await engine.loadIslandSnapshot(
                islandId: "daily_ledger", viewId: "home", params: [:], viewState: viewState, nowMs: nowMs, tzOffsetSecs: tz
            )
            let chart = arena.nodes.compactMap { node -> ChartProps? in
                if node.irNodeId == "ledger_cat_chart", case let .chart(props) = node.kind { return props }
                return nil
            }.first
            let segment = arena.nodes.compactMap { node -> SegmentedControlProps? in
                if case let .segmentedControl(props) = node.kind { return props }
                return nil
            }.first
            return (try #require(chart), try #require(segment))
        }

        let (pie, pieSegment) = try await chartAndSegment([:])
        #expect(pie.chartType == .pie)
        #expect(pieSegment.stateKey == "cat_chart_mode")
        #expect(pieSegment.currentValue == "pie")
        #expect(pieSegment.options.map(\.value) == ["pie", "bar"])
        #expect(!pie.points.isEmpty)

        let (bar, barSegment) = try await chartAndSegment(["cat_chart_mode": .text("bar")])
        #expect(bar.chartType == .horizontalBar)
        #expect(barSegment.currentValue == "bar")
    }

    #if os(macOS)
    @Test("All five shapes instantiate with duplicate x labels, empty data and all-zero data without crashing")
    func instantiatesEveryShape() async {
        let store = makeStore()
        let duplicates = [
            ChartPoint(x: "周一", y: 3),
            ChartPoint(x: "周一", y: 5),
            ChartPoint(x: "周二", y: 0),
            ChartPoint(x: "周二", y: 4),
        ]
        let datasets: [[ChartPoint]] = [
            duplicates,
            [],
            [ChartPoint(x: "a", y: 0), ChartPoint(x: "b", y: 0)],
            [ChartPoint(x: "only", y: 9)],
        ]
        for type in allTypes {
            for points in datasets {
                let props = ChartProps(
                    chartType: type,
                    title: "测试图表",
                    xLabel: "分类",
                    yLabel: "数值",
                    points: points,
                    thresholdLine: ChartThreshold(value: 4, label: "目标", tone: .positive),
                    tone: .accent
                )
                let arena = singleNodeArena(.chart(props))
                let view = ArenaNodeView(node: arena.nodes[0], context: renderContext(arena, store: store))
                    .frame(width: 360)
                let (window, hosting) = mountForRendering(view, size: CGSize(width: 360, height: 500))
                await pumpRunLoop(0.05)
                #expect(hosting.fittingSize.height > 0)
                window.orderOut(nil)
            }
        }
    }
    #endif

    private let props = SegmentedControlProps(stateKey: "search", label: "视图", currentValue: "pie", options: segmentOptions)

    @Test("normalizedValue falls back to the first option for unknown values")
    func normalization() {
        #expect(HolmSegmentedControlView.normalizedValue("bar", options: segmentOptions) == "bar")
        #expect(HolmSegmentedControlView.normalizedValue("ghost", options: segmentOptions) == "pie")
        #expect(HolmSegmentedControlView.normalizedValue("x", options: []) == "")
    }

    @Test("Snapshot reconciliation: adopt matching external changes, ignore stale snapshots and echoes")
    func reconciliationRules() {
        // External change (SetState / Time Machine) that agrees with the store → adopt.
        #expect(HolmSegmentedControlView.reconciledSelection(local: "pie", incoming: "bar", storeValue: .text("bar"), options: segmentOptions) == "bar")
        // No local value in the store yet → adopt.
        #expect(HolmSegmentedControlView.reconciledSelection(local: "pie", incoming: "bar", storeValue: nil, options: segmentOptions) == "bar")
        // Echo of what the control already shows → nothing to do.
        #expect(HolmSegmentedControlView.reconciledSelection(local: "bar", incoming: "bar", storeValue: .text("bar"), options: segmentOptions) == nil)
        // User quickly went pie → bar → area; an older snapshot ("bar") lands while the store holds "area".
        #expect(HolmSegmentedControlView.reconciledSelection(local: "area", incoming: "bar", storeValue: .text("area"), options: segmentOptions) == nil)
        // Store holds an option that no longer exists → trust the snapshot (runtime fell back to first).
        #expect(HolmSegmentedControlView.reconciledSelection(local: "gone", incoming: "pie", storeValue: .text("gone"), options: segmentOptions) == "pie")
        // Incoming garbage is normalized to the first option instead of leaking into the Picker.
        #expect(HolmSegmentedControlView.reconciledSelection(local: "bar", incoming: "ghost", storeValue: nil, options: segmentOptions) == "pie")
    }

    @Test("Committing a selection writes IslandStore.viewState")
    func commitWritesViewState() async {
        let spy = SpyEngineClient()
        let store = makeStore(spy)
        await store.loadIslands()
        let arena = singleNodeArena(.segmentedControl(props))
        let context = renderContext(arena, store: store)

        let ok = await HolmSegmentedControlView.commitSelection("bar", props: props, context: context)
        #expect(ok)
        #expect(store.viewState["search"] == .text("bar"))
    }

    @Test("Ghost preview, selection mode and unknown values never write state")
    func blockedPaths() async {
        let store = makeStore()
        await store.loadIslands()
        let arena = singleNodeArena(.segmentedControl(props))

        let preview = renderContext(arena, store: store, preview: true)
        #expect(await HolmSegmentedControlView.commitSelection("bar", props: props, context: preview) == false)
        #expect(!HolmSegmentedControlView.canCommit(context: preview))

        let selecting = renderContext(arena, store: store, selecting: true)
        #expect(await HolmSegmentedControlView.commitSelection("bar", props: props, context: selecting) == false)
        #expect(!HolmSegmentedControlView.canCommit(context: selecting))

        let normal = renderContext(arena, store: store)
        #expect(await HolmSegmentedControlView.commitSelection("not_an_option", props: props, context: normal) == false)
        #expect(store.viewState["search"] == nil)
    }

    @Test("Rapid pie → bar → area: the slow first response never overwrites the newest snapshot (snapshotSeq gate)")
    func rapidSwitchDoesNotBounce() async throws {
        let spy = SpyEngineClient()
        // The response for "bar" is slow; "area" answers immediately and carries a newer snapshotSeq.
        await spy.setDelay(.milliseconds(200), forQuery: "bar")
        let store = makeStore(spy)
        await store.loadIslands()
        await store.selectIsland("test_island")
        let arena = singleNodeArena(.segmentedControl(props))
        let context = renderContext(arena, store: store)

        // Unstructured tasks inherit the test's MainActor isolation (same shape as the view's own
        // `Task { ... }`), so the non-Sendable `RenderContext` is never sent across an actor boundary.
        let first = Task {
            await HolmSegmentedControlView.commitSelection("bar", props: props, context: context)
        }
        try await Task.sleep(for: .milliseconds(30))
        let second = Task {
            await HolmSegmentedControlView.commitSelection("area", props: props, context: context)
        }
        _ = await (first.value, second.value)

        #expect(store.viewState["search"] == .text("area"))
        if case let .page(page)? = store.arena?.rootNode?.kind {
            #expect(page.title == "home:area")
        } else {
            Issue.record("Expected a page root")
        }

        // Replaying the slow response afterwards as a stale snapshot is rejected by the store.
        let stale = SpyEngineClient.makeArena(seq: 1, title: "home:bar")
        #expect(store.applySnapshotIfNewer(stale) == false)
        // …and the control's own guard would ignore the same stale value.
        #expect(
            HolmSegmentedControlView.reconciledSelection(
                local: "area", incoming: "bar", storeValue: store.viewState["search"], options: segmentOptions
            ) == nil
        )
    }

    @Test("Mock ledger: selecting 'bar' through the store flips the rendered chart to horizontal bars")
    func mockLedgerEndToEnd() async throws {
        let store = makeStore(PreviewMockEngineClient())
        await store.loadIslands()
        await store.selectIsland("daily_ledger")
        let segment = SegmentedControlProps(stateKey: "cat_chart_mode", currentValue: "pie", options: [
            SegmentedOption(value: "pie", label: "饼图"), SegmentedOption(value: "bar", label: "条形"),
        ])
        let context = renderContext(try #require(store.arena), store: store)
        #expect(await HolmSegmentedControlView.commitSelection("bar", props: segment, context: context))

        let chart = try #require(store.arena?.nodes.compactMap { node -> ChartProps? in
            if node.irNodeId == "ledger_cat_chart", case let .chart(props) = node.kind { return props }
            return nil
        }.first)
        #expect(chart.chartType == .horizontalBar)
        #expect(store.viewState["cat_chart_mode"] == .text("bar"))
    }

    #if os(macOS)
    /// page → section → list(3 rows sharing one irNodeId) + form(2 fields) + progress + segmented + chart.
    private func sampleArena() -> ResolvedArena {
        var nodes: [FlatResolvedNode] = []
        func add(_ ir: String, _ kind: FlatNodeKind, _ children: [UInt32] = [], render: String? = nil) -> UInt32 {
            nodes.append(FlatResolvedNode(irNodeId: ir, renderId: render ?? ir, kind: kind, childrenIndices: children))
            return UInt32(nodes.count - 1)
        }
        let rows = (0..<3).map { index in
            add(
                "row_today_entry",
                .recordRow(RecordRowProps(recordKey: "rec_\(index)", title: "冰美式 \(index)")),
                render: "row_today_entry#rec_\(index)"
            )
        }
        let list = add("list_today_entries", .list(ListProps()), rows)
        let sectionList = add("sec_today_list", .section(SectionProps(title: "今日记录")), [list])
        let fields = [
            add("f_drink", .fieldInput(FieldInputProps(field: "drink", label: "饮品", fieldType: .text))),
            add("f_mg", .fieldInput(FieldInputProps(field: "mg", label: "含量", fieldType: .integer))),
        ]
        let form = add("intake_form", .form(FormProps(entity: "intake", mode: .create, submitActionId: "save")), fields)
        let progress = add("p_goal", .progressBar(ProgressBarProps(label: "目标", current: 1, target: 2, ratio: 0.5)))
        let segmented = add("seg_mode", .segmentedControl(SegmentedControlProps(stateKey: "mode", currentValue: "pie", options: segmentOptions)))
        let chart = add("c_pie", .chart(ChartProps(chartType: .pie, points: [ChartPoint(x: "a", y: 1), ChartPoint(x: "a", y: 2)])))
        let sectionRest = add("sec_rest", .section(SectionProps(title: "其他")), [form, progress, segmented, chart])
        let root = add("page_home", .page(PageProps(title: "今日")), [sectionList, sectionRest])
        return ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: root, nodes: nodes)
    }

    @Test("Normal mode reports zero anchors; selection mode reports every realized node keyed by renderId")
    func anchorsOnlyInSelectionMode() async throws {
        let store = makeStore()
        let controller = PointToEditController()
        let probe = AnchorProbe()
        let arena = sampleArena()

        let root = ArenaRootView(arena: arena, store: store, viewId: "home", pointToEdit: controller)
            .onPreferenceChange(AnchorBoundsPreferenceKey.self) { value in
                probe.anchors = value
            }
        let (window, hosting) = mountForRendering(root, size: CGSize(width: 420, height: 1400))
        defer { window.orderOut(nil) }
        _ = hosting
        await pumpRunLoop()
        #expect(probe.anchors.isEmpty)

        controller.enterSelectionMode()
        await pumpRunLoop()

        let keys = Set(probe.anchors.keys)
        // Rows share one irNodeId but are all present under distinct renderIds (no key collision).
        for index in 0..<3 {
            #expect(keys.contains("row_today_entry#rec_\(index)"))
        }
        #expect(Set(probe.anchors.values.filter { $0.irNodeId == "row_today_entry" }.map(\.renderId)).count == 3)
        // Form fields bypass ArenaNodeView but still report anchors with the form in their path.
        #expect(keys.contains("f_drink"))
        #expect(keys.contains("f_mg"))
        let field = try #require(probe.anchors["f_drink"])
        #expect(field.ancestorPath.map(\.irNodeId) == ["page_home", "sec_rest", "intake_form", "f_drink"])
        #expect(field.depth == 3)
        // New primitives are selectable too.
        #expect(keys.contains("p_goal"))
        #expect(keys.contains("seg_mode"))
        #expect(keys.contains("c_pie"))
        // Rows know their full ancestry: page > section > list > row.
        let row = try #require(probe.anchors["row_today_entry#rec_1"])
        #expect(row.ancestorPath.map(\.irNodeId) == ["page_home", "sec_today_list", "list_today_entries", "row_today_entry"])
        #expect(row.ancestorPath.last?.renderId == "row_today_entry#rec_1")

        controller.exitSelectionMode()
        await pumpRunLoop()
        #expect(probe.anchors.isEmpty)
    }

    @Test("ArenaRootView defaults pointToEdit to nil and stays inert; Ghost preview ignores a live controller")
    func inertWithoutControllerOrInPreview() async {
        let store = makeStore()
        let arena = sampleArena()
        let legacy = ArenaRootView(arena: arena, store: store)
        #expect(legacy.pointToEdit == nil)

        let controller = PointToEditController()
        controller.enterSelectionMode()
        let probe = AnchorProbe()
        let preview = ArenaRootView(arena: arena, store: store, viewId: "home", isPreviewMode: true, pointToEdit: controller)
            .onPreferenceChange(AnchorBoundsPreferenceKey.self) { probe.anchors = $0 }
        let (window, hosting) = mountForRendering(preview, size: CGSize(width: 420, height: 1400))
        defer { window.orderOut(nil) }
        _ = hosting
        await pumpRunLoop()
        #expect(probe.anchors.isEmpty)
    }

    @Test("Mock seed islands (incl. ProgressBar / SegmentedControl / pie) render in both modes without crashing")
    func seedIslandsRenderInBothModes() async throws {
        let engine = PreviewMockEngineClient()
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tz = Int32(TimeZone.current.secondsFromGMT())
        let store = makeStore()
        let controller = PointToEditController()

        for islandId in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
            let arena = try await engine.loadIslandSnapshot(
                islandId: islandId, viewId: "home", params: [:], viewState: [:], nowMs: nowMs, tzOffsetSecs: tz
            )
            let probe = AnchorProbe()
            let root = ArenaRootView(arena: arena, store: store, viewId: "home", pointToEdit: controller)
                .onPreferenceChange(AnchorBoundsPreferenceKey.self) { probe.anchors = $0 }
            let (window, hosting) = mountForRendering(root, size: CGSize(width: 480, height: 1800))
            _ = hosting
            await pumpRunLoop(0.15)
            controller.enterSelectionMode()
            await pumpRunLoop(0.15)
            #expect(!probe.anchors.isEmpty)
            // The page root is reported at depth 0 and every anchor key is a real arena renderId.
            #expect(probe.anchors[arena.rootNode?.renderId ?? ""]?.depth == 0)
            let arenaIds = Set(arena.nodes.map(\.renderId))
            #expect(Set(probe.anchors.keys).isSubset(of: arenaIds))
            controller.exitSelectionMode()
            await pumpRunLoop(0.1)
            window.orderOut(nil)
        }
    }
    #endif
}
