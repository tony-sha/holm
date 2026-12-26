import XCTest

@testable import HolmKit

// Item115 (C-LEAK-01 / B-ABANDON-RESIDUE-01): unsent composer drafts must be
// isolated per island context. Clear-on-switch semantics are the agreed
// product behavior for this fix: switching islands, entering/leaving Today
// Space, starting a new conversation and abandoning a create-island preview
// all drop the current unsent text and pending media. Sent history is never
// deleted and is restored for the target context.
@MainActor
final class Item115DraftIslandIsolationTests: XCTestCase {

    /// The exact marker text from QA C-LEAK-01.
    private let leakedDraftText = "DRAFTREAL7f3a9"

    private func makeController() -> (AgentTalkController, ScriptedToolEngine) {
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: MockAgentTransport())
        return (AgentTalkController(session: session, engine: engine), engine)
    }

    /// Valid 1x1 transparent PNG; AgentImageResizer accepts it synchronously.
    private func tinyPNGData() -> Data {
        let base64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
        return Data(base64Encoded: base64)!
    }

    private func assertComposerEmpty(_ controller: AgentTalkController, _ message: String = "", file: StaticString = #filePath, line: UInt = #line) {
        let suffix = message.isEmpty ? "" : " — \(message)"
        XCTAssertTrue(controller.inputText.isEmpty, "draft text must be cleared\(suffix)", file: file, line: line)
        XCTAssertNil(controller.pendingImage, "pending image must be cleared\(suffix)", file: file, line: line)
        XCTAssertNil(controller.pendingAttachmentId, "pending attachment id must be cleared\(suffix)", file: file, line: line)
        XCTAssertFalse(controller.hasPendingAttachment, "no pending attachment may remain\(suffix)", file: file, line: line)
    }

    // MARK: - C-LEAK-01: island switch isolation

    func testDraftTextAndImageDoNotLeakAcrossIslandSwitch() async throws {
        let (controller, _) = makeController()
        await controller.switchIsland("handoff_island")

        controller.inputText = leakedDraftText
        controller.attachImageData(tinyPNGData())
        XCTAssertEqual(controller.inputText, leakedDraftText)
        XCTAssertNotNil(controller.pendingImage)
        XCTAssertTrue(controller.hasPendingAttachment)

        // QA path: typed in 交接岛, switched to 生活试验台.
        await controller.switchIsland("life_lab_island")

        XCTAssertEqual(controller.activeIslandId, "life_lab_island")
        assertComposerEmpty(controller)
    }

    func testSwitchingBackDoesNotResurrectClearedDraft() async throws {
        let (controller, _) = makeController()
        await controller.switchIsland("handoff_island")
        controller.inputText = leakedDraftText
        controller.attachImageData(tinyPNGData())

        await controller.switchIsland("life_lab_island")
        assertComposerEmpty(controller)

        // Clear-on-switch semantics: returning to the handoff island starts a
        // clean composer rather than restoring the unsent draft.
        await controller.switchIsland("handoff_island")
        XCTAssertEqual(controller.activeIslandId, "handoff_island")
        assertComposerEmpty(controller)
    }

    func testSameIslandSwitchIsNoOpAndPreservesDraft() async throws {
        let (controller, _) = makeController()
        await controller.switchIsland("handoff_island")
        controller.inputText = leakedDraftText

        // Refresh / repeated selection of the same context must not wipe input.
        await controller.switchIsland("handoff_island")
        XCTAssertEqual(controller.inputText, leakedDraftText)
    }

    func testSwitchToNilGlobalContextClearsDraft() async throws {
        let (controller, _) = makeController()
        await controller.switchIsland("handoff_island")
        controller.inputText = leakedDraftText
        controller.attachImageData(tinyPNGData())

        await controller.switchIsland(nil)
        XCTAssertNil(controller.activeIslandId)
        assertComposerEmpty(controller)
    }

    // MARK: - Today Space nil-context isolation

    func testEnterTodaySpaceClearsIslandDraftAndLeaveClearsGlobalDraft() async throws {
        let (controller, _) = makeController()
        await controller.switchIsland("handoff_island")
        controller.inputText = leakedDraftText
        controller.attachImageData(tinyPNGData())

        let returnId = await controller.enterTodaySpaceContext()
        XCTAssertEqual(returnId, "handoff_island")
        XCTAssertNil(controller.activeIslandId)
        assertComposerEmpty(controller, "entering Today Space must isolate the draft")

        // A draft typed inside Today Space must not survive leaving either.
        controller.inputText = "today-space-only-note"
        await controller.leaveTodaySpaceContext()
        XCTAssertEqual(controller.activeIslandId, "handoff_island")
        assertComposerEmpty(controller, "leaving Today Space must clear the global-context draft")
    }

    // MARK: - B-ABANDON-RESIDUE-01: new conversation / abandon

    func testStartNewConversationClearsTextAndPendingMedia() async throws {
        let (controller, _) = makeController()
        await controller.switchIsland("reading_island")
        controller.inputText = "做一个读书打卡小岛，记录书名页数和评分，"
        controller.attachImageData(tinyPNGData())
        XCTAssertTrue(controller.hasPendingAttachment)

        await controller.startNewConversation(for: "reading_island")

        assertComposerEmpty(controller)
        XCTAssertTrue(controller.transcript.isEmpty, "new conversation presents an empty transcript")
    }

    func testDiscardActivePreviewClearsDraftTextAndMedia() async throws {
        let (controller, _) = makeController()
        await controller.switchIsland(nil)
        controller.activePreviewProposal = AgentPreviewProposal(
            previewId: "item115-create-preview",
            toolName: "create_island",
            kind: .createIsland,
            islandId: nil,
            summary: "做一个读书打卡小岛",
            payloadJson: "{\"island_id\":\"reading_island\"}"
        )
        controller.inputText = "做一个读书打卡小岛，记录书名页数和评分，"
        controller.attachImageData(tinyPNGData())

        controller.discardActivePreview()

        XCTAssertNil(controller.activePreviewProposal)
        assertComposerEmpty(controller)
    }

    func testDiscardActivePreviewClearsStaleTranscriptStepsAndBanner() async throws {
        // Reproduce the B-ABANDON residue observed in QA trees through real
        // public flows: a failed tool run leaves bubbles + a failed step (the
        // "N 个步骤失败" process card), and an empty-token undo surfaces a banner.
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "q115", name: "query_records", argsJson: "{}")
            ]),
            AgentChatResponse(text: "稍后再试。"),
        ])
        let engine = ScriptedToolEngine { _, name, _, _ in
            AgentToolOutputModel(
                ok: false,
                toolName: name,
                sideEffect: .read,
                payloadJson: #"{"ok":false,"error":"模拟引擎故障"}"#,
                errorCode: "BOOM"
            )
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let controller = AgentTalkController(session: session, engine: engine)

        controller.submit(islandId: nil, explicitPrompt: "查一下读书记录")
        await waitUntil { !controller.isRunning }

        XCTAssertFalse(controller.transcript.isEmpty, "run must leave stale bubbles")
        XCTAssertFalse(controller.steps.isEmpty, "run must leave a process step")
        XCTAssertEqual(controller.steps.first?.phase, .failed)

        let bannerCard = AgentWriteActionCard(
            toolName: "delete_record",
            islandId: "reading_island",
            islandName: "读书打卡",
            entity: "record",
            recordId: "r1",
            summaryLabel: "删除",
            undoToken: ""
        )
        await controller.undoWriteAction(bannerCard)
        XCTAssertNotNil(controller.noticeBanner, "test setup must surface a banner")

        controller.activePreviewProposal = AgentPreviewProposal(
            previewId: "item115-create-preview-2",
            toolName: "create_island",
            kind: .createIsland,
            islandId: nil,
            summary: "做一个读书打卡小岛",
            payloadJson: "{\"island_id\":\"reading_island\"}"
        )
        controller.inputText = "做一个读书打卡小岛，记录书名页数和评分，"
        controller.attachImageData(tinyPNGData())

        controller.discardActivePreview()

        XCTAssertTrue(controller.transcript.isEmpty, "abandon must clear stale bubbles")
        XCTAssertTrue(controller.steps.isEmpty, "abandon must clear the failure step summary")
        XCTAssertNil(controller.noticeBanner, "abandon must clear the stale banner")
        XCTAssertNil(controller.activePreviewProposal)
        assertComposerEmpty(controller)
    }

    private func waitUntil(timeout: TimeInterval = 8, _ condition: @escaping () -> Bool) async {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() && Date() < deadline {
            try? await Task.sleep(nanoseconds: 20_000_000)
        }
        XCTAssertTrue(condition(), "condition not met before timeout")
    }

    func testClearComposerDraftRemovesTextImageAndAttachmentFlag() {
        let (controller, _) = makeController()
        controller.inputText = leakedDraftText
        controller.attachImageData(tinyPNGData())
        XCTAssertTrue(controller.hasPendingAttachment)

        controller.clearComposerDraft()

        assertComposerEmpty(controller)
    }

    // MARK: - Item115 P1: late async image/voice results are generation-bound

    func testP1SameGenerationLateImageStillAttaches() {
        let (controller, _) = makeController()
        let generationAtPick = controller.draftGeneration

        // Normal PhotosPicker transfer completing within the same context attaches.
        let accepted = controller.attachImageData(tinyPNGData(), generation: generationAtPick)

        XCTAssertTrue(accepted)
        XCTAssertNotNil(controller.pendingImage)
        XCTAssertTrue(controller.hasPendingAttachment)
    }

    func testP1StaleLateImageAfterIslandSwitchIsRejected() async throws {
        let (controller, _) = makeController()
        await controller.switchIsland("island_a")
        let generationOnA = controller.draftGeneration

        // A -> B switch while loadTransferable is still in flight.
        await controller.switchIsland("island_b")
        XCTAssertGreaterThan(controller.draftGeneration, generationOnA)

        // The slow transfer resolves after the switch and calls back with A's
        // generation: it must be discarded, not re-enter B's draft.
        let accepted = controller.attachImageData(tinyPNGData(), generation: generationOnA)

        XCTAssertFalse(accepted)
        assertComposerEmpty(controller)
    }

    func testP1StaleLateImageCannotBeSubmittedToNewIsland() async throws {
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "ok", toolCalls: [])
        ])
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: transport)
        let controller = AgentTalkController(session: session, engine: engine)

        await controller.switchIsland("island_a")
        let generationOnA = controller.draftGeneration
        await controller.switchIsland("island_b")

        let accepted = controller.attachImageData(tinyPNGData(), generation: generationOnA)
        XCTAssertFalse(accepted)

        controller.submit(islandId: "island_b", explicitPrompt: "看看这张图")
        await waitUntil { !controller.isRunning }

        let requests = await transport.capturedRequests
        let userMessages = requests.flatMap(\.messages).filter { $0.role == .user }
        let lastUser = try XCTUnwrap(userMessages.last)
        XCTAssertNil(lastUser.imageDataUrl, "A's late image must not be sent to B")
    }

    func testP1AfterResetOldGenerationRejectedButNewPickAttaches() {
        let (controller, _) = makeController()
        let oldGeneration = controller.draftGeneration

        // New chat / abandon within the same island bumps the generation.
        controller.clearComposerDraft()
        let newGeneration = controller.draftGeneration
        XCTAssertEqual(oldGeneration + 1, newGeneration)

        XCTAssertFalse(
            controller.attachImageData(tinyPNGData(), generation: oldGeneration),
        )
        XCTAssertNil(controller.pendingImage)

        // A fresh pick under the new generation attaches normally.
        XCTAssertTrue(
            controller.attachImageData(tinyPNGData(), generation: newGeneration),
        )
        XCTAssertNotNil(controller.pendingImage)
    }

    // MARK: - Sent history is preserved across the same switches that clear drafts

    func testSentHistorySurvivesIslandSwitchRoundTrip() async throws {
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: MockAgentTransport())
        let controller = AgentTalkController(session: session, engine: engine)

        await controller.switchIsland("handoff_island")
        let saved = try await engine.createAgentSession(
            islandId: "handoff_island",
            title: "交接岛历史",
            nowMs: 1_700_000_000_000
        )
        _ = try await engine.appendAgentMessage(
            sessionId: saved.sessionId,
            role: "user",
            contentText: "已经发送过的句子",
            toolCallsJson: nil,
            toolCallId: nil,
            toolName: nil,
            uiMetaJson: nil,
            nowMs: 1_700_000_000_001
        )
        _ = try await engine.appendAgentMessage(
            sessionId: saved.sessionId,
            role: "assistant",
            contentText: "已经收到的回复",
            toolCallsJson: nil,
            toolCallId: nil,
            toolName: nil,
            uiMetaJson: nil,
            nowMs: 1_700_000_000_002
        )

        // Unsent draft is cleared by the switches, but persisted messages return.
        controller.inputText = leakedDraftText
        await controller.switchIsland("life_lab_island")
        await controller.switchIsland("handoff_island")

        XCTAssertEqual(controller.transcript.map(\.text), ["已经发送过的句子", "已经收到的回复"])
        XCTAssertTrue(controller.inputText.isEmpty)
    }

    // MARK: - Item115 P2: detached post-submit attachment save is generation-bound

    func testP2DetachedSaveAfterSwitchDoesNotWriteBackAndBSendIsClean() async throws {
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "A ok", toolCalls: []),
            AgentChatResponse(text: "B ok", toolCalls: []),
        ])
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: transport)
        let controller = AgentTalkController(session: session, engine: engine)
        let gate = Item115SaveGate()
        // 64 lowercase hex chars so the id passes LocalMediaProcessor validation.
        let lateAId = String(repeating: "a", count: 64)
        await engine.setSaveMediaAttachmentHandler { _, _, _, _, _, _ in
            await gate.markEntered()
            await gate.waitForRelease()
            return MediaAttachmentMeta(
                attachmentId: lateAId,
                mimeType: "image/jpeg",
                byteSize: 1,
                thumbBytes: 1,
                width: 1,
                height: 1,
                relPath: "item115-a.jpg",
                thumbPath: "item115-a-thumb.jpg",
                createdAt: 1
            )
        }
        controller.attachmentsRootProvider = { "/tmp/item115-p2-apple-root" }

        await controller.switchIsland("island_a")
        controller.attachImageData(tinyPNGData())
        // Attachment id is not ready yet -> submit detaches the save task.
        controller.submit(islandId: "island_a", explicitPrompt: "A 岛图片")
        await gate.waitUntilEntered()

        // Switch lands while the save is blocked: clear + generation bump +
        // cancel of the retained detached handle.
        await controller.switchIsland("island_b")
        XCTAssertNil(controller.pendingAttachmentId)

        await gate.release()
        // The explicit A submit is still valid and runs to completion; its
        // completion also proves the guarded late writeback has executed.
        await waitUntil { !controller.isRunning }

        XCTAssertNil(
            controller.pendingAttachmentId,
            "late A save must never write the id into B's controller draft",
        )
        // The explicit A submit is valid and its run binds A's id to A.
        let slotAfterA = await session.activePendingAttachmentId
        XCTAssertEqual(slotAfterA, lateAId)
        let aCurrentSid = await session.currentSessionId
        let aSessionId = try XCTUnwrap(aCurrentSid)

        // B plain-text send must present no attachment and carry no image.
        controller.submit(islandId: "island_b", explicitPrompt: "B 岛纯文本")
        await waitUntil { !controller.isRunning }

        XCTAssertNil(controller.pendingAttachmentId)
        let bBubbles = controller.transcript.filter { $0.role == .user && $0.text == "B 岛纯文本" }
        XCTAssertEqual(bBubbles.count, 1)
        XCTAssertFalse(
            bBubbles.first?.hasAttachment ?? true,
            "B's plain-text bubble must not carry A's attachment",
        )

        let requests = await transport.capturedRequests
        let lastRequest = try XCTUnwrap(requests.last)
        let bUser = lastRequest.messages.filter { $0.role == .user }.last
        XCTAssertNotNil(bUser)
        XCTAssertNil(bUser?.imageDataUrl, "B's wire message must not carry A's image")

        // The shared session slot must not carry A's id into B's run.
        let slotAfterB = await session.activePendingAttachmentId
        XCTAssertNil(slotAfterB, "B's plain-text run must drop the cross-island stale slot")

        // Persisted metadata is island-clean too: A keeps its id, B never sees it.
        let bCurrentSid = await session.currentSessionId
        let bSessionId = try XCTUnwrap(bCurrentSid)
        let aMessages = try await engine.listAgentMessages(sessionId: aSessionId)
        let aUserMeta = aMessages.first {
            $0.role == "user" && $0.contentText == "A 岛图片"
        }?.uiMetaJson
        XCTAssertTrue(
            aUserMeta?.contains(lateAId) ?? false,
            "A's own persisted user message keeps its attachment id",
        )
        let bMessages = try await engine.listAgentMessages(sessionId: bSessionId)
        let bUserMeta = bMessages.first {
            $0.role == "user" && $0.contentText == "B 岛纯文本"
        }?.uiMetaJson
        XCTAssertFalse(
            bUserMeta?.contains(lateAId) ?? false,
            "B's persisted ui_meta_json must not reference A's attachment id",
        )
    }

    func testP2SameGenerationDetachedSaveStillAttachesAndSends() async throws {
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "ok", toolCalls: [])
        ])
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: transport)
        let controller = AgentTalkController(session: session, engine: engine)
        let gate = Item115SaveGate()
        let savedId = String(repeating: "b", count: 64)
        await engine.setSaveMediaAttachmentHandler { _, _, _, _, _, _ in
            await gate.markEntered()
            await gate.waitForRelease()
            return MediaAttachmentMeta(
                attachmentId: savedId,
                mimeType: "image/jpeg",
                byteSize: 1,
                thumbBytes: 1,
                width: 1,
                height: 1,
                relPath: "item115-b.jpg",
                thumbPath: "item115-b-thumb.jpg",
                createdAt: 1
            )
        }
        controller.attachmentsRootProvider = { "/tmp/item115-p2-apple-root" }

        await controller.switchIsland("island_a")
        controller.attachImageData(tinyPNGData())
        controller.submit(islandId: "island_a", explicitPrompt: "A 岛图片同代际")
        await gate.waitUntilEntered()

        // No switch / reset: the same-generation send-before-id-ready path must
        // keep its original behavior.
        await gate.release()
        await waitUntil { !controller.isRunning }

        XCTAssertEqual(controller.pendingAttachmentId, savedId)
        let userBubbles = controller.transcript.filter { $0.role == .user }
        XCTAssertTrue(userBubbles.first?.hasAttachment ?? false, "same-gen A bubble keeps attachment")
        let requests = await transport.capturedRequests
        let lastUser = try XCTUnwrap(requests.last?.messages.filter { $0.role == .user }.last)
        XCTAssertNotNil(lastUser.imageDataUrl, "same-gen send carries the inline image")
        let sameGenSlot = await session.activePendingAttachmentId
        XCTAssertEqual(sameGenSlot, savedId)
    }
}

/// Deterministic gate for scripted media saves: the handler blocks until the
/// test has arranged the switch/reset, then releases it.
private actor Item115SaveGate {
    private var enteredContinuation: CheckedContinuation<Void, Never>?
    private var releaseContinuation: CheckedContinuation<Void, Never>?
    private var entered = false
    private var released = false

    func markEntered() {
        entered = true
        enteredContinuation?.resume()
        enteredContinuation = nil
    }

    func waitUntilEntered() async {
        if entered { return }
        await withCheckedContinuation { enteredContinuation = $0 }
    }

    func waitForRelease() async {
        if released { return }
        await withCheckedContinuation { releaseContinuation = $0 }
    }

    func release() {
        released = true
        releaseContinuation?.resume()
        releaseContinuation = nil
    }
}
