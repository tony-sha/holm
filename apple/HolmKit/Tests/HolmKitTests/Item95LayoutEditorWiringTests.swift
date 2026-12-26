import Foundation
import SwiftUI
import Testing
@testable import HolmKit

#if os(macOS)
import AppKit
import CoreGraphics
#endif

// MARK: - Mock engine

/// Recording layout engine for Item 95 state/wiring tests.
private actor Item95MockLayoutEngine: DirectLayoutEditingEngine {
    struct Call: Sendable {
        let islandId: String
        let viewId: String
        let action: DirectLayoutTweakAction
    }

    private(set) var calls: [Call] = []
    private(set) var undoneRevs: [(islandId: String, revId: String)] = []
    var failure: Error?
    var outcome: DirectLayoutTweakOutcome

    init(
        outcome: DirectLayoutTweakOutcome = DirectLayoutTweakOutcome(
            newRevId: "rev_new",
            previousRevId: "rev_prev",
            summaryZh: "布局已调整",
            summaryEn: "Layout adjusted"
        ),
        failure: Error? = nil
    ) {
        self.outcome = outcome
        self.failure = failure
    }

    func applyLayoutTweak(
        islandId: String,
        viewId: String,
        action: DirectLayoutTweakAction
    ) async throws -> DirectLayoutTweakOutcome {
        calls.append(Call(islandId: islandId, viewId: viewId, action: action))
        if let failure { throw failure }
        return outcome
    }

    func undoLayoutTweak(islandId: String, previousRevId: String) async throws {
        undoneRevs.append((islandId, previousRevId))
    }

    func recordedActions() -> [DirectLayoutTweakAction] {
        calls.map(\.action)
    }
}

private struct Item95MockLayoutError: Error, LocalizedError {
    var errorDescription: String? { "simulated engine rejection" }
}

// MARK: - Node builders

private func item95Node(
    _ kind: FlatNodeKind,
    id: String = "block",
    column: DesktopColumn? = nil
) -> FlatResolvedNode {
    FlatResolvedNode(irNodeId: id, renderId: id, kind: kind, desktopColumn: column)
}

private func item95Section(title: String? = "分区", column: DesktopColumn? = nil) -> FlatResolvedNode {
    item95Node(.section(SectionProps(title: title)), column: column)
}

// MARK: - Page layout mapping

@Suite("Item95 Page layout wire mapping")
struct Item95PageLayoutMappingTests {
    @Test("Maps every desktop_layout wire value to the editor mode")
    func mapping() {
        #expect(LayoutPageMode.from(desktopLayout: nil) == .singleColumn)
        #expect(LayoutPageMode.from(desktopLayout: "") == .singleColumn)
        #expect(LayoutPageMode.from(desktopLayout: "   ") == .singleColumn)
        #expect(LayoutPageMode.from(desktopLayout: "single_column") == .singleColumn)
        #expect(LayoutPageMode.from(desktopLayout: "two_column") == .twoColumn)
        #expect(LayoutPageMode.from(desktopLayout: "split") == .split)
        // Legacy dialect.
        #expect(LayoutPageMode.from(desktopLayout: "split_2col") == .split)
        // Unknown / future values safely default to the IR default.
        #expect(LayoutPageMode.from(desktopLayout: "single_column_mode") == .singleColumn)
        #expect(LayoutPageMode.from(desktopLayout: "totally_new") == .singleColumn)
    }

    @Test("Syncs page mode from a resolved arena root Page")
    func syncFromArena() {
        #expect(DirectLayoutPageSync.pageMode(from: nil) == .singleColumn)

        func arena(layout: String?, archetype: PageArchetype? = nil, rootKind: FlatNodeKind? = nil) -> ResolvedArena {
            let kind = rootKind ?? .page(PageProps(title: "P", desktopLayout: layout, archetype: archetype))
            let root = FlatResolvedNode(irNodeId: "page", renderId: "page", kind: kind)
            return ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [root])
        }

