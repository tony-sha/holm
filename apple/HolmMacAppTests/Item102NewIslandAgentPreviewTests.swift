import Foundation
import Testing
@testable import HolmKit
@testable import HolmMacApp

/// Item102: deterministic App-level coverage for the agent `create_island`
/// preview → canvas binding → Apply/Discard state machine.
///
/// The spy implements the full `HolmEngineClient` surface (the 26 core
/// requirements have no protocol defaults) but only the sandbox/island methods
/// are scripted; every other call fails loudly so an unexpected engine path is
/// visible instead of silently returning mock data.
actor Item102SpyEngine: HolmEngineClient {
    static let oldIslandId = "item102_old_island"
    static let newIslandId = "item102_new_island"
    static let previewId = "pv_item102_create_1"
    static let previewArenaTitle = "ITEM102_AGENT_PREVIEW_ARENA"

    private(set) var confirmCalls: [String] = []
    private(set) var discardCalls: [String] = []
    private(set) var snapshotIslandIds: [String] = []
    // Native Shaper session observations for the P1 leak regression.
    private(set) var shapeBeginCalls = 0
    private(set) var shapeDiscardCalls: [String] = []
    // Mirrors the real engine's monotonic snapshot sequence: IslandStore drops
    // any snapshot whose snapshotSeq is <= the last applied seq.
    private var snapshotSeqCounter: UInt64 = 0
    var confirmThrows = false
    /// When true, `beginShape` returns a parked `needLlm` step instead of failing.
    var stubShapeBegin = false
    var shapeSessionId = "item102_shape_session_1"

    func setStubShapeBegin(_ value: Bool) { stubShapeBegin = value }

    func setConfirmThrows(_ value: Bool) { confirmThrows = value }
    var confirmResult = AgentSandboxCommitResult(
        islandId: Item102SpyEngine.newIslandId,
        revId: "rev_item102_new",
        schemaRev: 1,
        summary: "item102 created island",
        isCreate: true
    )

    func listIslands() async throws -> [IslandSummary] {
        [
            IslandSummary(
                islandId: Self.oldIslandId,
                name: "Item102 Old Island",
                icon: "sparkles",
                accent: "amber",
                headRevId: "rev_old_1",
                schemaRev: 3,
                recordCount: 7,
                updatedAtMs: 1_700_000_000_000
            ),
            IslandSummary(
                islandId: Self.newIslandId,
                name: "Item102 New Island",
                icon: "leaf",
                accent: "teal",
                headRevId: "rev_new_1",
                schemaRev: 1,
                recordCount: 0,
                updatedAtMs: 1_700_000_001_000
            ),
        ]
    }

    func loadIslandSnapshot(
        islandId: String,
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena {
        snapshotIslandIds.append(islandId)
        snapshotSeqCounter += 1
        return Self.arena(title: "STORE_ARENA_\(islandId)", snapshotSeq: snapshotSeqCounter)
    }

    func renderAgentSandboxPreview(
        previewId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena {
        return Self.arena(title: Self.previewArenaTitle, snapshotSeq: 1)
    }

    func confirmAgentSandboxPreview(
        previewId: String,
        nowMs: Int64
    ) async throws -> AgentSandboxCommitResult {
        confirmCalls.append(previewId)
        if confirmThrows {
            throw HolmEngineError.coreFailure("item102 confirm boom")
        }
        return confirmResult
    }

    func discardAgentSandboxPreview(previewId: String) async throws -> Bool {
        discardCalls.append(previewId)
        return true
    }

    static func arena(title: String, snapshotSeq: UInt64 = 1) -> ResolvedArena {
        ResolvedArena(
            snapshotSeq: snapshotSeq,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "page_home",
                    renderId: "page_home",
                    kind: .page(PageProps(title: title))
                ),
            ]
        )
    }

    // MARK: - Core protocol requirements (unused by these flows; fail loudly)

    func executeAction(
        islandId: String,
        actionId: String,
        args: [String: HolmValue],
        formDraft: [String: HolmValue],
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ActionOutcome {
        throw HolmEngineError.coreFailure("item102 spy: executeAction not stubbed")
    }

    func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep {
        throw HolmEngineError.coreFailure("item102 spy: stepShape not stubbed")
    }

    func commitShape(sessionId: String) async throws -> RevisionInfo {
        throw HolmEngineError.coreFailure("item102 spy: commitShape not stubbed")
    }

    func discardShape(sessionId: String) async throws {
        shapeDiscardCalls.append(sessionId)
    }

    func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String
    ) async throws -> ShapeStep {
        shapeBeginCalls += 1
        guard stubShapeBegin else {
            throw HolmEngineError.coreFailure("item102 spy: beginShape not stubbed")
        }
        return .needLlm(
            sessionId: shapeSessionId,
            attempt: 1,
            stageLabel: "item102-understanding",
            systemPrompt: "item102 system",
            userPrompt: userInstruction
        )
    }

    func listRevisions(islandId: String) async throws -> [RevisionInfo] {
        throw HolmEngineError.coreFailure("item102 spy: listRevisions not stubbed")
    }

    func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo {
        throw HolmEngineError.coreFailure("item102 spy: rollbackToRevision not stubbed")
    }

    func exportIslandJson(islandId: String) async throws -> String {
        throw HolmEngineError.coreFailure("item102 spy: exportIslandJson not stubbed")
    }

    func deleteIsland(islandId: String, nowMs: Int64) async throws {
        throw HolmEngineError.coreFailure("item102 spy: deleteIsland not stubbed")
    }

    func reorderIslands(orderedIslandIds: [String]) async throws {
        throw HolmEngineError.coreFailure("item102 spy: reorderIslands not stubbed")
    }

    func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {
        throw HolmEngineError.coreFailure("item102 spy: deleteRecord not stubbed")
    }

    func restoreBuiltInSeeds() async throws -> [String] {
        throw HolmEngineError.coreFailure("item102 spy: restoreBuiltInSeeds not stubbed")
    }

    func restoreDeletedRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {
        throw HolmEngineError.coreFailure("item102 spy: restoreDeletedRecord not stubbed")
    }

    func classifyTalkIntent(
        islandId: String,
        rawInput: String,
        lockedMode: TalkMode?
    ) async throws -> TalkIntentResult {
        throw HolmEngineError.coreFailure("item102 spy: classifyTalkIntent not stubbed")
    }

    func answerLocalDataQuestion(
        islandId: String,
        rawQuestion: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> LocalQaAnswer {
        throw HolmEngineError.coreFailure("item102 spy: answerLocalDataQuestion not stubbed")
    }

    func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord {
        throw HolmEngineError.coreFailure("item102 spy: getMcpIslandPermission not stubbed")
    }

    func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord] {
        throw HolmEngineError.coreFailure("item102 spy: listMcpIslandPermissions not stubbed")
    }

    func setMcpIslandPermission(
        islandId: String,
        canRead: Bool,
        canWriteData: Bool,
        canShapeIsland: Bool,
        updatedAt: Int64,
        note: String?
    ) async throws -> McpIslandPermissionRecord {
        throw HolmEngineError.coreFailure("item102 spy: setMcpIslandPermission not stubbed")
    }

    func listMcpAuditLogs(islandId: String?, limit: UInt32) async throws -> [McpAuditLogRecord] {
        throw HolmEngineError.coreFailure("item102 spy: listMcpAuditLogs not stubbed")
    }

    func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult {
        throw HolmEngineError.coreFailure("item102 spy: validateThemePackJson not stubbed")
    }

    func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord {
        throw HolmEngineError.coreFailure("item102 spy: importThemePack not stubbed")
    }

    func listThemePacks() async throws -> [StoredThemePackRecord] {
        throw HolmEngineError.coreFailure("item102 spy: listThemePacks not stubbed")
    }

    func deleteThemePack(packId: String) async throws -> Bool {
        throw HolmEngineError.coreFailure("item102 spy: deleteThemePack not stubbed")
    }

    func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] {
        throw HolmEngineError.coreFailure("item102 spy: listEvolutionFrames not stubbed")
    }

    func extractDominantColor(
        rgba32x32: Data,
        defaultAccentHex: String,
        einkMode: Bool
    ) async throws -> ExtractedPaletteRecord {
        throw HolmEngineError.coreFailure("item102 spy: extractDominantColor not stubbed")
    }
}

