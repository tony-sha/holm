import CoreGraphics
import Foundation
import ImageIO
import Synchronization
import UniformTypeIdentifiers
import XCTest

@testable import HolmKit

// MARK: - Deterministic Test Doubles

private final class AgentTestURLProtocol: URLProtocol {
    nonisolated(unsafe) static var handler: (@Sendable (URLRequest) throws -> (HTTPURLResponse, Data))?
    private static let lock = NSLock()

    static func setHandler(_ newHandler: (@Sendable (URLRequest) throws -> (HTTPURLResponse, Data))?) {
        lock.lock()
        defer { lock.unlock() }
        handler = newHandler
    }

    static func currentHandler() -> (@Sendable (URLRequest) throws -> (HTTPURLResponse, Data))? {
        lock.lock()
        defer { lock.unlock() }
        return handler
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let handler = Self.currentHandler() else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        do {
            let (response, data) = try handler(request)
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}

private struct InMemorySecretStore: SecretStore {
    let secrets: [String: String]
    func saveSecret(_ value: String, for account: String) throws {}
    func loadSecret(for account: String) throws -> String? { secrets[account] }
    func deleteSecret(for account: String) throws {}
}

actor MockAgentTransport: AgentTransporting {
    nonisolated let isConfigured: Bool
    nonisolated let supportsVision: Bool
    nonisolated let forceJsonProtocol: Bool

    private var script: [@Sendable (AgentChatRequestParams, Int) async throws -> AgentChatResponse]
    private var callIndex = 0
    private(set) var capturedRequests: [AgentChatRequestParams] = []
    var onSend: (@Sendable (Int) async -> Void)?

    init(
        isConfigured: Bool = true,
        supportsVision: Bool = true,
        forceJsonProtocol: Bool = false,
        responses: [AgentChatResponse] = [],
        script: [@Sendable (AgentChatRequestParams, Int) async throws -> AgentChatResponse]? = nil
    ) {
        self.isConfigured = isConfigured
        self.supportsVision = supportsVision
        self.forceJsonProtocol = forceJsonProtocol
        if let script {
            self.script = script
        } else {
            self.script = responses.map { resp in
                { _, _ in resp }
            }
        }
    }

    func setOnSend(_ hook: (@Sendable (Int) async -> Void)?) {
        self.onSend = hook
    }

    func send(
        request: AgentChatRequestParams,
        onTextDelta: @escaping @Sendable (String) async -> Void
    ) async throws -> AgentChatResponse {
        capturedRequests.append(request)
        let idx = callIndex
        callIndex += 1
        if let onSend {
            await onSend(idx)
        }
        try Task.checkCancellation()
        guard idx < script.count else {
            return AgentChatResponse(text: "done", toolCalls: [])
        }
        let resp = try await script[idx](request, idx)
        if !resp.text.isEmpty {
            await onTextDelta(resp.text)
        }
        return resp
    }
}

actor ScriptedToolEngine: HolmEngineClient, HolmAgentTurnContextAwareDispatching {
    private let delegate = PreviewMockEngineClient()
    private var toolHandler: @Sendable (AgentToolContextModel, String, String, Int) async throws -> AgentToolOutputModel
    private(set) var toolInvocations: [(name: String, argsJson: String, ctx: AgentToolContextModel)] = []
    private(set) var turnInvocations: [(name: String, userTurnText: String?, userTurnHasImage: Bool)] = []

    // Smart form hooks
    var smartFormContextResponse: String = "{\"entity\":\"intake\",\"schema\":{}}"
    var smartFormValidateHandler: (@Sendable (String, String) async throws -> SmartFormFillResultModel)?
    var smartFormOfflineHandler: (@Sendable (String) async throws -> SmartFormFillResultModel)?
    private(set) var smartFormValidateInputs: [String] = []
    // Item115 P2: controllable local-media save for detached writeback tests.
    var saveMediaAttachmentHandler: (@Sendable (String, Data, Data, UInt32, UInt32, Int64) async throws -> MediaAttachmentMeta)?

    init(
        toolHandler: @escaping @Sendable (AgentToolContextModel, String, String, Int) async throws -> AgentToolOutputModel = { _, name, _, _ in
            AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read, payloadJson: "{\"ok\":true}")
        }
    ) {
        self.toolHandler = toolHandler
    }

    func setSmartFormHandlers(
        validate: (@Sendable (String, String) async throws -> SmartFormFillResultModel)? = nil,
        offline: (@Sendable (String) async throws -> SmartFormFillResultModel)? = nil
    ) {
        self.smartFormValidateHandler = validate
        self.smartFormOfflineHandler = offline
    }

    func dispatchAgentTool(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String
    ) async throws -> AgentToolOutputModel {
        let index = toolInvocations.count
        toolInvocations.append((toolName, argsJson, context))
        return try await toolHandler(context, toolName, argsJson, index)
    }

    func dispatchAgentTool(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String,
        userTurnText: String?,
        userTurnHasImage: Bool
    ) async throws -> AgentToolOutputModel {
        turnInvocations.append((toolName, userTurnText, userTurnHasImage))
        return try await dispatchAgentTool(context: context, toolName: toolName, argsJson: argsJson)
    }

    func createAgentSession(islandId: String?, title: String, nowMs: Int64) async throws -> AgentSessionModel {
        try await delegate.createAgentSession(islandId: islandId, title: title, nowMs: nowMs)
    }

    func getActiveAgentSession(islandId: String?) async throws -> AgentSessionModel? {
        try await delegate.getActiveAgentSession(islandId: islandId)
    }

    func listAgentSessions(islandId: String?, limit: UInt32) async throws -> [AgentSessionModel] {
        try await delegate.listAgentSessions(islandId: islandId, limit: limit)
    }

    func deleteAgentSession(sessionId: String) async throws -> Bool {
        try await delegate.deleteAgentSession(sessionId: sessionId)
    }

    func appendAgentMessage(
        sessionId: String,
        role: String,
        contentText: String,
        toolCallsJson: String?,
        toolCallId: String?,
        toolName: String?,
        uiMetaJson: String?,
        nowMs: Int64
    ) async throws -> AgentMessageModel {
        try await delegate.appendAgentMessage(
            sessionId: sessionId,
            role: role,
            contentText: contentText,
            toolCallsJson: toolCallsJson,
            toolCallId: toolCallId,
            toolName: toolName,
            uiMetaJson: uiMetaJson,
            nowMs: nowMs
        )
    }

    func listAgentMessages(sessionId: String) async throws -> [AgentMessageModel] {
        try await delegate.listAgentMessages(sessionId: sessionId)
    }

    func buildSmartFormPromptContext(
        islandId: String,
        entity: String,
        mode: SmartFormModeModel,
        userInput: String,
        currentValuesJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> String {
        smartFormContextResponse
    }

    func validateAndMergeSmartFormFill(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawModelJson: String
    ) async throws -> SmartFormFillResultModel {
        smartFormValidateInputs.append(rawModelJson)
        if let handler = smartFormValidateHandler {
            return try await handler(currentValuesJson, rawModelJson)
        }
        return SmartFormFillResultModel(
            resultJson: "{\"fields\":{},\"sources\":{},\"estimation_notes\":{},\"quick_adjustments\":[],\"diagnostics\":[],\"is_offline_fallback\":false}",
            diagnostics: [],
            isOfflineFallback: false
        )
    }

    func extractSmartFormOffline(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> SmartFormFillResultModel {
        if let handler = smartFormOfflineHandler {
            return try await handler(rawText)
        }
        return SmartFormFillResultModel(
            resultJson: "{\"fields\":{},\"sources\":{},\"estimation_notes\":{},\"quick_adjustments\":[],\"diagnostics\":[],\"is_offline_fallback\":true}",
            diagnostics: [],
            isOfflineFallback: true
        )
    }

    // Minimal forwarding for required protocol members
    func listIslands() async throws -> [IslandSummary] { try await delegate.listIslands() }
    func loadIslandSnapshot(islandId: String, viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ResolvedArena {
        try await delegate.loadIslandSnapshot(islandId: islandId, viewId: viewId, params: params, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }
    func loadMenuBarSnapshot(islandId: String, viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> MenuBarSnapshot {
        try await delegate.loadMenuBarSnapshot(islandId: islandId, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }
    func executeAction(islandId: String, actionId: String, args: [String: HolmValue], formDraft: [String: HolmValue], viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ActionOutcome {
        try await delegate.executeAction(islandId: islandId, actionId: actionId, args: args, formDraft: formDraft, viewId: viewId, params: params, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }
    func beginShape(islandId: String?, targetIrNodeId: String?, userInstruction: String) async throws -> ShapeStep {
        try await delegate.beginShape(islandId: islandId, targetIrNodeId: targetIrNodeId, userInstruction: userInstruction)
    }
    func refineShape(sessionId: String, followUpInstruction: String, targetIrNodeId: String?) async throws -> ShapeStep {
        try await delegate.refineShape(sessionId: sessionId, followUpInstruction: followUpInstruction, targetIrNodeId: targetIrNodeId)
    }
    func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep {
        try await delegate.stepShape(sessionId: sessionId, rawLlmOutput: rawLlmOutput)
    }
    func commitShape(sessionId: String) async throws -> RevisionInfo {
        try await delegate.commitShape(sessionId: sessionId)
    }
    func discardShape(sessionId: String) async throws { try await delegate.discardShape(sessionId: sessionId) }
    func cancelRefine(sessionId: String) async throws { try await delegate.cancelRefine(sessionId: sessionId) }
    func listRevisions(islandId: String) async throws -> [RevisionInfo] { try await delegate.listRevisions(islandId: islandId) }
    func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo { try await delegate.rollbackToRevision(islandId: islandId, revId: revId) }
    func exportIslandJson(islandId: String) async throws -> String { try await delegate.exportIslandJson(islandId: islandId) }
    func deleteIsland(islandId: String, nowMs: Int64) async throws { try await delegate.deleteIsland(islandId: islandId, nowMs: nowMs) }
    func reorderIslands(orderedIslandIds: [String]) async throws { try await delegate.reorderIslands(orderedIslandIds: orderedIslandIds) }
    func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws { try await delegate.deleteRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs) }
    func restoreBuiltInSeeds() async throws -> [String] { try await delegate.restoreBuiltInSeeds() }
    func restoreDeletedRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws { try await delegate.restoreDeletedRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs) }
    func classifyTalkIntent(islandId: String, rawInput: String, lockedMode: TalkMode?) async throws -> TalkIntentResult { try await delegate.classifyTalkIntent(islandId: islandId, rawInput: rawInput, lockedMode: lockedMode) }
    func answerLocalDataQuestion(islandId: String, rawQuestion: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> LocalQaAnswer { try await delegate.answerLocalDataQuestion(islandId: islandId, rawQuestion: rawQuestion, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs) }
    func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord { try await delegate.getMcpIslandPermission(islandId: islandId) }
    func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord] { try await delegate.listMcpIslandPermissions() }
    func setMcpIslandPermission(islandId: String, canRead: Bool, canWriteData: Bool, canShapeIsland: Bool, updatedAt: Int64, note: String?) async throws -> McpIslandPermissionRecord { try await delegate.setMcpIslandPermission(islandId: islandId, canRead: canRead, canWriteData: canWriteData, canShapeIsland: canShapeIsland, updatedAt: updatedAt, note: note) }
    func listMcpAuditLogs(islandId: String?, limit: UInt32) async throws -> [McpAuditLogRecord] { try await delegate.listMcpAuditLogs(islandId: islandId, limit: limit) }
    func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult { try await delegate.validateThemePackJson(rawJson: rawJson) }
    func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord { try await delegate.importThemePack(rawJson: rawJson, nowMs: nowMs) }
    func listThemePacks() async throws -> [StoredThemePackRecord] { try await delegate.listThemePacks() }
    func deleteThemePack(packId: String) async throws -> Bool { try await delegate.deleteThemePack(packId: packId) }
    func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] { try await delegate.listEvolutionFrames(islandId: islandId) }
    func extractDominantColor(rgba32x32: Data, defaultAccentHex: String, einkMode: Bool) async throws -> ExtractedPaletteRecord { try await delegate.extractDominantColor(rgba32x32: rgba32x32, defaultAccentHex: defaultAccentHex, einkMode: einkMode) }
    // Item115 P2: scripted media save (the protocol default throws coreFailure).
    func setSaveMediaAttachmentHandler(
        _ handler: (@Sendable (String, Data, Data, UInt32, UInt32, Int64) async throws -> MediaAttachmentMeta)?
    ) {
        saveMediaAttachmentHandler = handler
    }

    func saveMediaAttachment(
        attachmentsRoot: String,
        mainBytes: Data,
        thumbBytes: Data,
        width: UInt32,
        height: UInt32,
        nowMs: Int64
    ) async throws -> MediaAttachmentMeta {
        if let saveMediaAttachmentHandler {
            return try await saveMediaAttachmentHandler(attachmentsRoot, mainBytes, thumbBytes, width, height, nowMs)
        }
        throw HolmEngineError.coreFailure("ScriptedToolEngine: saveMediaAttachment not scripted")
    }
}

// MARK: - Tests

final class HolmAgentCoreTests: XCTestCase {
    private static func makeImageWithExif(width: Int, height: Int) -> Data {
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue
        let ctx = CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: colorSpace,
            bitmapInfo: bitmapInfo
        )!
        ctx.setFillColor(red: 0.25, green: 0.55, blue: 0.85, alpha: 1.0)
        ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
        ctx.setFillColor(red: 0.95, green: 0.45, blue: 0.2, alpha: 1.0)
        ctx.fill(CGRect(x: width / 4, y: height / 4, width: width / 2, height: height / 2))
        let cgImage = ctx.makeImage()!

        let out = NSMutableData()
        let dest = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil)!
        let meta: [CFString: Any] = [
            kCGImagePropertyExifDictionary: [
                kCGImagePropertyExifUserComment: "secret-gps-comment",
                kCGImagePropertyExifLensModel: "SecretLens 50mm",
            ],
            kCGImagePropertyGPSDictionary: [
                kCGImagePropertyGPSLatitude: 37.7749,
                kCGImagePropertyGPSLatitudeRef: "N",
                kCGImagePropertyGPSLongitude: 122.4194,
                kCGImagePropertyGPSLongitudeRef: "W",
            ],
            kCGImageDestinationLossyCompressionQuality: 0.9,
        ]
        CGImageDestinationAddImage(dest, cgImage, meta as CFDictionary)
        CGImageDestinationFinalize(dest)
        return out as Data
    }

    // 1. Infinite multi-turn loop (> 6 turns)
    func testInfiniteLoopRunsBeyondSixTurns() async throws {
        var responses: [AgentChatResponse] = []
        for idx in 0..<8 {
            responses.append(
                AgentChatResponse(
                    text: "",
                    toolCalls: [
                        AgentToolCall(id: "c_\(idx)", name: "query_records", argsJson: "{\"step\":\(idx)}"),
                    ]
                )
            )
        }
        responses.append(AgentChatResponse(text: "全部 8 步已完成。", toolCalls: []))

        let transport = MockAgentTransport(responses: responses)
        let engine = ScriptedToolEngine { _, name, args, idx in
            AgentToolOutputModel(
                ok: true,
                toolName: name,
                sideEffect: .read,
                payloadJson: "{\"ok\":true,\"step\":\(idx),\"args\":\(args)}"
            )
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let events = await session.runAndCollect(
            userText: "帮我检查并汇总 8 个维度",
            context: AgentRunContext(activeIslandId: "caffeine_tracker")
        )

        let toolEnds = events.compactMap { event -> String? in
            if case let .toolEnd(_, name, true, _, _, _) = event { return name }
            return nil
        }
        XCTAssertEqual(toolEnds.count, 8, "Loop must continue past the old 6-turn ceiling")
        guard case let .agentEnd(reason, finalText) = events.last else {
            return XCTFail("Expected agentEnd")
        }
        XCTAssertEqual(reason, .completed)
        XCTAssertEqual(finalText, "全部 8 步已完成。")
    }

    // 2. dry_run_preview empty-chart feedback self-healing
    func testDryRunPreviewSelfHealsEmptyChartWarning() async throws {
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(
                text: "",
                toolCalls: [AgentToolCall(id: "c1", name: "dry_run_preview", argsJson: "{\"filter\":\"拿铁\"}")]
            ),
            AgentChatResponse(
                text: "",
                toolCalls: [AgentToolCall(id: "c2", name: "patch_island", argsJson: "{\"ops\":[{\"filter\":\"latte\"}]}")]
            ),
            AgentChatResponse(text: "已修正筛选条件，预览已准备好。", toolCalls: []),
        ])
        let engine = ScriptedToolEngine { _, name, args, _ in
            if name == "dry_run_preview" && args.contains("拿铁") {
                return AgentToolOutputModel(
                    ok: false,
                    toolName: name,
                    sideEffect: .read,
                    payloadJson: "{\"enum_filter_mismatches\":[\"拿铁->latte\"],\"empty_data_warnings\":[\"chart_1\"]}",
                    errorCode: "DRY_RUN_EMPTY"
                )
            }
            return AgentToolOutputModel(
                ok: true,
                toolName: name,
                sideEffect: .sandboxPreview,
                payloadJson: "{\"preview_id\":\"pv_42\",\"summary\":\"已修复图表筛选\"}",
                previewId: "pv_42"
            )
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let events = await session.runAndCollect(
            userText: "给咖啡岛加个拿铁趋势图",
            context: AgentRunContext(activeIslandId: "caffeine_tracker")
        )

        let previewEvents = events.compactMap { event -> AgentPreviewProposal? in
            if case let .previewReady(proposal) = event { return proposal }
            return nil
        }
        XCTAssertEqual(previewEvents.count, 1)
        XCTAssertEqual(previewEvents.first?.previewId, "pv_42")
        let reqs = await transport.capturedRequests
        XCTAssertEqual(reqs.count, 3)
        XCTAssertTrue(reqs[1].messages.last?.contentText.contains("enum_filter_mismatches") == true)
    }

    // 3. Steering injection before next turn
    func testSteeringInjectedBeforeNextTurn() async throws {
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(
                text: "",
                toolCalls: [AgentToolCall(id: "s1", name: "set_theme", argsJson: "{\"style\":\"retro_arcade\"}")]
            ),
            AgentChatResponse(
                text: "",
                toolCalls: [AgentToolCall(id: "s2", name: "set_theme", argsJson: "{\"style\":\"washi_journal\"}")]
            ),
            AgentChatResponse(text: "已切换为和纸手账主题。", toolCalls: []),
        ])
        let engine = ScriptedToolEngine { _, name, _, idx in
            AgentToolOutputModel(
                ok: true,
                toolName: name,
                sideEffect: .sandboxPreview,
                payloadJson: "{\"preview_id\":\"pv_\(idx)\",\"summary\":\"主题预览\"}",
                previewId: "pv_\(idx)"
            )
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        await transport.setOnSend { idx in
            if idx == 0 {
                await session.steer(text: "算了，换成和纸手账")
            }
        }

        let events = await session.runAndCollect(
            userText: "换成复古掌机主题",
            context: AgentRunContext(activeIslandId: "caffeine_tracker")
        )

        let requests = await transport.capturedRequests
        XCTAssertEqual(requests.count, 3)
        let secondTurnTexts = requests[1].messages.map(\.contentText)
        XCTAssertTrue(secondTurnTexts.contains("算了，换成和纸手账"))
        if case let .agentEnd(reason, text) = events.last {
            XCTAssertEqual(reason, .completed)
            XCTAssertEqual(text, "已切换为和纸手账主题。")
        } else {
            XCTFail("Expected completed agentEnd")
        }
    }

    // 4. Stop cancellation aborts in-flight transport
    func testStopCancelsInFlightRequest() async throws {
        let transport = MockAgentTransport(script: [
            { _, _ in
                try await Task.sleep(nanoseconds: 5_000_000_000)
                return AgentChatResponse(text: "should not finish")
            },
        ])
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: transport)

        let stream = await session.run(
            userText: "慢请求测试",
            context: AgentRunContext(activeIslandId: "caffeine_tracker")
        )

        let stopTask = Task {
            try? await Task.sleep(nanoseconds: 50_000_000)
            await session.stop()
        }

        var collected: [AgentEvent] = []
        for await event in stream {
            collected.append(event)
        }
        _ = await stopTask.value

        guard case .agentEnd(.cancelled, _) = collected.last else {
            return XCTFail("Expected .agentEnd(.cancelled), got \(String(describing: collected.last))")
        }
    }

    // 5. Stall circuit breaker (3x identical consecutive error)
    func testStallCircuitBreakerPausesAfterThreeIdenticalFailures() async throws {
        let responses = (0..<6).map { idx in
            AgentChatResponse(
                text: "",
                toolCalls: [AgentToolCall(id: "e_\(idx)", name: "patch_island", argsJson: "{\"ops\":[]}")]
            )
        }
        let transport = MockAgentTransport(responses: responses)
        let engine = ScriptedToolEngine { _, name, _, _ in
            AgentToolOutputModel(
                ok: false,
                toolName: name,
                sideEffect: .sandboxPreview,
                payloadJson: "{\"error\":\"invalid patch\"}",
                errorCode: "VALIDATION_FAILED"
            )
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let events = await session.runAndCollect(
            userText: "改坏结构",
            context: AgentRunContext(activeIslandId: "caffeine_tracker")
        )

        let invocations = await engine.toolInvocations
        XCTAssertEqual(invocations.count, 3)
        guard case let .agentEnd(.stalled(message), _) = events.last else {
            return XCTFail("Expected stalled ending, got \(String(describing: events.last))")
        }
        XCTAssertFalse(message.contains("stall"), "Must not expose jargon")
        XCTAssertFalse(message.contains("patch_island"), "Must not expose raw tool name")
    }

    // 6. maxTurns = 30 safety valve + continueFromTurnLimit
    func testMaxTurnsSafetyValve() async throws {
        let responses = (0..<35).map { idx in
            AgentChatResponse(
                text: "",
                toolCalls: [AgentToolCall(id: "m_\(idx)", name: "query_records", argsJson: "{\"page\":\(idx)}")]
            )
        }
        let transport = MockAgentTransport(responses: responses)
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: transport, maxTurns: 30)

        let events = await session.runAndCollect(
            userText: "翻很多页",
            context: AgentRunContext(activeIslandId: "caffeine_tracker")
        )
        guard case let .agentEnd(.maxTurnsReached(turns, _), _) = events.last else {
            return XCTFail("Expected maxTurnsReached, got \(String(describing: events.last))")
        }
        XCTAssertEqual(turns, 30)
    }

    // 7. 60% Context Compaction preserving tool_calls <-> tool pairing
    func testContextCompactionFoldsOldToolPayloadsAndPreservesPairing() {
        let bigPayload = "{\"ok\":true,\"count\":30,\"rows\":\"" + String(repeating: "x", count: 4000) + "\"}"
        var messages: [AgentChatMessage] = [
            AgentChatMessage(role: .user, contentText: "帮我查历史记录"),
            AgentChatMessage(
                role: .assistant,
                contentText: "",
                toolCalls: [AgentToolCall(id: "call_old", name: "query_records", argsJson: "{}")]
            ),
            AgentChatMessage(
                role: .tool,
                contentText: bigPayload,
                toolCallId: "call_old",
                toolName: "query_records"
            ),
        ]
        // Append 6 recent messages so the old pair sits before the protected tail.
        for i in 0..<3 {
            messages.append(AgentChatMessage(role: .assistant, contentText: "", toolCalls: [AgentToolCall(id: "r_\(i)", name: "list_islands", argsJson: "{}")]))
            messages.append(AgentChatMessage(role: .tool, contentText: "{\"ok\":true,\"i\":\(i)}", toolCallId: "r_\(i)", toolName: "list_islands"))
        }

        let result = AgentContextCompactor.compact(
            systemPrompt: "sys",
            messages: messages,
            contextWindowTokens: 1_200,
            keepRecentCount: 6
        )

        XCTAssertTrue(result.didCompact)
        XCTAssertGreaterThan(result.savedTokens, 0)
        XCTAssertEqual(result.messages.count, messages.count)
        // Old assistant tool_call & tool result remain strictly paired.
        XCTAssertEqual(result.messages[1].toolCalls.first?.id, "call_old")
        XCTAssertEqual(result.messages[2].role, .tool)
        XCTAssertEqual(result.messages[2].toolCallId, "call_old")
        XCTAssertTrue(result.messages[2].contentText.contains("\"compacted\":true"))
        XCTAssertLessThan(result.messages[2].contentText.count, 200)
    }

    // 8a. JSON Protocol fallback on HTTP 400 & side-effect replay guard
    func testJsonProtocolFallbackAndSideEffectReplayGuard() async throws {
        let transport = MockAgentTransport(script: [
            { req, _ in
                XCTAssertNotNil(req.toolsJson, "First attempt uses native tools[]")
                throw AgentTransportError(
                    httpStatus: 400,
                    rawBody: "{\"error\":\"tools parameter is not supported\"}",
                    mapped: LlmMappedError(
                        category: .badRequestOrUnsupportedModel,
                        httpStatus: 400,
                        title: "Bad Request",
                        message: "tools unsupported",
                        actionableHint: "",
                        retryable: false
                    )
                )
            },
            { req, _ in
                XCTAssertNil(req.toolsJson, "Fallback omits OpenAI tools[]")
                return AgentChatResponse(
                    text: "{\"action\":\"tool_call\",\"id\":\"w1\",\"tool\":\"add_record\",\"args\":{\"drink\":\"美式\"}}"
                )
            },
            { _, _ in
                return AgentChatResponse(
                    text: "{\"action\":\"final\",\"reply\":\"已记下美式。\"}"
                )
            },
        ])
        let engine = ScriptedToolEngine { _, name, _, _ in
            AgentToolOutputModel(
                ok: true,
                toolName: name,
                sideEffect: .writeUndoable,
                payloadJson: "{\"ok\":true,\"island_id\":\"caffeine_tracker\",\"routed_from_other_island\":true}",
                undoToken: "undo_1"
            )
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let events = await session.runAndCollect(
            userText: "喝了杯美式",
            context: AgentRunContext(activeIslandId: "habit_pulse")
        )

        let reqs = await transport.capturedRequests
        XCTAssertEqual(reqs.count, 3) // 1 failed native + 1 json tool_call + 1 json final
        XCTAssertNil(reqs[1].toolsJson)
        XCTAssertTrue(reqs[1].systemPrompt.contains("JSON Tool Protocol"))
        let undoEvents = events.compactMap { event -> AgentUndoNotice? in
            if case let .undoAvailable(notice) = event { return notice }
            return nil
        }
        XCTAssertEqual(undoEvents.count, 1)
        XCTAssertTrue(undoEvents.first?.routedFromOtherIsland == true)
        XCTAssertEqual(undoEvents.first?.expiresAfterSecs, 4.0)
    }

    // 8c. Side-effect replay prevention: duplicate write tool call in same turn is skipped
    func testJsonProtocolSkipsDuplicateWriteInSameTurn() async throws {
        let transport = MockAgentTransport(
            forceJsonProtocol: true,
            responses: [
                AgentChatResponse(
                    text: "{\"action\":\"tool_calls\",\"calls\":[{\"id\":\"w1\",\"tool\":\"add_record\",\"args\":{\"drink\":\"美式\"}},{\"id\":\"w2\",\"tool\":\"add_record\",\"args\":{\"drink\":\"美式\"}}]}"
                ),
                AgentChatResponse(text: "{\"action\":\"final\",\"reply\":\"已记下 1 次。\"}"),
            ]
        )
        let engine = ScriptedToolEngine { _, name, _, _ in
            AgentToolOutputModel(
                ok: true,
                toolName: name,
                sideEffect: .writeUndoable,
                payloadJson: "{\"ok\":true}",
                undoToken: "u_once"
            )
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let events = await session.runAndCollect(
            userText: "喝了杯美式",
            context: AgentRunContext(activeIslandId: "caffeine_tracker")
        )
        let invocations = await engine.toolInvocations
        XCTAssertEqual(invocations.count, 1, "Duplicate write tool call in the same turn must not replay")
        guard case .agentEnd(.completed, "已记下 1 次。") = events.last else {
            return XCTFail("Expected completed agentEnd")
        }
    }

    // 8b. HTTP 200 empty tool_calls containing JSON envelope & array cap <= 5
    func testJsonProtocolArrayCapAndFormatCorrection() {
        let manyCalls = (0..<7).map { idx in
            "{\"id\":\"j\(idx)\",\"tool\":\"list_islands\",\"args\":{}}"
        }.joined(separator: ",")
        let parsed = JsonProtocolCodec.parse("```json\n{\"action\":\"tool_calls\",\"calls\":[\(manyCalls)]}\n```")
        guard case let .toolCalls(calls) = parsed else {
            return XCTFail("Expected toolCalls")
        }
        XCTAssertEqual(calls.count, 5, "Must enforce max 5 concurrent JSON protocol calls")

        let invalid = JsonProtocolCodec.parse("{\"action\":\"tool_call\",\"args\":{}}")
        if case .invalid = invalid {
            // expected
        } else {
            XCTFail("Expected invalid parse result")
        }
    }

    // 9. Text-only model rejects image -> strips imageDataUrl, emits notice, preserves pending attachment
    func testTextOnlyModelImageRejectionDegradesGracefully() async throws {
        let attachmentId = String(repeating: "a", count: 64)
        let img = try AgentImageResizer.resize(rawData: Self.makeImageWithExif(width: 400, height: 300))

        let transport = MockAgentTransport(script: [
            { req, _ in
                if req.messages.contains(where: { $0.imageDataUrl != nil }) {
                    throw AgentTransportError(
                        httpStatus: 400,
                        rawBody: "{\"error\":\"model does not support image_url input\"}",
                        mapped: LlmMappedError(
                            category: .badRequestOrUnsupportedModel,
                            httpStatus: 400,
                            title: "Unsupported",
                            message: "image_url not supported",
                            actionableHint: "",
                            retryable: false
                        )
                    )
                }
                return AgentChatResponse(text: "已收到你的文字说明，保存时可挂载原图。")
            },
        ])
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: transport)
        let events = await session.runAndCollect(
            userText: "帮我记下这杯饮品",
            context: AgentRunContext(activeIslandId: "caffeine_tracker"),
            attachedImage: img,
            pendingAttachmentId: attachmentId
        )

        let reqs = await transport.capturedRequests
        XCTAssertEqual(reqs.count, 2)
        XCTAssertNotNil(reqs[0].messages.first?.imageDataUrl)
        XCTAssertNil(reqs[1].messages.first?.imageDataUrl)

        let pending = await session.activePendingAttachmentId
        XCTAssertEqual(pending, attachmentId, "Local pending attachment must be preserved")

        let notices = events.compactMap { event -> String? in
            if case let .notice(msg) = event { return msg }
            return nil
        }
        XCTAssertEqual(notices.count, 1)
        XCTAssertTrue(notices[0].contains("保留本地图片"))

        // Verify persisted ui_meta_json never stores raw image bytes or base64 data URLs.
        let sid = await session.currentSessionId!
        let persisted = try await engine.listAgentMessages(sessionId: sid)
        for msg in persisted {
            XCTAssertFalse(msg.uiMetaJson?.contains("data:image") == true)
            XCTAssertFalse(msg.uiMetaJson?.contains("base64,") == true)
        }
    }

    // 10. AgentImageResizer bounds & EXIF/GPS stripping
    func testAgentImageResizerBoundsAndStripsExifGps() throws {
        let raw = Self.makeImageWithExif(width: 2400, height: 1800)
        XCTAssertTrue(AgentImageResizer.containsSensitiveMetadata(in: raw), "Fixture must contain EXIF/GPS")

        let resized = try AgentImageResizer.resize(rawData: raw, includeVisionDataURL: true)
        XCTAssertLessThanOrEqual(max(resized.width, resized.height), AgentImageResizer.maxMainLongEdge)
        XCTAssertLessThanOrEqual(resized.mainJpegData.count, AgentImageResizer.maxMainImageBytes)
        XCTAssertLessThanOrEqual(resized.thumbJpegData.count, AgentImageResizer.maxThumbImageBytes)
        XCTAssertFalse(AgentImageResizer.containsSensitiveMetadata(in: resized.mainJpegData))
        XCTAssertFalse(AgentImageResizer.containsSensitiveMetadata(in: resized.thumbJpegData))
        XCTAssertTrue(resized.visionDataURL?.hasPrefix("data:image/jpeg;base64,") == true)
    }

    // 11. OnDeviceVoiceInput permission denial & unavailable fallback
    @MainActor
    func testOnDeviceVoiceInputPermissionDeniedAndUnavailable() async {
        let deniedVoice = OnDeviceVoiceInput(
            locale: Locale(identifier: "zh-CN"),
            environment: VoiceInputEnvironment(
                requestPermissions: { false },
                isOnDeviceAvailable: { _ in true }
            )
        )
        await deniedVoice.startListening()
        if case let .unavailable(reason) = deniedVoice.state {
            XCTAssertTrue(reason.contains("键盘"))
        } else {
            XCTFail("Expected .unavailable when permission denied")
        }

        let noPackVoice = OnDeviceVoiceInput(
            locale: Locale(identifier: "en-US"),
            environment: VoiceInputEnvironment(
                requestPermissions: { true },
                isOnDeviceAvailable: { _ in false }
            )
        )
        await noPackVoice.startListening()
        if case let .unavailable(reason) = noPackVoice.state {
            XCTAssertTrue(reason.lowercased().contains("typing"))
        } else {
            XCTFail("Expected .unavailable when on-device pack missing")
        }
    }

    // 12. Unconfigured / offline graceful fallback
    func testUnconfiguredModelFallsBackOfflineWithoutError() async {
        let transport = MockAgentTransport(isConfigured: false)
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: transport)
        let events = await session.runAndCollect(
            userText: "今天喝了多少咖啡",
            context: AgentRunContext(activeIslandId: "caffeine_tracker")
        )
        guard case .agentEnd(.offlineFallback, _) = events.last else {
            return XCTFail("Expected .offlineFallback, got \(String(describing: events.last))")
        }
    }

    // 13. SmartFormFill extracted/estimated/manual protection + 1x self-heal retry
    func testSmartFormFillSelfHealAndOfflineFallback() async throws {
        let badJson = "{\"fields\":{\"drink\":\"拿铁\",\"mg\":\"150mg\",\"category\":\"bad_enum\"}}"
        let healedJson = "{\"fields\":{\"drink\":\"拿铁\",\"mg\":150,\"category\":\"coffee\"},\"estimated\":[\"mg\"],\"notes\":{\"mg\":\"标准大杯拿铁估算\"},\"quick_adjustments\":[{\"field\":\"mg\",\"label\":\"中杯\",\"value\":95}]}"

        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: badJson),
            AgentChatResponse(text: healedJson),
        ])
        let engine = ScriptedToolEngine()
        await engine.setSmartFormHandlers(
            validate: { _, raw in
                if raw.contains("bad_enum") {
                    return SmartFormFillResultModel(
                        resultJson: "{\"fields\":{\"drink\":\"拿铁\"},\"sources\":{\"drink\":\"extracted\"},\"estimation_notes\":{},\"quick_adjustments\":[],\"diagnostics\":[\"invalid enum 'bad_enum'\"],\"is_offline_fallback\":false}",
                        diagnostics: ["invalid enum 'bad_enum'"],
                        isOfflineFallback: false
                    )
                }
                return SmartFormFillResultModel(
                    resultJson: "{\"fields\":{\"drink\":\"东方树叶\",\"mg\":150,\"category\":\"coffee\"},\"sources\":{\"drink\":\"manual\",\"mg\":\"estimated\",\"category\":\"extracted\"},\"estimation_notes\":{\"mg\":\"标准大杯估算\"},\"quick_adjustments\":[{\"field\":\"mg\",\"label\":\"中杯\",\"value\":95}],\"diagnostics\":[],\"is_offline_fallback\":false}",
                    diagnostics: [],
                    isOfflineFallback: false
                )
            }
        )