        #expect(DirectLayoutPageSync.pageMode(from: arena(layout: nil)) == .singleColumn)
        #expect(DirectLayoutPageSync.pageMode(from: arena(layout: "single_column")) == .singleColumn)
        #expect(DirectLayoutPageSync.pageMode(from: arena(layout: "two_column")) == .twoColumn)
        #expect(DirectLayoutPageSync.pageMode(from: arena(layout: "split")) == .split)
        #expect(DirectLayoutPageSync.pageMode(from: arena(layout: "split_2col")) == .split)
        // Non-page root degrades to single.
        #expect(DirectLayoutPageSync.pageMode(from: arena(layout: "two_column", rootKind: .vStack(StackProps()))) == .singleColumn)
    }

    @Test("Branch resolver stacks explicit single, preserves archetype in dual")
    func branchResolver() {
        // Explicit single-column choice forces the plain stack regardless of archetype.
        #expect(DirectLayoutPageBranch.resolve(mode: .singleColumn, hasArchetype: true, layoutExplicit: true) == .singleStack)
        #expect(DirectLayoutPageBranch.resolve(mode: .singleColumn, hasArchetype: false, layoutExplicit: true) == .singleStack)
        // Explicit dual/split always use the planner segments — even with an
        // archetype present — and must NOT fall back to the archetype view.
        #expect(DirectLayoutPageBranch.resolve(mode: .twoColumn, hasArchetype: true, layoutExplicit: true) == .plannerSegments)
        #expect(DirectLayoutPageBranch.resolve(mode: .split, hasArchetype: true, layoutExplicit: true) == .plannerSegments)
        #expect(DirectLayoutPageBranch.resolve(mode: .twoColumn, hasArchetype: false, layoutExplicit: true) == .plannerSegments)
        #expect(DirectLayoutPageBranch.resolve(mode: .split, hasArchetype: false, layoutExplicit: true) == .plannerSegments)
    }

    @Test("Legacy/seed single_column without explicit marker keeps archetype default")
    func legacyDefaultKeepsArchetype() {
        // The weekend_handoff seed ships desktop_layout=single_column together
        // with archetype=artifact_card but no layout_explicit marker. It must
        // keep the centered archetype card form, not be forced into a stack.
        #expect(DirectLayoutPageBranch.resolve(mode: .singleColumn, hasArchetype: true, layoutExplicit: false) == .archetypeComposition)
        // A legacy archetype page stays in the archetype composition even when
        // its raw wire mode is already dual/split (the marker absence means
        // "authored default").
        #expect(DirectLayoutPageBranch.resolve(mode: .twoColumn, hasArchetype: true, layoutExplicit: false) == .archetypeComposition)
        #expect(DirectLayoutPageBranch.resolve(mode: .split, hasArchetype: true, layoutExplicit: false) == .archetypeComposition)
        // Pages without an archetype are mode-driven even without the marker:
        // single is the plain stack (original three-state behavior).
        #expect(DirectLayoutPageBranch.resolve(mode: .singleColumn, hasArchetype: false, layoutExplicit: false) == .singleStack)
        #expect(DirectLayoutPageBranch.resolve(mode: .twoColumn, hasArchetype: false, layoutExplicit: false) == .plannerSegments)
    }

    @Test("UI Default choice tracks legacy archetype state and never reads as Single")
    func modeChoiceDefaultForLegacyArchetype() {
        // weekend_handoff: raw wire mode is single_column but the effective
        // selection must be the distinct Default choice, never Single.
        let legacy = DirectLayoutModeChoice.resolve(
            mode: .singleColumn, hasArchetype: true, layoutExplicit: false
        )
        #expect(legacy == .default)
        #expect(legacy != .singleColumn)
        #expect(legacy.pageMode == nil)
        #expect(legacy.label(isEnglish: false) == "默认")
        #expect(legacy.label(isEnglish: true) == "Default")

        // Tapping Single from Default is a concrete explicit override.
        let explicitSingle = DirectLayoutModeChoice.resolve(
            mode: .singleColumn, hasArchetype: true, layoutExplicit: true
        )
        #expect(explicitSingle == .singleColumn)
        #expect(explicitSingle.pageMode == .singleColumn)

        // Explicit dual/split resolve to the planner choices, not Default.
        #expect(DirectLayoutModeChoice.resolve(mode: .twoColumn, hasArchetype: true, layoutExplicit: true) == .twoColumn)
        #expect(DirectLayoutModeChoice.resolve(mode: .split, hasArchetype: true, layoutExplicit: true) == .split)

        // Archetype-less pages never show Default.
        #expect(DirectLayoutModeChoice.resolve(mode: .singleColumn, hasArchetype: false, layoutExplicit: false) == .singleColumn)
        #expect(DirectLayoutModeChoice.resolve(mode: .twoColumn, hasArchetype: false, layoutExplicit: false) == .twoColumn)
    }

    @Test("Editor state derives choice and placement gate from effective branch")
    @MainActor
    func stateChoiceAndPlacementGate() {
        let state = DirectLayoutEditorState(initialLayout: .singleColumn)
        // Legacy archetype default: Default selected, placement hidden.
        state.syncPageLayout(mode: .singleColumn, hasArchetype: true, layoutExplicit: false)
        #expect(state.layoutChoice == .default)
        #expect(state.effectiveRenderBranch == .archetypeComposition)
        #expect(state.columnPlacementAllowed == false)

        // Direct Single override: explicit stack, placement hidden.
        state.syncPageLayout(mode: .singleColumn, hasArchetype: true, layoutExplicit: true)
        #expect(state.layoutChoice == .singleColumn)
        #expect(state.effectiveRenderBranch == .singleStack)
        #expect(state.columnPlacementAllowed == false)

        // Explicit Dual/Split with archetype: planner branch, placement shown.
        state.syncPageLayout(mode: .twoColumn, hasArchetype: true, layoutExplicit: true)
        #expect(state.layoutChoice == .twoColumn)
        #expect(state.effectiveRenderBranch == .plannerSegments)
        #expect(state.columnPlacementAllowed == true)
        state.syncPageLayout(mode: .split, hasArchetype: true, layoutExplicit: true)
        #expect(state.effectiveRenderBranch == .plannerSegments)
        #expect(state.columnPlacementAllowed == true)

        // Archetype-less dual page also allows placement.
        state.syncPageLayout(mode: .twoColumn, hasArchetype: false, layoutExplicit: false)
        #expect(state.columnPlacementAllowed == true)
    }

    @Test("hasArchetype sync reads the root Page archetype and defaults false")
    func hasArchetypeSync() {
        #expect(DirectLayoutPageSync.hasArchetype(from: nil) == false)
        func arena(archetype: PageArchetype?) -> ResolvedArena {
            let kind = FlatNodeKind.page(PageProps(title: "P", desktopLayout: "single_column", archetype: archetype, layoutExplicit: false))
            let root = FlatResolvedNode(irNodeId: "page", renderId: "page", kind: kind)
            return ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [root])
        }
        #expect(DirectLayoutPageSync.hasArchetype(from: arena(archetype: nil)) == false)
        #expect(DirectLayoutPageSync.hasArchetype(from: arena(archetype: .artifactCard)) == true)
    }

    @Test("layoutExplicit sync reads the root Page marker and defaults false")
    func layoutExplicitSync() {
        #expect(DirectLayoutPageSync.layoutExplicit(from: nil) == false)

        func arena(layoutExplicit: Bool) -> ResolvedArena {
            let kind = FlatNodeKind.page(PageProps(title: "P", desktopLayout: "single_column", archetype: .artifactCard, layoutExplicit: layoutExplicit))
            let root = FlatResolvedNode(irNodeId: "page", renderId: "page", kind: kind)
            return ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [root])
        }
        #expect(DirectLayoutPageSync.layoutExplicit(from: arena(layoutExplicit: false)) == false)
        #expect(DirectLayoutPageSync.layoutExplicit(from: arena(layoutExplicit: true)) == true)
    }
}

