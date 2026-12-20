import HolmKit
import SwiftUI

/// Renders the currently selected island's live Arena (or Shadow-DB Ghost Preview Arena when active),
/// along with Push/Sheet navigation for sub-views and Escape-Hatch JSON Export / Time Machine sheets.
public struct IslandDetailContainer: View {
    @Bindable public var appModel: HolmAppModel
    @State private var isHoldComparingOriginal: Bool = false
    @State private var isCompareLocked: Bool = false

    /// iOS modal exclusion: a form `.sheet` and the Shaper `.sheet` must never be on screen together.
    /// The request is parked here until the form sheet's `onDismiss` fires, then the Shaper opens.
    @State private var pendingShaperLaunch: PendingShaperLaunch?

    private struct PendingShaperLaunch: Equatable {
        let irNodeId: String
        let suggestedPrompt: String
        let displayLabel: String?
    }

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    private var isGhostPreviewActive: Bool {
        if case .preview = appModel.shaper.phase { return true }
        return false
    }

    /// Container that currently receives Point-to-Edit gestures: sheet > pushed page > main page.
    private var topmostViewId: String {
        appModel.store.presentedSheet?.viewId
            ?? appModel.store.navigationPath.last?.viewId
            ?? appModel.store.currentViewId
    }

    private var openViewIds: Set<String> {
        var ids: Set<String> = [appModel.store.currentViewId]
        for destination in appModel.store.navigationPath {
            ids.insert(destination.viewId)
        }
        if let sheet = appModel.store.presentedSheet {
            ids.insert(sheet.viewId)
        }
        return ids
    }

    /// Shared "AI 修改" entry used by section buttons, context menus, error placeholders and the
    /// Point-to-Edit breadcrumb. The selection was already persisted by `commitForShaper`.
    private func requestAiModify(irNodeId: String, suggestedPrompt: String?) {
        let displayLabel = appModel.pointToEdit.currentSelection?.displayLabel
        if appModel.store.presentedSheet != nil {
            pendingShaperLaunch = PendingShaperLaunch(
                irNodeId: irNodeId,
                suggestedPrompt: suggestedPrompt ?? "",
                displayLabel: displayLabel
            )
            appModel.store.dismissSheet()
            return
        }
        Task {
            await appModel.openShaperForCurrentIsland(
                targetIrNodeId: irNodeId,
                suggestedPrompt: suggestedPrompt ?? "",
                targetDisplayLabel: displayLabel
            )
        }
    }

    private func launchPendingShaperIfNeeded() {
        guard let pending = pendingShaperLaunch else { return }
        pendingShaperLaunch = nil
        Task {
            await appModel.openShaperForCurrentIsland(
                targetIrNodeId: pending.irNodeId,
                suggestedPrompt: pending.suggestedPrompt,
                targetDisplayLabel: pending.displayLabel
            )
        }
    }

    private var accentColor: Color {
        if let accent = appModel.store.currentIslandSummary?.accent {
            return DesignTokens.accentColor(named: accent)
        }
        return .accentColor
    }

    private var isOverlayShortcutSuppressed: Bool {
        SyncShortcutSuppressionPolicy.shouldSuppressOverlayShortcuts(
            isShaperPreviewReady: appModel.shaper.isPreviewReady,
            isFormSheetPresented: appModel.store.presentedSheet != nil,
            isConfirmationPresented: appModel.store.pendingConfirmation != nil,
            isCommandPalettePresented: appModel.isCommandPalettePresented,
            isModelSettingsPresented: appModel.isSettingsPresented,
            isTimeMachinePresented: appModel.isTimeMachinePresented,
            isJsonExportPresented: appModel.exportedJsonContent != nil,
            isShaperPresented: appModel.isShaperPresented,
            isSyncOverlayPresented: appModel.isSyncOverlayPresented
        )
    }