actor Item102LegacyApplyCounter {
    var calls = 0
    func increment() { calls += 1 }
}

@Suite("Item102 New-island agent preview selection")
@MainActor
struct Item102NewIslandAgentPreviewTests {
    private func makeModel(engine: Item102SpyEngine) async throws -> HolmAppModel {
        try await makeModel(engine: engine, shaperClient: nil)
    }

    private func makeModel(
        engine: Item102SpyEngine,
        shaperClient: (any LlmCompleting)?
    ) async throws -> HolmAppModel {
        let model = HolmAppModel(
            engineClient: engine,
            shaperLlmClient: shaperClient ?? SidebarTestLlmClient(responses: ["{}"])
        )
        await model.store.loadIslands()
        return model
    }

    /// Bounded wait for the MainActor coordinator to reach a `.running` phase
    /// carrying `sessionId`. The loop parks inside the (cancellation-responsive)
    /// LLM call once `beginShape` returns, so this is the deterministic "live
    /// native session" barrier.
    private func waitForRunningSession(
        _ coordinator: ShaperCoordinator,
        sessionId: String,
        attempts: Int = 250
    ) async -> Bool {
        for _ in 0..<attempts {
            if case let .running(currentId, _, _) = coordinator.phase, currentId == sessionId {
                return true
            }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return false
    }

    private func makeCreateProposal(
        previewId: String = Item102SpyEngine.previewId,
        islandId: String? = Item102SpyEngine.newIslandId
    ) -> AgentPreviewProposal {
        AgentPreviewProposal(
            previewId: previewId,
            toolName: "create_island",
            kind: .createIsland,
            islandId: islandId,
            summary: "Item102 new island preview",
            payloadJson: "{\"island_id\":\"\(islandId ?? Item102SpyEngine.newIslandId)\"}"
        )
    }

    private func pageTitle(of arena: ResolvedArena?) -> String? {
        guard let arena, let root = arena.rootNode else { return nil }
        if case let .page(props) = root.kind { return props.title }
        return nil
    }

    private func openCreateDrawer(
        model: HolmAppModel,
        proposal: AgentPreviewProposal
    ) -> String {
        model.agentController.activePreviewProposal = proposal
        model.agentController.onOpenShaperDrawer?(proposal)
        return model.activeNewIslandDraftId ?? ""
    }

    @Test("create_island preview binds a new draft and owns the canvas ahead of the old arena")
    func testCreatePreviewBindsDraftAndOwnsCanvas() async throws {
        let engine = Item102SpyEngine()
        let model = try await makeModel(engine: engine)
        let oldId = try #require(model.store.currentIslandId)
        #expect(oldId == Item102SpyEngine.oldIslandId)
        #expect(pageTitle(of: model.store.arena) == "STORE_ARENA_\(oldId)")

        let proposal = makeCreateProposal()
        let draftId = openCreateDrawer(model: model, proposal: proposal)
        #expect(!draftId.isEmpty)

        // Scope stays on the new draft; the zero-loss current island is untouched.
        guard case let .newIsland(scopeDraftId) = model.activeShaperScope else {
            Issue.record("Expected .newIsland scope after create preview drawer open")
            return
        }
        #expect(scopeDraftId == draftId)
        #expect(model.store.currentIslandId == oldId)
        #expect(model.sidebarSelection == .newIslandDraft(draftId))
        #expect(model.isShaperPresented)

        // The model-level gate admits the proposal and the view branch seam agrees.
        #expect(model.gatedCanvasAgentPreview(proposal)?.previewId == proposal.previewId)
        #expect(model.activeCreateIslandCanvasPreview?.previewId == proposal.previewId)
        let container = IslandDetailContainer(appModel: model)
        #expect(container.mainCanvasBranch == .agentCreateIslandPreview)

        // The container loads the SANDBOX preview arena through the real loader,
        // and it is distinguishable from the old island's store arena. The loader
        // returns the exact arena it assigns to its @State, so the assertion does
        // not depend on hosting the view (a manually constructed SwiftUI View does
        // not project @State writes back through the test's copy).
        let loadedArena = await container.loadAgentPreviewIfNeeded()
        #expect(pageTitle(of: loadedArena) == Item102SpyEngine.previewArenaTitle)
        #expect(pageTitle(of: model.store.arena) == "STORE_ARENA_\(oldId)")
    }

    @Test("Apply confirms the sandbox exactly once and selects the committed island")
    func testApplyConfirmsOnceAndCommitsNewIsland() async throws {
        let engine = Item102SpyEngine()
        let model = try await makeModel(engine: engine)
        let oldId = try #require(model.store.currentIslandId)

        let proposal = makeCreateProposal()
        let draftId = openCreateDrawer(model: model, proposal: proposal)
        #expect(!draftId.isEmpty)

        let legacyCounter = Item102LegacyApplyCounter()
        await model.agentController.applyActivePreview(
            legacyApply: { await legacyCounter.increment() }
        )

        #expect(await engine.confirmCalls == [proposal.previewId])
        #expect(await legacyCounter.calls == 0)
        #expect(model.agentController.activePreviewProposal == nil)

        // Explicit commit callback selected the new island and cleaned the draft.
        #expect(model.store.currentIslandId == Item102SpyEngine.newIslandId)
        #expect(model.store.currentIslandId != oldId)
        #expect(model.sidebarSelection == .island(Item102SpyEngine.newIslandId))
        #expect(!model.isShaperPresented)
        #expect(model.newIslandDrafts.isEmpty)
        #expect(model.newIslandShapers[draftId] == nil)
        #expect(model.activeNewIslandDraftId == nil)
        #expect(model.activeShaperScope == .island(Item102SpyEngine.newIslandId))
        #expect(model.shaper.phase == .idle)
        #expect(pageTitle(of: model.store.arena) == "STORE_ARENA_\(Item102SpyEngine.newIslandId)")

        // Async summary/current refreshes (onDataMutated / watcher-shaped) must
        // not reconcile selection back to the old island.
        try await Task.sleep(for: .milliseconds(120))
        await model.store.loadIslands(selectFirstIfNeeded: false)
        #expect(model.store.currentIslandId == Item102SpyEngine.newIslandId)
        #expect(model.sidebarSelection == .island(Item102SpyEngine.newIslandId))
    }

    @Test("Apply cancels and discards a bound draft's live native Shaper session (P1 leak)")
    func testApplyDiscardsLiveNativeShaperSession() async throws {
        let engine = Item102SpyEngine()
        await engine.setStubShapeBegin(true)
        let sessionId = await engine.shapeSessionId
        // A long, cancellation-responsive LLM call keeps the coordinator parked
        // in `.running` until discardOrCancel cancels it.
        let hangingLLM = SidebarTestLlmClient(responses: ["{}"], delay: .seconds(30))
        let model = try await makeModel(engine: engine, shaperClient: hangingLLM)
        let oldId = try #require(model.store.currentIslandId)

        let proposal = makeCreateProposal()
        let draftId = openCreateDrawer(model: model, proposal: proposal)

        // Pre-place a bound draft whose native coordinator owns an active
        // session and an in-flight running task (the leak precondition).
        let coordinator = model.coordinator(for: .newIsland(draftId))
        let shapingTask = coordinator.startShaping(
            islandId: nil,
            targetIrNodeId: nil,
            instruction: "item102 leak probe"
        )
        let reachedRunning = await waitForRunningSession(
            coordinator,
            sessionId: sessionId
        )
        #expect(reachedRunning, "coordinator should reach .running with the stub session")
        #expect(await engine.shapeBeginCalls == 1)
        #expect(coordinator.hasActiveSession)

        // Apply the agent create preview through the real controller commit path.
        await model.agentController.applyActivePreview(
            legacyApply: { await Item102LegacyApplyCounter().increment() }
        )

        // The bound native session must be cancelled and discarded exactly for
        // the active session id (the loop's own cancellation catch may also
        // discard; either way the id must be present and the task must exit).
        let discarded = await engine.shapeDiscardCalls
        #expect(discarded.contains(sessionId),
                "expected discardShape(\(sessionId)) got \(discarded)")
        #expect(coordinator.phase == .idle)
        #expect(!coordinator.hasActiveSession)

        // The orphaned shaping task has fully exited (no leaked running task).
        await shapingTask.value

        // Draft/shaper pools retired; the new island stays selected with no
        // rebound to the old island.
        #expect(model.newIslandShapers[draftId] == nil)
        #expect(model.newIslandDrafts.isEmpty)
        #expect(model.activeNewIslandDraftId == nil)
        #expect(model.store.currentIslandId == Item102SpyEngine.newIslandId)
        #expect(model.store.currentIslandId != oldId)
        #expect(model.sidebarSelection == .island(Item102SpyEngine.newIslandId))
        #expect(model.activeShaperScope == .island(Item102SpyEngine.newIslandId))
        #expect(pageTitle(of: model.store.arena) == "STORE_ARENA_\(Item102SpyEngine.newIslandId)")

        // A delayed refresh must not rebound selection to the old island.
        try await Task.sleep(for: .milliseconds(120))
        await model.store.loadIslands(selectFirstIfNeeded: false)
        #expect(model.store.currentIslandId == Item102SpyEngine.newIslandId)
        #expect(model.sidebarSelection == .island(Item102SpyEngine.newIslandId))
    }

