import Foundation
import Testing
@testable import HolmKit
#if os(macOS)
import AppKit
import SwiftUI
#endif

private actor BoundaryStubEngine: HolmEngineClient {
    private let inner = PreviewMockEngineClient()
    private var nextSteps: [ShapeStep]
    private(set) var beginCount = 0
    private(set) var stepCount = 0
    private(set) var recordedInstructions: [String] = []

    init(nextSteps: [ShapeStep]) {
        self.nextSteps = nextSteps
    }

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
        beginCount += 1
        recordedInstructions.append(userInstruction)
        return .needLlm(
            sessionId: "sess_\(beginCount)",
            attempt: 1,
            stageLabel: "正在生成方案",
            systemPrompt: "sys",
            userPrompt: userInstruction
        )
    }

    func refineShape(sessionId: String, followUpInstruction: String, targetIrNodeId: String?) async throws -> ShapeStep {
        recordedInstructions.append(followUpInstruction)
        return .needLlm(
            sessionId: sessionId,
            attempt: 1,
            stageLabel: "正在微调方案",
            systemPrompt: "sys",
            userPrompt: followUpInstruction
        )
    }

    func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep {
        stepCount += 1
        if !nextSteps.isEmpty {
            return nextSteps.removeFirst()
        }
        return .failed(message: "no stub step", diagnostics: [])
    }

    func commitShape(sessionId: String) async throws -> RevisionInfo {
        RevisionInfo(revId: "rev_1", islandId: "caffeine_tracker", parentRevId: nil, schemaRev: 2, summary: "ok", createdAtMs: 0, isHead: true)
    }

    func discardShape(sessionId: String) async throws {}
    func cancelRefine(sessionId: String) async throws {}
    func listRevisions(islandId: String) async throws -> [RevisionInfo] { try await inner.listRevisions(islandId: islandId) }
    func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo { try await inner.rollbackToRevision(islandId: islandId, revId: revId) }
    func exportIslandJson(islandId: String) async throws -> String { try await inner.exportIslandJson(islandId: islandId) }
    func deleteIsland(islandId: String, nowMs: Int64) async throws { try await inner.deleteIsland(islandId: islandId, nowMs: nowMs) }
    func reorderIslands(orderedIslandIds: [String]) async throws { try await inner.reorderIslands(orderedIslandIds: orderedIslandIds) }
    func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws { try await inner.deleteRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs) }
    func restoreBuiltInSeeds() async throws -> [String] { try await inner.restoreBuiltInSeeds() }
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

private func makeMinimalArena() -> ResolvedArena {
    ResolvedArena(
        snapshotSeq: 1,
        refreshPolicy: .onMutationOnly,
        rootIndex: 0,
        nodes: [
            FlatResolvedNode(
                irNodeId: "page_home",
                renderId: "page_home",
                kind: .page(PageProps(title: "Home"))
            ),
        ]
    )
}

@Suite("Graceful Degradation & Capability Boundary Tests")
struct GracefulBoundaryTests {
    @Test("Coordinator enters friendly unsupported state on round 1 and alternative pill triggers immediate generation")
    @MainActor
    func testUnsupportedStateAndAlternativeTrigger() async {
        let alt = UnsupportedAlternative(
            label: "手动记录条码清单",
            prompt: "创建一个支持手动输入条码和备注的本地物品清单"
        )
        let arena = makeMinimalArena()
        let stubEngine = BoundaryStubEngine(nextSteps: [
            .unsupportedCapability(
                reason: "当前离线沙箱不支持调用摄像头扫码。",
                alternatives: [alt]
            ),
            .readyForPreview(
                sessionId: "sess_2",
                summary: "创建手动物品清单",
                changeItems: [],
                diffCounts: .zero,
                previewArena: arena,
                degradationNote: "已用本地列表与搜索替代扫码检索。"
            ),
        ])
        let service = HolmEngineService(client: stubEngine)
        let llm = StubLlmClient(responses: [
            #"{"kind":"unsupported"}"#,
            #"{"kind":"create_island"}"#,
        ])
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)
        let scopeKey = "__create__#__root__"

        let task1 = coordinator.startShaping(
            islandId: nil,
            targetIrNodeId: nil,
            instruction: "调用摄像头扫码入库"
        )
        await task1.value

        #expect(await llm.callCount == 1)
        #expect(await stubEngine.stepCount == 1)
        guard case let .unsupported(reason, alternatives) = coordinator.phase else {
            Issue.record("Expected unsupported phase, got \(coordinator.phase)")
            return
        }
        #expect(reason.contains("摄像头扫码"))
        #expect(alternatives == [alt])
        #expect(coordinator.degradationNote == nil)

        // Clicking an alternative pill fills the prompt draft and immediately runs shaping.
        let task2 = coordinator.applyUnsupportedAlternative(
            alt,
            scopeKey: scopeKey,
            islandId: nil,
            targetIrNodeId: nil
        )
        await task2.value