    private var isBaseShortcutSuppressed: Bool {
        SyncShortcutSuppressionPolicy.shouldSuppressBaseShortcuts(
            isOverlaySuppressed: isOverlayShortcutSuppressed,
            hasPushedDestination: !appModel.store.navigationPath.isEmpty
        )
    }

    private var isFormSheetShortcutSuppressed: Bool {
        SyncShortcutSuppressionPolicy.shouldSuppressFormSheetShortcuts(
            isConfirmationPresented: appModel.store.pendingConfirmation != nil,
            isCommandPalettePresented: appModel.isCommandPalettePresented,
            isModelSettingsPresented: appModel.isSettingsPresented,
            isTimeMachinePresented: appModel.isTimeMachinePresented,
            isJsonExportPresented: appModel.exportedJsonContent != nil,
            isSyncOverlayPresented: appModel.isSyncOverlayPresented
        )
    }

    private var navigationPathBinding: Binding<[RouteDestination]> {
        Binding(
            get: { appModel.store.navigationPath },
            set: { appModel.store.navigationPath = $0 }
        )
    }

    private var pushedDestinationBinding: Binding<RouteDestination?> {
        Binding(
            get: { appModel.store.navigationPath.last },
            set: { newValue in
                if newValue == nil, !appModel.store.navigationPath.isEmpty {
                    appModel.store.navigationPath.removeLast()
                }
            }
        )
    }

    public var body: some View {
        #if os(macOS)
        NavigationStack(path: navigationPathBinding) {
            detailContent
                .navigationDestination(for: RouteDestination.self) { destination in
                    pushedDestinationView(destination)
                }
        }
        #else
        detailContent
            .navigationDestination(item: pushedDestinationBinding) { destination in
                pushedDestinationView(destination)
            }
        #endif
    }

