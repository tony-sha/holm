import Foundation
import Testing
@testable import HolmKit

@Suite("Island Reorder Persistence")
struct IslandReorderTests {
    @Test("reorderIslands persists across database reopen and survives middle delete")
    func liveReorderPersistsAndSurvivesDelete() async throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-reorder-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let dbPath = dir.appendingPathComponent("holm.sqlite").path
        do {
            let client = try LiveHolmEngineClient(dbPath: dbPath)
            let service = HolmEngineService(client: client)
            _ = try await client.installBundledSeedsIfEmpty()

            let initial = try await service.listIslands().map(\.islandId)
            #expect(initial.count >= 3)

            // Reorder reversed subset and include an unknown id.
            let desired = [initial[2], "nonexistent_island", initial[0]]
            try await service.reorderIslands(orderedIslandIds: desired)

            let after = try await service.listIslands().map(\.islandId)
            #expect(after[0] == initial[2])
            #expect(after[1] == initial[0])
            #expect(after[2] == initial[1])
        }

        // Reopen database and verify order persisted.
        do {
            let client = try LiveHolmEngineClient(dbPath: dbPath)
            let service = HolmEngineService(client: client)
            let reopened = try await service.listIslands().map(\.islandId)
            let expectedFirst = reopened[0]
            let middle = reopened[1]
            let expectedLast = reopened[2]

            // Delete the middle island and verify relative order remains intact.
            try await service.deleteIsland(islandId: middle, nowMs: 1_765_000_000_000)
            let afterDelete = try await service.listIslands().map(\.islandId)
            #expect(afterDelete == [expectedFirst, expectedLast])
        }
    }

    @Test("PreviewMockEngineClient reorderIslands matches Rust semantics")
    func mockReorderMatchesContract() async throws {
        let mock = PreviewMockEngineClient()
        let service = HolmEngineService(client: mock)
        let initial = try await service.listIslands().map(\.islandId)
        #expect(initial.count >= 3)

        try await service.reorderIslands(orderedIslandIds: [initial[2], "unknown", initial[0]])
        let after = try await service.listIslands().map(\.islandId)
        #expect(after.prefix(3) == [initial[2], initial[0], initial[1]][...])
    }
}
