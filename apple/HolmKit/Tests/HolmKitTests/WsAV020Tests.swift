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
        #expect(GhostQuickRefineAction.switchChart.helpText(hasChart: false).contains("不含图表"))
    }

    @Test("Ghost diff summary formatter renders concise deterministic single-line text")
    func ghostDiffSummaryFormatter() {
        #expect(
            GhostDiffSummaryFormatter.oneLineSummary(added: 0, modified: 0, moved: 0, removed: 0)
                == "无变更"
        )
        let summary = GhostDiffSummaryFormatter.oneLineSummary(
            added: 2,
            modified: 1,
            moved: 0,
            removed: 0,
            schemaChanged: 1
        )
        #expect(summary.contains("新增 2 项"))
        #expect(summary.contains("修改 1 项"))
        #expect(summary.contains("调整 1 项字段"))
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
}