    private var detailContent: some View {
        VStack(spacing: 0) {
            if let syncCoordinator = appModel.syncCoordinator {
                SyncAlertBannerView(
                    coordinator: syncCoordinator,
                    islandId: appModel.store.currentIslandId,
                    onOpenTimeMachine: { appModel.isTimeMachinePresented = true },
                    onOpenSyncSettings: { appModel.openSyncSettings() }
                )
            }

            if appModel.isShaperPreviewVisible,
               case let .preview(_, summary, changeItems, previewArena) = appModel.shaper.phase {
                let canCompareOriginal = (appModel.shaper.targetIslandId != nil && appModel.store.arena != nil)
                let isComparingOriginal = canCompareOriginal && (isHoldComparingOriginal || isCompareLocked)
                let displayedArena = isComparingOriginal ? (appModel.store.arena ?? previewArena) : previewArena

                let hasChart = previewArena.nodes.contains { node in
                    if case .chart = node.kind { return true }
                    return false
                }

                VStack(spacing: 0) {
                    previewComparisonHeaderBar(
                        isComparingOriginal: isComparingOriginal,
                        schemaRev: appModel.store.currentIslandSummary?.schemaRev
                    )

                    Divider()

                    ArenaRootView(
                        arena: displayedArena,
                        store: appModel.store,
                        viewId: "home",
                        accentColor: accentColor,
                        isPreviewMode: true,
                        isShortcutSuppressed: true
                    )
                }

                Divider()

                GhostPreviewBanner(
                    summary: summary,
                    changeItems: changeItems,
                    canCompareOriginal: canCompareOriginal,
                    isCompareLocked: isCompareLocked,
                    refinementRound: appModel.shaper.refinementRound,
                    hasChart: hasChart,
                    onQuickRefine: { instruction in
                        appModel.shaper.refineShaping(
                            instruction: instruction,
                            targetIrNodeId: appModel.shaper.targetIrNodeId
                        )
                    },
                    onHoldComparingChanged: { holding in
                        isHoldComparingOriginal = holding
                    },
                    onToggleCompareLock: {
                        isCompareLocked.toggle()
                    },
                    onApply: {
                        Task {
                            do {
                                try await appModel.applyShaperPreview()
                            } catch {
                                appModel.store.activeToast = ToastMessage(
                                    message: error.localizedDescription,
                                    tone: .critical
                                )
                            }
                        }
                    },
                    onDiscard: {
                        Task {
                            isHoldComparingOriginal = false
                            isCompareLocked = false
                            await appModel.shaper.discardOrCancel()
                        }
                    }
                )
            } else if let arena = appModel.store.arena {
                ArenaRootView(
                    arena: arena,
                    store: appModel.store,
                    viewId: appModel.store.currentViewId,
                    accentColor: accentColor,
                    isPreviewMode: false,
                    isShortcutSuppressed: isBaseShortcutSuppressed,
                    onRequestAiModify: { irNodeId, suggestedPrompt in
                        requestAiModify(irNodeId: irNodeId, suggestedPrompt: suggestedPrompt)
                    },
                    pointToEdit: appModel.pointToEdit
                )
            } else if appModel.store.isLoading {
                ProgressView("正在加载小岛...")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView(
                    "选择或创建一个小岛",
                    systemImage: "circle.hexagongrid",
                    description: Text("从列表选择一个内置种子岛，或让 Shaper 帮你新建一座。")
                )
            }
        }
        .onChange(of: isGhostPreviewActive, initial: true) { _, isPreview in
            appModel.pointToEdit.setPreviewBlocked(isPreview)
        }
        .onChange(of: appModel.isSyncOverlayPresented, initial: true) { _, isBlocked in
            appModel.pointToEdit.setModalBlocked(isBlocked)
        }
        .onChange(of: topmostViewId, initial: true) { _, viewId in
            appModel.pointToEdit.setTopmostViewId(viewId)
        }
        .onChange(of: openViewIds) { _, ids in
            appModel.pointToEdit.prune(keeping: ids)
        }
        .onChange(of: appModel.isShaperPresented) { _, presented in
            if !presented {
                appModel.pointToEdit.releaseCommitted()
                appModel.pointToEdit.prune(keeping: openViewIds)
            }
        }
        .syncHotReloadObserver(store: appModel.store, adapter: appModel.syncHotReloadAdapter)
        .onChange(of: appModel.shaper.isPreviewReady) { _, isPreview in
            if !isPreview {
                isHoldComparingOriginal = false
                isCompareLocked = false
            }
        }
        .sheet(
            item: Binding(
                get: { appModel.store.presentedSheet },
                set: { if $0 == nil { appModel.store.dismissSheet() } }
            ),
            onDismiss: {
                launchPendingShaperIfNeeded()
            }
        ) { destination in
            NavigationStack {
                Group {
                    if let sheetArena = appModel.store.sheetArena {
                        ArenaRootView(
                            arena: sheetArena,
                            store: appModel.store,
                            viewId: destination.viewId,
                            accentColor: accentColor,
                            isShortcutSuppressed: isFormSheetShortcutSuppressed,
                            onRequestAiModify: { irNodeId, suggestedPrompt in
                                requestAiModify(irNodeId: irNodeId, suggestedPrompt: suggestedPrompt)
                            },
                            pointToEdit: appModel.pointToEdit
                        )
                    } else {
                        ProgressView("加载表单...")
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("取消") {
                            appModel.store.dismissSheet()
                        }
                    }
                    // `.sheet` content is a separate view tree with its own host; it needs its own entry
                    // point to selection mode (the main window's toolbar is not reachable while modal).
                    ToolbarItem(placement: .primaryAction) {
                        PointToEditToggleButton(appModel: appModel, compact: true)
                    }
                }
            }
            #if os(macOS)
            .frame(minWidth: 420, minHeight: 440)
            #endif
        }
        .sheet(isPresented: $appModel.isTimeMachinePresented) {
            TimeMachineView(store: appModel.store, syncCoordinator: appModel.syncCoordinator) {
                appModel.isTimeMachinePresented = false
            }
            #if os(macOS)
            .frame(minWidth: 480, minHeight: 420)
            #endif
        }
        .sheet(
            isPresented: Binding(
                get: { appModel.exportedJsonContent != nil },
                set: { if !$0 { appModel.exportedJsonContent = nil } }
            )
        ) {
            if let json = appModel.exportedJsonContent {
                JsonExportSheet(
                    islandName: appModel.store.currentIslandSummary?.name ?? "Holm Island",
                    jsonContent: json
                ) {
                    appModel.exportedJsonContent = nil
                }
                #if os(macOS)
                .frame(minWidth: 520, minHeight: 440)
                #endif
            }
        }
    }