// MARK: - Block info derivation

@Suite("Item95 DirectLayoutBlockInfo derivation")
struct Item95BlockInfoFactoryTests {
    @Test("Move boundaries and sole-block flag follow top-level ordinal")
    func moveBoundaries() {
        let a = item95Node(.section(SectionProps(title: "A")), id: "a")
        let b = item95Node(.section(SectionProps(title: "B")), id: "b")
        let c = item95Node(.section(SectionProps(title: "C")), id: "c")

        let first = DirectLayoutBlockInfoFactory.make(node: a, index: 0, totalCount: 3, isEnglish: true)
        let middle = DirectLayoutBlockInfoFactory.make(node: b, index: 1, totalCount: 3, isEnglish: true)
        let last = DirectLayoutBlockInfoFactory.make(node: c, index: 2, totalCount: 3, isEnglish: true)

        #expect(first.id == "a")
        #expect(first.canMoveUp == false)
        #expect(first.canMoveDown == true)
        #expect(first.isOnlyPageBlock == false)

        #expect(middle.canMoveUp == true)
        #expect(middle.canMoveDown == true)
        #expect(middle.isOnlyPageBlock == false)

        #expect(last.canMoveUp == true)
        #expect(last.canMoveDown == false)
        #expect(last.isOnlyPageBlock == false)

        let sole = DirectLayoutBlockInfoFactory.make(node: a, index: 0, totalCount: 1, isEnglish: true)
        #expect(sole.canMoveUp == false)
        #expect(sole.canMoveDown == false)
        #expect(sole.isOnlyPageBlock == true)
    }

    @Test("Derives grid columns for metricGrid, coverShelf and mediaGallery only")
    func gridColumns() {
        let metric = DirectLayoutBlockInfoFactory.make(
            node: item95Node(.metricGrid(MetricGridProps(columns: 3)), id: "g"),
            index: 0, totalCount: 1
        )
        #expect(metric.supportsGridColumns == true)
        #expect(metric.currentGridColumns == 3)

        let shelf = DirectLayoutBlockInfoFactory.make(
            node: item95Node(.coverShelf(CoverShelfProps(columns: 4, items: [])), id: "s"),
            index: 0, totalCount: 1
        )
        #expect(shelf.supportsGridColumns == true)
        #expect(shelf.currentGridColumns == 4)

        let gallery = DirectLayoutBlockInfoFactory.make(
            node: item95Node(.mediaGallery(MediaGalleryProps(columns: 2, items: []), onAdd: nil), id: "mg"),
            index: 0, totalCount: 1
        )
        #expect(gallery.supportsGridColumns == true)
        #expect(gallery.currentGridColumns == 2)

        let section = DirectLayoutBlockInfoFactory.make(node: item95Section(), index: 0, totalCount: 1)
        #expect(section.supportsGridColumns == false)
        #expect(section.currentGridColumns == nil)

        let vstack = DirectLayoutBlockInfoFactory.make(node: item95Node(.vStack(StackProps())), index: 0, totalCount: 1)
        #expect(vstack.supportsGridColumns == false)
    }

    @Test("Derives chart type for chart nodes")
    func chartType() {
        func chart(_ type: ChartType) -> DirectLayoutBlockInfo {
            DirectLayoutBlockInfoFactory.make(
                node: item95Node(.chart(ChartProps(chartType: type, title: "T", points: []))),
                index: 0, totalCount: 1
            )
        }
        #expect(chart(.bar).currentChartType == .bar)
        #expect(chart(.horizontalBar).currentChartType == .horizontalBar)
        #expect(chart(.line).currentChartType == .line)
        #expect(chart(.area).currentChartType == .area)
        #expect(chart(.pie).currentChartType == .pie)
        #expect(chart(.line).supportsChartType == true)

        let nonChart = DirectLayoutBlockInfoFactory.make(node: item95Section(), index: 0, totalCount: 1)
        #expect(nonChart.supportsChartType == false)
        #expect(nonChart.currentChartType == nil)
    }

