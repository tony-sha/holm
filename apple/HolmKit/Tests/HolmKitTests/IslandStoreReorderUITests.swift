import Foundation
import Testing
@testable import HolmKit

@Suite("IslandStore Reorder & Move Helpers")
@MainActor
struct IslandStoreReorderUITests {
    @Test("applyIslandOrder matches Rust semantics and preserves unspecified items")
    func applyOrderSemantics() {
        let items = [
            IslandSummary(islandId: "a", name: "A", icon: "star", accent: "blue", headRevId: "r1", schemaRev: 1, recordCount: 1, updatedAtMs: 100),
            IslandSummary(islandId: "b", name: "B", icon: "star", accent: "teal", headRevId: "r2", schemaRev: 1, recordCount: 2, updatedAtMs: 200),
            IslandSummary(islandId: "c", name: "C", icon: "star", accent: "orange", headRevId: "r3", schemaRev: 1, recordCount: 3, updatedAtMs: 300),
        ]
        let reordered = IslandStore.applyIslandOrder(orderedIslandIds: ["c", "unknown", "a"], to: items)
        #expect(reordered.map(\.islandId) == ["c", "a", "b"])
    }

    @Test("moveIslands persists via engine and notifies order observer")
    func moveIslandsPersistsAndNotifies() async throws {
        let mock = PreviewMockEngineClient()
        let service = HolmEngineService(client: mock)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        let initial = store.islands.map(\.islandId)
        #expect(initial.count >= 3)

        var notified = 0
        store.onDidChangeIslandOrder = {
            notified += 1
        }

        // Move index 2 to top (index 0).
        let ok = await store.moveIslands(fromOffsets: IndexSet(integer: 2), toOffset: 0)
        #expect(ok)
        #expect(notified == 1)
        #expect(store.islands[0].islandId == initial[2])
        #expect(store.islands[1].islandId == initial[0])
        #expect(store.islands[2].islandId == initial[1])

        // Re-fetching from engine confirms persistence.
        await store.refreshIslandsSummaryOnly()
        #expect(store.islands.prefix(3).map(\.islandId) == [initial[2], initial[0], initial[1]])
    }
}
