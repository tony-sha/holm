import Foundation
import Testing
@testable import HolmKit

private actor RefineStubLlmClient: LlmCompleting {
    private var responses: [String]
    private(set) var receivedPrompts: [String] = []
    private let delay: Duration?

    init(responses: [String], delay: Duration? = nil) {
        self.responses = responses
        self.delay = delay
    }

    func complete(system: String, user: String) async throws -> String {
        receivedPrompts.append(user)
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

@Suite("Shaper Multi-Round Refinement & 0-Key Demo Tests")
struct ShaperRefinementDemoTests {
    private static let fixedNowMs: Int64 = 1_800_000_000_000
    private static let tzOffsetSecs: Int32 = 8 * 3600

    @Test("Multi-round refinement advances round/history and commits a single RevisionRow")
    @MainActor
    func testMultiRoundRefinementAndSingleCommit() async throws {
        let tracker = StepLoopTrackingEngine()
        let service = HolmEngineService(client: tracker)
        let llm = RefineStubLlmClient(responses: [
            "{\"ops\":[]}",
            "{\"ops\":[]}",
            "{\"ops\":[]}",
        ])
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)

        let round0Task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: nil,
            instruction: "添加 250mg 阈值"
        )
        await round0Task.value
        #expect(coordinator.isPreviewReady)
        #expect(coordinator.refinementRound == 0)
        #expect(coordinator.instructionHistory == ["添加 250mg 阈值"])

        let round1Task = coordinator.refineShaping(instruction: "把趋势图改成折线图")
        await round1Task.value
        #expect(coordinator.isPreviewReady)
        #expect(coordinator.refinementRound == 1)
        #expect(coordinator.instructionHistory == ["添加 250mg 阈值", "把趋势图改成折线图"])
        #expect(coordinator.canRestorePreviousPreview == false)

        let round2Task = coordinator.refineShaping(instruction: "高亮今日累计卡片")
        await round2Task.value
        #expect(coordinator.isPreviewReady)
        #expect(coordinator.refinementRound == 2)
        #expect(coordinator.instructionHistory == ["添加 250mg 阈值", "把趋势图改成折线图", "高亮今日累计卡片"])

        let revisionsBeforeCommit = try await service.listRevisions(islandId: "caffeine_tracker")
        let rev = try await coordinator.applyPreview()
        #expect(rev.schemaRev == 3)
        let revisionsAfterCommit = try await service.listRevisions(islandId: "caffeine_tracker")
        #expect(revisionsAfterCommit.count == revisionsBeforeCommit.count + 1)
        #expect(coordinator.refinementRound == 0)
        #expect(coordinator.instructionHistory.isEmpty)
    }

    @Test("Cancelling in-flight refinement calls cancelRefine (not discardShape) and restores prior preview")
    @MainActor
    func testCancelRefinementPreservesRound1Preview() async throws {
        let tracker = StepLoopTrackingEngine()
        let service = HolmEngineService(client: tracker)
        let llm = RefineStubLlmClient(responses: [
            "{\"ops\":[]}",
            "{\"ops\":[]}",
        ], delay: .milliseconds(200))
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)

        let round0Task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: nil,
            instruction: "第一轮预览"
        )
        await round0Task.value
        guard case let .preview(sessionId, round0Summary, _, _) = coordinator.phase else {
            Issue.record("Expected round 0 preview")
            return
        }

        let refineTask = coordinator.refineShaping(instruction: "第二轮将被取消")
        try await Task.sleep(for: .milliseconds(30))
        #expect(coordinator.isRunning)
        #expect(coordinator.canRestorePreviousPreview)

        await coordinator.discardOrCancel()
        await refineTask.value

        #expect(await tracker.discardedSessionIds.isEmpty)
        #expect(await tracker.cancelledRefineSessionIds == [sessionId])
        #expect(coordinator.refinementRound == 0)
        #expect(coordinator.canRestorePreviousPreview == false)
        if case let .preview(restoredId, restoredSummary, _, _) = coordinator.phase {
            #expect(restoredId == sessionId)
            #expect(restoredSummary == round0Summary)
        } else {
            Issue.record("Expected restored round 0 preview, got \(coordinator.phase)")
        }

        let committed = try await coordinator.applyPreview()
        #expect(committed.schemaRev == 3)
    }

    @Test("Failed refinement keeps round-1 session alive and restorePreviousPreview recovers cleanly")
    @MainActor
    func testFailedRefinementAllowsRestorePreviousPreview() async throws {
        let tracker = StepLoopTrackingEngine()
        let service = HolmEngineService(client: tracker)
        let llm = RefineStubLlmClient(responses: [
            "{\"ops\":[]}",
            // 1 initial attempt + 5 self-heal retries (MAX_SHAPE_ATTEMPTS = 6) per refinement round.
            "INVALID_PATCH",
            "INVALID_PATCH",
            "INVALID_PATCH",
            "INVALID_PATCH",
            "INVALID_PATCH",
            "INVALID_PATCH",
        ])
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)

        let round0Task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: nil,
            instruction: "第一轮有效方案"
        )
        await round0Task.value
        #expect(coordinator.isPreviewReady)

        let failedRefineTask = coordinator.refineShaping(instruction: "会失败的追问")
        await failedRefineTask.value

        guard case .failed = coordinator.phase else {
            Issue.record("Expected .failed phase after exhausting refinement retries")
            return
        }
        #expect(coordinator.canRestorePreviousPreview == true)
        #expect(await tracker.discardedSessionIds.isEmpty)

        coordinator.restorePreviousPreview()
        #expect(coordinator.isPreviewReady)
        #expect(coordinator.canRestorePreviousPreview == false)
        #expect(coordinator.instructionHistory == ["第一轮有效方案"])

        let rev = try await coordinator.applyPreview()
        #expect(rev.schemaRev == 3)
    }

    @Test("DemoScriptedLlmClient passes real Rust Gate 1~4 end-to-end and is idempotent on repeat runs")
    @MainActor
    func testDemoScriptedLlmClientRealRustPipelineAndIdempotency() async throws {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: client)

        // Dummy failing primary LLM proves Demo bypasses user BYOK key completely.
        let unconfiguredLlm = RefineStubLlmClient(responses: [])
        let coordinator = ShaperCoordinator(engine: service, llmClient: unconfiguredLlm)

        // First demo run: inserts chip_demo_espresso_shot, updates daily_limit_mg=250 & chart threshold
        let firstDemo = coordinator.startDemoShaping(
            islandId: "caffeine_tracker",
            simulatedDelay: .zero
        )
        await firstDemo.value

        guard case let .preview(_, _, _, previewArena) = coordinator.phase else {
            Issue.record("Expected demo round 1 to reach real Rust .preview, got \(coordinator.phase)")
            return
        }
        #expect(previewArena.nodes.contains { $0.irNodeId == "chip_demo_espresso_shot" })
        let chartNode = previewArena.nodes.first { $0.irNodeId == "chart_last_7_days" }
        if case let .chart(chartProps)? = chartNode?.kind {
            #expect(chartProps.thresholdLine?.value == 250.0)
        } else {
            Issue.record("Expected chart_last_7_days node in demo preview")
        }

        let rev2 = try await coordinator.applyPreview()
        let revsAfterFirst = try await service.listRevisions(islandId: "caffeine_tracker")
        #expect(revsAfterFirst.count == 2)
        #expect(revsAfterFirst.first?.revId == rev2.revId)
        #expect(revsAfterFirst.first?.isHead == true)

        // Second demo run on the already-modified island: must idempotently use ui.replace_node and pass Gates 1~4!
        let secondDemo = coordinator.startDemoShaping(
            islandId: "caffeine_tracker",
            simulatedDelay: .zero
        )
        await secondDemo.value

        guard case let .preview(_, _, _, secondPreviewArena) = coordinator.phase else {
            Issue.record("Expected repeated demo run to remain idempotent and reach .preview, got \(coordinator.phase)")
            return
        }
        #expect(secondPreviewArena.nodes.filter { $0.irNodeId == "chip_demo_espresso_shot" }.count == 1)
        let rev3 = try await coordinator.applyPreview()
        #expect(rev3.revId != rev2.revId)
        let revsAfterSecond = try await service.listRevisions(islandId: "caffeine_tracker")
        #expect(revsAfterSecond.count == 3)

        // Time Machine rollback back to v1 works losslessly and restores 400mg threshold
        let v1 = try #require(revsAfterSecond.last)
        let rolledBack = try await service.rollbackToRevision(islandId: "caffeine_tracker", revId: v1.revId)
        #expect(rolledBack.isHead == true)
        let revsAfterRollback = try await service.listRevisions(islandId: "caffeine_tracker")
        #expect(revsAfterRollback.count == 4)

        let postRollbackArena = try await service.loadIslandSnapshot(
            islandId: "caffeine_tracker",
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(!postRollbackArena.nodes.contains { $0.irNodeId == "chip_demo_espresso_shot" })
        if case let .chart(restoredChart)? = (postRollbackArena.nodes.first { $0.irNodeId == "chart_last_7_days" })?.kind {
            #expect(restoredChart.thresholdLine?.value == 400.0)
        } else {
            Issue.record("Expected restored chart_last_7_days after rollback")
        }

        // Mock engine supports 2-round Demo follow-up (bar -> line) seamlessly
        let mockService = HolmEngineService(client: PreviewMockEngineClient())
        let mockCoord = ShaperCoordinator(engine: mockService, llmClient: unconfiguredLlm)
        let mockDemo1 = mockCoord.startDemoShaping(islandId: "caffeine_tracker", simulatedDelay: .zero)
        await mockDemo1.value
        #expect(mockCoord.isDemoMode)
        #expect(mockCoord.isPreviewReady)

        let mockDemo2 = mockCoord.refineShaping(instruction: "把近 7 日柱状图改成折线图")
        await mockDemo2.value
        #expect(mockCoord.refinementRound == 1)
        #expect(mockCoord.instructionHistory.count == 2)
    }
}
