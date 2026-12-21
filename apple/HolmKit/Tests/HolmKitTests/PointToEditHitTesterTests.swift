import CoreGraphics
import Foundation
import SwiftUI
import Testing
@testable import HolmKit

#if os(macOS)
import AppKit
#endif

// MARK: - Fixtures

private func item(
    _ renderId: String,
    irNodeId: String? = nil,
    depth: Int,
    rect: CGRect,
    type: String = "section",
    label: String? = nil,
    path: [AncestorBreadcrumbItem] = []
) -> ResolvedNodeBounds {
    ResolvedNodeBounds(
        renderId: renderId,
        irNodeId: irNodeId ?? renderId.components(separatedBy: "#").first ?? renderId,
        nodeType: type,
        displayLabel: label ?? renderId,
        depth: depth,
        rect: rect,
        ancestorPath: path
    )
}

/// Deterministic generator so shuffled-order assertions are reproducible.
private struct SeededGenerator: RandomNumberGenerator {
    private var state: UInt64
    init(seed: UInt64) { state = seed == 0 ? 0x9E3779B97F4A7C15 : seed }
    mutating func next() -> UInt64 {
        state ^= state << 13
        state ^= state >> 7
        state ^= state << 17
        return state
    }
}

private let hostRect = CGRect(x: 0, y: 0, width: 400, height: 800)

// MARK: - Hit tester

// MARK: - Controller: per-view persistence & breadcrumb ascension

private func crumb(_ renderId: String, ir: String? = nil, type: String = "section", label: String? = nil, depth: Int) -> AncestorBreadcrumbItem {
    AncestorBreadcrumbItem(
        renderId: renderId,
        irNodeId: ir ?? renderId.components(separatedBy: "#").first ?? renderId,
        nodeType: type,
        displayLabel: label ?? renderId,
        depth: depth
    )
}

private func rowSelection(viewId: String = "home", index: Int = 12) -> PointToEditSelection {
    let path = [
        crumb("page", type: "page", label: "今日", depth: 0),
        crumb("sec_today_list", label: "今日记录", depth: 1),
        crumb("list_today_entries", type: "list", label: "列表", depth: 2),
        crumb("row_today_entry#rec_\(index)", type: "record_row", label: "冰美式", depth: 3),
    ]
    return PointToEditSelection(
        viewId: viewId,
        renderId: "row_today_entry#rec_\(index)",
        irNodeId: "row_today_entry",
        nodeType: "record_row",
        displayLabel: "冰美式",
        ancestorPath: path
    )
}

// MARK: - RenderContext path propagation

// MARK: - Structure-constant hosting (macOS)

#if os(macOS)

@MainActor
private final class HostProbe {
    var appearCount = 0
    var disappearCount = 0
    var stateTokens: Set<UUID> = []
}

private struct ProbeContent: View {
    let probe: HostProbe
    @State private var token = UUID()

    var body: some View {
        probe.stateTokens.insert(token)
        return Color.blue.frame(width: 200, height: 200)
            .onAppear { probe.appearCount += 1 }
            .onDisappear { probe.disappearCount += 1 }
    }
}

/// Exercise the actual AI modifier and real Section/SearchBar/Form subtrees, not just the host.
private struct AiModifierIdentityFixture: View {
    let controller: PointToEditController
    let probe: HostProbe
    let store: IslandStore
    let arena: ResolvedArena

    var body: some View {
        let context = RenderContext(
            arena: arena, store: store, viewId: "home",
            onRequestAiModify: { _, _ in }, isSelectionMode: controller.isSelectionMode
        )
        VStack {
            ProbeContent(probe: probe)
            ArenaNodeView(node: arena.nodes[0], context: context)
        }
        .holmAiModifiable(irNodeId: "identity_section", context: context)
    }
}

