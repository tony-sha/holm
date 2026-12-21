import Foundation
import Testing
@testable import HolmKit

actor StubLlmClient: LlmCompleting {
    private var responses: [String]
    private(set) var callCount: Int = 0
    private let delay: Duration?

    init(responses: [String], delay: Duration? = nil) {
        self.responses = responses
        self.delay = delay
    }

    func complete(system: String, user: String) async throws -> String {
        callCount += 1
        if let delay {
            try await Task.sleep(for: delay)
        }
        try Task.checkCancellation()
        if responses.isEmpty {
            return "{}"
        }
        return responses.removeFirst()
    }
}

actor StepLoopTrackingEngine: HolmEngineClient {
    private let inner = PreviewMockEngineClient()
    private(set) var discardedSessionIds: [String] = []
    private(set) var cancelledRefineSessionIds: [String] = []
    private(set) var refineInstructions: [String] = []
    private(set) var stepInputs: [String] = []

    func listIslands() async throws -> [IslandSummary] { try await inner.listIslands() }

    func loadIslandSnapshot(islandId: String, viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ResolvedArena {
        try await inner.loadIslandSnapshot(islandId: islandId, viewId: viewId, params: params, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    func loadMenuBarSnapshot(islandId: String, viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> MenuBarSnapshot {
        try await inner.loadMenuBarSnapshot(islandId: islandId, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    func executeAction(islandId: String, actionId: String, args: [String: HolmValue], formDraft: [String: HolmValue], viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ActionOutcome {
        try await inner.executeAction(islandId: islandId, actionId: actionId, args: args, formDraft: formDraft, viewId: viewId, params: params, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    func beginShape(islandId: String?, targetIrNodeId: String?, userInstruction: String) async throws -> ShapeStep {
        try await inner.beginShape(islandId: islandId, targetIrNodeId: targetIrNodeId, userInstruction: userInstruction)
    }

    func refineShape(sessionId: String, followUpInstruction: String, targetIrNodeId: String?) async throws -> ShapeStep {
        refineInstructions.append(followUpInstruction)
        return try await inner.refineShape(sessionId: sessionId, followUpInstruction: followUpInstruction, targetIrNodeId: targetIrNodeId)
    }

    func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep {
        stepInputs.append(rawLlmOutput)
        return try await inner.stepShape(sessionId: sessionId, rawLlmOutput: rawLlmOutput)
    }

    func commitShape(sessionId: String) async throws -> RevisionInfo {
        try await inner.commitShape(sessionId: sessionId)
    }

    func discardShape(sessionId: String) async throws {
        discardedSessionIds.append(sessionId)
        try await inner.discardShape(sessionId: sessionId)
    }

    func cancelRefine(sessionId: String) async throws {
        cancelledRefineSessionIds.append(sessionId)
        try await inner.cancelRefine(sessionId: sessionId)
    }

    func listRevisions(islandId: String) async throws -> [RevisionInfo] {
        try await inner.listRevisions(islandId: islandId)
    }

    func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo {
        try await inner.rollbackToRevision(islandId: islandId, revId: revId)
    }

    func exportIslandJson(islandId: String) async throws -> String {
        try await inner.exportIslandJson(islandId: islandId)
    }
    func deleteIsland(islandId: String, nowMs: Int64) async throws {
        try await inner.deleteIsland(islandId: islandId, nowMs: nowMs)
    }
    func reorderIslands(orderedIslandIds: [String]) async throws {
        try await inner.reorderIslands(orderedIslandIds: orderedIslandIds)
    }
    func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {
        try await inner.deleteRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs)
    }
    func restoreBuiltInSeeds() async throws -> [String] {
        try await inner.restoreBuiltInSeeds()
    }
    func restoreDeletedRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws { try await inner.restoreDeletedRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs) }
    func classifyTalkIntent(islandId: String, rawInput: String, lockedMode: TalkMode?) async throws -> TalkIntentResult { try await inner.classifyTalkIntent(islandId: islandId, rawInput: rawInput, lockedMode: lockedMode) }
    func answerLocalDataQuestion(islandId: String, rawQuestion: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> LocalQaAnswer { try await inner.answerLocalDataQuestion(islandId: islandId, rawQuestion: rawQuestion, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs) }
    func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord { try await inner.getMcpIslandPermission(islandId: islandId) }
    func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord] { try await inner.listMcpIslandPermissions() }
    func setMcpIslandPermission(islandId: String, canRead: Bool, canWriteData: Bool, canShapeIsland: Bool, updatedAt: Int64, note: String?) async throws -> McpIslandPermissionRecord { try await inner.setMcpIslandPermission(islandId: islandId, canRead: canRead, canWriteData: canWriteData, canShapeIsland: canShapeIsland, updatedAt: updatedAt, note: note) }
    func listMcpAuditLogs(islandId: String?, limit: UInt32) async throws -> [McpAuditLogRecord] { try await inner.listMcpAuditLogs(islandId: islandId, limit: limit) }
    func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult { try await inner.validateThemePackJson(rawJson: rawJson) }
    func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord { try await inner.importThemePack(rawJson: rawJson, nowMs: nowMs) }
    func listThemePacks() async throws -> [StoredThemePackRecord] { try await inner.listThemePacks() }
    func deleteThemePack(packId: String) async throws -> Bool { try await inner.deleteThemePack(packId: packId) }
    func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] { try await inner.listEvolutionFrames(islandId: islandId) }
    func extractDominantColor(rgba32x32: Data, defaultAccentHex: String, einkMode: Bool) async throws -> ExtractedPaletteRecord { try await inner.extractDominantColor(rgba32x32: rgba32x32, defaultAccentHex: defaultAccentHex, einkMode: einkMode) }
}

@Suite("ShaperCoordinator Step Loop Tests")
struct ShaperCoordinatorTests {
    @Test("Step loop self-heals after initial invalid patch and reaches preview")
    @MainActor
    func testStepLoopSelfHealingSuccess() async throws {
        let tracker = StepLoopTrackingEngine()
        let service = HolmEngineService(client: tracker)
        // First response intentionally fails gate check; second succeeds
        let llm = StubLlmClient(responses: ["INVALID_PATCH", "{\"ops\":[]}"])
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)

        let task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "sec_metrics",
            instruction: "增加晚间睡眠提醒"
        )
        await task.value

        #expect(await llm.callCount == 2)
        let inputs = await tracker.stepInputs
        #expect(inputs == ["INVALID_PATCH", "{\"ops\":[]}"])

        guard case let .preview(_, summary, changes, _) = coordinator.phase else {
            Issue.record("Expected preview phase, got \(coordinator.phase)")
            return
        }
        #expect(summary.contains("增加晚间睡眠提醒"))
        #expect(changes.first?.targetIrNodeId == "sec_metrics")

        let rev = try await coordinator.applyPreview()
        #expect(rev.schemaRev == 3)
        if case let .committed(committedRev) = coordinator.phase {
            #expect(committedRev.revId == rev.revId)
        } else {
            Issue.record("Expected committed phase")
        }
    }

    @Test("Step loop stops and reports diagnostics after exceeding retry budget")
    @MainActor
    func testStepLoopExceedsRetryBudget() async {
        let tracker = StepLoopTrackingEngine()
        let service = HolmEngineService(client: tracker)
        let llm = StubLlmClient(responses: Array(repeating: "INVALID_PATCH", count: 6))
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)

        let task = coordinator.startShaping(
            islandId: "daily_ledger",
            targetIrNodeId: nil,
            instruction: "添加非法公式"
        )
        await task.value

        #expect(await llm.callCount == 6)
        guard case let .failed(message, diagnostics) = coordinator.phase else {
            Issue.record("Expected failed phase, got \(coordinator.phase)")
            return
        }
        #expect(message.contains("5 次"))
        #expect(diagnostics.first?.gate == "Gate2")
    }

    @Test("Cancelling in-flight shaping cancels LLM Task and discards Rust session")
    @MainActor
    func testStepLoopTaskCancellation() async throws {
        let tracker = StepLoopTrackingEngine()
        let service = HolmEngineService(client: tracker)
        let llm = StubLlmClient(responses: ["{\"ops\":[]}"], delay: .seconds(5))
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)

        let task = coordinator.startShaping(
            islandId: nil,
            targetIrNodeId: nil,
            instruction: "新建读书笔记岛"
        )

        // Wait deterministically until the LLM request is actually in-flight (with generous timeout for parallel test load)
        let deadline = ContinuousClock.now + .seconds(3)
        while ContinuousClock.now < deadline {
            let calls = await llm.callCount
            if coordinator.isRunning && calls >= 1 {
                break
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(coordinator.isRunning)
        #expect(await llm.callCount >= 1)

        await coordinator.discardOrCancel()
        await task.value

        #expect(coordinator.phase == .idle)
        let discarded = await tracker.discardedSessionIds
        #expect(discarded.count == 1)
    }

    @Test("Single-shot injectMemoriesForNextRequest resets after beginShape and on discardOrCancel")
    @MainActor
    func injectMemoriesResetsAfterSingleShotAndDiscard() async {
        let engine = HolmEngineService(client: PreviewMockEngineClient())
        let llm = StubLlmClient(responses: ["{}"], delay: .milliseconds(250))
        let coordinator = ShaperCoordinator(engine: engine, llmClient: llm)

        coordinator.injectMemoriesForNextRequest = false
        let task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: nil,
            instruction: "降低每日上限"
        )
        await coordinator.discardOrCancel()
        await task.value
        #expect(coordinator.injectMemoriesForNextRequest == true)
        #expect(coordinator.previewTargetIrNodeId == nil)

        coordinator.injectMemoriesForNextRequest = false
        coordinator.resetToIdle()
        #expect(coordinator.injectMemoriesForNextRequest == true)
        #expect(coordinator.previewTargetIrNodeId == nil)
    }

    @Test("Discarding a Ghost preview preserves the user prompt draft for quick re-shaping")
    @MainActor
    func discardPreviewPreservesPromptDraft() async throws {
        let engine = HolmEngineService(client: PreviewMockEngineClient())
        let coordinator = ShaperCoordinator(engine: engine, llmClient: StubLlmClient(responses: ["{}"]))
        let scopeKey = "__create__#__root__"
        let prompt = "做一个读书笔记岛，记录书名、页数和评分"
        coordinator.setDraftText(prompt, for: scopeKey)

        await coordinator.startShaping(islandId: nil, targetIrNodeId: nil, instruction: prompt).value
        #expect(coordinator.isPreviewReady)

        await coordinator.discardOrCancel()
        #expect(coordinator.phase == .idle)
        #expect(coordinator.draftText(for: scopeKey) == prompt)

        // Even if the draft field had been cleared, discarding restores the last submitted instruction.
        coordinator.clearDraftText(for: scopeKey)
        await coordinator.startShaping(islandId: nil, targetIrNodeId: nil, instruction: prompt).value
        #expect(coordinator.isPreviewReady)
        await coordinator.discardOrCancel()
        #expect(coordinator.draftText(for: scopeKey) == prompt)
    }
}
