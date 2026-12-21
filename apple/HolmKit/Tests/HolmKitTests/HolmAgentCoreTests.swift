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

private actor MockAgentTransport: AgentTransporting {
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

private actor ScriptedToolEngine: HolmEngineClient {
    private let delegate = PreviewMockEngineClient()
    private var toolHandler: @Sendable (AgentToolContextModel, String, String, Int) async throws -> AgentToolOutputModel
    private(set) var toolInvocations: [(name: String, argsJson: String, ctx: AgentToolContextModel)] = []

    // Smart form hooks
    var smartFormContextResponse: String = "{\"entity\":\"intake\",\"schema\":{}}"
    var smartFormValidateHandler: (@Sendable (String, String) async throws -> SmartFormFillResultModel)?
    var smartFormOfflineHandler: (@Sendable (String) async throws -> SmartFormFillResultModel)?
    private(set) var smartFormValidateInputs: [String] = []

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
            if case let .toolEnd(_, name, true, _, _) = event { return name }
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
}