@MainActor
private func mount<V: View>(_ view: V, size: CGSize = CGSize(width: 420, height: 700)) -> (NSWindow, NSHostingView<V>) {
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
private func spinMainRunLoop() {
    // `RunLoop.run(until:)` is annotated unavailable from async contexts in the current SDK;
    // a synchronous helper keeps the main run loop flushing during SwiftUI hosting tests.
    RunLoop.main.run(until: Date().addingTimeInterval(0.05))
}

@MainActor
private func pump(_ seconds: Double = 0.25) async {
    try? await Task.sleep(for: .seconds(seconds))
    spinMainRunLoop()
}

#endif


@Suite("WS-B Point-to-Edit hit testing, controller, context and host", .serialized)
@MainActor
struct WSBConsolidatedPointToEditTests {
    @Test("Deepest child wins over enclosing Section and Page (max depth)")
    func deepestChildBeatsAncestors() {
        let page = item("page", depth: 0, rect: hostRect, type: "page")
        let section = item("sec", depth: 1, rect: CGRect(x: 10, y: 100, width: 380, height: 300))
        let grid = item("grid", depth: 2, rect: CGRect(x: 20, y: 120, width: 360, height: 120), type: "metric_grid")
        let card = item("card", depth: 3, rect: CGRect(x: 30, y: 130, width: 160, height: 80), type: "metric_card")

        let hit = PointToEditHitTester.hitTest(
            point: CGPoint(x: 50, y: 150),
            candidates: [page, section, grid, card]
        )
        #expect(hit?.renderId == "card")

        // Outside the card but inside the grid → grid; inside section only → section; blank page → page.
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 300, y: 150), candidates: [page, section, grid, card])?.renderId == "grid")
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 300, y: 350), candidates: [page, section, grid, card])?.renderId == "sec")
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 5, y: 700), candidates: [page, section, grid, card])?.renderId == "page")
    }

    @Test("A smaller, shallower node never beats a deeper one (depth is strictly first)")
    func depthIsStrictlyBeforeArea() {
        let deepButHuge = item("deep_huge", depth: 4, rect: CGRect(x: 0, y: 0, width: 400, height: 800))
        let shallowTiny = item("shallow_tiny", depth: 1, rect: CGRect(x: 100, y: 100, width: 4, height: 4))
        let hit = PointToEditHitTester.hitTest(point: CGPoint(x: 101, y: 101), candidates: [shallowTiny, deepButHuge])
        #expect(hit?.renderId == "deep_huge")
    }

    @Test("Equal depth overlap picks the smallest area; equal area falls back to renderId order")
    func sameDepthPicksSmallestArea() {
        let big = item("big", depth: 2, rect: CGRect(x: 0, y: 0, width: 200, height: 200))
        let small = item("small", depth: 2, rect: CGRect(x: 40, y: 40, width: 50, height: 50))
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 50, y: 50), candidates: [big, small])?.renderId == "small")
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 50, y: 50), candidates: [small, big])?.renderId == "small")

        // Identical rects: final tiebreak is lexicographic renderId (lowest wins), independent of order.
        let a = item("a_node", depth: 2, rect: CGRect(x: 0, y: 0, width: 10, height: 10))
        let b = item("b_node", depth: 2, rect: CGRect(x: 0, y: 0, width: 10, height: 10))
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 5, y: 5), candidates: [b, a])?.renderId == "a_node")
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 5, y: 5), candidates: [a, b])?.renderId == "a_node")
    }

    @Test("Sub-half-pixel area differences quantize to a strict weak ordering (no tolerance intransitivity)")
    func quantizedAreaIsStrictWeakOrder() {
        // Areas 100.00, 100.30, 100.60: pairwise |Δ| ≤ 0.5 for (A,B) and (B,C) but not (A,C).
        // With a tolerance comparator A≈B, B≈C, A≉C is not transitive; quantized ints are.
        let a = item("a", depth: 3, rect: CGRect(x: 0, y: 0, width: 10, height: 10))
        let b = item("b", depth: 3, rect: CGRect(x: 0, y: 0, width: 10.03, height: 10))
        let c = item("c", depth: 3, rect: CGRect(x: 0, y: 0, width: 10.06, height: 10))
        #expect(a.quantizedArea == 200)
        #expect(b.quantizedArea == 201)
        #expect(c.quantizedArea == 201)

        let candidates = [a, b, c]
        let expected = PointToEditHitTester.hitTest(point: CGPoint(x: 5, y: 5), candidates: candidates)?.renderId
        #expect(expected == "a")

        // Every permutation yields the same answer.
        var perms: [[ResolvedNodeBounds]] = []
        for i in 0..<3 { for j in 0..<3 where j != i {
            let k = 3 - i - j
            perms.append([candidates[i], candidates[j], candidates[k]])
        } }
        #expect(perms.count == 6)
        for perm in perms {
            #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 5, y: 5), candidates: perm)?.renderId == expected)
        }
    }

    @Test("Random candidate permutations always produce the same winner")
    func randomPermutationsAreStable() {
        var candidates: [ResolvedNodeBounds] = []
        for i in 0..<60 {
            // Many overlapping rects at mixed depths with deliberate area / depth ties.
            candidates.append(item(
                "n\(String(format: "%02d", i))",
                depth: i % 4,
                rect: CGRect(x: CGFloat(i % 5), y: CGFloat(i % 3), width: 100 + CGFloat(i % 6) * 10, height: 100 + CGFloat(i % 2) * 10)
            ))
        }
        let point = CGPoint(x: 50, y: 50)
        let baseline = PointToEditHitTester.hitTest(point: point, candidates: candidates)
        #expect(baseline != nil)

        var rng = SeededGenerator(seed: 42)
        for _ in 0..<200 {
            let shuffled = candidates.shuffled(using: &rng)
            #expect(PointToEditHitTester.hitTest(point: point, candidates: shuffled)?.renderId == baseline?.renderId)
        }
    }

    @Test("500-row List: renderId keys never collide and each row resolves back to the shared irNodeId")
    func fiveHundredRowsKeepUniqueRenderIds() {
        let rows: [ResolvedNodeBounds] = (0..<500).map { index in
            item(
                "row_today_entry#rec_\(index)",
                irNodeId: "row_today_entry",
                depth: 4,
                rect: CGRect(x: 16, y: CGFloat(index) * 44, width: 368, height: 40),
                type: "record_row",
                label: "第 \(index) 行"
            )
        }
        // The host dictionary is keyed by renderId (never irNodeId).
        let keyed = Dictionary(uniqueKeysWithValues: rows.map { ($0.renderId, $0) })
        #expect(keyed.count == 500)
        #expect(Set(rows.map(\.irNodeId)) == ["row_today_entry"])

        // Merging with `AnchorBoundsPreferenceKey`'s rule (newest wins per key) keeps all 500.
        var merged: [String: ResolvedNodeBounds] = [:]
        for row in rows { merged.merge([row.renderId: row]) { _, newest in newest } }
        #expect(merged.count == 500)

        let list = item("list", depth: 3, rect: CGRect(x: 16, y: 0, width: 368, height: 22_000), type: "list")
        let candidates = rows + [list]
        for index in [0, 1, 137, 250, 499] {
            let point = CGPoint(x: 100, y: CGFloat(index) * 44 + 20)
            let hit = PointToEditHitTester.hitTest(point: point, candidates: candidates)
            #expect(hit?.renderId == "row_today_entry#rec_\(index)")
            #expect(hit?.irNodeId == "row_today_entry")
        }
        // The 4pt gap between rows belongs to the list container, not to any row.
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 100, y: 42), candidates: candidates)?.renderId == "list")
    }

    @Test("Zero-area, negative, non-finite rects and out-of-bounds / NaN points return nil safely")
    func nilSafety() {
        let zeroWidth = item("zw", depth: 3, rect: CGRect(x: 10, y: 10, width: 0, height: 50))
        let zeroHeight = item("zh", depth: 3, rect: CGRect(x: 10, y: 10, width: 50, height: 0))
        let negative = item("neg", depth: 3, rect: CGRect(x: 10, y: 10, width: -50, height: 50))
        let infinite = item("inf", depth: 3, rect: CGRect(x: 0, y: 0, width: CGFloat.infinity, height: 50))
        let nan = item("nan", depth: 3, rect: CGRect(x: CGFloat.nan, y: 0, width: 50, height: 50))
        let degenerate = [zeroWidth, zeroHeight, negative, infinite, nan]
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 20, y: 20), candidates: degenerate) == nil)
        #expect(zeroWidth.area == 0)
        #expect(negative.area == 0)
        #expect(infinite.quantizedArea > 0) // must not trap converting an infinite area to Int

        let page = item("page", depth: 0, rect: hostRect, type: "page")
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: -5, y: 10), candidates: [page]) == nil)
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 1000, y: 10), candidates: [page]) == nil)
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: CGFloat.nan, y: 10), candidates: [page]) == nil)
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 10, y: CGFloat.infinity), candidates: [page]) == nil)
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 10, y: 10), candidates: []) == nil)

        // Degenerate siblings never shadow a valid enclosing node.
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 20, y: 20), candidates: degenerate + [page])?.renderId == "page")
    }

    @Test("excludingRootPage skips depth-0 candidates")
    func excludingRootPage() {
        let page = item("page", depth: 0, rect: hostRect, type: "page")
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 5, y: 5), candidates: [page], excludingRootPage: true) == nil)
        #expect(PointToEditHitTester.hitTest(point: CGPoint(x: 5, y: 5), candidates: [page])?.renderId == "page")
    }

    @Test("Tap stores the hit as activeSelection for its viewId with the real irNodeId")
    func tapSelectsAndKeepsIrNodeId() {
        let controller = PointToEditController()
        controller.enterSelectionMode()
        let row = item(
            "row_today_entry#rec_3",
            irNodeId: "row_today_entry",
            depth: 3,
            rect: CGRect(x: 0, y: 0, width: 100, height: 40),
            type: "record_row",
            label: "冰美式",
            path: [crumb("page", type: "page", depth: 0), crumb("row_today_entry#rec_3", type: "record_row", depth: 3)]
        )
        let selection = controller.handleTap(at: CGPoint(x: 10, y: 10), candidates: [row], viewId: "home")
        #expect(selection?.renderId == "row_today_entry#rec_3")
        #expect(selection?.irNodeId == "row_today_entry")
        #expect(controller.activeSelection(for: "home")?.displayLabel == "冰美式")
    }

    @Test("Taps are ignored outside selection mode, in Ghost preview, and on non-topmost hosts")
    func gatingOfTaps() {
        let controller = PointToEditController()
        let row = item("r", depth: 1, rect: CGRect(x: 0, y: 0, width: 10, height: 10))

        #expect(controller.handleTap(at: CGPoint(x: 1, y: 1), candidates: [row], viewId: "home") == nil)

        controller.enterSelectionMode()
        controller.setTopmostViewId("add_item")
        #expect(controller.handleTap(at: CGPoint(x: 1, y: 1), candidates: [row], viewId: "home") == nil)
        #expect(controller.isActiveHost(viewId: "add_item"))
        #expect(!controller.isActiveHost(viewId: "home"))

        controller.setTopmostViewId(nil)
        controller.setPreviewBlocked(true)
        #expect(!controller.isSelectionMode)
        #expect(controller.enterSelectionMode() == false)
        #expect(controller.handleTap(at: CGPoint(x: 1, y: 1), candidates: [row], viewId: "home") == nil)

        controller.setPreviewBlocked(false)
        #expect(controller.enterSelectionMode())
        #expect(controller.handleTap(at: CGPoint(x: 1, y: 1), candidates: [row], viewId: "home")?.renderId == "r")
    }

    @Test("A missed tap (zero-area / outside) keeps the previous selection")
    func missedTapKeepsSelection() {
        let controller = PointToEditController()
        controller.enterSelectionMode()
        controller.select(rowSelection())
        let degenerate = item("z", depth: 5, rect: CGRect(x: 0, y: 0, width: 0, height: 0))
        #expect(controller.handleTap(at: CGPoint(x: 0, y: 0), candidates: [degenerate], viewId: "home") == nil)
        #expect(controller.activeSelection(for: "home")?.renderId == "row_today_entry#rec_12")
    }

    @Test("LazyVStack anchor absence never clears activeSelection; only a debounced arena-level absence does")
    func lazyAnchorAbsenceKeepsSelection() {
        let controller = PointToEditController(missThreshold: 2)
        controller.enterSelectionMode()
        controller.select(rowSelection())

        // Row scrolled out of the viewport: anchors for it are gone, but the IR arena still contains it.
        let arenaIds: Set<String> = ["page", "sec_today_list", "list_today_entries", "row_today_entry#rec_12"]
        for _ in 0..<10 {
            controller.reconcile(viewId: "home", liveRenderIds: arenaIds)
        }
        #expect(controller.activeSelection(for: "home")?.renderId == "row_today_entry#rec_12")

        // A tap on blank space while the row is not realized does not clear it either.
        let page = item("page", depth: 0, rect: hostRect, type: "page")
        controller.handleTap(at: CGPoint(x: 5, y: 5), candidates: [page], viewId: "home")
        // (a hit on the page re-targets; re-select the row to continue the scenario)
        controller.select(rowSelection())

        // Debounced removal: one miss is tolerated, a reappearance resets the counter.
        controller.reconcile(viewId: "home", liveRenderIds: ["page"])
        #expect(controller.activeSelection(for: "home") != nil)
        controller.reconcile(viewId: "home", liveRenderIds: arenaIds)
        controller.reconcile(viewId: "home", liveRenderIds: ["page"])
        #expect(controller.activeSelection(for: "home") != nil)
        // Two consecutive absences drop it.
        controller.reconcile(viewId: "home", liveRenderIds: ["page"])
        #expect(controller.activeSelection(for: "home") == nil)
    }

    @Test("Selections are isolated per viewId and closing one container leaves the others")
    func perViewIsolation() {
        let controller = PointToEditController()
        controller.select(rowSelection(viewId: "home", index: 1))
        controller.select(rowSelection(viewId: "add_item", index: 2))
        #expect(controller.activeSelection(for: "home")?.renderId.hasSuffix("rec_1") == true)
        #expect(controller.activeSelection(for: "add_item")?.renderId.hasSuffix("rec_2") == true)

        controller.viewClosed("add_item")
        #expect(controller.activeSelection(for: "add_item") == nil)
        #expect(controller.activeSelection(for: "home") != nil)

        controller.prune(keeping: ["other"])
        #expect(controller.activeSelection(for: "home") == nil)
    }

    @Test("Breadcrumb ascension re-targets ancestors, keeps the tapped leaf reachable, and feeds the parent's irNodeId")
    func breadcrumbAscension() {
        let controller = PointToEditController()
        controller.select(rowSelection())

        let toList = controller.ascend(viewId: "home", to: "list_today_entries")
        #expect(toList?.irNodeId == "list_today_entries")
        #expect(toList?.ancestorPath.map(\.renderId) == ["page", "sec_today_list", "list_today_entries"])
        // Breadcrumb still shows the whole chain so the leaf can be re-selected.
        #expect(toList?.breadcrumbPath.count == 4)

        let toSection = controller.ascend(viewId: "home", to: "sec_today_list")
        #expect(toSection?.irNodeId == "sec_today_list")
        #expect(toSection?.parent?.irNodeId == "page")

        let backToLeaf = controller.ascend(viewId: "home", to: "row_today_entry#rec_12")
        #expect(backToLeaf?.renderId == "row_today_entry#rec_12")
        #expect(backToLeaf?.irNodeId == "row_today_entry")

        #expect(controller.ascend(viewId: "home", to: "not_on_path") == nil)
        #expect(controller.ascend(viewId: "missing_view", to: "page") == nil)
        #expect(controller.activeSelection(for: "home")?.renderId == "row_today_entry#rec_12")
    }

    @Test("commitForShaper leaves selection mode, keeps the selection through sheet teardown, and release re-allows pruning")
    func commitForShaperSurvivesSheetDismissal() {
        let controller = PointToEditController()
        controller.enterSelectionMode()
        controller.select(rowSelection(viewId: "add_expense"))

        let committed = controller.commitForShaper(viewId: "add_expense")
        #expect(committed?.irNodeId == "row_today_entry")
        #expect(!controller.isSelectionMode)

        // iOS flow: sheet dismissed → open view ids no longer contain it, selection must survive.
        controller.viewClosed("add_expense")
        controller.prune(keeping: ["home"])
        #expect(controller.activeSelection(for: "add_expense") != nil)

        // After the Shaper closes the entry is an ordinary one again.
        controller.releaseCommitted()
        controller.prune(keeping: ["home"])
        #expect(controller.activeSelection(for: "add_expense") == nil)
    }

    @Test("Explicit exit clears the topmost selection; toggle cycles the mode")
    func explicitExitClears() {
        let controller = PointToEditController()
        controller.setTopmostViewId("home")
        controller.toggleSelectionMode()
        #expect(controller.isSelectionMode)
        controller.select(rowSelection())
        controller.toggleSelectionMode()
        #expect(!controller.isSelectionMode)
        #expect(controller.activeSelection(for: "home") == nil)
    }

    private func makeStore() -> IslandStore {
        IslandStore(engine: HolmEngineService(client: SpyEngineClient()))
    }

    @Test("entering(node) appends the node with its own depth and hands children depth + 1")
    func enteringBuildsBreadcrumbPath() {
        let page = FlatResolvedNode(irNodeId: "page_home", renderId: "page_home", kind: .page(PageProps(title: "今日")), childrenIndices: [1])
        let section = FlatResolvedNode(irNodeId: "sec_list", renderId: "sec_list", kind: .section(SectionProps(title: "今日记录")), childrenIndices: [2])
        let row = FlatResolvedNode(
            irNodeId: "row_today_entry",
            renderId: "row_today_entry#rec_12",
            kind: .recordRow(RecordRowProps(recordKey: "rec_12", title: "冰美式"))
        )
        let arena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [page, section, row])
        let root = RenderContext(arena: arena, store: makeStore(), viewId: "home", isSelectionMode: true)
        #expect(root.depth == 0)
        #expect(root.ancestorPath.isEmpty)

        let level1 = root.entering(page)
        let level2 = level1.entering(section)
        #expect(level2.depth == 2)
        #expect(level2.ancestorPath.map(\.renderId) == ["page_home", "sec_list"])
        #expect(level2.ancestorPath.map(\.depth) == [0, 1])
        #expect(level2.ancestorPath.map(\.displayLabel) == ["今日", "今日记录"])
        #expect(level2.ancestorPath.map(\.nodeType) == ["page", "section"])
        #expect(level2.isSelectionMode)

        // The row's own item carries renderId vs irNodeId separation.
        let rowContext = level2.entering(row)
        let last = rowContext.ancestorPath.last
        #expect(last?.renderId == "row_today_entry#rec_12")
        #expect(last?.irNodeId == "row_today_entry")
        #expect(last?.displayLabel == "冰美式")
        #expect(rowContext.depth == 3)
    }

    @Test("with(isSelectionMode:) isolates the toolbar without touching depth or path")
    func toolbarIsolation() {
        let page = FlatResolvedNode(irNodeId: "p", renderId: "p", kind: .page(PageProps(title: "T")))
        let arena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [page])
        let selecting = RenderContext(arena: arena, store: makeStore(), viewId: "home", isSelectionMode: true)
        let toolbar = selecting.with(isSelectionMode: false)
        #expect(!toolbar.isSelectionMode)
        #expect(selecting.isSelectionMode)
        #expect(toolbar.depth == selecting.depth)
        #expect(!toolbar.blocksBusinessInteraction)
        #expect(selecting.blocksBusinessInteraction)

        let preview = RenderContext(arena: arena, store: makeStore(), viewId: "home", isPreviewMode: true)
        #expect(preview.blocksBusinessInteraction)
    }

    @Test("Every node kind has a stable primitive name and a non-empty Chinese selection label")
    func kindLabels() {
        let kinds: [FlatNodeKind] = [
            .page(PageProps(title: "")),
            .section(SectionProps(title: nil)),
            .progressBar(ProgressBarProps(current: 1, target: 2, ratio: 0.5)),
            .segmentedControl(SegmentedControlProps(stateKey: "k", currentValue: "a", options: [])),
            .chart(ChartProps(chartType: .pie, points: [])),
            .recordRow(RecordRowProps(recordKey: "1", title: "冰美式")),
        ]
        #expect(kinds.map(\.primitiveTypeName) == ["page", "section", "progress_bar", "segmented_control", "chart", "record_row"])
        for kind in kinds {
            #expect(!kind.selectionDisplayLabel.isEmpty)
        }
        #expect(FlatNodeKind.recordRow(RecordRowProps(recordKey: "1", title: "冰美式")).selectionDisplayLabel == "冰美式")
        #expect(FlatNodeKind.section(SectionProps(title: "今日记录")).selectionDisplayLabel == "今日记录")
    }

    #if os(macOS)
    @Test("Toggling selection mode neither re-creates nor re-appears the host content (@State survives)")
    func togglePreservesContentIdentity() async {
        let controller = PointToEditController()
        let probe = HostProbe()
        let store = IslandStore(engine: HolmEngineService(client: SpyEngineClient()))
        let key = FormDraftKey(viewId: "home", formNodeId: "identity_form", recordId: nil)
        store.formDraftStore.hydrateIfNeeded(key: key, initialValues: ["note": .text("中文草稿")], fieldDefaults: [:])
        let arena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [
            FlatResolvedNode(irNodeId: "identity_section", renderId: "identity_section", kind: .section(SectionProps(title: "稳定容器")), childrenIndices: [1, 2]),
            FlatResolvedNode(irNodeId: "identity_search", renderId: "identity_search", kind: .searchBar(SearchBarProps(stateKey: "search", placeholder: "搜索", currentValue: "输入中"))),
            FlatResolvedNode(irNodeId: "identity_form", renderId: "identity_form", kind: .form(FormProps(entity: "entry", mode: .create, submitActionId: "save")), childrenIndices: [3]),
            FlatResolvedNode(irNodeId: "identity_field", renderId: "identity_field", kind: .fieldInput(FieldInputProps(field: "note", label: "备注", fieldType: .text))),
        ])
        let host = PointToEditHost(viewId: "home", controller: controller) {
            AiModifierIdentityFixture(controller: controller, probe: probe, store: store, arena: arena)
        }
        let (window, hosting) = mount(host)
        defer { window.orderOut(nil) }
        _ = hosting
        await pump()
        #expect(probe.appearCount == 1)

        for _ in 0..<3 {
            controller.enterSelectionMode()
            await pump(0.1)
            controller.exitSelectionMode()
            await pump(0.1)
        }
        #expect(probe.appearCount == 1)
        #expect(probe.disappearCount == 0)
        #expect(probe.stateTokens.count == 1)
        #expect(store.formDraftStore.draft(for: key)["note"] == .text("中文草稿"))
    }
    #endif

    @Test("Draft stores are independent of the controller: toggling never touches FormDraftStore or search drafts")
    func draftsSurviveToggle() {
        let store = FormDraftStore()
        let key = FormDraftKey(viewId: "add_intake", formNodeId: "f", recordId: nil)
        store.hydrateIfNeeded(key: key, initialValues: [:], fieldDefaults: ["drink": .text("")])
        store.setValue(.text("冷萃咖啡"), for: key, field: "drink", nodeId: "f_drink")

        let controller = PointToEditController()
        controller.enterSelectionMode()
        controller.select(rowSelection(viewId: "add_intake"))
        controller.exitSelectionMode(clearSelection: true)
        controller.enterSelectionMode()
        controller.exitSelectionMode()

        #expect(store.value(for: key, field: "drink") == .text("冷萃咖啡"))
    }
}