    @Test("Confirm failure retains proposal, draft, scope and panel with error notice")
    func testConfirmFailureRetainsEverything() async throws {
        let engine = Item102SpyEngine()
        await engine.setConfirmThrows(true)
        let model = try await makeModel(engine: engine)
        let oldId = try #require(model.store.currentIslandId)

        let proposal = makeCreateProposal()
        let draftId = openCreateDrawer(model: model, proposal: proposal)

        await model.agentController.applyActivePreview()

        #expect(await engine.confirmCalls == [proposal.previewId])
        #expect(model.agentController.activePreviewProposal?.previewId == proposal.previewId)
        #expect(model.agentController.noticeBanner?.contains("item102 confirm boom") == true)
        #expect(model.store.currentIslandId == oldId)
        #expect(model.activeShaperScope == .newIsland(draftId))
        #expect(model.isShaperPresented)
        #expect(model.newIslandDrafts.contains { $0.id == draftId })
        #expect(model.activeCreateIslandCanvasPreview?.previewId == proposal.previewId)

        let container = IslandDetailContainer(appModel: model)
        #expect(container.mainCanvasBranch == .agentCreateIslandPreview)
    }

    @Test("Discard clears the proposal and returns to the blank draft canvas")
    func testDiscardReturnsToBlankDraftCanvas() async throws {
        let engine = Item102SpyEngine()
        let model = try await makeModel(engine: engine)
        let oldId = try #require(model.store.currentIslandId)

        let proposal = makeCreateProposal()
        let draftId = openCreateDrawer(model: model, proposal: proposal)

        model.agentController.discardActivePreview()

        #expect(model.agentController.activePreviewProposal == nil)
        #expect(model.activeCreateIslandCanvasPreview == nil)
        #expect(model.store.currentIslandId == oldId)
        #expect(model.activeShaperScope == .newIsland(draftId))
        #expect(model.activeBlankNewIslandDraftId == draftId)
        #expect(model.sidebarSelection == .newIslandDraft(draftId))

        let container = IslandDetailContainer(appModel: model)
        #expect(container.mainCanvasBranch == .blankNewIslandDraft)

        // The engine discard call is fire-and-forget; wait for the actor hop.
        for _ in 0..<100 {
            if !(await engine.discardCalls).isEmpty { break }
            try await Task.sleep(for: .milliseconds(20))
        }
        #expect(await engine.discardCalls == [proposal.previewId])
    }

