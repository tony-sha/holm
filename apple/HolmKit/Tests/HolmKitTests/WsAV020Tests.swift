import Testing
import SwiftUI
@testable import HolmKit

@Suite("WS-A v0.2.0: Ghost Banner, Point-to-Edit Guards & Shortcut Suppression")
struct WsAV020Tests {
    @Test("Ghost quick refine actions expose deterministic instructions and chart gating")
    func ghostQuickRefineActions() {
        #expect(GhostQuickRefineAction.allCases.count == 3)
        #expect(GhostQuickRefineAction.compact.isEnabled(hasChart: false))
        #expect(GhostQuickRefineAction.compact.isEnabled(hasChart: true))
        #expect(GhostQuickRefineAction.simplify.isEnabled(hasChart: false))
        #expect(GhostQuickRefineAction.simplify.isEnabled(hasChart: true))
        #expect(!GhostQuickRefineAction.switchChart.isEnabled(hasChart: false))
        #expect(GhostQuickRefineAction.switchChart.isEnabled(hasChart: true))
        let isEn = HolmKitL10n.isEnglish()
        #expect(
            GhostQuickRefineAction.switchChart.helpText(hasChart: false)
                .contains(isEn ? "no chart" : "不含图表")
        )
    }

    @Test("Ghost diff summary formatter renders concise deterministic single-line text")
    func ghostDiffSummaryFormatter() {
        let isEn = HolmKitL10n.isEnglish()
        #expect(
            GhostDiffSummaryFormatter.oneLineSummary(added: 0, modified: 0, moved: 0, removed: 0)
                == (isEn ? "No changes" : "无变更")
        )
        let summary = GhostDiffSummaryFormatter.oneLineSummary(
            added: 2,
            modified: 1,
            moved: 0,
            removed: 0,
            schemaChanged: 1
        )
        #expect(summary.contains(isEn ? "+2 added" : "新增 2 项"))
        #expect(summary.contains(isEn ? "1 modified" : "修改 1 项"))
        #expect(summary.contains(isEn ? "1 schema" : "调整 1 项字段"))
        #expect(summary.contains(" · "))
    }

    @Test("Ghost 4-stage enum preserves deterministic order")
    func ghostStageOrdering() {
        #expect(GhostShapeStage.allCases == [
            .understandingIntent,
            .generatingStructure,
            .validatingGates,
            .renderingPreview,
        ])
    }

    @Test("PointToEditController modal blocking suspends mode while preserving selection")
    @MainActor
    func pointToEditModalBlockingPreservesSelection() {
        let controller = PointToEditController()
        controller.setTopmostViewId("home")
        #expect(controller.enterSelectionMode())

        let selection = PointToEditSelection(
            viewId: "home",
            renderId: "metric_card_1",
            irNodeId: "metric_card_1",
            nodeType: "metric_card",
            displayLabel: "今日咖啡因",
            ancestorPath: [],
            breadcrumbPath: [
                AncestorBreadcrumbItem(
                    renderId: "metric_card_1",
                    irNodeId: "metric_card_1",
                    nodeType: "metric_card",
                    displayLabel: "今日咖啡因",
                    depth: 0
                )
            ]
        )
        controller.select(selection)

        controller.setModalBlocked(true)
        #expect(controller.isModalBlocked)
        #expect(!controller.isSelectionMode)
        #expect(!controller.isActiveHost(viewId: "home"))
        #expect(!controller.enterSelectionMode())
        // Temporary modal must preserve selection for when the overlay dismisses.
        #expect(controller.activeSelection(for: "home") == selection)

        controller.setModalBlocked(false)
        #expect(!controller.isModalBlocked)
        #expect(controller.enterSelectionMode())
        #expect(controller.isActiveHost(viewId: "home"))
    }

    @Test("SyncShortcutSuppressionPolicy keeps Point-to-Edit active when Shaper Inspector is open")
    func pointToEditShortcutSuppressionPolicy() {
        // Shaper Inspector open suppresses overlay shortcuts, NOT Point-to-Edit shortcuts.
        #expect(
            SyncShortcutSuppressionPolicy.shouldSuppressOverlayShortcuts(
                isShaperPreviewReady: false,
                isFormSheetPresented: false,
                isConfirmationPresented: false,
                isCommandPalettePresented: false,
                isModelSettingsPresented: false,
                isTimeMachinePresented: false,
                isJsonExportPresented: false,
                isShaperPresented: true,
                isSyncOverlayPresented: false
            )
        )
        #expect(
            !SyncShortcutSuppressionPolicy.shouldSuppressPointToEditShortcuts(
                isShaperPreviewReady: false,
                isFormSheetPresented: false,
                isConfirmationPresented: false,
                isCommandPalettePresented: false,
                isModelSettingsPresented: false,
                isTimeMachinePresented: false,
                isJsonExportPresented: false,
                isSyncOverlayPresented: false
            )
        )

        // New batch/island import modal flags suppress overlay, form sheet, and Point-to-Edit shortcuts.
        #expect(
            SyncShortcutSuppressionPolicy.shouldSuppressPointToEditShortcuts(
                isShaperPreviewReady: false,
                isFormSheetPresented: false,
                isConfirmationPresented: false,
                isCommandPalettePresented: false,
                isModelSettingsPresented: false,
                isTimeMachinePresented: false,
                isJsonExportPresented: false,
                isSyncOverlayPresented: false,
                isBatchImportPresented: true
            )
        )
        #expect(
            SyncShortcutSuppressionPolicy.shouldSuppressPointToEditShortcuts(
                isShaperPreviewReady: false,
                isFormSheetPresented: false,
                isConfirmationPresented: false,
                isCommandPalettePresented: false,
                isModelSettingsPresented: false,
                isTimeMachinePresented: false,
                isJsonExportPresented: false,
                isSyncOverlayPresented: false,
                isIslandImportPresented: true
            )
        )
        #expect(
            SyncShortcutSuppressionPolicy.shouldSuppressOverlayShortcuts(
                isShaperPreviewReady: false,
                isFormSheetPresented: false,
                isConfirmationPresented: false,
                isCommandPalettePresented: false,
                isModelSettingsPresented: false,
                isTimeMachinePresented: false,
                isJsonExportPresented: false,
                isShaperPresented: false,
                isSyncOverlayPresented: false,
                isBatchImportPresented: true
            )
        )
        #expect(
            SyncShortcutSuppressionPolicy.shouldSuppressFormSheetShortcuts(
                isConfirmationPresented: false,
                isCommandPalettePresented: false,
                isModelSettingsPresented: false,
                isTimeMachinePresented: false,
                isJsonExportPresented: false,
                isSyncOverlayPresented: false,
                isIslandImportPresented: true
            )
        )
    }

    @Test("GhostPreviewBanner and PointToEditHost accept v0.2.0 closure & suppression parameters")
    @MainActor
    func bannerAndHostInitializers() {
        var refined: String?
        let banner = GhostPreviewBanner(
            summary: "测试摘要",
            changeItems: [],
            hasChart: true,
            onQuickRefine: { refined = $0 },
            onApply: {},
            onDiscard: {}
        )
        banner.onQuickRefine?(GhostQuickRefineAction.compact.instruction)
        #expect(refined == GhostQuickRefineAction.compact.instruction)

        let host = PointToEditHost(
            viewId: "home",
            controller: nil,
            isShortcutSuppressed: true
        ) {
            Text("content")
        }
        #expect(host.isShortcutSuppressed)

        let bar = SelectionBreadcrumbBar(
            selection: nil,
            isShortcutSuppressed: true,
            onSelectLevel: { _ in },
            onAiModify: {},
            onExit: {}
        )
        #expect(bar.isShortcutSuppressed)
    }

    @Test("New Island (L3) preview supports module-granularity targetIrNodeId refinement and exits cleanly on Apply/Discard")
    @MainActor
    func newIslandPreviewPointToEditAndCleanExit() async throws {
        actor RecordingEngine: HolmEngineClient {
            let inner = PreviewMockEngineClient()
            var recordedRefineTargets: [String?] = []

            func listIslands() async throws -> [IslandSummary] { try await inner.listIslands() }
            func loadIslandSnapshot(islandId: String, viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ResolvedArena {
                try await inner.loadIslandSnapshot(islandId: islandId, viewId: viewId, params: params, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
            }
            func executeAction(islandId: String, actionId: String, args: [String: HolmValue], formDraft: [String: HolmValue], viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ActionOutcome {
                try await inner.executeAction(islandId: islandId, actionId: actionId, args: args, formDraft: formDraft, viewId: viewId, params: params, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
            }
            func beginShape(islandId: String?, targetIrNodeId: String?, userInstruction: String) async throws -> ShapeStep {
                try await inner.beginShape(islandId: islandId, targetIrNodeId: targetIrNodeId, userInstruction: userInstruction)
            }
            func refineShape(sessionId: String, followUpInstruction: String, targetIrNodeId: String?) async throws -> ShapeStep {
                recordedRefineTargets.append(targetIrNodeId)
                return try await inner.refineShape(sessionId: sessionId, followUpInstruction: followUpInstruction, targetIrNodeId: targetIrNodeId)
            }
            func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep {
                try await inner.stepShape(sessionId: sessionId, rawLlmOutput: rawLlmOutput)
            }
            func commitShape(sessionId: String) async throws -> RevisionInfo {
                try await inner.commitShape(sessionId: sessionId)
            }
            func discardShape(sessionId: String) async throws {
                try await inner.discardShape(sessionId: sessionId)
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

        let recorder = RecordingEngine()
        let service = HolmEngineService(client: recorder)
        let llm = StubLlmClient(responses: [
            "{\"kind\":\"create_island\"}",
            "{\"kind\":\"patch_ops\",\"ops\":[]}",
        ])
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)

        let createTask = coordinator.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "做一个读书笔记岛")
        await createTask.value
        #expect(coordinator.isNewIslandPreviewReady)

        // Pick a module in the L3 preview and issue a scoped follow-up refinement.
        coordinator.setPreviewTarget(irNodeId: "card_books_total", displayLabel: "总阅读页数")
        #expect(coordinator.previewTargetIrNodeId == "card_books_total")
        #expect(coordinator.previewTargetDisplayLabel == "总阅读页数")

        let refineTask = coordinator.refineShaping(instruction: "改成 accent 色调并突出本周增量")
        await refineTask.value

        let targets = await recorder.recordedRefineTargets
        #expect(targets == ["card_books_total"])
        #expect(coordinator.previewTargetIrNodeId == nil)
        #expect(coordinator.targetIrNodeId == nil)

        // Setting another preview target and discarding clears it cleanly.
        coordinator.setPreviewTarget(irNodeId: "chart_weekly", displayLabel: "本周趋势")
        await coordinator.discardOrCancel()
        #expect(coordinator.previewTargetIrNodeId == nil)
        #expect(coordinator.previewTargetDisplayLabel == nil)

        // Verify RenderContext allowPointToEditInPreview gate stays false by default.
        let store = IslandStore(engine: service)
        let emptyArena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [])
        let defaultPreview = ArenaRootView(arena: emptyArena, store: store, isPreviewMode: true)
        #expect(!defaultPreview.allowPointToEditInPreview)
        let interactivePreview = ArenaRootView(arena: emptyArena, store: store, isPreviewMode: true, allowPointToEditInPreview: true)
        #expect(interactivePreview.allowPointToEditInPreview)
    }
}
