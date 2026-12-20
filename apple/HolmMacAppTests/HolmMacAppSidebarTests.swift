import Foundation
import HolmKit
import Testing
@testable import HolmMacApp

actor SidebarTestLlmClient: LlmCompleting {
    private var responses: [String]
    private let delay: Duration?

    init(responses: [String], delay: Duration? = nil) {
        self.responses = responses
        self.delay = delay
    }

    func complete(system: String, user: String) async throws -> String {
        if let delay {
            try await Task.sleep(for: delay)
        }
        try Task.checkCancellation()
        return responses.isEmpty ? "{}" : responses.removeFirst()
    }
}

@Suite("macOS Hub Sidebar Selection Tests")
@MainActor
struct HolmMacAppSidebarTests {
    @Test("New island flow owns selection through generation and commit")
    func testNewIslandSelectionThroughCommit() async throws {
        let engine = try LiveHolmEngineClient.inMemory()
        _ = try await engine.installBundledSeedsIfEmpty()
        let seed = try HolmSeedLoader.loadSeedJson(named: "habit_pulse")
        var creation = try #require(JSONSerialization.jsonObject(with: Data(seed.utf8)) as? [String: Any])
        creation["kind"] = "create_island"
        var meta = try #require(creation["meta"] as? [String: Any])
        meta["island_id"] = "sidebar_created_island"
        meta["name"] = "侧栏创建验收"
        creation["meta"] = meta
        let response = String(decoding: try JSONSerialization.data(withJSONObject: creation), as: UTF8.self)
        let appModel = HolmAppModel(
            engineClient: engine,
            shaperLlmClient: SidebarTestLlmClient(responses: [response])
        )
        await appModel.store.loadIslands()
        guard let previousIslandId = appModel.store.currentIslandId else {
            Issue.record("Expected a seeded island to be selected")
            return
        }

        #expect(appModel.sidebarSelection == .island(previousIslandId))

        await appModel.openShaperForNewIsland()
        #expect(appModel.sidebarSelection == .newIsland)
        #expect(appModel.store.currentIslandId == previousIslandId)

        let task = appModel.shaper.startShaping(
            islandId: nil,
            targetIrNodeId: nil,
            instruction: "创建一个阅读记录岛"
        )
        #expect(appModel.shaper.isRunning)
        #expect(appModel.sidebarSelection == .newIsland)

        await task.value
        #expect(appModel.shaper.isPreviewReady)
        #expect(appModel.sidebarSelection == .newIsland)

        let revision = try await appModel.applyShaperPreview()
        #expect(revision.schemaRev == 1)
        #expect(!appModel.isShaperPresented)
        guard let createdIslandId = appModel.store.currentIslandId else {
            Issue.record("Expected the created island to become current")
            return
        }
        #expect(createdIslandId != previousIslandId)
        #expect(createdIslandId == revision.islandId)
        #expect(appModel.store.currentIslandSummary?.name == "侧栏创建验收")
        #expect(appModel.store.arena != nil)
        #expect(appModel.store.islands.contains { $0.islandId == createdIslandId })
        #expect(appModel.sidebarSelection == .island(createdIslandId))
    }