    @Test("Update and cross-island gates keep historical safety semantics")
    func testUpdateAndCrossIslandGates() async throws {
        let engine = Item102SpyEngine()
        let model = try await makeModel(engine: engine)
        let oldId = try #require(model.store.currentIslandId)

        // Current-island update proposal passes the gate.
        let currentUpdate = AgentPreviewProposal(
            previewId: "pv_update_current",
            toolName: "apply_layout",
            kind: .layout,
            islandId: oldId,
            summary: "current island update",
            payloadJson: "{}"
        )
        #expect(model.gatedCanvasAgentPreview(currentUpdate)?.previewId == currentUpdate.previewId)

        // Cross-island update proposal is blocked.
        let crossIslandUpdate = AgentPreviewProposal(
            previewId: "pv_update_cross",
            toolName: "apply_layout",
            kind: .layout,
            islandId: "some_other_island",
            summary: "cross island update",
            payloadJson: "{}"
        )
        #expect(model.gatedCanvasAgentPreview(crossIslandUpdate) == nil)

        // A create proposal is admitted under a live new-island scope.
        let create = makeCreateProposal()
        model.agentController.activePreviewProposal = create
        await model.openShaperForNewIsland()
        let draftId = try #require(model.activeNewIslandDraftId)
        #expect(model.gatedCanvasAgentPreview(create)?.previewId == create.previewId)

        // Once the scope moves to an island, the create preview is gated out.
        await model.selectIsland(oldId)
        #expect(model.activeShaperScope == .island(oldId))
        #expect(model.gatedCanvasAgentPreview(create) == nil)

        // Returning to the draft scope restores admission.
        await model.selectNewIslandDraft(draftId)
        #expect(model.gatedCanvasAgentPreview(create)?.previewId == create.previewId)

        // A create proposal whose candidate id collides with the current island
        // is blocked even under a new-island scope (defensive id collision).
        let collidingCreate = makeCreateProposal(
            previewId: "pv_create_collision",
            islandId: oldId
        )
        #expect(model.gatedCanvasAgentPreview(collidingCreate) == nil)

        // A create proposal without an island id is still admitted (the equality
        // guard only applies when the engine supplies one).
        let idlessCreate = makeCreateProposal(
            previewId: "pv_create_idless",
            islandId: nil
        )
        #expect(model.gatedCanvasAgentPreview(idlessCreate)?.previewId == idlessCreate.previewId)
    }
}