    @Test("Maps explicit desktopColumn and nil auto placement")
    func columnPlacement() {
        let left = DirectLayoutBlockInfoFactory.make(node: item95Section(column: .left), index: 0, totalCount: 1)
        let right = DirectLayoutBlockInfoFactory.make(node: item95Section(column: .right), index: 0, totalCount: 1)
        let full = DirectLayoutBlockInfoFactory.make(node: item95Section(column: .full), index: 0, totalCount: 1)
        let auto = DirectLayoutBlockInfoFactory.make(node: item95Section(column: nil), index: 0, totalCount: 1)
        #expect(left.currentColumn == .left)
        #expect(right.currentColumn == .right)
        #expect(full.currentColumn == .full)
        #expect(auto.currentColumn == nil)
    }

    @Test("Rename support mirrors the Rust allowed-patch field list")
    func renameSupport() {
        // Titled / label / content kinds the engine can rename.
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.section(SectionProps(title: "s"))) == true)
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.chart(ChartProps(chartType: .line, points: []))) == true)
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.metricCard(MetricCardProps(label: "l", value: "v"))) == true)
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.timeline(TimelineProps(dateField: "date", entries: []))) == true)
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.coverShelf(CoverShelfProps(items: []))) == true)
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.creativeCanvas(CreativeCanvasProps(canvasKind: "canvas", title: nil, baseAttachmentId: nil), onSaveSketch: nil, onMoveItem: nil)) == true)

        // Container / structural kinds without a rename field.
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.vStack(StackProps())) == false)
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.hStack(StackProps())) == false)
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.metricGrid(MetricGridProps())) == false)
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.mediaGallery(MediaGalleryProps(items: []), onAdd: nil)) == false)
        #expect(DirectLayoutBlockInfoFactory.supportsRename(.layoutFrame(LayoutFrameProps(frameKind: "bento"))) == false)
    }

    @Test("Display title prefers explicit text and falls back to localized kind name")
    func displayTitle() {
        let titled = DirectLayoutBlockInfoFactory.make(
            node: item95Node(.section(SectionProps(title: "  本周概览  ")), id: "s"),
            index: 0, totalCount: 1, isEnglish: false
        )
        #expect(titled.displayTitle == "  本周概览  ") // full source text preserved for rename

        let blankTitle = DirectLayoutBlockInfoFactory.make(
            node: item95Node(.section(SectionProps(title: "   ")), id: "s"),
            index: 0, totalCount: 1, isEnglish: true
        )
        #expect(blankTitle.displayTitle == "Section")

        let fallbackEn = DirectLayoutBlockInfoFactory.make(
            node: item95Node(.vStack(StackProps())), index: 0, totalCount: 1, isEnglish: true
        )
        #expect(fallbackEn.displayTitle == "Vertical stack")

        let fallbackZh = DirectLayoutBlockInfoFactory.make(
            node: item95Node(.vStack(StackProps())), index: 0, totalCount: 1, isEnglish: false
        )
        #expect(fallbackZh.displayTitle == "纵向容器")

        // Timeline / cover shelf with no projected title fall back to localized name.
        let timelineZh = DirectLayoutBlockInfoFactory.make(
            node: item95Node(.timeline(TimelineProps(dateField: "date", entries: []))), index: 0, totalCount: 1, isEnglish: false
        )
        #expect(timelineZh.displayTitle == "时间轴")
        let shelfEn = DirectLayoutBlockInfoFactory.make(
            node: item95Node(.coverShelf(CoverShelfProps(items: []))), index: 0, totalCount: 1, isEnglish: true
        )
        #expect(shelfEn.displayTitle == "Cover shelf")
    }

    @Test("Rename prefill projects the real timeline/shelf title verbatim")
    func renamePrefillProjectsRealTitle() {
        // P2-1: the rename dialog must prefill the current IR title (a row
        // template for these kinds) rather than a type-generic localized name.
        let timelineNode = item95Node(.timeline(TimelineProps(title: "第 {{item.day_num}} 天 · {{item.verdict}}", dateField: "day_num", entries: [])))
        let timeline = DirectLayoutBlockInfoFactory.make(
            node: timelineNode, index: 0, totalCount: 1, isEnglish: false
        )
        #expect(timeline.displayTitle == "第 {{item.day_num}} 天 · {{item.verdict}}")
        #expect(DirectLayoutBlockInfoFactory.displayTitle(for: timelineNode, isEnglish: false) == "第 {{item.day_num}} 天 · {{item.verdict}}")

        let shelfNode = item95Node(.coverShelf(CoverShelfProps(title: "{{item.item_name}} · {{item.action}}", items: [])))
        let shelf = DirectLayoutBlockInfoFactory.make(
            node: shelfNode, index: 0, totalCount: 1, isEnglish: true
        )
        #expect(shelf.displayTitle == "{{item.item_name}} · {{item.action}}")
        #expect(DirectLayoutBlockInfoFactory.displayTitle(for: shelfNode, isEnglish: true) == "{{item.item_name}} · {{item.action}}")
    }
}