        #expect(coordinator.draftText(for: scopeKey) == alt.prompt)
        #expect(await llm.callCount == 2)
        #expect(coordinator.isPreviewReady)
        #expect(coordinator.degradationNote == "已用本地列表与搜索替代扫码检索。")
    }

    @Test("degradationNote survives restorePreviousPreview after unsupported refine")
    @MainActor
    func testDegradationNotePreservedAcrossUnsupportedRefine() async {
        let arena = makeMinimalArena()
        let stubEngine = BoundaryStubEngine(nextSteps: [
            .readyForPreview(
                sessionId: "sess_1",
                summary: "看板转为分段筛选视图",
                changeItems: [],
                diffCounts: .zero,
                previewArena: arena,
                degradationNote: "已将拖拽看板等价实现为状态分段 + 一键流转。"
            ),
            .unsupportedCapability(
                reason: "当前版本不支持后台定时推送。",
                alternatives: [
                    UnsupportedAlternative(label: "首页提醒条", prompt: "增加今日待办提醒条"),
                ]
            ),
        ])
        let service = HolmEngineService(client: stubEngine)
        let llm = StubLlmClient(responses: ["round0", "round1"])
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)

        await coordinator.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "做一个任务看板").value
        #expect(coordinator.degradationNote == "已将拖拽看板等价实现为状态分段 + 一键流转。")

        await coordinator.refineShaping(instruction: "加上后台推送提醒").value
        guard case .unsupported = coordinator.phase else {
            Issue.record("Expected unsupported phase after refine, got \(coordinator.phase)")
            return
        }
        #expect(coordinator.canRestorePreviousPreview)

        coordinator.restorePreviousPreview()
        #expect(coordinator.isPreviewReady)
        #expect(coordinator.degradationNote == "已将拖拽看板等价实现为状态分段 + 一键流转。")
    }

    @Test("GhostPreviewBanner accepts optional degradationNote and live Rust bridge maps unsupported end-to-end")
    @MainActor
    func testGhostPreviewBannerAndLiveRustUnsupported() async throws {
        let banner = GhostPreviewBanner(
            summary: "改用趋势图",
            changeItems: [],
            degradationNote: "已将热力图等价实现为近 7 日趋势图。",
            onApply: {},
            onDiscard: {}
        )
        #expect(banner.degradationNote == "已将热力图等价实现为近 7 日趋势图。")

        let liveEngine = try LiveHolmEngineClient.inMemory()
        let service = HolmEngineService(client: liveEngine)
        let begin = try await service.beginShape(
            islandId: nil,
            targetIrNodeId: nil,
            userInstruction: "调用第三方天气 API"
        )
        guard case let .needLlm(sessionId, attempt, _, _, _) = begin else {
            Issue.record("Expected needLlm, got \(begin)")
            return
        }
        #expect(attempt == 1)

        let raw = """
        {"kind":"unsupported","reason":"离线沙箱不支持联网天气 API。","alternatives":[{"label":"手动天气日志","prompt":"做一个手动记录每天天气与心情的小岛"}]}
        """
        let step = try await service.stepShape(sessionId: sessionId, rawLlmOutput: raw)
        guard case let .unsupportedCapability(reason, alternatives) = step else {
            Issue.record("Expected unsupportedCapability from live Rust FFI, got \(step)")
            return
        }
        #expect(reason.contains("联网天气"))
        #expect(alternatives.count == 1)
        #expect(alternatives.first?.label == "手动天气日志")
    }

    #if os(macOS)
    @Test("ShaperInputScrollView configures vertical scroller and allows scrolling long multiline prompts")
    @MainActor
    func testMacShaperMultilineEditorScrollsLongPrompt() {
        let longPrompt = (1 ... 40).map { "第 \($0) 行：这是一个很长的复杂需求描述，用来验证输入框可以顺畅纵向滚动而不被裁剪。" }.joined(separator: "\n")
        var boundText = longPrompt
        let editor = ShaperMultilineEditor(
            text: Binding(get: { boundText }, set: { boundText = $0 }),
            placeholder: "Placeholder",
            minHeight: 96,
            maxHeight: 180,
            isEnabled: true
        )
        let hosting = NSHostingView(rootView: editor.frame(width: 280))
        hosting.frame = NSRect(x: 0, y: 0, width: 280, height: 180)
        hosting.layoutSubtreeIfNeeded()

        func findScrollView(in view: NSView) -> ShaperInputScrollView? {
            if let found = view as? ShaperInputScrollView {
                return found
            }
            for sub in view.subviews {
                if let found = findScrollView(in: sub) {
                    return found
                }
            }
            return nil
        }

        let scrollView = findScrollView(in: hosting)
        #expect(scrollView != nil)
        #expect(scrollView?.hasVerticalScroller == true)
        #expect(scrollView?.autohidesScrollers == true)
        if let tv = scrollView?.documentView as? NSTextView {
            tv.layoutManager?.ensureLayout(for: tv.textContainer!)
            #expect(tv.string == longPrompt)
            #expect(tv.isVerticallyResizable == true)
            #expect(tv.frame.height > (scrollView?.contentView.bounds.height ?? 0))
        } else {
            Issue.record("Expected NSTextView as documentView")
        }
    }
    #endif
}