        let session = HolmAgentSession(engine: engine, transport: transport)
        let result = await session.smartFillForm(
            islandId: "caffeine_tracker",
            formViewId: "intake",
            prompt: "补全咖啡因含量",
            currentValues: ["drink": .text("东方树叶")],
            onlyEmptyFields: true
        )

        let validateCalls = await engine.smartFormValidateInputs
        XCTAssertEqual(validateCalls.count, 2, "Must perform exactly 1 self-heal retry")
        XCTAssertEqual(result.fields["drink"], .text("东方树叶"))
        XCTAssertEqual(result.sources["drink"], .manual)
        XCTAssertEqual(result.sources["mg"], .estimated)
        XCTAssertEqual(result.estimationNotes["mg"], "标准大杯估算")
        XCTAssertEqual(result.quickAdjustments.first?.label, "中杯")
        XCTAssertFalse(result.isOfflineFallback)

        // Offline fallback when unconfigured
        let offlineSession = HolmAgentSession(
            engine: engine,
            transport: MockAgentTransport(isConfigured: false)
        )
        let offlineRes = await offlineSession.smartFillForm(
            islandId: "caffeine_tracker",
            formViewId: "intake",
            prompt: "冰美式 120mg",
            currentValues: [:]
        )
        XCTAssertTrue(offlineRes.isOfflineFallback)
    }

    // 14. Zero raw tool names / technical jargon in human-facing status labels
    func testHumanStatusCopyNeverExposesToolNames() {
        let allTools = [
            "list_memories", "save_memory", "forget_memory",
            "list_todos", "create_todo", "complete_todo", "schedule_reminder",
            "list_islands", "get_island_schema", "query_records", "aggregate_records",
            "get_recent_activity", "add_record", "update_record", "delete_record",
            "propose_batch_mutation", "export_html", "sync_markdown",
            "set_theme", "apply_layout_tweak", "get_ir_guide", "patch_island",
            "create_island", "dry_run_preview", "list_revisions", "preview_rollback",
        ]
        for tool in allTools {
            for locale in ["zh-Hans", "en"] {
                let start = AgentStatusCopy.humanStatusLabel(for: tool, locale: locale)
                let endOk = AgentStatusCopy.humanCompletionLabel(for: tool, ok: true, locale: locale)
                XCTAssertFalse(start.isEmpty)
                XCTAssertFalse(endOk.isEmpty)
                XCTAssertFalse(start.contains(tool), "Status label leaked tool name \(tool): \(start)")
                XCTAssertFalse(start.contains("_"), "Status label leaked snake_case: \(start)")
                XCTAssertFalse(endOk.contains(tool), "Completion label leaked tool name \(tool): \(endOk)")
            }
        }
    }

    // 15. Live SQLite v7 persistence & SmartFormFill integration via LiveHolmEngineClient
    func testLiveEngineSessionPersistenceAndSmartFormIntegration() async throws {
        let live = try LiveHolmEngineClient.inMemory()
        _ = try await live.installBundledSeedsIfEmpty()

        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "你好，我已了解咖啡岛。"),
        ])
        let session = HolmAgentSession(engine: live, transport: transport)
        _ = await session.runAndCollect(
            userText: "嗨",
            context: AgentRunContext(activeIslandId: "caffeine_tracker")
        )
        guard let firstSessionId = await session.currentSessionId else {
            return XCTFail("Expected persisted session ID")
        }

        // Restoring on a new session instance recovers persisted messages.
        let restored = HolmAgentSession(engine: live, transport: transport)
        let (foundSession, foundMessages) = await restored.restoreSession(islandId: "caffeine_tracker")
        XCTAssertEqual(foundSession?.sessionId, firstSessionId)
        XCTAssertGreaterThanOrEqual(foundMessages.count, 2)

        // Starting a new session creates a distinct session without deleting the old one.
        let second = await restored.startNewSession(islandId: "caffeine_tracker", title: "新话题")
        XCTAssertNotNil(second)
        XCTAssertNotEqual(second?.sessionId, firstSessionId)
        let allSessions = try await live.listAgentSessions(islandId: "caffeine_tracker", limit: 10)
        XCTAssertEqual(allSessions.count, 2)

        // Real Rust SmartFormFill validation (with bundled caffeine_tracker entity "entry")
        let validJsonTransport = MockAgentTransport(responses: [
            AgentChatResponse(text: "{\"fields\":{\"drink_name\":\"拿铁\",\"caffeine_mg\":150},\"estimated\":[\"caffeine_mg\"],\"notes\":{\"caffeine_mg\":\"标准大杯拿铁估算\"}}"),
        ])
        let liveSmartSession = HolmAgentSession(engine: live, transport: validJsonTransport)
        let liveFill = await liveSmartSession.smartFillForm(
            islandId: "caffeine_tracker",
            formViewId: "entry",
            prompt: "喝了杯大杯拿铁",
            currentValues: [:]
        )
        XCTAssertFalse(liveFill.isOfflineFallback, "Configured transport must hit live Rust validation")

        let offlineOnly = HolmAgentSession(
            engine: live,
            transport: MockAgentTransport(isConfigured: false)
        )
        let offlineRes = await offlineOnly.smartFillForm(
            islandId: "caffeine_tracker",
            formViewId: "entry",
            prompt: "冰美式 120mg",
            currentValues: [:]
        )
        XCTAssertTrue(offlineRes.isOfflineFallback)
    }

    // 16. LiveAgentSseTransport OpenAI / Anthropic / Gemini SSE delta accumulation
    func testLiveAgentSseTransportStreamsToolCallDeltas() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [AgentTestURLProtocol.self]
        let mockSession = URLSession(configuration: config)

        let ssePayload = """
        data: {"choices":[{"delta":{"content":"正在查"},"finish_reason":null}]}

        data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_abc","function":{"name":"query_records","arguments":"{\\"island_id\\":"}}]},"finish_reason":null}]}

        data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\\"caffeine_tracker\\"}"}}]},"finish_reason":"tool_calls"}]}

        data: [DONE]

        """
        AgentTestURLProtocol.setHandler { req in
            let url = req.url ?? URL(string: "http://127.0.0.1:3425/v1/chat/completions")!
            let http = HTTPURLResponse(
                url: url,
                statusCode: 200,
                httpVersion: "HTTP/1.1",
                headerFields: ["Content-Type": "text/event-stream"]
            )!
            return (http, Data(ssePayload.utf8))
        }
        defer { AgentTestURLProtocol.setHandler(nil) }

        let snapshot = ActiveProfileSnapshotBox.Snapshot(
            profileId: "test",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            modelId: "gpt-4o-mini",
            requiresAPIKey: true,
            temperature: 0.2,
            secretAccount: "test_key"
        )
        let transport = LiveAgentSseTransport(
            snapshotProvider: { snapshot },
            secretStore: InMemorySecretStore(secrets: ["test_key": "sk-test"]),
            session: mockSession
        )

        final class DeltaBox: @unchecked Sendable {
            var chunks: [String] = []
        }
        let deltaBox = DeltaBox()
        let resp = try await transport.send(
            request: AgentChatRequestParams(
                systemPrompt: "sys",
                messages: [AgentChatMessage(role: .user, contentText: "hi")],
                stream: true
            ),
            onTextDelta: { delta in
                deltaBox.chunks.append(delta)
            }
        )

        XCTAssertEqual(deltaBox.chunks, ["正在查"])
        XCTAssertEqual(resp.text, "正在查")
        XCTAssertEqual(resp.toolCalls.count, 1)
        XCTAssertEqual(resp.toolCalls[0].id, "call_abc")
        XCTAssertEqual(resp.toolCalls[0].name, "query_records")
        XCTAssertEqual(resp.toolCalls[0].argsJson, "{\"island_id\":\"caffeine_tracker\"}")
    }

    func testToolCallDeltaAccumulatorHandlesAnthropicBlockIndexAfterTextBlock() {
        var acc = ToolCallDeltaAccumulator()
        // Preceding text block occupied index 0, so tool_use starts at index 1 (`idx_1:toolu_01`).
        acc.ingest([AgentToolCall(id: "idx_1:toolu_01", name: "set_theme", argsJson: "")])
        acc.ingest([AgentToolCall(id: "idx_1", name: "", argsJson: "{\"style\":\"retro_")])
        acc.ingest([AgentToolCall(id: "idx_1", name: "", argsJson: "arcade\"}")])
        let calls = acc.finalizedCalls()
        XCTAssertEqual(calls.count, 1)
        XCTAssertEqual(calls[0].id, "toolu_01")
        XCTAssertEqual(calls[0].name, "set_theme")
        XCTAssertEqual(calls[0].argsJson, "{\"style\":\"retro_arcade\"}")
    }

    // MARK: - v1.0.0 WS-2 Tests: Privacy Web Search, Ledger Guard & Decision Check-in Routines

    func testWebSearchSanitizerScrubsPrivateDataAndTruncates() {
        let hex64 = String(repeating: "a1b2c3d4", count: 8)
        let raw = "瑞幸生椰拿铁咖啡因\n\(hex64) user@example.com 13812345678 6222021234567890 sk-proj-secret1234567890"
        let clean = AgentWebSearchSanitizer.sanitize(raw)
        XCTAssertTrue(clean.contains("瑞幸生椰拿铁咖啡因"))
        XCTAssertFalse(clean.contains(hex64))
        XCTAssertFalse(clean.contains("user@example.com"))
        XCTAssertFalse(clean.contains("13812345678"))
        XCTAssertFalse(clean.contains("6222021234567890"))
        XCTAssertFalse(clean.contains("sk-proj-"))
        XCTAssertFalse(clean.contains("\n"))

        let veryLong = String(repeating: "咖啡因含量测试 ", count: 40)
        XCTAssertLessThanOrEqual(AgentWebSearchSanitizer.sanitize(veryLong).count, AgentWebSearchSanitizer.maxQueryCharacters)
    }

    func testWebSearchParsersHandleDuckDuckGoTavilyAndBrave() {
        let ddgHtml = """
        <html>
        <head><style>.x{color:red}</style><script>alert("xss")</script></head>
        <body>
          <div class="result">
            <a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.starbucks.com%2Fmenu">Starbucks Iced &amp; Hot Americano</a>
            <a class="result__snippet">A grande iced americano contains about <b>225 mg</b> of caffeine.</a>
          </div>
        </body>
        </html>
        """
        let htmlResults = AgentWebSearchClient.parseDuckDuckGoHtml(ddgHtml, maxResults: 5)
        XCTAssertEqual(htmlResults.count, 1)
        XCTAssertEqual(htmlResults[0].title, "Starbucks Iced & Hot Americano")
        XCTAssertEqual(htmlResults[0].url, "https://www.starbucks.com/menu")
        XCTAssertEqual(htmlResults[0].snippet, "A grande iced americano contains about 225 mg of caffeine.")
        XCTAssertEqual(htmlResults[0].sourceDomain, "starbucks.com")

        let instantJson = Data(#"{"Heading":"USD to CNY","AbstractText":"1 USD is approximately 7.25 CNY.","AbstractURL":"https://example.org/fx"}"#.utf8)
        let instantResults = AgentWebSearchClient.parseDuckDuckGoInstantAnswerJson(instantJson, maxResults: 3)
        XCTAssertEqual(instantResults.count, 1)
        XCTAssertEqual(instantResults[0].title, "USD to CNY")

        let tavilyJson = Data(#"{"results":[{"title":"Luckin Nutrition","url":"https://luckin.example.com/menu","content":"Coconut latte has ~110mg caffeine."}]}"#.utf8)
        let tavilyResults = AgentWebSearchClient.parseTavilyJson(tavilyJson, maxResults: 3)
        XCTAssertEqual(tavilyResults.count, 1)
        XCTAssertEqual(tavilyResults[0].sourceDomain, "luckin.example.com")

        let braveJson = Data(#"{"web":{"results":[{"title":"Matcha Caffeine","url":"https://tea.example.com/matcha","description":"A cup of matcha has ~70mg caffeine."}]}}"#.utf8)
        let braveResults = AgentWebSearchClient.parseBraveJson(braveJson, maxResults: 3)
        XCTAssertEqual(braveResults.count, 1)
        XCTAssertEqual(braveResults[0].snippet, "A cup of matcha has ~70mg caffeine.")
    }

    func testWebSearchDisabledAndOfflineSkipGracefully() async {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [AgentTestURLProtocol.self]
        let mockSession = URLSession(configuration: config)

        final class CounterBox: Sendable {
            let count = Mutex<Int>(0)
        }
        let counter = CounterBox()
        AgentTestURLProtocol.setHandler { _ in
            counter.count.withLock { $0 += 1 }
            throw URLError(.notConnectedToInternet)
        }
        defer { AgentTestURLProtocol.setHandler(nil) }

        // 1. Disabled switch: 0 network requests, clean disabled fallback.
        let disabledClient = AgentWebSearchClient(
            configProvider: { AgentWebSearchConfigSnapshot(isEnabled: false) },
            session: mockSession
        )
        let disabledResp = await disabledClient.search(query: "冰美式 咖啡因")
        XCTAssertFalse(disabledResp.ok)
        XCTAssertTrue(disabledResp.offline)
        XCTAssertEqual(disabledResp.provider, "disabled")
        XCTAssertEqual(counter.count.withLock { $0 }, 0, "Disabled toggle must send zero network requests")

        // 2. Enabled + offline error: gracefully degrades to { ok: false, offline: true }.
        let offlineClient = AgentWebSearchClient(
            configProvider: { AgentWebSearchConfigSnapshot(isEnabled: true, provider: .duckDuckGo) },
            session: mockSession
        )
        let offlineResp = await offlineClient.search(query: "美元汇率")
        XCTAssertFalse(offlineResp.ok)
        XCTAssertTrue(offlineResp.offline)
        XCTAssertTrue(offlineResp.results.isEmpty)
        XCTAssertGreaterThan(counter.count.withLock { $0 }, 0)
    }

    func testHolmAgentSessionWebSearchToolInjectionExecutionAndToggleOff() async {
        final class StubWebSearch: AgentWebSearching, Sendable {
            let isEnabled: Bool
            private let queries = Mutex<[String]>([])

            init(isEnabled: Bool) {
                self.isEnabled = isEnabled
            }

            func capturedQueries() -> [String] {
                queries.withLock { $0 }
            }

            func search(query: String, maxResults: Int) async -> AgentWebSearchResponse {
                let sanitized = AgentWebSearchSanitizer.sanitize(query)
                queries.withLock { $0.append(sanitized) }
                return AgentWebSearchResponse(
                    ok: true,
                    offline: false,
                    query: sanitized,
                    provider: "duckduckgo",
                    results: [
                        AgentWebSearchResult(
                            title: "Chagee Bo Ya Jue Xian",
                            url: "https://nutrition.example.com/chagee",
                            snippet: "Medium cup contains ~95mg caffeine and ~190 kcal."
                        ),
                    ]
                )
            }
        }

        XCTAssertEqual(AgentStatusCopy.humanStatusLabel(for: "web_search", locale: "zh-Hans"), "正在联网查一下…")
        XCTAssertEqual(AgentStatusCopy.humanStatusLabel(for: "web_search", locale: "en"), "Searching the web…")

        // A. Enabled: injects `web_search` schema, intercepts tool call client-side without touching Rust engine.
        let webSearch = StubWebSearch(isEnabled: true)
        let engine = ScriptedToolEngine()
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(
                text: "",
                toolCalls: [
                    AgentToolCall(
                        id: "ws_1",
                        name: "web_search",
                        argsJson: #"{"query":"霸王茶姬 伯牙绝弦 咖啡因 user@private.com","max_results":3}"#
                    ),
                ]
            ),
            AgentChatResponse(text: "中杯伯牙绝弦大约含 95mg 咖啡因。"),
        ])
        let session = HolmAgentSession(engine: engine, transport: transport, webSearchClient: webSearch)
        let events = await session.runAndCollect(
            userText: "霸王茶姬伯牙绝弦有多少咖啡因？",
            context: AgentRunContext(activeIslandId: "caffeine_tracker", locale: "zh-Hans")
        )

        let requests = await transport.capturedRequests
        XCTAssertEqual(requests.count, 2)
        XCTAssertTrue(requests[0].toolsJson?.contains("\"web_search\"") == true)
        let rustToolInvocations = await engine.toolInvocations
        XCTAssertTrue(rustToolInvocations.isEmpty, "web_search must execute on Apple client, never via Rust FFI")
        XCTAssertEqual(webSearch.capturedQueries(), ["霸王茶姬 伯牙绝弦 咖啡因"])
        XCTAssertTrue(events.contains {
            if case let .toolStart(_, name, label, _) = $0 {
                return name == "web_search" && label == "正在联网搜索「霸王茶姬 伯牙绝弦 咖啡因」…"
            }
            return false
        })

        // B. Disabled: web_search schema is NOT injected into LLM tool list.
        let disabledSearch = StubWebSearch(isEnabled: false)
        let transport2 = MockAgentTransport(responses: [AgentChatResponse(text: "基于已有知识回答。")])
        let session2 = HolmAgentSession(engine: engine, transport: transport2, webSearchClient: disabledSearch)
        _ = await session2.runAndCollect(
            userText: "现在美元汇率是多少？",
            context: AgentRunContext(activeIslandId: "daily_ledger", locale: "zh-Hans")
        )
        let requests2 = await transport2.capturedRequests
        XCTAssertFalse(requests2[0].toolsJson?.contains("\"web_search\"") == true)
    }

    func testSmartFormWebSearchEnrichmentAndStrictDailyLedgerAmountGuard() async throws {
        struct StubWebSearch: AgentWebSearching {
            let isEnabled: Bool = true
            func search(query: String, maxResults: Int) async -> AgentWebSearchResponse {
                AgentWebSearchResponse(
                    ok: true,
                    offline: false,
                    query: query,
                    provider: "duckduckgo",
                    results: [
                        AgentWebSearchResult(
                            title: "Chagee Nutrition",
                            url: "https://chagee.example.com/nutrition",
                            snippet: "Bo Ya Jue Xian medium cup ~95mg caffeine"
                        ),
                    ]
                )
            }
        }

        let live = try LiveHolmEngineClient.inMemory()
        _ = try await live.installBundledSeedsIfEmpty()

        // 1. SmartFormFill enriches caffeine_tracker drink lookup with source domain citation.
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: #"{"fields":{"drink":"伯牙绝弦","mg":95},"estimated":["mg"],"notes":{"mg":"中杯估算约 95mg"}}"#),
        ])
        let session = HolmAgentSession(engine: live, transport: transport, webSearchClient: StubWebSearch())
        let filled = await session.smartFillForm(
            islandId: "caffeine_tracker",
            formViewId: "entry",
            prompt: "霸王茶姬 伯牙绝弦",
            currentValues: [:]
        )
        let sentPrompt = await transport.capturedRequests.first?.messages.first?.contentText ?? ""
        XCTAssertTrue(sentPrompt.contains("chagee.example.com"))
        XCTAssertTrue(filled.estimationNotes["mg"]?.contains("chagee.example.com") == true)

        // 2. Empty SmartFormFill prompt returns inline guidance diagnostic.
        let emptyFill = await session.smartFillForm(
            islandId: "daily_ledger",
            formViewId: "transaction",
            prompt: "   ",
            currentValues: [:]
        )
        XCTAssertFalse(emptyFill.diagnostics.isEmpty)
        XCTAssertTrue(emptyFill.fields.isEmpty)

        // 3. Strict daily_ledger "abc" rejection in SmartFormFill: never guesses default amount.
        let abcFill = await session.smartFillForm(
            islandId: "daily_ledger",
            formViewId: "transaction",
            prompt: "abc",
            currentValues: [:]
        )
        XCTAssertNil(abcFill.fields["amount"], "Must never fabricate a default amount for 'abc'")
        XCTAssertFalse(abcFill.diagnostics.isEmpty)

        // 4. Strict daily_ledger "abc" rejection in Agent tool loop: rejects INVALID_AMOUNT before SQLite write.
        let badToolTransport = MockAgentTransport(responses: [
            AgentChatResponse(
                text: "",
                toolCalls: [
                    AgentToolCall(
                        id: "bad_amt",
                        name: "add_record",
                        argsJson: #"{"island_id":"daily_ledger","entity":"transaction","data":{"title":"午餐","amount":"abc"}}"#
                    ),
                ]
            ),
            AgentChatResponse(text: "请告诉我具体花了多少钱？"),
        ])
        let ledgerSession = HolmAgentSession(engine: live, transport: badToolTransport)
        let events = await ledgerSession.runAndCollect(
            userText: "abc",
            context: AgentRunContext(activeIslandId: "daily_ledger", locale: "zh-Hans")
        )
        XCTAssertTrue(events.contains {
            if case let .toolEnd(_, name, ok, _, code, _) = $0 {
                return name == "add_record" && !ok && code == "INVALID_AMOUNT"
            }
            return false
        })
        let islands = try await live.listIslands()
        XCTAssertEqual(islands.first(where: { $0.islandId == "daily_ledger" })?.recordCount, 0)

        // 5. A1: AgentTalkController only blocks truly blank input; "abc" is no longer
        //    intercepted at the UI layer and instead flows into the Agent loop where the
        //    tool-layer amount guard rejects fabricated amounts before SQLite.
        await MainActor.run {
            let controller = AgentTalkController(session: ledgerSession, engine: live)
            controller.submit(islandId: "daily_ledger", explicitPrompt: "   ")
            XCTAssertNotNil(controller.inlineGuidanceHint)
            XCTAssertFalse(controller.isRunning)

            controller.submit(islandId: "daily_ledger", explicitPrompt: "abc")
            XCTAssertNil(controller.inlineGuidanceHint, "A1: non-empty input must not be blocked in the talk bar")
            controller.stop()
        }
    }

    @MainActor
    func testRoutineCategoriesAndDecisionCheckinEndToEndLoop() async throws {
        // 1. Verify all 4 deterministic category badges.
        let sampleRun = AgentRoutineRunModel(
            runId: "r1",
            routineId: "rt1",
            islandId: "caffeine_tracker",
            dedupKey: "k1",
            status: "unread",
            title: "T",
            summaryMarkdown: "S",
            widgetJson: nil,
            engineMode: "offline_template",
            createdAt: 1000
        )
        let dailyRoutine = AgentRoutineModel(
            routineId: "rt1",
            islandId: "caffeine_tracker",
            title: "每日提醒",
            promptText: "",
            triggerKind: "schedule",
            triggerJson: RoutineScheduleTrigger(hour: 9, minute: 0).encodedJson(),
            cooldownBucket: "day",
            lastFiredKey: nil,
            enabled: true,
            readOnly: true,
            createdAt: 1000,
            updatedAt: 1000
        )
        XCTAssertEqual(RoutineRunCategory.classify(run: sampleRun, routine: dailyRoutine), .reminder)

        let thresholdRoutine = AgentRoutineModel(
            routineId: "rt2",
            islandId: "caffeine_tracker",
            title: "咖啡因偏高",
            promptText: "",
            triggerKind: "threshold",
            triggerJson: RoutineThresholdTrigger(metricLabel: "咖啡因", op: "gt", threshold: 300).encodedJson(),
            cooldownBucket: "day",
            lastFiredKey: nil,
            enabled: true,
            readOnly: true,
            createdAt: 1000,
            updatedAt: 1000
        )
        XCTAssertEqual(RoutineRunCategory.classify(run: sampleRun, routine: thresholdRoutine), .worthALook)

        let weeklyRoutine = AgentRoutineModel(
            routineId: "rt3",
            islandId: "daily_ledger",
            title: "每周消费小结",
            promptText: "",
            triggerKind: "schedule",
            triggerJson: RoutineScheduleTrigger(hour: 18, minute: 0, weekdays: [5]).encodedJson(),
            cooldownBucket: "week",
            lastFiredKey: nil,
            enabled: true,
            readOnly: true,
            createdAt: 1000,
            updatedAt: 1000
        )
        XCTAssertEqual(RoutineRunCategory.classify(run: sampleRun, routine: weeklyRoutine), .weeklyRecap)

        // 2. End-to-end "Ask me in two weeks" loop on live SQLite `decision_journal`.
        final class ClockBox: Sendable {
            let value = Mutex<Int64>(1_800_000_000_000)
            func now() -> Int64 { value.withLock { $0 } }
            func advance(by deltaMs: Int64) { value.withLock { $0 += deltaMs } }
        }
        let clock = ClockBox()
        let live = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { clock.now() },
            tzOffsetProvider: { 8 * 3600 }
        )
        _ = try await live.seedMissingStarterIslandsOnce()
        _ = try await live.installSeedIfEmpty(seedJson: HolmSeedLoader.loadSeedJson(named: "decision_journal"))

        let createdOutcome = try await live.executeAction(
            islandId: "decision_journal",
            actionId: "create_decision",
            args: [:],
            formDraft: [
                "title": .text("接下跨团队重构"),
                "certainty": .float(75),
                "impact": .float(85),
                "initial_thesis": .text("预计两周理顺核心链路，风险可控。"),
                "decided_at": .timestampMs(clock.now()),
                "review_due_at": .timestampMs(clock.now() + 14 * 86_400_000),
            ],
            viewId: "create_decision",
            params: [:],
            viewState: [:],
            snapshotSeq: 1,
            nowMs: clock.now(),
            tzOffsetSecs: 8 * 3600
        )
        XCTAssertTrue(createdOutcome.succeeded)
        let decisionRecordId = try XCTUnwrap(createdOutcome.insertedRecords.first?.recordId)

        let store = RoutineInboxStore(
            engine: live,
            nowMsProvider: { clock.now() },
            tzOffsetProvider: { 8 * 3600 }
        )

        let scheduled = await store.scheduleDecisionCheckin(
            recordId: decisionRecordId,
            decisionTitle: "接下跨团队重构",
            originalThesis: "预计两周理顺核心链路，风险可控。",
            horizonDays: 14,
            decidedAtMs: clock.now()
        )
        XCTAssertNotNil(scheduled)
        XCTAssertEqual(scheduled?.cooldownBucket, "once")

        // Before due date: 0 runs generated.
        await store.refresh()
        XCTAssertEqual(store.unreadCount, 0)

        // Advance +14 days: due check-in fires once (`once`).
        clock.advance(by: 14 * 86_400_000 + 1_000)
        await store.refresh()
        XCTAssertEqual(store.unreadCount, 1)
        let firstRun = try XCTUnwrap(store.unreadRuns.first)
        XCTAssertEqual(RoutineRunCategory.classify(run: firstRun, routine: store.routine(for: firstRun)), .needsYourTake)
        XCTAssertTrue(firstRun.dedupKey.hasSuffix(":once"))

        // Snooze ("改天再说" +7 days): dismisses current run and bumps snooze_count -> 1.
        let snoozed = await store.snoozeDecisionCheckin(run: firstRun, days: 7)
        XCTAssertTrue(snoozed)
        XCTAssertEqual(store.unreadCount, 0)

        // Advance +7 days: fires again with `once:s1` deduplication key.
        clock.advance(by: 7 * 86_400_000 + 1_000)
        await store.refresh()
        XCTAssertEqual(store.unreadCount, 1)
        let secondRun = try XCTUnwrap(store.unreadRuns.first)
        XCTAssertTrue(secondRun.dedupKey.hasSuffix(":once:s1"))

        // Inline writeback ("写回选择日志"): updates real SQLite `decision_entry` and closes one-shot routine.
        let written = await store.submitDecisionCheckinOutcome(
            run: secondRun,
            actualOutcome: "主干已稳定上线，耗时 12 天。",
            reflection: "前期拆解清晰非常关键。"
        )
        XCTAssertTrue(written)
        XCTAssertEqual(store.unreadCount, 0)
        XCTAssertEqual(store.routines.first(where: { $0.routineId == scheduled?.routineId })?.enabled, false)

        // Confirm real SQLite `decision_entry` now contains actual_outcome & status == "reviewed".
        let queryOut = try await live.dispatchReadonlyRoutineToolCall(
            context: AgentToolContextModel(
                activeIslandId: "decision_journal",
                nowMs: clock.now(),
                tzOffsetSecs: 8 * 3600,
                locale: "zh-Hans"
            ),
            toolName: "query_records",
            argsJson: #"{"island_id":"decision_journal","entity":"decision_entry","limit":10}"#
        )
        XCTAssertTrue(queryOut.ok)
        XCTAssertTrue(queryOut.payloadJson.contains("主干已稳定上线，耗时 12 天。"))
        XCTAssertTrue(queryOut.payloadJson.contains("reviewed"))
    }

    // MARK: - v1.0.0 WS-2 (A1–A5, A7, A9) Design v2 coverage

    func testV100EntryModeToolNarrowingAndFallbackEntryContext() async throws {
        let allTools: Set<String> = [
            "list_memories", "save_memory", "forget_memory",
            "list_todos", "create_todo", "complete_todo", "schedule_reminder",
            "list_islands", "get_island_schema", "query_records", "aggregate_records", "get_recent_activity",
            "add_record", "update_record", "delete_record", "propose_batch_mutation",
            "export_html", "sync_markdown",
            "set_theme", "apply_layout_tweak", "get_ir_guide",
            "patch_island", "create_island", "dry_run_preview",
            "list_revisions", "preview_rollback",
        ]
        let talkBar = Set(SessionEntryMode.talkBar.allowedToolNames())
        XCTAssertEqual(talkBar, allTools)
        XCTAssertTrue(Set(SessionEntryMode.talkBar.allowedToolNames(for: .core)).isSubset(of: allTools))

        for mode in [SessionEntryMode.createIsland, .shapeIsland, .shapeNode] {
            let allowed = Set(mode.allowedToolNames())
            XCTAssertTrue(allowed.isSubset(of: allTools), "Mode \(mode.rawValue) must stay inside 26-tool catalog")
            XCTAssertFalse(allowed.contains("add_record"), "\(mode.rawValue) must exclude add_record")
            XCTAssertFalse(allowed.contains("update_record"), "\(mode.rawValue) must exclude update_record")
            XCTAssertFalse(allowed.contains("delete_record"), "\(mode.rawValue) must exclude delete_record")
            XCTAssertFalse(allowed.contains("propose_batch_mutation"), "\(mode.rawValue) must exclude propose_batch_mutation")
            XCTAssertFalse(allowed.contains("list_todos"), "\(mode.rawValue) must exclude todos")
            XCTAssertFalse(allowed.contains("export_html"), "\(mode.rawValue) must exclude export")
        }
        let recordFocus = Set(SessionEntryMode.recordFocus.allowedToolNames())
        XCTAssertTrue(recordFocus.isSuperset(of: ["add_record", "update_record", "delete_record", "propose_batch_mutation"]))
        XCTAssertFalse(recordFocus.contains("save_memory"))
        XCTAssertFalse(recordFocus.contains("forget_memory"))
        XCTAssertFalse(recordFocus.contains("list_todos"))

        XCTAssertTrue(SessionEntryMode.talkBar.allowsWebSearch)
        XCTAssertTrue(SessionEntryMode.createIsland.allowsWebSearch)
        XCTAssertTrue(SessionEntryMode.recordFocus.allowsWebSearch)
        XCTAssertFalse(SessionEntryMode.shapeIsland.allowsWebSearch)
        XCTAssertFalse(SessionEntryMode.shapeNode.allowsWebSearch)

        let live = try LiveHolmEngineClient.inMemory()
        _ = try await live.installBundledSeedsIfEmpty()
        let nowMs: Int64 = 1_700_000_000_000
        _ = try await live.upsertShaperMemory(
            memoryId: nil,
            category: .styleLayout,
            keySlug: "ws2_compact_layout",
            content: "偏好紧凑双列布局",
            enabled: true,
            nowMs: nowMs
        )
        let shapePayload = try await live.buildSessionEntryContext(
            request: SessionEntryRequestModel(
                mode: .shapeIsland,
                activeIslandId: "daily_ledger",
                focusedNodeId: "node_ws2_1",
                focusedDisplayLabel: "收支流水",
                includeMemories: true,
                locale: "zh-Hans",
                nowMs: nowMs,
                tzOffsetSecs: 8 * 3600
            )
        )
        XCTAssertTrue(shapePayload.contextEnvelope.contains("[entry_mode=shape_island]"))
        XCTAssertTrue(shapePayload.contextEnvelope.contains("island=daily_ledger"))
        XCTAssertTrue(shapePayload.contextEnvelope.contains("views:"))
        XCTAssertTrue(shapePayload.contextEnvelope.contains("偏好紧凑双列布局"))
        XCTAssertFalse(shapePayload.injectedMemories.isEmpty)
        XCTAssertEqual(shapePayload.allowedToolNames, SessionEntryMode.shapeIsland.allowedToolNames())
        XCTAssertGreaterThan(shapePayload.estimatedTokens, 0)
        XCTAssertNotNil(shapePayload.activeIslandName)

        let talkPayload = try await live.buildSessionEntryContext(
            request: SessionEntryRequestModel(
                mode: .talkBar,
                activeIslandId: nil,
                includeMemories: false,
                locale: "zh-Hans",
                nowMs: nowMs,
                tzOffsetSecs: 8 * 3600
            )
        )
        XCTAssertTrue(talkPayload.contextEnvelope.contains("scope=today_space"))
        XCTAssertTrue(talkPayload.contextEnvelope.contains("islands_catalog"))
        XCTAssertTrue(talkPayload.injectedMemories.isEmpty)
        XCTAssertNil(talkPayload.activeIslandName)
    }

    func testV100SessionTurnContextInjectionToolNarrowingAndTurnAwareDispatch() async throws {
        // 1. Shape mode narrows tools_json to exclude record writes and injects entry context into system prompt.
        let shapeTransport = MockAgentTransport(responses: [AgentChatResponse(text: "已调整颜色。")])
        let shapeEngine = ScriptedToolEngine()
        let shapeSession = HolmAgentSession(engine: shapeEngine, transport: shapeTransport)
        let shapeEvents = await shapeSession.runAndCollect(
            userText: "把这个岛的主色换成暖陶色",
            context: AgentRunContext(activeIslandId: "daily_ledger", entryMode: .shapeIsland, locale: "zh-Hans")
        )
        let shapeRequests = await shapeTransport.capturedRequests
        let shapeReq = try XCTUnwrap(shapeRequests.first)
        XCTAssertTrue(shapeReq.systemPrompt.contains("[entry_mode=shape_island]"))
        let toolsJson = try XCTUnwrap(shapeReq.toolsJson)
        XCTAssertFalse(toolsJson.contains("\"add_record\""))
        XCTAssertFalse(toolsJson.contains("\"update_record\""))
        XCTAssertTrue(toolsJson.contains("\"patch_island\""))
        XCTAssertTrue(shapeEvents.contains {
            if case .memoriesInjected = $0 { return true }
            return false
        })

        // 2. Turn-aware dispatch hook receives user text and image flag; tool-layer amount guard rejects fabricated amount.
        let toolTransport = MockAgentTransport(responses: [
            AgentChatResponse(
                text: "",
                toolCalls: [
                    AgentToolCall(
                        id: "t1",
                        name: "add_record",
                        argsJson: #"{"island_id":"daily_ledger","entity":"transaction","fields":{"title":"午餐","amount":28.5}}"#
                    ),
                ]
            ),
            AgentChatResponse(text: "请先告诉我这次实际花了多少钱？"),
        ])
        let toolEngine = ScriptedToolEngine { _, name, _, _ in
            AgentToolOutputModel(ok: true, toolName: name, sideEffect: .writeUndoable, payloadJson: #"{"ok":true}"#, undoToken: "u_ws2")
        }
        let toolSession = HolmAgentSession(engine: toolEngine, transport: toolTransport)
        let toolEvents = await toolSession.runAndCollect(
            userText: "abc",
            context: AgentRunContext(activeIslandId: "daily_ledger", entryMode: .recordFocus, locale: "zh-Hans")
        )
        let turnCalls = await toolEngine.turnInvocations
        // The anti-hallucination guard intercepts before dispatching to the engine.
        XCTAssertTrue(turnCalls.isEmpty)
        XCTAssertTrue(toolEvents.contains {
            if case let .toolEnd(_, name, ok, _, code, _) = $0 {
                return name == "add_record" && !ok && code == "AMOUNT_NOT_PROVIDED_IN_USER_INPUT"
            }
            return false
        })

        // Grounded amount flows through the turn-aware hook with userTurnText populated.
        let groundedTransport = MockAgentTransport(responses: [
            AgentChatResponse(
                text: "",
                toolCalls: [
                    AgentToolCall(
                        id: "q1",
                        name: "query_records",
                        argsJson: #"{"island_id":"daily_ledger"}"#
                    ),
                ]
            ),
            AgentChatResponse(text: "已查过。"),
        ])
        let groundedEngine = ScriptedToolEngine { _, name, _, _ in
            AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read, payloadJson: #"{"ok":true}"#)
        }
        let groundedSession = HolmAgentSession(engine: groundedEngine, transport: groundedTransport)
        _ = await groundedSession.runAndCollect(
            userText: "查一下本月记录",
            context: AgentRunContext(activeIslandId: "daily_ledger", entryMode: .recordFocus)
        )
        let groundedCalls = await groundedEngine.turnInvocations
        XCTAssertEqual(groundedCalls.count, 1)
        XCTAssertEqual(groundedCalls.first?.name, "query_records")
        XCTAssertEqual(groundedCalls.first?.userTurnText, "查一下本月记录")
        XCTAssertEqual(groundedCalls.first?.userTurnHasImage, false)
    }

    func testV100AmountTextGuardArabicChineseAndToolRejectsFabrication() async throws {
        let positives = [
            "午餐 28.5",
            "午餐 28.5 元",
            "打车三十五块",
            "买咖啡二十八块五",
            "花了1,200元",
            "两百",
            "¥38",
            "3块",
            "房租 2000",
        ]
        for text in positives {
            XCTAssertTrue(HolmAmountTextGuard.containsPositiveAmountLiteral(text), "Should detect amount literal in: \(text)")
        }
        let negatives = [
            "abc",
            "吃了顿饭",
            "买了两杯咖啡",
            "五个人聚餐",
            "昨天 2026-12-21 喝了杯美式",
            "三天",
            "十二点开会",
        ]
        for text in negatives {
            XCTAssertFalse(HolmAmountTextGuard.containsPositiveAmountLiteral(text), "Should NOT detect amount literal in: \(text)")
        }

        let invalidArgs = #"{"island_id":"daily_ledger","entity":"transaction","fields":{"title":"午餐","amount":"abc"}}"#
        let invalid = HolmAgentSession.validateLedgerToolAmountIfNeeded(
            toolName: "add_record",
            argsJson: invalidArgs,
            activeIslandId: "daily_ledger",
            userTurnText: "abc",
            userTurnHasImage: false
        )
        XCTAssertEqual(invalid?.errorCode, "INVALID_AMOUNT")

        let fabricatedArgs = #"{"island_id":"daily_ledger","entity":"transaction","fields":{"title":"午餐","amount":28.5}}"#
        let fabricated = HolmAgentSession.validateLedgerToolAmountIfNeeded(
            toolName: "add_record",
            argsJson: fabricatedArgs,
            activeIslandId: "daily_ledger",
            userTurnText: "午餐吃过了",
            userTurnHasImage: false
        )
        XCTAssertEqual(fabricated?.errorCode, "AMOUNT_NOT_PROVIDED_IN_USER_INPUT")

        let grounded = HolmAgentSession.validateLedgerToolAmountIfNeeded(
            toolName: "add_record",
            argsJson: fabricatedArgs,
            activeIslandId: "daily_ledger",
            userTurnText: "午餐 28.5 元",
            userTurnHasImage: false
        )
        XCTAssertNil(grounded)

        let imageAllowed = HolmAgentSession.validateLedgerToolAmountIfNeeded(
            toolName: "add_record",
            argsJson: fabricatedArgs,
            activeIslandId: "daily_ledger",
            userTurnText: "abc",
            userTurnHasImage: true
        )
        XCTAssertNil(imageAllowed, "Image turns may estimate amounts from visible receipts")

        let updateNoAmount = HolmAgentSession.validateLedgerToolAmountIfNeeded(
            toolName: "update_record",
            argsJson: #"{"island_id":"daily_ledger","entity":"transaction","record_id":"r1","fields":{"title":"晚餐"}}"#,
            activeIslandId: "daily_ledger",
            userTurnText: "abc",
            userTurnHasImage: false
        )
        XCTAssertNil(updateNoAmount)

        let nonLedger = HolmAgentSession.validateLedgerToolAmountIfNeeded(
            toolName: "add_record",
            argsJson: #"{"island_id":"caffeine_tracker","entity":"cup","fields":{"amount":28.5}}"#,
            activeIslandId: "caffeine_tracker",
            userTurnText: "abc",
            userTurnHasImage: false
        )
        XCTAssertNil(nonLedger)
    }

    func testV100WriteActionCardPersistenceUndoAndPreviewChangeLines() async throws {
        // 1. Preview proposal human-readable change lines & preserved count.
        let previewPayload = #"{"summary":"调整配色","change_lines":[" 将主色改为暖陶色 ","新增 1 个汇总卡片","","保留原有布局"],"preserved_record_count":12}"#
        XCTAssertEqual(
            AgentPreviewProposal.extractChangeLines(from: previewPayload),
            ["将主色改为暖陶色", "新增 1 个汇总卡片", "保留原有布局"]
        )
        XCTAssertEqual(AgentPreviewProposal.extractPreservedRecordCount(from: previewPayload), 12)
        let sevenLines = (1...7).map { "\"改动 \($0)\"" }.joined(separator: ",")
        let longPayload = "{\"change_lines\":[\(sevenLines)]}"
        XCTAssertEqual(AgentPreviewProposal.extractChangeLines(from: longPayload).count, 5)

        let previewTransport = MockAgentTransport(responses: [
            AgentChatResponse(
                text: "",
                toolCalls: [
                    AgentToolCall(id: "p1", name: "patch_island", argsJson: #"{"island_id":"daily_ledger","ops":[]}"#),
                ]
            ),
            AgentChatResponse(text: "预览已经准备好了。"),
        ])
        let previewEngine = ScriptedToolEngine { _, name, _, _ in
            AgentToolOutputModel(
                ok: true,
                toolName: name,
                sideEffect: .sandboxPreview,
                payloadJson: previewPayload,
                previewId: "pv_ws2"
            )
        }
        let previewSession = HolmAgentSession(engine: previewEngine, transport: previewTransport)
        let previewEvents = await previewSession.runAndCollect(
            userText: "把主色改成暖陶色",
            context: AgentRunContext(activeIslandId: "daily_ledger", entryMode: .shapeIsland)
        )
        let previews = previewEvents.compactMap { event -> AgentPreviewProposal? in
            if case let .previewReady(proposal) = event { return proposal }
            return nil
        }
        let proposal = try XCTUnwrap(previews.first)
        XCTAssertEqual(proposal.changeLines, ["将主色改为暖陶色", "新增 1 个汇总卡片", "保留原有布局"])
        XCTAssertEqual(proposal.preservedRecordCount, 12)

        // 2. Real write action card + safe ui_meta persistence + undo restoring SQLite state.
        let live = try LiveHolmEngineClient.inMemory()
        _ = try await live.installBundledSeedsIfEmpty()
        let nowMs: Int64 = 1_760_000_000_000
        let writeTransport = MockAgentTransport(responses: [
            AgentChatResponse(
                text: "",
                toolCalls: [
                    AgentToolCall(
                        id: "w1",
                        name: "add_record",
                        argsJson: #"{"island_id":"daily_ledger","entity":"transaction","fields":{"title":"午餐","amount":28.5,"kind":"expense","category":"餐饮","spent_at":1760000000000}}"#
                    ),
                ]
            ),
            AgentChatResponse(text: "已记下午餐 28.5 元。"),
        ])
        let session = HolmAgentSession(engine: live, transport: writeTransport)
        let events = await session.runAndCollect(
            userText: "午餐 28.5 元",
            context: AgentRunContext(activeIslandId: "daily_ledger", locale: "zh-Hans")
        )
        let cards = events.compactMap { event -> AgentWriteActionCard? in
            if case let .writeActionReady(card) = event { return card }
            return nil
        }
        let card = try XCTUnwrap(cards.first)
        XCTAssertEqual(card.toolName, "add_record")
        XCTAssertEqual(card.islandId, "daily_ledger")
        XCTAssertFalse(card.recordId.isEmpty)
        XCTAssertNotNil(card.undoToken)
        XCTAssertFalse(card.summaryLabel.isEmpty)
        XCTAssertFalse(card.summaryLabel.contains("add_record"))

        let encodedPersisted = String(decoding: try JSONEncoder().encode(card.persistedMeta), as: UTF8.self)
        XCTAssertFalse(encodedPersisted.contains("undo_token"))
        XCTAssertTrue(encodedPersisted.contains("write_action") == false)
        XCTAssertTrue(encodedPersisted.contains("add_record"))

        let sessions = try await live.listAgentSessions(islandId: "daily_ledger", limit: 5)
        let activeSession = try XCTUnwrap(sessions.first)
        let messages = try await live.listAgentMessages(sessionId: activeSession.sessionId)
        let assistantWithMeta = messages.last(where: { $0.uiMetaJson?.contains("\"write_action\"") == true })
        XCTAssertNotNil(assistantWithMeta)
        XCTAssertFalse(assistantWithMeta?.uiMetaJson?.contains("undo_token") ?? false)

        let before = try await live.listIslands().first(where: { $0.islandId == "daily_ledger" })?.recordCount ?? 0
        XCTAssertGreaterThanOrEqual(before, 1)
        let token = try XCTUnwrap(card.undoToken)
        let undone = try await live.undoAgentAction(undoToken: token, nowMs: nowMs)
        XCTAssertTrue(undone)
        let after = try await live.listIslands().first(where: { $0.islandId == "daily_ledger" })?.recordCount ?? 0
        XCTAssertEqual(after, before - 1)
    }

    func testV100MemoryInjectionTransparencyAndOptInSuggestionDoesNotSilentlyWrite() async throws {
        let live = try LiveHolmEngineClient.inMemory()
        _ = try await live.installBundledSeedsIfEmpty()

        // 1. First run: prompt suggests a habit; zero silent persistence.
        let transport1 = MockAgentTransport(responses: [AgentChatResponse(text: "好的。")])
        let session1 = HolmAgentSession(engine: live, transport: transport1)
        let events1 = await session1.runAndCollect(
            userText: "我习惯每周一复盘工作进度。",
            context: AgentRunContext(locale: "zh-Hans")
        )
        let memoriesAfterSuggestion = try await live.listShaperMemories(includeDisabled: true)
        XCTAssertTrue(memoriesAfterSuggestion.isEmpty, "Memory suggestion must never silently persist")
        let suggestions = events1.compactMap { event -> AgentMemorySuggestion? in
            if case let .memorySuggestionReady(suggestion) = event { return suggestion }
            return nil
        }
        let suggestion = try XCTUnwrap(suggestions.first)
        XCTAssertTrue(suggestion.keySlug.hasPrefix("pref_"))
        XCTAssertTrue(suggestion.contentZh.contains("每周一复盘"))
        XCTAssertFalse(suggestion.localizedContent(isEnglish: true).isEmpty)
        XCTAssertEqual(suggestion.shaperCategory, .favoriteInstruction)

        // 2. Explicit user acceptance writes the habit once.
        _ = try await live.upsertShaperMemory(
            memoryId: nil,
            category: suggestion.shaperCategory,
            keySlug: suggestion.keySlug,
            content: suggestion.contentZh,
            enabled: true,
            nowMs: 1_700_000_000_000
        )
        let stored = try await live.listShaperMemories(includeDisabled: false)
        XCTAssertEqual(stored.count, 1)

        // 3. Next run transparently emits memoriesInjected and injects habit content into Turn-1 system prompt.
        let transport2 = MockAgentTransport(responses: [AgentChatResponse(text: "明白。")])
        let session2 = HolmAgentSession(engine: live, transport: transport2)
        let events2 = await session2.runAndCollect(
            userText: "今天复盘一下",
            context: AgentRunContext(injectMemories: true, locale: "zh-Hans")
        )
        let injectedRefs = events2.compactMap { event -> [InjectedMemoryRef]? in
            if case let .memoriesInjected(refs) = event { return refs }
            return nil
        }.flatMap { $0 }
        XCTAssertFalse(injectedRefs.isEmpty)
        XCTAssertTrue(injectedRefs.contains { $0.content.contains("每周一复盘") })
        let reqs2 = await transport2.capturedRequests
        let req2 = try XCTUnwrap(reqs2.first)
        XCTAssertTrue(req2.systemPrompt.contains("每周一复盘"))
        XCTAssertTrue(req2.systemPrompt.contains("用户偏好习惯"))
        XCTAssertTrue(req2.systemPrompt.contains("favorite_instruction"))

        // 4. Turning injection off skips habits entirely.
        let transport3 = MockAgentTransport(responses: [AgentChatResponse(text: "好的。")])
        let session3 = HolmAgentSession(engine: live, transport: transport3)
        let events3 = await session3.runAndCollect(
            userText: "随便聊聊",
            context: AgentRunContext(injectMemories: false, locale: "zh-Hans")
        )
        let injected3 = events3.compactMap { event -> [InjectedMemoryRef]? in
            if case let .memoriesInjected(refs) = event { return refs }
            return nil
        }.flatMap { $0 }
        XCTAssertTrue(injected3.isEmpty)
        let reqs3 = await transport3.capturedRequests
        XCTAssertFalse((reqs3.first?.systemPrompt ?? "").contains("每周一复盘"))
    }

    func testV100GestureIsolationAndKeyboardDismissPoliciesAndDraftPreservation() async throws {
        // A7: all 7 interactive primitive families isolate ancestor long-press context menus.
        let interactiveKinds: [(String, FlatNodeKind)] = [
            ("stampGrid", .stampGrid(StampGridProps(title: "习惯", cells: []), onStamp: nil)),
            ("pebbleJar", .pebbleJar(PebbleJarProps(title: "罐子", jarShape: "jar", shakeEnabled: true, overflowCount: 0, pebbles: []), onPebbleTap: nil)),
            ("creativeCanvas", .creativeCanvas(CreativeCanvasProps(canvasKind: "sketch", title: "画布", baseAttachmentId: nil), onSaveSketch: nil, onMoveItem: nil)),
            ("tactileDial", .tactileDial(TactileDialProps(label: "旋钮", value: 5, min: 0, max: 10, step: 1, unit: nil), onChange: nil)),
            ("compareSlider", .compareSlider(CompareSliderProps(title: "对比", beforeLabel: "前", afterLabel: "后", pairs: []))),
            ("imagePinboard", .imagePinboard(ImagePinboardProps(title: "拼贴", pins: []))),
            ("visualPlot", .visualPlot(VisualPlotProps(mark: "line", title: "轨迹"), onSelect: nil)),
        ]
        for (label, kind) in interactiveKinds {
            XCTAssertTrue(HolmGestureIsolationPolicy.isolatesAncestorContextMenu(for: kind), "\(label) must isolate ancestor context menu")
        }
        XCTAssertFalse(HolmGestureIsolationPolicy.isolatesAncestorContextMenu(for: .text(TextProps(content: "普通文本"))))
        XCTAssertEqual(HolmGestureIsolationPolicy.stampGridDragCancelThresholdPt, 14.0)
        XCTAssertFalse(HolmGestureIsolationPolicy.shouldCancelStampCharge(translation: CGSize(width: 10, height: 8)))
        XCTAssertTrue(HolmGestureIsolationPolicy.shouldCancelStampCharge(translation: CGSize(width: 15, height: 0)))
        XCTAssertTrue(HolmGestureIsolationPolicy.shouldCancelStampCharge(translation: CGSize(width: 0, height: 15)))

        // Section containing interactive subtree never wraps children; header-only or none.
        XCTAssertEqual(
            HolmGestureIsolationPolicy.sectionAiModifyTarget(hasHeader: true, containsInteractiveChild: true),
            .headerOnly
        )
        XCTAssertEqual(
            HolmGestureIsolationPolicy.sectionAiModifyTarget(hasHeader: false, containsInteractiveChild: true),
            .none
        )
        XCTAssertEqual(
            HolmGestureIsolationPolicy.sectionAiModifyTarget(hasHeader: true, containsInteractiveChild: false),
            .headerOnly
        )
        XCTAssertEqual(
            HolmGestureIsolationPolicy.sectionAiModifyTarget(hasHeader: false, containsInteractiveChild: false),
            .fullContainer
        )

        // A9: non-blocking outside-tap keyboard dismissal thresholds.
        XCTAssertEqual(HolmKeyboardDismissPolicy.maxTapMovementPt, 10.0)
        XCTAssertEqual(HolmKeyboardDismissPolicy.maxTapDurationSeconds, 0.25)
        XCTAssertTrue(HolmKeyboardDismissPolicy.shouldDismissKeyboard(distancePt: 3, durationSeconds: 0.1, touchedInsideTextInput: false))
        XCTAssertTrue(HolmKeyboardDismissPolicy.shouldDismissKeyboard(distancePt: 9.9, durationSeconds: 0.24, touchedInsideTextInput: false))
        XCTAssertFalse(HolmKeyboardDismissPolicy.shouldDismissKeyboard(distancePt: 10, durationSeconds: 0.1, touchedInsideTextInput: false))
        XCTAssertFalse(HolmKeyboardDismissPolicy.shouldDismissKeyboard(distancePt: 3, durationSeconds: 0.25, touchedInsideTextInput: false))
        XCTAssertFalse(HolmKeyboardDismissPolicy.shouldDismissKeyboard(distancePt: 3, durationSeconds: 0.1, touchedInsideTextInput: true))
        XCTAssertFalse(HolmKeyboardDismissPolicy.shouldDismissKeyboard(distancePt: -1, durationSeconds: 0.1, touchedInsideTextInput: false))
        XCTAssertFalse(HolmKeyboardDismissPolicy.shouldDismissKeyboard(distancePt: .nan, durationSeconds: 0.1, touchedInsideTextInput: false))
        XCTAssertFalse(HolmKeyboardDismissPolicy.shouldDismissKeyboard(distancePt: 3, durationSeconds: .infinity, touchedInsideTextInput: false))

        // A9: external keyboard dismissal/focus loss preserves the draft inputText.
        let draft = "午餐 28.5 元"
        let savedDraft: String = await MainActor.run {
            let controller = AgentTalkController(session: HolmAgentSession(engine: ScriptedToolEngine(), transport: MockAgentTransport()), engine: ScriptedToolEngine())
            controller.inputText = draft
            controller.submit(islandId: "daily_ledger", explicitPrompt: "   ")
            return controller.inputText
        }
        XCTAssertEqual(savedDraft, draft)
    }
}

// MARK: - Agent progress semantic state transitions (v100)

@MainActor
final class AgentProgressStateTransitionTests: XCTestCase {

    private func waitFor(_ timeout: TimeInterval = 6, _ condition: () -> Bool) async {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return }
            try? await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertTrue(condition(), "timed out waiting for controller condition")
    }

    func testSuccessfulToolTransitionRendersSemanticSuccessAndAggregate() async {
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "q1", name: "query_records", argsJson: #"{"island_id":"daily_ledger"}"#)
            ]),
            AgentChatResponse(text: "最近查到 3 条记录。"),
        ])
        let engine = ScriptedToolEngine { _, name, _, _ in
            AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read,
                                 payloadJson: #"{"ok":true,"count":3}"#)
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let controller = AgentTalkController(session: session, engine: engine)

        controller.submit(islandId: "daily_ledger", explicitPrompt: "看看最近记录")
        await waitFor { !controller.isRunning }

        XCTAssertEqual(controller.steps.count, 1)
        let step = try? XCTUnwrap(controller.steps.first)
        XCTAssertEqual(step?.phase, .succeeded)
        XCTAssertEqual(controller.processState, .succeeded)
        XCTAssertFalse(step?.label.contains("query_records") ?? true,
                       "primary label must not be the raw tool name")
        if controller.currentLocaleTag.hasPrefix("en") {
            // The mock entry context resolves daily_ledger to its seeded name.
            XCTAssertEqual(controller.processSummaryText, "Reviewed records in \"极简日常记账\" (3)")
        } else {
            XCTAssertEqual(controller.processSummaryText, "已查看「极简日常记账」的记录（3 条）")
        }
        XCTAssertTrue(controller.processAccessibilityLabel.contains("个步骤")
                      || controller.processAccessibilityLabel.contains("steps"))
    }

    func testFailedToolTransitionPreservesErrorMessageAndAggregateFailure() async {
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "q2", name: "query_records", argsJson: "{}")
            ]),
            AgentChatResponse(text: "稍后再试。"),
        ])
        let engine = ScriptedToolEngine { _, name, _, _ in
            AgentToolOutputModel(
                ok: false, toolName: name, sideEffect: .read,
                payloadJson: #"{"ok":false,"error":"模拟引擎故障：连接被拒绝"}"#,
                errorCode: "BOOM"
            )
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let controller = AgentTalkController(session: session, engine: engine)

        controller.submit(islandId: nil, explicitPrompt: "查一下")
        await waitFor { !controller.isRunning }

        XCTAssertEqual(controller.steps.count, 1)
        let step = try? XCTUnwrap(controller.steps.first)
        XCTAssertEqual(step?.phase, .failed)
        XCTAssertEqual(step?.errorMessage, "模拟引擎故障：连接被拒绝",
                       "the underlying error must survive into the step model")
        XCTAssertEqual(controller.processState, .failed)
        XCTAssertEqual(controller.processSummaryText, step?.label)
        if controller.currentLocaleTag.hasPrefix("en") {
            XCTAssertTrue(controller.processAccessibilityLabel.contains("failed"))
        } else {
            XCTAssertTrue(controller.processAccessibilityLabel.contains("失败"))
        }
        XCTAssertTrue(controller.processAccessibilityLabel.contains("模拟引擎故障"))
        // VoiceOver label carries the error too.
        let spoken = step?.accessibilityLabel(locale: controller.currentLocaleTag) ?? ""
        XCTAssertTrue(spoken.contains("模拟引擎故障"))
    }

    func testStopCancelsInFlightRunningStepAndMarksCancelledPhase() async {
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "hang1", name: "query_records", argsJson: "{}")
            ]),
            AgentChatResponse(text: "done"),
        ])
        let engine = ScriptedToolEngine { _, name, _, _ in
            // Simulate a long-running tool that only unwinds on cancellation.
            try? await Task.sleep(for: .seconds(5))
            return AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read,
                                        payloadJson: #"{"ok":true}"#)
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let controller = AgentTalkController(session: session, engine: engine)

        controller.submit(islandId: nil, explicitPrompt: "慢慢查")
        await waitFor { controller.steps.contains { $0.phase == .running } }

        controller.stop()

        XCTAssertFalse(controller.isRunning)
        XCTAssertEqual(controller.steps.count, 1)
        XCTAssertEqual(controller.steps.first?.phase, .cancelled)
        XCTAssertEqual(controller.processState, .cancelled)
        let spoken = controller.steps.first?.accessibilityLabel(locale: controller.currentLocaleTag) ?? ""
        XCTAssertTrue(spoken.hasPrefix("已取消") || spoken.hasPrefix("Cancelled"))
    }

    func testRunningAggregateReflectsInFlightStepBeforeCompletion() async {
        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "r1", name: "aggregate_records", argsJson: "{}")
            ]),
            AgentChatResponse(text: "汇总完成。"),
        ])
        let engine = ScriptedToolEngine { _, name, _, _ in
            try? await Task.sleep(for: .seconds(1))
            return AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read,
                                        payloadJson: #"{"ok":true}"#)
        }
        let session = HolmAgentSession(engine: engine, transport: transport)
        let controller = AgentTalkController(session: session, engine: engine)

        controller.submit(islandId: nil, explicitPrompt: "算个汇总")
        await waitFor { controller.steps.contains { $0.phase == .running } }

        XCTAssertEqual(controller.processState, .running)
        if controller.currentLocaleTag.hasPrefix("en") {
            XCTAssertEqual(controller.processSummaryText, "Calculating your summary…")
        } else {
            XCTAssertEqual(controller.processSummaryText, "正在计算汇总…")
        }
        controller.stop()
    }
}