// MARK: - State / engine interaction

@Suite("Item95 editor state actions")
@MainActor
struct Item95EditorStateTests {
    @Test("setPageLayout forwards to engine and updates mode + undo notice")
    func setPageLayoutCallsEngineAndUpdatesMode() async throws {
        let engine = Item95MockLayoutEngine()
        let state = DirectLayoutEditorState(initialLayout: .twoColumn)

        let ok = await state.perform(
            .setPageLayout(.singleColumn),
            islandId: "isl", viewId: "home", using: engine, isEnglish: true
        )
        #expect(ok == true)
        #expect(state.currentPageLayout == .singleColumn)
        #expect(state.activeUndoNotice?.previousRevId == "rev_prev")
        #expect(state.activeUndoNotice?.durationMs == 5_000)
        let actions = await engine.recordedActions()
        #expect(actions == [.setPageLayout(.singleColumn)])
        let call = await engine.calls.first
        #expect(call?.islandId == "isl")
        #expect(call?.viewId == "home")
    }

    @Test("Successful undo calls rollback with previous revision and clears notice")
    func undoPath() async throws {
        let engine = Item95MockLayoutEngine()
        let state = DirectLayoutEditorState()
        _ = await state.perform(.moveDown(nodeId: "b"), islandId: "i", viewId: "home", using: engine)
        #expect(state.activeUndoNotice != nil)

        let undone = await state.performUndo(islandId: "i", using: engine)
        #expect(undone == true)
        #expect(state.activeUndoNotice == nil)
        let revs = await engine.undoneRevs
        #expect(revs.count == 1)
        #expect(revs.first?.islandId == "i")
        #expect(revs.first?.revId == "rev_prev")
    }

    @Test("Engine failure surfaces an error and leaves page mode unchanged")
    func errorPath() async throws {
        let engine = Item95MockLayoutEngine(failure: Item95MockLayoutError())
        let state = DirectLayoutEditorState(initialLayout: .twoColumn)

        let ok = await state.perform(
            .setPageLayout(.singleColumn),
            islandId: "i", viewId: "home", using: engine, isEnglish: true
        )
        #expect(ok == false)
        #expect(state.errorMessage?.contains("simulated engine rejection") == true)
        // Optimistic mode update only happens after success.
        #expect(state.currentPageLayout == .twoColumn)
        #expect(state.activeUndoNotice == nil)
        #expect(state.isApplying == false)
    }

    @Test("Last-block delete guard blocks removal and shows a message")
    func lastBlockGuard() {
        let state = DirectLayoutEditorState()
        let sole = DirectLayoutBlockInfoFactory.make(
            node: item95Section(), index: 0, totalCount: 1, isEnglish: false
        )
        state.requestDelete(sole, isEnglish: false)
        #expect(state.pendingDeleteBlock == nil)
        #expect(state.errorMessage?.contains("至少需要保留一个") == true)

        let first = DirectLayoutBlockInfoFactory.make(node: item95Section(), index: 0, totalCount: 2)
        state.errorMessage = nil
        state.requestDelete(first, isEnglish: true)
        #expect(state.pendingDeleteBlock?.id == "block")
        #expect(state.errorMessage == nil)
    }

    @Test("Rename validation enforces 64-char limit and non-empty title")
    func renameValidation() {
        #expect(DirectLayoutEditorState.validateTitle("ok", isEnglish: true).isSuccess)
        let boundary = String(repeating: "字", count: 64)
        #expect(DirectLayoutEditorState.validateTitle(boundary, isEnglish: true).isSuccess)
        let tooLong = String(repeating: "字", count: 65)
        if case let .failure(msg) = DirectLayoutEditorState.validateTitle(tooLong, isEnglish: true) {
            #expect(msg.text.contains("64"))
        } else {
            Issue.record("Expected 65-char title to fail")
        }
        if case .failure = DirectLayoutEditorState.validateTitle("   ", isEnglish: true) {
            // expected
        } else {
            Issue.record("Expected blank title to fail")
        }
    }

    @Test("Column placement submenu is gated to dual page layouts")
    func columnPlacementGate() async {
        let engine = Item95MockLayoutEngine()
        let block = DirectLayoutBlockInfoFactory.make(node: item95Section(), index: 0, totalCount: 2)

        let single = DirectLayoutBlockMenuItems(
            state: DirectLayoutEditorState(initialLayout: .singleColumn),
            block: block, islandId: "i", engine: engine
        )
        #expect(single.columnPlacementEnabled == false)

        let two = DirectLayoutBlockMenuItems(
            state: DirectLayoutEditorState(initialLayout: .twoColumn),
            block: block, islandId: "i", engine: engine
        )
        #expect(two.columnPlacementEnabled == true)

        let split = DirectLayoutBlockMenuItems(
            state: DirectLayoutEditorState(initialLayout: .split),
            block: block, islandId: "i", engine: engine
        )
        #expect(split.columnPlacementEnabled == true)
    }
}

// MARK: - Real engine round-trip + reload data path

@Suite("Item95 real engine page-layout round trip")
struct Item95EngineRoundTripTests {
    private static let nowMs: Int64 = 1_800_000_000_000
    private static let tz: Int32 = 8 * 3600

