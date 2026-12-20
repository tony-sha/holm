import Foundation
import Testing
@testable import HolmKit

@Suite("MenuBar Snapshot, Cross-Island ViewState & Focus Leak Tests")
struct MenuBarSyncTests {
    @Test("PreviewMockEngineClient produces menubar pill summaries and reacts to viewState")
    func testMenuBarSnapshotPillAndViewState() async throws {
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tz = Int32(TimeZone.current.secondsFromGMT())
        let mock = PreviewMockEngineClient(referenceDate: Date(timeIntervalSince1970: Double(nowMs) / 1000.0))
        let service = HolmEngineService(client: mock)

        let cafSnap = try await service.loadMenuBarSnapshot(
            islandId: "caffeine_tracker",
            viewState: [:],
            nowMs: nowMs,
            tzOffsetSecs: tz
        )
        #expect(cafSnap.pillIcon == "☕")
        #expect(cafSnap.pillText.hasSuffix("mg"))
        #expect(cafSnap.refreshPolicy == .onMinuteTick)

        let habSnap = try await service.loadMenuBarSnapshot(
            islandId: "habit_pulse",
            viewState: [:],
            nowMs: nowMs,
            tzOffsetSecs: tz
        )
        #expect(habSnap.pillIcon == "🔥")
        #expect(habSnap.pillText.hasSuffix("天"))

        // daily_ledger falls back to first MetricCard and respects viewState["month_offset"]
        let ledgerCurrent = try await service.loadMenuBarSnapshot(
            islandId: "daily_ledger",
            viewState: [:],
            nowMs: nowMs,
            tzOffsetSecs: tz
        )
        #expect(ledgerCurrent.pillIcon == nil)
        #expect(ledgerCurrent.pillText.hasPrefix("¥"))
        #expect(ledgerCurrent.pillText != "¥0.00")

        let ledgerPastMonth = try await service.loadMenuBarSnapshot(
            islandId: "daily_ledger",
            viewState: ["month_offset": .int(-12)],
            nowMs: nowMs,
            tzOffsetSecs: tz
        )
        #expect(ledgerPastMonth.pillText == "¥0.00")
        #expect(ledgerPastMonth.arena.snapshotSeq > ledgerCurrent.arena.snapshotSeq)
    }

    @Test("IslandStore syncExternalViewState, silent summary refresh, and change callbacks work without loading flicker")
    @MainActor
    func testIslandStoreSyncAndSilentSummaryRefresh() async throws {
        let mock = PreviewMockEngineClient()
        let service = HolmEngineService(client: mock)
        let store = IslandStore(engine: service)

        var changedIslandIds: [String] = []
        store.onDidChangeIslandState = { islandId in
            changedIslandIds.append(islandId)
        }

        await store.loadIslands()
        #expect(changedIslandIds == ["caffeine_tracker"])

        await store.selectIsland("daily_ledger")
        #expect(changedIslandIds == ["caffeine_tracker", "daily_ledger"])

        store.syncExternalViewState(["search": .text("咖啡"), "month_offset": .int(-1)])
        #expect(store.viewState["search"] == .text("咖啡"))
        #expect(store.viewState["month_offset"] == .int(-1))

        // Quick add in caffeine_tracker externally, then silent summary refresh must update recordCount without isLoading=true
        _ = try await service.executeAction(
            islandId: "caffeine_tracker",
            actionId: "quick_add",
            args: ["drink": .text("澳白"), "mg": .int(110)],
            viewId: "home"
        )
        await store.refreshIslandsSummaryOnly()
        #expect(store.isLoading == false)
        #expect(store.islands.first { $0.islandId == "caffeine_tracker" }?.recordCount == 4)

        // State update triggers onDidChangeIslandState
        await store.updateState(key: "search", value: .text("地铁"))
        #expect(changedIslandIds.last == "daily_ledger")
    }

    @Test("focusedRenderIds prevents focus count leak across dual/single-column layout transitions (P1-2)")
    @MainActor
    func testFocusedRenderIdsPreventsLeak() {
        let service = HolmEngineService(client: PreviewMockEngineClient())
        let store = IslandStore(engine: service)

        #expect(store.isUserInteracting == false)
        #expect(store.focusedInputCount == 0)

        // Simulate SearchBar focusing, then rebuilding under new layout (duplicate true/false events)
        store.setInputFocused(true, renderId: "search_main")
        store.setInputFocused(true, renderId: "search_main")
        #expect(store.focusedInputCount == 1)
        #expect(store.isUserInteracting == true)

        // Second field gains focus before old layout's onDisappear fires
        store.setInputFocused(true, renderId: "field_note")
        #expect(store.focusedInputCount == 2)

        // Old SearchBar's onDisappear fires multiple times -> must never decrement field_note
        store.setInputFocused(false, renderId: "search_main")
        store.setInputFocused(false, renderId: "search_main")
        #expect(store.focusedInputCount == 1)
        #expect(store.isUserInteracting == true)

        store.setInputFocused(false, renderId: "field_note")
        #expect(store.focusedInputCount == 0)
        #expect(store.isUserInteracting == false)
    }
}
