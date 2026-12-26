import Foundation
import Testing
@testable import HolmKit

/// Item118 N1: a failed island switch/reload must clear the stale arena/canvas
/// (and its seq gate) so the sidebar selection and center canvas cannot split
/// across two islands, while the error banner stays visible.
@Suite("Item118 R3 N1 reload failure clears stale arena")
@MainActor
struct Item118R3ReloadFailureTests {
    private func makeStore() async -> (IslandStore, SpyEngineClient) {
        let engine = SpyEngineClient()
        let service = HolmEngineService(client: engine)
        let store = IslandStore(engine: service)
        return (store, engine)
    }

    @Test("Switching to an island whose snapshot load fails clears the old arena")
    func switchFailureClearsOldArena() async throws {
        let (store, engine) = await makeStore()

        // Seed island A through the real select path (spy returns seq 1 arena).
        await store.selectIsland("test_island")
        #expect(store.currentIslandId == "test_island")
        #expect(store.arena != nil)
        #expect(store.latestSnapshotSeq == 1)

        // Island B's load fails deterministically.
        await engine.setLoadSnapshotErrorForTest(
            HolmEngineError.invalidInput("item118 simulated snapshot failure")
        )
        await store.selectIsland("broken_island")

        #expect(store.currentIslandId == "broken_island")
        #expect(store.arena == nil, "stale island-A arena must be cleared on switch failure")
        #expect(store.latestSnapshotSeq == nil, "seq gate must reset with the arena")
        #expect(store.errorMessage?.contains("item118 simulated snapshot failure") == true)
    }

    @Test("Same-island reload failure also clears canvas and keeps banner")
    func reloadFailureClearsCanvas() async throws {
        let (store, engine) = await makeStore()
        await store.selectIsland("test_island")
        #expect(store.arena != nil)

        await engine.setLoadSnapshotErrorForTest(
            HolmEngineError.invalidInput("item118 reload boom")
        )
        await store.reloadCurrentIsland()

        #expect(store.currentIslandId == "test_island")
        #expect(store.arena == nil)
        #expect(store.latestSnapshotSeq == nil)
        #expect(store.errorMessage?.contains("item118 reload boom") == true)
    }

    @Test("A later successful reload repopulates the arena after a failure")
    func successfulReloadRecoversAfterFailure() async throws {
        let (store, engine) = await makeStore()
        await store.selectIsland("test_island")

        await engine.setLoadSnapshotErrorForTest(
            HolmEngineError.invalidInput("transient")
        )
        await store.reloadCurrentIsland()
        #expect(store.arena == nil)
        #expect(store.errorMessage != nil)

        await engine.setLoadSnapshotErrorForTest(nil)
        await store.reloadCurrentIsland()

        #expect(store.arena != nil, "recovery load must mount a fresh arena")
        #expect(store.latestSnapshotSeq != nil)
        #expect(store.errorMessage == nil)
    }
}
