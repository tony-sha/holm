import Foundation
import HolmKit
import HolmWidgetShared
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
        let draftId = try #require(appModel.activeNewIslandDraftId)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))
        #expect(appModel.store.currentIslandId == previousIslandId)

        let task = appModel.shaper.startShaping(
            islandId: nil,
            targetIrNodeId: nil,
            instruction: "创建一个阅读记录岛"
        )
        #expect(appModel.shaper.isRunning)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))

        await task.value
        #expect(appModel.shaper.isPreviewReady)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))

        let revision = try await appModel.applyShaperPreview()
        #expect(revision.schemaRev == 1)
        #expect(!appModel.isShaperPresented)
        #expect(appModel.newIslandDrafts.isEmpty)
        #expect(appModel.newIslandShapers[draftId] == nil)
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

    @Test("Blank new-island draft canvas gate masks the stale previous island arena")
    func testBlankDraftCanvasGateDoesNotLeakPreviousIsland() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"])
        )
        await appModel.store.loadIslands()
        let previousIslandId = try #require(appModel.store.currentIslandId)
        // The previous island's full Arena is loaded and would fill the canvas on its own.
        #expect(appModel.store.arena != nil)

        // Reproduces the reported state: draft row selected + scope badge "新建小岛",
        // while the store binding still points at the previous island.
        await appModel.openShaperForNewIsland()
        let draftId = try #require(appModel.activeNewIslandDraftId)
        #expect(appModel.store.currentIslandId == previousIslandId)
        #expect(appModel.store.arena != nil)
        #expect(appModel.activeBlankNewIslandDraftId == draftId)

        // Tapping the draft row again (the exact sidebar action from the report) keeps
        // the explicit blank draft canvas active.
        await appModel.selectIsland(previousIslandId)
        #expect(appModel.activeBlankNewIslandDraftId == nil)
        await appModel.selectNewIslandDraft(draftId)
        #expect(appModel.activeBlankNewIslandDraftId == draftId)

        // Dismissing the Shaper returns the previous island's canvas instead of the draft.
        appModel.isShaperPresented = false
        #expect(appModel.activeBlankNewIslandDraftId == nil)

        // Reopening the draft restores the blank page.
        await appModel.selectNewIslandDraft(draftId)
        #expect(appModel.activeBlankNewIslandDraftId == draftId)

        // A generated preview owns the canvas; the blank gate clears so the preview Arena shows.
        await appModel.shaper.startShaping(
            islandId: nil,
            targetIrNodeId: nil,
            instruction: "生成一个新岛预览"
        ).value
        #expect(appModel.shaper.isPreviewReady)
        #expect(appModel.isShaperPreviewVisible)
        #expect(appModel.activeBlankNewIslandDraftId == nil)

        // Switching to another island while the draft preview is retained keeps both behaviors.
        await appModel.selectIsland(previousIslandId)
        #expect(appModel.store.currentIslandId == previousIslandId)
        #expect(appModel.activeBlankNewIslandDraftId == nil)
        await appModel.selectNewIslandDraft(draftId)
        #expect(appModel.isShaperPreviewVisible)
        #expect(appModel.activeBlankNewIslandDraftId == nil)
    }

    @Test("Selecting another island after opening a blank draft restores its arena")
    func testSwitchingAwayFromBlankDraftRestoresIslandCanvas() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"])
        )
        await appModel.store.loadIslands()
        let previousIslandId = try #require(appModel.store.currentIslandId)
        let previousArena = appModel.store.arena

        await appModel.openShaperForNewIsland()
        #expect(appModel.activeBlankNewIslandDraftId != nil)

        await appModel.selectIsland(previousIslandId)
        #expect(appModel.activeBlankNewIslandDraftId == nil)
        #expect(appModel.store.currentIslandId == previousIslandId)
        #expect(appModel.store.arena == previousArena)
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
        let draftId = try #require(appModel.activeNewIslandDraftId)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))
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
        let draftId = try #require(appModel.activeNewIslandDraftId)
        let task = appModel.shaper.startShaping(
            islandId: nil,
            targetIrNodeId: nil,
            instruction: "稍后取消的新岛"
        )
        #expect(appModel.shaper.isRunning)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))

        await appModel.shaper.discardOrCancel()
        await task.value

        #expect(appModel.shaper.phase == .idle)
        #expect(appModel.isShaperPresented)
        #expect(appModel.store.currentIslandId == previousIslandId)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))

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
        let draftId = try #require(appModel.activeNewIslandDraftId)
        let task = appModel.shaper.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "新建草稿")

        await appModel.toggleShaperForCurrentIsland()
        #expect(appModel.sidebarSelection == .island(previousIslandId))
        await task.value
        let draft = appModel.shaper.phase
        #expect(appModel.shaper.isPreviewReady)
        #expect(!appModel.isShaperPreviewVisible)
        #expect(appModel.store.arena == previousArena)

        await appModel.toggleShaperForCurrentIsland()
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))
        #expect(appModel.isShaperPreviewVisible)
        #expect(appModel.shaper.phase == draft)
        #expect(appModel.shaperRequest?.islandId == nil)

        appModel.isShaperPresented = false
        #expect(appModel.sidebarSelection == .island(previousIslandId))
        #expect(!appModel.isShaperPreviewVisible)
        await appModel.selectNewIslandDraft(draftId)
        #expect(appModel.shaper.phase == draft)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))
    }

    @Test("Selecting another island preserves new-island generation and preview draft", arguments: [false, true])
    func testSelectRetainedIsland(duringFollowUp: Bool) async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}", "{}"])
        )
        await appModel.store.loadIslands()
        let previousIslandId = try #require(appModel.store.currentIslandId)
        await appModel.openShaperForNewIsland()
        let draftId = try #require(appModel.activeNewIslandDraftId)
        let draftScope = ShaperScopeKey.newIsland(draftId)
        let draftKey = "\(draftScope.draftPrefix)#__root__"
        appModel.newIslandShaper.setDraftText("新建草稿", for: draftKey)
        await appModel.newIslandShaper.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "新建草稿").value
        let expectedDraftPhase = appModel.newIslandShaper.phase
        let followUp = duringFollowUp ? appModel.newIslandShaper.refineShaping(instruction: "追加微调") : nil

        await appModel.selectIsland(previousIslandId)
        await followUp?.value

        #expect(appModel.sidebarSelection == .island(previousIslandId))
        #expect(appModel.store.currentIslandId == previousIslandId)
        #expect(appModel.shaperRequest?.islandId == previousIslandId)
        #expect(appModel.newIslandShaper.isPreviewReady)
        #expect(appModel.shaperStatus(for: draftScope) == .previewReady)
        #expect(appModel.newIslandShaper.draftText(for: draftKey) == "新建草稿")
        if !duringFollowUp {
            #expect(appModel.newIslandShaper.phase == expectedDraftPhase)
        }

        // Clicking back to that draft row restores its intact Ghost preview seamlessly.
        await appModel.selectNewIslandDraft(draftId)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))
        #expect(appModel.isShaperPreviewVisible)
        #expect(appModel.newIslandShaper.isPreviewReady)
    }

    @Test("Canceling a new-island follow-up restores its draft and selection")
    func testCancelFollowUpRetainsDraft() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"])
        )
        await appModel.store.loadIslands()
        await appModel.openShaperForNewIsland()
        let draftId = try #require(appModel.activeNewIslandDraftId)
        await appModel.shaper.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "新建草稿").value
        let draft = appModel.shaper.phase
        let followUp = appModel.shaper.refineShaping(instruction: "保留前一轮草稿")

        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))
        await appModel.shaper.discardOrCancel()
        await followUp.value

        #expect(appModel.shaper.phase == draft)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))
        #expect(appModel.isShaperPreviewVisible)

        // Force-discarding a draft during an in-flight follow-up clears the session cleanly
        // instead of restoring the previous preview.
        let followUp2 = appModel.shaper.refineShaping(instruction: "将被强制关闭")
        await appModel.discardNewIslandDraft(draftId)
        await followUp2.value
        #expect(appModel.newIslandDrafts.isEmpty)
        #expect(appModel.newIslandShapers[draftId] == nil)
    }

    @Test("Creation and per-island edit sessions stay isolated with zero progress loss")
    func testSwitchBetweenCreationAndExistingEdit() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}", "{}"])
        )
        await appModel.store.loadIslands()
        let previousIslandId = try #require(appModel.store.currentIslandId)
        await appModel.openShaperForCurrentIsland()
        await appModel.shaper.startShaping(islandId: previousIslandId, targetIrNodeId: nil, instruction: "修改旧岛").value
        let editPhase = appModel.shaper.phase
        #expect(appModel.sidebarSelection == .island(previousIslandId))
        #expect(appModel.shaperStatus(for: .island(previousIslandId)) == .previewReady)

        // Opening New Island leaves the existing island's preview intact in its own scope.
        await appModel.openShaperForNewIsland()
        let draftId = try #require(appModel.activeNewIslandDraftId)
        #expect(appModel.newIslandShaper.phase == .idle)
        #expect(appModel.sidebarSelection == .newIslandDraft(draftId))
        #expect(!appModel.isShaperPreviewVisible)
        #expect(appModel.coordinator(for: .island(previousIslandId)).phase == editPhase)

        // Start & finish New Island preview, then switch back to editing the existing island.
        await appModel.newIslandShaper.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "新建草稿").value
        let createPhase = appModel.newIslandShaper.phase
        #expect(appModel.shaperStatus(for: .newIsland(draftId)) == .previewReady)

        await appModel.openShaperForCurrentIsland(targetIrNodeId: "card_today_total")
        #expect(appModel.shaper.phase == editPhase)
        #expect(appModel.newIslandShaper.phase == createPhase)
        #expect(appModel.shaperRequest?.islandId == previousIslandId)
        #expect(appModel.shaperRequest?.targetIrNodeId == "card_today_total")
        #expect(appModel.sidebarSelection == .island(previousIslandId))
    }

    @Test("Deleting non-current, current, shaping, and final islands transitions cleanly and restores seeds")
    func testDeleteIslandLifecycleAndRestore() async throws {
        let engine = try LiveHolmEngineClient.inMemory()
        _ = try await engine.installBundledSeedsIfEmpty()
        let appModel = HolmAppModel(
            engineClient: engine,
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"], delay: .seconds(5))
        )
        await appModel.store.loadIslands()
        #expect(appModel.store.islands.count == 3)
        let first = appModel.store.islands[0]
        let second = appModel.store.islands[1]
        let third = appModel.store.islands[2]
        #expect(appModel.store.currentIslandId == first.islandId)

        // Start a background creation task AND a background shaping task on `second`.
        await appModel.openShaperForNewIsland()
        let createTask = appModel.newIslandShaper.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "后台新建")
        await appModel.selectIsland(first.islandId)
        let doomedShaper = appModel.coordinator(for: .island(second.islandId))
        let doomedTask = doomedShaper.startShaping(islandId: second.islandId, targetIrNodeId: nil, instruction: "即将删除")
        #expect(appModel.shaperStatus(for: .island(second.islandId)) == .running)

        // 1. Delete non-current island (`second`): current island and new-island task remain untouched!
        await appModel.deleteIsland(second)
        await doomedTask.value
        #expect(appModel.store.currentIslandId == first.islandId)
        #expect(appModel.islandShapers[second.islandId] == nil)
        #expect(appModel.newIslandShaper.isRunning)
        #expect(appModel.store.islands.count == 2)

        // 2. Delete current island (`first`): smoothly selects adjacent neighbor (`third`).
        await appModel.deleteIsland(first)
        #expect(appModel.store.currentIslandId == third.islandId)
        #expect(appModel.store.islands.count == 1)

        // 3. Delete last remaining island (`third`): enters 0-island empty state cleanly.
        await appModel.deleteIsland(third)
        #expect(appModel.store.islands.isEmpty)
        #expect(appModel.store.currentIslandId == nil)
        #expect(appModel.store.arena == nil)

        // Clean up background creation task before restoring.
        await appModel.newIslandShaper.discardOrCancel()
        await createTask.value

        // 4. Restore all 4 coding-agent starter islands cleanly.
        await appModel.restoreBuiltInSeeds()
        #expect(appModel.store.islands.count == 4)
        #expect(appModel.store.currentIslandId != nil)
        #expect(appModel.store.arena != nil)
    }

    @Test("Multiple new-island drafts run concurrently without cross-talk and commit/discard independently")
    func testConcurrentNewIslandDraftPool() async throws {
        let engine = try LiveHolmEngineClient.inMemory()
        _ = try await engine.installBundledSeedsIfEmpty()

        let readingResponse = """
        {
          "kind": "create_island",
          "ir_version": "0.5",
          "meta": {
            "island_id": "reading_log_parallel",
            "name": "读书笔记并行",
            "description": "并发草稿 A",
            "icon": "book",
            "accent": "indigo",
            "capabilities": ["local_storage"]
          },
          "schema": {
            "entities": {
              "books": {
                "fields": {
                  "title": { "field_type": "text", "required": true }
                }
              }
            }
          },
          "state": {},
          "queries": {
            "all_books": { "entity": "books" }
          },
          "views": {
            "home": {
              "id": "home_page",
              "type": "page",
              "title": "读书笔记并行",
              "children": [
                {
                  "id": "books_list",
                  "type": "list",
                  "data": "queries.all_books",
                  "item_template": {
                    "id": "book_row",
                    "type": "record_row",
                    "title": "{{item.title}}"
                  },
                  "empty_state": {
                    "id": "books_empty",
                    "type": "empty_state",
                    "title": "暂无书目"
                  }
                }
              ]
            }
          },
          "actions": {}
        }
        """

        let sleepResponse = readingResponse
            .replacingOccurrences(of: "reading_log_parallel", with: "sleep_tracker_parallel")
            .replacingOccurrences(of: "读书笔记并行", with: "睡眠追踪并行")

        let appModel = HolmAppModel(
            engineClient: engine,
            shaperLlmClient: SidebarTestLlmClient(responses: [readingResponse, sleepResponse])
        )
        await appModel.store.loadIslands()

        // Open draft 1 with prompt -> blank draft allocated -> clicking again reuses blank? NO, non-blank allocates draft 2!
        await appModel.openShaperForNewIsland(prefillPrompt: "创建一个读书笔记并行小岛记录书名")
        let draft1Id = try #require(appModel.activeNewIslandDraftId)
        let draft1Scope = ShaperScopeKey.newIsland(draft1Id)
        let draft1Coord = appModel.coordinator(for: draft1Scope)
        #expect(appModel.newIslandDrafts.count == 1)

        // Opening another new-island draft while draft 1 is non-blank allocates a second concurrent slot.
        await appModel.openShaperForNewIsland(prefillPrompt: "创建一个睡眠追踪并行小岛")
        let draft2Id = try #require(appModel.activeNewIslandDraftId)
        let draft2Scope = ShaperScopeKey.newIsland(draft2Id)
        let draft2Coord = appModel.coordinator(for: draft2Scope)
        #expect(draft1Id != draft2Id)
        #expect(appModel.newIslandDrafts.count == 2)
        #expect(draft1Coord !== draft2Coord)

        // Draft buffers stay strictly isolated.
        #expect(draft1Coord.draftText(for: "\(draft1Scope.draftPrefix)#__root__").contains("读书笔记"))
        #expect(draft2Coord.draftText(for: "\(draft2Scope.draftPrefix)#__root__").contains("睡眠追踪"))

        // Opening with NO active blank draft allocates draft 3; clicking again while draft 3 IS blank reuses draft 3.
        await appModel.openShaperForNewIsland()
        let draft3Id = try #require(appModel.activeNewIslandDraftId)
        #expect(appModel.newIslandDrafts.count == 3)
        await appModel.openShaperForNewIsland()
        #expect(appModel.activeNewIslandDraftId == draft3Id)
        #expect(appModel.newIslandDrafts.count == 3)

        // Shape drafts 1 and 2 concurrently!
        let t1 = draft1Coord.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "创建一个读书笔记并行小岛")
        let t2 = draft2Coord.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "创建一个睡眠追踪并行小岛")
        await t1.value
        await t2.value
        #expect(appModel.shaperStatus(for: draft1Scope) == .previewReady)
        #expect(appModel.shaperStatus(for: draft2Scope) == .previewReady)

        // Switch between draft 1 and draft 2 without losing either preview.
        await appModel.selectNewIslandDraft(draft1Id)
        #expect(appModel.sidebarSelection == .newIslandDraft(draft1Id))
        #expect(appModel.isShaperPreviewVisible)
        let draft1Title = appModel.title(for: try #require(appModel.newIslandDrafts.first { $0.id == draft1Id }))
        #expect(draft1Title == "读书笔记并行")

        // Discard draft 2 and blank draft 3; draft 1 remains intact and commits cleanly.
        await appModel.discardNewIslandDraft(draft2Id)
        await appModel.discardNewIslandDraft(draft3Id)
        #expect(appModel.newIslandDrafts.count == 1)
        #expect(appModel.shaperStatus(for: draft1Scope) == .previewReady)

        await appModel.selectNewIslandDraft(draft1Id)
        let committed = try await appModel.applyShaperPreview()
        #expect(committed.islandId == "reading_log_parallel")
        #expect(appModel.newIslandDrafts.isEmpty)
        #expect(appModel.store.currentIslandId == "reading_log_parallel")
        // Verify capacity cap (5 drafts) focuses latest draft WITHOUT overwriting its prompt.
        var fifthId = ""
        for idx in 1...5 {
            await appModel.openShaperForNewIsland(prefillPrompt: "草稿编号 \(idx)")
            if idx == 5 { fifthId = try #require(appModel.activeNewIslandDraftId) }
        }
        #expect(appModel.newIslandDrafts.count == HolmAppModel.maxConcurrentNewIslandDrafts)
        let fifthScope = ShaperScopeKey.newIsland(fifthId)
        let fifthCoord = appModel.coordinator(for: fifthScope)
        await appModel.openShaperForNewIsland(prefillPrompt: "不应覆盖第五个草稿")
        #expect(appModel.newIslandDrafts.count == HolmAppModel.maxConcurrentNewIslandDrafts)
        #expect(appModel.activeNewIslandDraftId == fifthId)
        #expect(fifthCoord.draftText(for: "\(fifthScope.draftPrefix)#__root__") == "草稿编号 5")
        for draft in appModel.newIslandDrafts {
            await appModel.discardNewIslandDraft(draft.id)
        }
        #expect(appModel.newIslandDrafts.isEmpty)
        #expect(LlmHttpClient.shaperRequestTimeoutSecs == 240)
        #expect(LlmHttpClient.shaperResourceTimeoutSecs == 300)
    }

    @Test("Applying a Shaper edit on an existing island exposes a 5-second rollback toast action")
    func testApplyEditRollbackToast() async throws {
        let appModel = HolmAppModel(
            engineClient: PreviewMockEngineClient(),
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"])
        )
        await appModel.store.loadIslands()
        let islandId = try #require(appModel.store.currentIslandId)
        let originalHeadRev = try #require(appModel.store.currentIslandSummary?.headRevId)

        await appModel.openShaperForCurrentIsland()
        await appModel.shaper.startShaping(islandId: islandId, targetIrNodeId: nil, instruction: "调整样式").value
        let appliedRev = try await appModel.applyShaperPreview()
        #expect(appliedRev.revId != originalHeadRev)
        #expect(appModel.store.activeToastAction != nil)

        await appModel.store.performActiveToastAction()
        #expect(appModel.store.currentIslandSummary?.headRevId != appliedRev.revId)
    }

    @Test("Confirmation dialog race (cancel clears pending before task runs) still deletes captured target on file-backed DB")
    func testConfirmDeleteIslandCapturesTargetAcrossDialogDismissal() async throws {
        let tmpDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_del_dialog_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }
        let dbPath = tmpDir.appendingPathComponent("holm.sqlite").path

        let engine = try LiveHolmEngineClient(dbPath: dbPath)
        _ = try await engine.installBundledSeedsIfEmpty()
        let appModel = HolmAppModel(engineClient: engine)
        await appModel.store.loadIslands()
        #expect(appModel.store.islands.count == 3)

        let target = appModel.store.islands[0]
        appModel.requestDeleteIsland(target)
        #expect(appModel.pendingDeleteIsland?.islandId == target.islandId)
        #expect(!appModel.lastPendingDeleteIslandName.isEmpty)

        // Simulate SwiftUI synchronously dismissing the confirmationDialog (`set(false)` -> `cancelDeleteIsland()`)
        // before the destructive button's `Task` body executes on @MainActor.
        let captured = try #require(appModel.pendingDeleteIsland)
        appModel.cancelDeleteIsland()
        #expect(appModel.pendingDeleteIsland == nil)

        await appModel.confirmDeleteIsland(captured)
        #expect(!appModel.store.islands.contains(where: { $0.islandId == target.islandId }))
        #expect(appModel.store.islands.count == 2)
        #expect(appModel.store.activeToast?.tone != .critical)
        #expect(appModel.store.errorMessage == nil)
    }

    @Test("Sheet toolbar never places PointToEditToggleButton in .primaryAction")
    func testSheetToolbarDoesNotPlacePointToEditInPrimaryAction() throws {
        let testFile = URL(fileURLWithPath: #filePath)
        let repoRoot = testFile
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let detailPath = repoRoot.appendingPathComponent("apple/HolmApp/Shared/IslandDetailContainer.swift")
        let source = try String(contentsOf: detailPath, encoding: .utf8)
        #expect(!source.contains("ToolbarItem(placement: .primaryAction) {\n                        PointToEditToggleButton"))
        #expect(!source.contains("ToolbarItem(placement: .primaryAction) {\n                    PointToEditToggleButton"))
        #expect(source.contains("storeErrorBanner"))
        #expect(source.contains(".frame(minWidth: 420, idealWidth: 480, minHeight: 540, idealHeight: 580)"))
    }

    @Test("P1-2: Replaying quickNote queued for island B while viewing island A writes to island B")
    func testReplayQuickNoteForNonCurrentIsland() async throws {
        let engine = try LiveHolmEngineClient.inMemory()
        _ = try await engine.installBundledSeedsIfEmpty()
        let appModel = HolmAppModel(engineClient: engine)
        await appModel.store.loadIslands()

        // Ensure we have at least 2 distinct seeded islands (caffeine_tracker has drink + mg quick note).
        #expect(appModel.store.islands.count >= 2)
        let islandB = try #require(appModel.store.islands.first { $0.islandId == "caffeine_tracker" })
        let islandA = try #require(appModel.store.islands.first { $0.islandId != islandB.islandId })

        await appModel.selectIsland(islandA.islandId)
        #expect(appModel.store.currentIslandId == islandA.islandId)

        let beforeIslands = try await engine.listIslands()
        let beforeACount = try #require(beforeIslands.first { $0.islandId == islandA.islandId }).recordCount
        let beforeBCount = try #require(beforeIslands.first { $0.islandId == islandB.islandId }).recordCount

        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_replay_test_\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let queued = PendingWidgetAction(
            islandId: islandB.islandId,
            actionId: nil,
            quickNote: "冰美式 120mg"
        )
        #expect(WidgetSnapshotWriter.enqueuePendingAction(queued, in: tempDir))

        await appModel.replayPendingWidgetActions(from: tempDir)

        // Selection stays on island A while island B receives the replayed record.
        #expect(appModel.store.currentIslandId == islandA.islandId)
        let afterIslands = try await engine.listIslands()
        let afterACount = try #require(afterIslands.first { $0.islandId == islandA.islandId }).recordCount
        let afterBCount = try #require(afterIslands.first { $0.islandId == islandB.islandId }).recordCount
        #expect(afterACount == beforeACount)
        #expect(afterBCount == beforeBCount + 1)
    }

    @Test("P2-4: Cold-start replay with currentIslandId == nil writes quickNote to target island")
    func testColdStartReplayQuickNoteWithNilCurrentIsland() async throws {
        let engine = try LiveHolmEngineClient.inMemory()
        _ = try await engine.installBundledSeedsIfEmpty()
        let appModel = HolmAppModel(engineClient: engine)
        await appModel.store.loadIslands(selectFirstIfNeeded: false)
        #expect(appModel.store.currentIslandId == nil)

        let target = try #require(appModel.store.islands.first { $0.islandId == "caffeine_tracker" })
        let before = try #require(try await engine.listIslands().first { $0.islandId == target.islandId }).recordCount

        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_cold_replay_\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let queued = PendingWidgetAction(
            islandId: target.islandId,
            actionId: nil,
            quickNote: "拿铁 110mg"
        )
        #expect(WidgetSnapshotWriter.enqueuePendingAction(queued, in: tempDir))

        await appModel.replayPendingWidgetActions(from: tempDir)

        let after = try #require(try await engine.listIslands().first { $0.islandId == target.islandId }).recordCount
        #expect(after == before + 1)
    }
}
