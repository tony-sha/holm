import Foundation
import Testing
@testable import HolmKit

@Suite("HolmEngineService Dynamic Dispatch")
struct HolmEngineServiceDispatchTests {
    @Test("v0.2.0 methods dynamically dispatch through any HolmEngineClient to LiveHolmEngineClient")
    func v020MethodsDispatchToLiveClient() async throws {
        let liveClient = try LiveHolmEngineClient.inMemory()
        _ = try await liveClient.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: liveClient)

        // 1. Shaper Memory write + read through HolmEngineService (previously hit extension stub).
        let saved = try await service.upsertShaperMemory(
            memoryId: nil,
            category: .styleLayout,
            keySlug: "compact_kpi",
            content: "Prefer compact KPI cards",
            enabled: true,
            nowMs: 1_765_000_000_000
        )
        let listed = try await service.listShaperMemories(includeDisabled: true)
        #expect(listed.contains(where: { $0.memoryId == saved.memoryId }))

        // 2. Offline HTML export through HolmEngineService (previously hit extension stub).
        let htmlResult = try await service.exportIslandHtml(
            islandId: "caffeine_tracker",
            mode: .templateSynthetic,
            locale: "en",
            nowMs: 1_765_000_000_000,
            tzOffsetSecs: 8 * 3600
        )
        #expect(htmlResult.htmlContent.contains("<!DOCTYPE html>"))
        #expect(htmlResult.byteLen > 0)

        // 3. Batch record parsing through HolmEngineService (previously hit extension stub).
        let csv = "drink,mg\nEspresso,75\nMatcha,60\n"
        let parsed = try await service.parseBatchRecords(
            islandId: "caffeine_tracker",
            entity: "entry",
            rawInput: csv,
            format: .csv,
            columnOverrides: [:],
            nowMs: 1_765_000_000_000,
            tzOffsetSecs: 8 * 3600
        )
        #expect(parsed.rows.count == 2)

        // 4. Island delete + restoreBuiltInSeeds dynamically dispatch to LiveHolmEngineClient.
        try await service.deleteIsland(islandId: "caffeine_tracker", nowMs: 1_765_000_000_001)
        let afterDelete = try await service.listIslands()
        #expect(!afterDelete.contains(where: { $0.islandId == "caffeine_tracker" }))

        var threwNotFound = false
        do {
            try await service.deleteIsland(islandId: "caffeine_tracker", nowMs: 1_765_000_000_002)
        } catch HolmEngineError.islandNotFound {
            threwNotFound = true
        }
        #expect(threwNotFound)

        _ = try await service.restoreBuiltInSeeds()
        let afterRestore = try await service.listIslands()
        #expect(afterRestore.contains(where: { $0.islandId == "agent_approvals" }))
        #expect(afterRestore.contains(where: { $0.islandId == "eval_cockpit" }))
        #expect(afterRestore.contains(where: { $0.islandId == "agent_task_inbox" }))
        #expect(afterRestore.contains(where: { $0.islandId == "local_knowledge_cards" }))

        // 5. Exact deleteRecord dynamically dispatches through HolmEngineService to LiveHolmEngineClient.
        let outcome = try await service.executeAction(
            islandId: "agent_approvals",
            actionId: "log_approval",
            formDraft: ["title": .text("Dispatch smoke check")],
            viewId: "home"
        )
        #expect(outcome.insertedRecords.count == 1)
        #expect(!outcome.hadDelete)
        let ref = outcome.insertedRecords[0]
        try await service.deleteRecord(islandId: "agent_approvals", entityId: ref.entityId, recordId: ref.recordId)
        let afterUndo = try await service.listIslands()
        #expect(afterUndo.first(where: { $0.islandId == "agent_approvals" })?.recordCount == 0)
    }
}