    @ViewBuilder
    private func previewComparisonHeaderBar(isComparingOriginal: Bool, schemaRev: Int64?) -> some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            previewComparisonPill(
                isComparingOriginal: isComparingOriginal,
                schemaRev: schemaRev
            )
            Text(
                isComparingOriginal
                    ? "正在对照原版视图"
                    : "沙箱真实数据预览 · 未写入原岛"
            )
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, DesignTokens.Spacing.md)
        .frame(minHeight: 32)
        .background(DesignTokens.cardBackground)
    }

    @ViewBuilder
    private func previewComparisonPill(isComparingOriginal: Bool, schemaRev: Int64?) -> some View {
        HStack(spacing: 5) {
            Image(systemName: isComparingOriginal ? "eye.fill" : "theatermasks.fill")
                .font(.caption2)
            Text(isComparingOriginal ? "原版对照 (v\(schemaRev ?? 1))" : "Ghost 预览")
                .font(.caption.weight(.semibold))
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 3)
        .foregroundStyle(isComparingOriginal ? Color.primary : Color.accentColor)
        .background(
            isComparingOriginal
                ? Color.primary.opacity(0.06)
                : Color.accentColor.opacity(0.12),
            in: Capsule()
        )
        .overlay(
            Capsule()
                .strokeBorder(
                    isComparingOriginal ? DesignTokens.subtleBorder : Color.accentColor.opacity(0.28),
                    lineWidth: 1
                )
        )
    }

    @ViewBuilder
    private func pushedDestinationView(_ destination: RouteDestination) -> some View {
        if let pushedArena = appModel.store.arena(for: destination) {
            ArenaRootView(
                arena: pushedArena,
                store: appModel.store,
                viewId: destination.viewId,
                accentColor: accentColor,
                isPreviewMode: false,
                isShortcutSuppressed: isOverlayShortcutSuppressed
                    || appModel.store.navigationPath.last?.id != destination.id,
                onRequestAiModify: { irNodeId, suggestedPrompt in
                    requestAiModify(irNodeId: irNodeId, suggestedPrompt: suggestedPrompt)
                },
                pointToEdit: appModel.pointToEdit
            )
        } else {
            ProgressView("加载页面...")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

/// Toolbar toggle for Point-to-Edit selection mode (main window, pushed pages and `.sheet` toolbars).
public struct PointToEditToggleButton: View {
    @Bindable public var appModel: HolmAppModel
    public let compact: Bool

    public init(appModel: HolmAppModel, compact: Bool = false) {
        self.appModel = appModel
        self.compact = compact
    }

    private var isDisabled: Bool {
        appModel.store.currentIslandId == nil
            || appModel.pointToEdit.isPreviewBlocked
            || appModel.shaper.isPreviewReady
    }

    public var body: some View {
        let isOn = appModel.pointToEdit.isSelectionMode
        Button {
            appModel.pointToEdit.toggleSelectionMode()
        } label: {
            if compact {
                Image(systemName: isOn ? "scope" : "viewfinder")
            } else {
                Label("点选组件", systemImage: isOn ? "scope" : "viewfinder")
            }
        }
        .disabled(isDisabled)
        .accessibilityLabel(isOn ? "退出点选组件" : "点选组件")
        .help(isOn ? "退出点选模式 (Esc)" : "点选任意组件并交给 Shaper 定向修改")
    }
}