    @Test("Switching page layout persists and reload reflects it; per-block columns survive")
    func layoutRoundTripAndColumnPersistence() async throws {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.nowMs },
            tzOffsetProvider: { Self.tz }
        )
        _ = try await client.installBundledSeedsIfEmpty()

        func snapshot() async throws -> ResolvedArena {
            try await client.loadIslandSnapshot(
                islandId: "caffeine_tracker", viewId: "home", params: [:], viewState: [:],
                nowMs: Self.nowMs, tzOffsetSecs: Self.tz
            )
        }
        func pageLayout(_ arena: ResolvedArena) -> String? {
            guard case let .page(props) = arena.rootNode?.kind else { return nil }
            return props.desktopLayout
        }

        let initial = try await snapshot()
        #expect(pageLayout(initial) == "two_column")
        #expect(DirectLayoutPageSync.pageMode(from: initial) == .twoColumn)

        // Assign an explicit column to a top-level block while in dual mode.
        _ = try await client.applyLayoutTweak(
            islandId: "caffeine_tracker", viewId: "home",
            action: .setNodeColumn(nodeId: "today_metrics", column: .left),
            nowMs: Self.nowMs, tzOffsetSecs: Self.tz
        )
        let withColumn = try await snapshot()
        let metricNode = withColumn.nodes.first { $0.irNodeId == "today_metrics" }
        #expect(metricNode?.desktopColumn == .left)

        // Switch to single: persisted page layout flips; saved block column is NOT rewritten.
        _ = try await client.applyLayoutTweak(
            islandId: "caffeine_tracker", viewId: "home",
            action: .setPageLayout(.singleColumn),
            nowMs: Self.nowMs, tzOffsetSecs: Self.tz
        )
        let single = try await snapshot()
        #expect(pageLayout(single) == "single_column")
        #expect(DirectLayoutPageSync.pageMode(from: single) == .singleColumn)
        let metricAfterSingle = single.nodes.first { $0.irNodeId == "today_metrics" }
        #expect(metricAfterSingle?.desktopColumn == .left)

        // Switch back to dual: layout restored and the block column still present.
        _ = try await client.applyLayoutTweak(
            islandId: "caffeine_tracker", viewId: "home",
            action: .setPageLayout(.twoColumn),
            nowMs: Self.nowMs, tzOffsetSecs: Self.tz
        )
        let dual = try await snapshot()
        #expect(pageLayout(dual) == "two_column")
        let metricAfterDual = dual.nodes.first { $0.irNodeId == "today_metrics" }
        #expect(metricAfterDual?.desktopColumn == .left)
    }

    private func makeTempDB() throws -> (dir: URL, path: String) {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-p2-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return (dir, dir.appendingPathComponent("holm.sqlite").path)
    }

    @Test("Rename prefill identity: no-change confirm preserves title; edit survives restart")
    func renameTitlePrefillRoundTripAcrossRestart() async throws {
        let db = try makeTempDB()
        var client: LiveHolmEngineClient? = try LiveHolmEngineClient(
            dbPath: db.path, nowMsProvider: { Self.nowMs }, tzOffsetProvider: { Self.tz }
        )
        try await client?.installSeedIfEmpty(seedJson: HolmSeedLoader.loadSeedJson(named: "decision_journal"))
        try await client?.installSeedIfEmpty(seedJson: HolmSeedLoader.loadSeedJson(named: "object_afterlife"))

        func title(_ arena: ResolvedArena, nodeId: String) -> String? {
            guard let node = arena.nodes.first(where: { $0.irNodeId == nodeId }) else { return nil }
            switch node.kind {
            case let .timeline(props): return props.title
            case let .coverShelf(props): return props.title
            default: return nil
            }
        }
        func snapshot(_ c: LiveHolmEngineClient) async throws -> ResolvedArena {
            try await c.loadIslandSnapshot(
                islandId: "decision_journal", viewId: "home", params: [:], viewState: [:],
                nowMs: Self.nowMs, tzOffsetSecs: Self.tz
            )
        }
        func shelfSnapshot(_ c: LiveHolmEngineClient) async throws -> ResolvedArena {
            try await c.loadIslandSnapshot(
                islandId: "object_afterlife", viewId: "home", params: [:], viewState: [:],
                nowMs: Self.nowMs, tzOffsetSecs: Self.tz
            )
        }

        // The projected title is the exact IR template the dialog prefills.
        let initial = try await snapshot(client!)
        #expect(title(initial, nodeId: "dj_timeline") == "{{item.title}}")
        let shelfInitial = try await shelfSnapshot(client!)
        #expect(title(shelfInitial, nodeId: "oa_cover_shelf") == "{{item.name}}")

        // Confirming without editing writes the same value back: identity, no generic overwrite.
        _ = try await client!.applyLayoutTweak(
            islandId: "decision_journal", viewId: "home",
            action: .renameNode(nodeId: "dj_timeline", newTitle: "{{item.title}}"),
            nowMs: Self.nowMs, tzOffsetSecs: Self.tz
        )
        let unchanged = try await snapshot(client!)
        #expect(title(unchanged, nodeId: "dj_timeline") == "{{item.title}}")

        _ = try await client!.applyLayoutTweak(
            islandId: "object_afterlife", viewId: "home",
            action: .renameNode(nodeId: "oa_cover_shelf", newTitle: "{{item.name}}"),
            nowMs: Self.nowMs, tzOffsetSecs: Self.tz
        )
        let shelfUnchanged = try await shelfSnapshot(client!)
        #expect(title(shelfUnchanged, nodeId: "oa_cover_shelf") == "{{item.name}}")

        // A real edit is persisted and visible after reopening the database (restart).
        _ = try await client!.applyLayoutTweak(
            islandId: "decision_journal", viewId: "home",
            action: .renameNode(nodeId: "dj_timeline", newTitle: "关键决策时间线"),
            nowMs: Self.nowMs, tzOffsetSecs: Self.tz
        )
        let edited = try await snapshot(client!)
        #expect(title(edited, nodeId: "dj_timeline") == "关键决策时间线")

        client = nil
        let reopened = try LiveHolmEngineClient(
            dbPath: db.path, nowMsProvider: { Self.nowMs }, tzOffsetProvider: { Self.tz }
        )
        let afterRestart = try await snapshot(reopened)
        #expect(title(afterRestart, nodeId: "dj_timeline") == "关键决策时间线")

        try? FileManager.default.removeItem(at: db.dir)
    }

    @Test("weekend_handoff keeps artifact_card default; explicit layout choice persists across restart")
    func weekendHandoffArchetypeDefaultAndExplicitMarker() async throws {
        let db = try makeTempDB()
        var client: LiveHolmEngineClient? = try LiveHolmEngineClient(
            dbPath: db.path, nowMsProvider: { Self.nowMs }, tzOffsetProvider: { Self.tz }
        )
        try await client?.installSeedIfEmpty(seedJson: HolmSeedLoader.loadSeedJson(named: "weekend_handoff"))

        func snapshot(_ c: LiveHolmEngineClient) async throws -> ResolvedArena {
            try await c.loadIslandSnapshot(
                islandId: "weekend_handoff", viewId: "home", params: [:], viewState: [:],
                nowMs: Self.nowMs, tzOffsetSecs: Self.tz
            )
        }
        func page(_ arena: ResolvedArena) -> PageProps? {
            guard case let .page(props) = arena.rootNode?.kind else { return nil }
            return props
        }

        // Fresh seed: single_column + artifact_card but NO explicit marker -> archetype default.
        let fresh = try await snapshot(client!)
        let freshPage = try #require(page(fresh))
        #expect(freshPage.desktopLayout == "single_column")
        #expect(freshPage.archetype == .artifactCard)
        #expect(freshPage.layoutExplicit == false)
        #expect(DirectLayoutPageSync.layoutExplicit(from: fresh) == false)
        #expect(DirectLayoutPageBranch.resolve(
            mode: .singleColumn, hasArchetype: true, layoutExplicit: freshPage.layoutExplicit
        ) == .archetypeComposition)

        // The user explicitly chooses single column: marker flips and the plain stack wins.
        _ = try await client!.applyLayoutTweak(
            islandId: "weekend_handoff", viewId: "home",
            action: .setPageLayout(.singleColumn),
            nowMs: Self.nowMs, tzOffsetSecs: Self.tz
        )
        let explicitSingle = try await snapshot(client!)
        let singlePage = try #require(page(explicitSingle))
        #expect(singlePage.layoutExplicit == true)
        #expect(DirectLayoutPageBranch.resolve(
            mode: .singleColumn, hasArchetype: true, layoutExplicit: true
        ) == .singleStack)

        // Switching to two columns applies immediately and stays a wide branch.
        _ = try await client!.applyLayoutTweak(
            islandId: "weekend_handoff", viewId: "home",
            action: .setPageLayout(.twoColumn),
            nowMs: Self.nowMs, tzOffsetSecs: Self.tz
        )
        let two = try await snapshot(client!)
        #expect(DirectLayoutPageSync.pageMode(from: two) == .twoColumn)
        #expect(DirectLayoutPageSync.layoutExplicit(from: two) == true)
        // Explicit Dual with an archetype goes to the planner segments, never
        // back to the archetype composition.
        #expect(DirectLayoutPageBranch.resolve(
            mode: .twoColumn, hasArchetype: true, layoutExplicit: true
        ) == .plannerSegments)
        #expect(DirectLayoutModeChoice.resolve(
            mode: .twoColumn, hasArchetype: true, layoutExplicit: true
        ) == .twoColumn)

        // Restart: the explicit marker and chosen mode survive.
        client = nil
        let reopened = try LiveHolmEngineClient(
            dbPath: db.path, nowMsProvider: { Self.nowMs }, tzOffsetProvider: { Self.tz }
        )
        let afterRestart = try await snapshot(reopened)
        let restartPage = try #require(page(afterRestart))
        #expect(restartPage.desktopLayout == "two_column")
        #expect(restartPage.layoutExplicit == true)
        #expect(DirectLayoutPageBranch.resolve(
            mode: .twoColumn, hasArchetype: true, layoutExplicit: true
        ) == .plannerSegments)

        // Explicit split also persists.
        _ = try await reopened.applyLayoutTweak(
            islandId: "weekend_handoff", viewId: "home",
            action: .setPageLayout(.split),
            nowMs: Self.nowMs, tzOffsetSecs: Self.tz
        )
        let split = try await snapshot(reopened)
        #expect(DirectLayoutPageSync.pageMode(from: split) == .split)
        #expect(DirectLayoutPageSync.layoutExplicit(from: split) == true)
        #expect(DirectLayoutPageBranch.resolve(
            mode: .split, hasArchetype: true, layoutExplicit: true
        ) == .plannerSegments)

        try? FileManager.default.removeItem(at: db.dir)
    }
}