    @Test("Closing new flow returns to previous island and editing keeps it selected")
    func testCloseAndEditSelection() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"])
        )
        await appModel.store.loadIslands()
        guard let previousIslandId = appModel.store.currentIslandId else {
            Issue.record("Expected a seeded island to be selected")
            return
        }

        await appModel.openShaperForNewIsland()
        #expect(appModel.sidebarSelection == .newIsland)
        appModel.isShaperPresented = false
        #expect(appModel.sidebarSelection == .island(previousIslandId))

        await appModel.openShaperForCurrentIsland()
        #expect(appModel.sidebarSelection == .island(previousIslandId))

        let task = appModel.shaper.startShaping(
            islandId: previousIslandId,
            targetIrNodeId: nil,
            instruction: "更新当前小岛"
        )
        #expect(appModel.sidebarSelection == .island(previousIslandId))
        await task.value

        _ = try await appModel.applyShaperPreview()
        #expect(appModel.store.currentIslandId == previousIslandId)
        #expect(appModel.sidebarSelection == .island(previousIslandId))
    }

    @Test("Canceling generation keeps the new-island flow selected until closed")
    func testCancelKeepsFlowSelection() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"], delay: .seconds(5))
        )
        await appModel.store.loadIslands()
        guard let previousIslandId = appModel.store.currentIslandId else {
            Issue.record("Expected a seeded island to be selected")
            return
        }

        await appModel.openShaperForNewIsland()
        let task = appModel.shaper.startShaping(
            islandId: nil,
            targetIrNodeId: nil,
            instruction: "稍后取消的新岛"
        )
        #expect(appModel.shaper.isRunning)
        #expect(appModel.sidebarSelection == .newIsland)

        await appModel.shaper.discardOrCancel()
        await task.value

        #expect(appModel.shaper.phase == .idle)
        #expect(appModel.isShaperPresented)
        #expect(appModel.store.currentIslandId == previousIslandId)
        #expect(appModel.sidebarSelection == .newIsland)

        appModel.isShaperPresented = false
        #expect(appModel.sidebarSelection == .island(previousIslandId))
    }

    @Test("Closing and resuming a creation draft restores both navigation and preview")
    func testHiddenCreationDraft() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"])
        )
        await appModel.store.loadIslands()
        let previousIslandId = try #require(appModel.store.currentIslandId)
        let previousArena = appModel.store.arena
        await appModel.openShaperForNewIsland()
        let task = appModel.shaper.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "新建草稿")

        await appModel.toggleShaperForCurrentIsland()
        #expect(appModel.sidebarSelection == .island(previousIslandId))
        await task.value
        let draft = appModel.shaper.phase
        #expect(appModel.shaper.isPreviewReady)
        #expect(!appModel.isShaperPreviewVisible)
        #expect(appModel.store.arena == previousArena)

        await appModel.toggleShaperForCurrentIsland()
        #expect(appModel.sidebarSelection == .newIsland)
        #expect(appModel.isShaperPreviewVisible)
        #expect(appModel.shaper.phase == draft)
        #expect(appModel.shaperRequest?.islandId == nil)

        appModel.isShaperPresented = false
        #expect(appModel.sidebarSelection == .island(previousIslandId))
        #expect(!appModel.isShaperPreviewVisible)
        await appModel.openShaperForNewIsland()
        #expect(appModel.shaper.phase == draft)
        #expect(appModel.sidebarSelection == .newIsland)
    }

    @Test("Selecting the retained island leaves creation and clears its draft", arguments: [false, true])
    func testSelectRetainedIsland(duringFollowUp: Bool) async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"])
        )
        await appModel.store.loadIslands()
        let previousIslandId = try #require(appModel.store.currentIslandId)
        await appModel.openShaperForNewIsland()
        await appModel.shaper.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "新建草稿").value
        let followUp = duringFollowUp ? appModel.shaper.refineShaping(instruction: "追加微调") : nil

        await appModel.selectIsland(previousIslandId)
        await followUp?.value

        #expect(appModel.sidebarSelection == .island(previousIslandId))
        #expect(appModel.shaper.phase == .idle)
        #expect(appModel.shaperRequest?.islandId == previousIslandId)
        #expect(appModel.store.currentIslandId == previousIslandId)
    }

    @Test("Canceling a new-island follow-up restores its draft and selection")
    func testCancelFollowUpRetainsDraft() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"])
        )
        await appModel.store.loadIslands()
        await appModel.openShaperForNewIsland()
        await appModel.shaper.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "新建草稿").value
        let draft = appModel.shaper.phase
        let followUp = appModel.shaper.refineShaping(instruction: "保留前一轮草稿")

        #expect(appModel.sidebarSelection == .newIsland)
        await appModel.shaper.discardOrCancel()
        await followUp.value

        #expect(appModel.shaper.phase == draft)
        #expect(appModel.sidebarSelection == .newIsland)
        #expect(appModel.isShaperPreviewVisible)
    }

    @Test("Explicit creation and edit requests leave previews for the other target")
    func testSwitchBetweenCreationAndExistingEdit() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}", "{}"])
        )
        await appModel.store.loadIslands()
        let previousIslandId = try #require(appModel.store.currentIslandId)
        await appModel.openShaperForCurrentIsland()
        await appModel.shaper.startShaping(islandId: previousIslandId, targetIrNodeId: nil, instruction: "修改旧岛").value
        #expect(appModel.sidebarSelection == .island(previousIslandId))

        let followUp = appModel.shaper.refineShaping(instruction: "继续修改旧岛")
        await appModel.openShaperForNewIsland()
        await followUp.value
        #expect(appModel.shaper.phase == .idle)
        #expect(appModel.sidebarSelection == .newIsland)
        #expect(!appModel.isShaperPreviewVisible)

        await appModel.shaper.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "新建草稿").value
        await appModel.openShaperForCurrentIsland(targetIrNodeId: "card_today_total")
        #expect(appModel.shaper.phase == .idle)
        #expect(appModel.shaperRequest?.islandId == previousIslandId)
        #expect(appModel.shaperRequest?.targetIrNodeId == "card_today_total")
        #expect(appModel.sidebarSelection == .island(previousIslandId))
    }
}
