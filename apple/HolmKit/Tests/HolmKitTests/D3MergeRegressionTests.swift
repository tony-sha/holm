import Foundation
import SwiftUI
import Testing
@testable import HolmKit

@Suite("D3 merged context and modal state regressions")
@MainActor
struct D3MergeRegressionTests {
    @Test("Synthetic new primitives round-trip through real Rust IR, Gates, UniFFI and Swift snapshots")
    func newPrimitivesThroughLiveEngine() async throws {
        let client = try LiveHolmEngineClient.inMemory()
        _ = try await client.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: client)
        let step = try await service.beginShape(islandId: "daily_ledger", targetIrNodeId: nil, userInstruction: "合成新原语")
        guard case let .needLlm(sessionId, _, _, _, _) = step else {
            Issue.record("Expected needLlm")
            return
        }
        let patch = """
        {"kind":"patch","summary":"新原语合成对证","ops":[
          {"op":"ui.insert_node","view_id":"home","parent_id":"ledger_home_page","anchor":{"position":"append"},"node":{"id":"live_progress","type":"progress_bar","current":"1500","target":"2000","show_percentage":true,"column":"left"}},
          {"op":"ui.insert_node","view_id":"home","parent_id":"ledger_home_page","anchor":{"position":"append"},"node":{"id":"live_segment","type":"segmented_control","state_key":"kind_filter","column":"right","options":[{"value":"all","label":"全部"},{"value":"expense","label":"支出"},{"value":"income","label":"收入"}]}},
          {"op":"ui.insert_node","view_id":"home","parent_id":"ledger_home_page","anchor":{"position":"append"},"node":{"id":"live_area","type":"chart","chart_type":"area","data":"queries.category_breakdown","x":"category","y":"total"}},
          {"op":"ui.insert_node","view_id":"home","parent_id":"ledger_home_page","anchor":{"position":"append"},"node":{"id":"live_pie","type":"chart","chart_type":"pie","data":"queries.category_breakdown","x":"category","y":"total"}},
          {"op":"ui.insert_node","view_id":"home","parent_id":"ledger_home_page","anchor":{"position":"append"},"node":{"id":"live_horizontal","type":"chart","chart_type":"horizontal_bar","data":"queries.category_breakdown","x":"category","y":"total"}}
        ]}
        """
        let preview = try await service.stepShape(sessionId: sessionId, rawLlmOutput: patch)
        guard case .readyForPreview = preview else {
            Issue.record("Synthetic IR failed real Gates: \(preview)")
            return
        }
        _ = try await service.commitShape(sessionId: sessionId)
        let arena = try await service.loadIslandSnapshot(islandId: "daily_ledger", viewId: "home")
        let progress = try #require(arena.nodes.first { $0.irNodeId == "live_progress" })
        #expect(progress.desktopColumn == .left)
        guard case let .progressBar(props) = progress.kind else {
            Issue.record("ProgressBar lost in round-trip")
            return
        }
        #expect(props.ratio == 0.75)
        let segment = try #require(arena.nodes.first { $0.irNodeId == "live_segment" })
        #expect(segment.desktopColumn == .right)
        guard case let .segmentedControl(selector) = segment.kind else {
            Issue.record("SegmentedControl lost in round-trip")
            return
        }
        #expect(selector.options.map(\.value) == ["all", "expense", "income"])
        let kinds = arena.nodes.compactMap { node -> ChartType? in
            guard node.irNodeId.hasPrefix("live_"), case let .chart(chart) = node.kind else { return nil }
            return chart.chartType
        }
        #expect(kinds == [.area, .pie, .horizontalBar])
    }

    @Test("Child contexts retain shortcut suppression and breadcrumb paths across desktop columns")
    func contextPropagation() {
        let store = IslandStore(engine: HolmEngineService(client: SpyEngineClient()))
        let page = FlatResolvedNode(irNodeId: "page", renderId: "page", kind: .page(PageProps(title: "首页")), childrenIndices: [1])
        let section = FlatResolvedNode(irNodeId: "section", renderId: "section", kind: .section(SectionProps(title: "右栏")), desktopColumn: .right)
        let arena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [page, section])
        let root = RenderContext(arena: arena, store: store, viewId: "home", isShortcutSuppressed: true, isSelectionMode: true)
        let child = root.entering(page)
        let leaf = child.entering(section)
        #expect(child.isShortcutSuppressed)
        #expect(leaf.isShortcutSuppressed)
        #expect(leaf.depth == 2)
        #expect(leaf.ancestorPath.map(\.irNodeId) == ["page", "section"])
        let toolbar = root.with(isSelectionMode: false)
        #expect(!toolbar.isSelectionMode)
        #expect(toolbar.isShortcutSuppressed)
        #expect(toolbar.depth == 0)
    }

    @Test("SegmentedControl refreshes the Sheet and Push arena using that route's parameters")
    func modalAndPushedStateRefresh() async throws {
        let spy = SpyEngineClient()
        let store = IslandStore(engine: HolmEngineService(client: spy))
        await store.loadIslands()
        let homeSeq = store.arena?.snapshotSeq
        let sheet = RouteDestination(viewId: "sheet_view", params: ["record_id": .text("sheet_record")])
        await store.loadSheetView(sheet)
        let previousSheetSeq = try #require(store.sheetArena?.snapshotSeq)
        let options = [SegmentedOption(value: "all", label: "全部"), SegmentedOption(value: "bar", label: "柱状")]
        let props = SegmentedControlProps(stateKey: "search", currentValue: "all", options: options)
        let context = RenderContext(arena: try #require(store.sheetArena), store: store, viewId: sheet.viewId)
        #expect(await HolmSegmentedControlView.commitSelection("bar", props: props, context: context))
        #expect((store.sheetArena?.snapshotSeq ?? 0) > previousSheetSeq)
        #expect(store.arena?.snapshotSeq == homeSeq)
        #expect(await spy.snapshotRequests.last?.viewId == "sheet_view")
        #expect(await spy.snapshotRequests.last?.params == sheet.params)
        store.dismissSheet()

        await store.triggerAction(ActionInvocation(actionId: "push_detail"))
        let pushed = try #require(store.navigationPath.last)
        let previousPushedSeq = try #require(store.arena(for: pushed)?.snapshotSeq)
        await store.updateState(key: "search", value: .text("all"), viewId: pushed.viewId)
        #expect((store.arena(for: pushed)?.snapshotSeq ?? 0) > previousPushedSeq)
        #expect(await spy.snapshotRequests.last?.viewId == pushed.viewId)
        #expect(await spy.snapshotRequests.last?.params == pushed.params)
    }

    @Test("A late Sheet state response neither overwrites a newer choice nor resurrects a closed Sheet")
    func modalStateRace() async throws {
        let spy = SpyEngineClient()
        await spy.setDelay(.milliseconds(80), forQuery: "slow")
        let store = IslandStore(engine: HolmEngineService(client: spy))
        await store.loadIslands()
        let destination = RouteDestination(viewId: "sheet_view")
        await store.loadSheetView(destination)
        let slow = Task { await store.updateState(key: "search", value: .text("slow"), viewId: destination.viewId) }
        try await Task.sleep(for: .milliseconds(10))
        await store.updateState(key: "search", value: .text("fast"), viewId: destination.viewId)
        let newest = store.sheetArena?.snapshotSeq
        await slow.value
        #expect(store.sheetArena?.snapshotSeq == newest)
        #expect(store.viewState["search"] == .text("fast"))
        let closing = Task { await store.updateState(key: "search", value: .text("slow"), viewId: destination.viewId) }
        try await Task.sleep(for: .milliseconds(10))
        store.dismissSheet()
        await closing.value
        #expect(store.presentedSheet == nil)
        #expect(store.sheetArena == nil)
    }
}