// MARK: - Hosted / bitmap mount checks

#if os(macOS)
@Suite("Item95 overlay mount behavior (bitmap)")
@MainActor
struct Item95OverlayMountBitmapTests {
    /// Renders `view` offscreen and returns the count of dark glyph pixels.
    private func darkPixelCount<V: View>(_ view: V, width: CGFloat, height: CGFloat, scale: CGFloat = 2) -> Int {
        let renderer = ImageRenderer(content: view)
        renderer.scale = scale
        guard let nsImage = renderer.nsImage,
              let cg = nsImage.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
            return -1
        }
        let w = cg.width, h = cg.height
        var pixels = [UInt8](repeating: 0, count: w * h * 4)
        guard let ctx = CGContext(
            data: &pixels, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
            space: CGColorSpace(name: CGColorSpace.sRGB)!,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else { return -1 }
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
        var dark = 0
        var opaque = 0
        var i = 0
        while i < pixels.count {
            let a = pixels[i + 3]
            if a > 200 {
                opaque += 1
                let r = Double(pixels[i]), g = Double(pixels[i + 1]), b = Double(pixels[i + 2])
                let lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
                if lum < 0.45 { dark += 1 }
            }
            i += 4
        }
        _ = opaque
        return dark
    }

    @Test("Edit mode mounts the ellipsis chrome; browse mode renders zero chrome")
    func chromeOnlyInEditMode() {
        let engine = Item95MockLayoutEngine()
        let state = DirectLayoutEditorState(initialLayout: .twoColumn)
        let block = DirectLayoutBlockInfoFactory.make(node: item95Section(title: "标题"), index: 0, totalCount: 2)

        func overlay() -> some View {
            DirectLayoutBlockOverlay(state: state, block: block, islandId: "i", engine: engine) {
                Color(red: 0.93, green: 0.93, blue: 0.96)
                    .frame(width: 280, height: 150)
            }
        }

        state.isEditing = false
        let browseDark = darkPixelCount(overlay(), width: 280, height: 150)
        #expect(browseDark >= 0)
        #expect(browseDark < 12, "browse mode must have no dark menu glyph, got \(browseDark)")

        state.isEditing = true
        let editDark = darkPixelCount(overlay(), width: 280, height: 150)
        #expect(editDark > 40, "edit mode must show the ellipsis menu glyph, got \(editDark)")
    }

    @Test("DirectLayoutPageBlock is a verbatim pass-through without a scope")
    func passThroughWithoutScope() {
        let marker = Text("PLAIN_BLOCK_MARKER").padding()
        let block = DirectLayoutPageBlock(node: item95Section(), index: 0, totalCount: 1) { marker }
        let renderer = ImageRenderer(content: block.frame(width: 200, height: 60))
        renderer.scale = 1
        #expect(renderer.nsImage != nil)
    }

    @Test("HolmPageView renders non-blank in both single and archetype-dual modes")
    func pageViewRendersBothBranches() {
        let store = IslandStore(engine: HolmEngineService(client: SpyEngineClient()))

        func arena(layout: String) -> ResolvedArena {
            let pageProps = PageProps(title: "测试小岛", desktopLayout: layout, archetype: .heroCockpit)
            let page = FlatResolvedNode(
                irNodeId: "page", renderId: "page",
                kind: .page(pageProps), childrenIndices: [1, 2, 3]
            )
            let cards: [FlatResolvedNode] = [
                FlatResolvedNode(irNodeId: "m1", renderId: "m1",
                                 kind: .metricCard(MetricCardProps(label: "指标一", value: "100"))),
                FlatResolvedNode(irNodeId: "m2", renderId: "m2",
                                 kind: .metricCard(MetricCardProps(label: "指标二", value: "200"))),
                FlatResolvedNode(irNodeId: "m3", renderId: "m3",
                                 kind: .metricCard(MetricCardProps(label: "指标三", value: "300"))),
            ]
            return ResolvedArena(
                snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0,
                nodes: [page] + cards
            )
        }

        for layout in ["single_column", "two_column"] {
            let a = arena(layout: layout)
            let root = a.rootNode!
            guard case let .page(props) = root.kind else { Issue.record(); continue }
            let ctx = RenderContext(arena: a, store: store, viewId: "home")
            let view = HolmPageView(node: root, props: props, context: ctx)
                .frame(width: 1100, height: 1400)
            let renderer = ImageRenderer(content: view.environment(\.colorScheme, .light))
            renderer.scale = 1
            let image = renderer.nsImage
            #expect(image != nil, "expected rendered image for \(layout)")
            if let cg = image?.cgImage(forProposedRect: nil, context: nil, hints: nil) {
                #expect(cg.width > 0 && cg.height > 0)
            }
        }
    }
}
#endif

// MARK: - Result helper

private extension Result {
    var isSuccess: Bool {
        if case .success = self { return true }
        return false
    }
}
