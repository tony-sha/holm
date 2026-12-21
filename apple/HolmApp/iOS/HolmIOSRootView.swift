#if os(iOS)
import HolmKit
import SwiftUI

/// iOS 18+ root shell powered by `NavigationStack`, half-screen Shaper `.sheet`,
/// and declarative `.sensoryFeedback` triggered by `ActionOutcome.haptic`.
public struct HolmIOSRootView: View {
    @Bindable public var appModel: HolmAppModel
    @State private var navigationPath: [String] = []
    @State private var pendingOpenSettings: Bool = false
    @State private var isTodaySpacePresented: Bool = false
    @State private var isRoutineInboxPresented: Bool = false
    @State private var todaySpaceStore: TodaySpaceStore?
    @State private var routineInboxStore: RoutineInboxStore?

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    private func ensureV060Stores() {
        if todaySpaceStore == nil {
            todaySpaceStore = TodaySpaceStore(engine: appModel.engineService.client)
        }
        if routineInboxStore == nil {
            routineInboxStore = RoutineInboxStore(
                engine: appModel.engineService.client,
                reminderScheduler: appModel.reminderScheduler
            )
        }
    }

    public var body: some View {
        NavigationStack(path: $navigationPath) {
            HolmHubListView(
                appModel: appModel,
                isTodaySpaceActive: isTodaySpacePresented,
                unreadBriefingCount: routineInboxStore?.unreadCount ?? 0,
                onOpenTodaySpace: {
                    ensureV060Stores()
                    isTodaySpacePresented = true
                },
                onOpenRoutineInbox: {
                    ensureV060Stores()
                    isRoutineInboxPresented = true
                }
            )
                .toolbar {
                    ToolbarItemGroup(placement: .topBarTrailing) {
                        if let syncCoordinator = appModel.syncCoordinator {
                            SyncStatusPillView(coordinator: syncCoordinator) {
                                appModel.openSyncSettings()
                            }
                        }

                        ModelQuickSwitcher(store: appModel.modelHub, compact: true) {
                            appModel.isSettingsPresented = true
                        }
                    }
                }
                .navigationDestination(for: String.self) { islandId in
                    IslandDetailContainer(appModel: appModel)
                        .task(id: islandId) {
                            await appModel.selectIsland(islandId)
                        }
                        .toolbar {
                            ToolbarItemGroup(placement: .topBarTrailing) {
                                let isEnglish = appModel.appLanguage.isEnglish()
                                let hasIsland = appModel.store.currentIslandId != nil

                                ModelQuickSwitcher(store: appModel.modelHub, compact: true) {
                                    appModel.isSettingsPresented = true
                                }

                                PointToEditToggleButton(appModel: appModel, compact: true)

                                Button {
                                    Task { await appModel.openShaperForCurrentIsland() }
                                } label: {
                                    Label(isEnglish ? "Shape" : "塑岛", systemImage: "sparkles")
                                }
                                .accessibilityLabel(isEnglish ? "Shape" : "塑岛")

                                Menu {
                                    if let createFormViewId = appModel.currentIslandCreateFormViewId, hasIsland {
                                        Button {
                                            Task {
                                                await appModel.store.loadSheetView(
                                                    RouteDestination(viewId: createFormViewId, params: [:])
                                                )
                                            }
                                        } label: {
                                            Label(
                                                isEnglish ? "Quick Log" : "记一笔",
                                                systemImage: "plus.circle"
                                            )
                                        }
                                    }

                                    Section(isEnglish ? "Import" : "导入") {
                                        Button {
                                            Task { await appModel.openBatchImport() }
                                        } label: {
                                            Label(
                                                isEnglish
                                                    ? "Batch Import Records (CSV / JSON / Text)…"
                                                    : "批量导入记录（CSV / JSON / 文本）…",
                                                systemImage: "tablecells.badge.ellipsis"
                                            )
                                        }
                                        .disabled(!hasIsland)

                                        Button {
                                            appModel.isIslandImportFilePickerPresented = true
                                        } label: {
                                            Label(
                                                isEnglish
                                                    ? "Import Island or Blueprint (.html / .holm.json / holm://)…"
                                                    : "导入小岛或蓝图（.html / .holm.json / holm://）…",
                                                systemImage: "square.stack.3d.down.forward"
                                            )
                                        }
                                    }

                                    Section(isEnglish ? "Share & Export" : "分享与导出") {
                                        Button {
                                            Task { await appModel.exportCurrentIsland(initialFormat: .htmlTemplate) }
                                        } label: {
                                            Label(
                                                isEnglish
                                                    ? "Export Offline Single-File HTML…"
                                                    : "导出单文件离线 HTML…",
                                                systemImage: "doc.richtext"
                                            )
                                        }
                                        .disabled(!hasIsland)

                                        Button {
                                            Task { await appModel.exportCurrentIsland(initialFormat: .packageJson) }
                                        } label: {
                                            Label(
                                                isEnglish
                                                    ? "Export Data Package (.holm.json)…"
                                                    : "导出数据包 (.holm.json)…",
                                                systemImage: "doc.badge.gearshape"
                                            )
                                        }
                                        .disabled(!hasIsland)

                                        Button {
                                            Task { await appModel.exportCurrentIsland(initialFormat: .htmlTemplate, openPosterInitially: true) }
                                        } label: {
                                            Label(
                                                isEnglish
                                                    ? "Create Blueprint Poster…"
                                                    : "生成创意蓝图海报…",
                                                systemImage: "qrcode.viewfinder"
                                            )
                                        }
                                        .disabled(!hasIsland)
                                    }

                                    Section(isEnglish ? "Appearance & Automation" : "外观与自动化") {
                                        Button {
                                            appModel.isThemeStudioPresented = true
                                        } label: {
                                            Label(
                                                isEnglish ? "Appearance & Theme…" : "外观主题…",
                                                systemImage: "paintpalette"
                                            )
                                        }
                                        .disabled(!hasIsland)

                                        Button {
                                            appModel.isRemindersPresented = true
                                        } label: {
                                            Label(
                                                isEnglish ? "Reminders…" : "提醒设置…",
                                                systemImage: "bell.badge"
                                            )
                                        }

                                        Button {
                                            ensureV060Stores()
                                            isRoutineInboxPresented = true
                                        } label: {
                                            Label(
                                                isEnglish ? "Routine Briefings…" : "例行简报箱…",
                                                systemImage: "tray.full"
                                            )
                                        }

                                        Button {
                                            Task { await appModel.openCrossIslandGrants() }
                                        } label: {
                                            Label(
                                                isEnglish ? "Cross-Island Links & Permissions…" : "跨岛联动与权限…",
                                                systemImage: "point.3.connected.trianglepath.dotted"
                                            )
                                        }
                                    }

                                    Section(isEnglish ? "Manage & Settings" : "管理与设置") {
                                        Button {
                                            appModel.layoutEditorState.toggleEditing()
                                        } label: {
                                            Label(
                                                isEnglish ? "Adjust Layout" : "调整布局",
                                                systemImage: "slider.horizontal.3"
                                            )
                                        }
                                        .disabled(!hasIsland)

                                        Button {
                                            appModel.isDataToIslandPresented = true
                                        } label: {
                                            Label(
                                                isEnglish ? "Create Island from Data…" : "从数据创建小岛…",
                                                systemImage: "tablecells.badge.ellipsis"
                                            )
                                        }

                                        Button {
                                            appModel.isMarkdownSyncPresented = true
                                        } label: {
                                            Label(
                                                isEnglish ? "Markdown Folder Sync…" : "Markdown 文件夹同步…",
                                                systemImage: "folder.badge.gearshape"
                                            )
                                        }
                                        .disabled(!hasIsland)

                                        Button {
                                            appModel.isTimeMachinePresented = true
                                        } label: {
                                            Label(
                                                isEnglish ? "Version History…" : "版本历史…",
                                                systemImage: "clock.arrow.circlepath"
                                            )
                                        }
                                        .disabled(!hasIsland)

                                        if appModel.syncCoordinator != nil {
                                            Button {
                                                appModel.openSyncSettings()
                                            } label: {
                                                Label(
                                                    isEnglish ? "Sync Settings…" : "跨端同步设置…",
                                                    systemImage: "arrow.triangle.2.circlepath.icloud"
                                                )
                                            }
                                        }

                                        Button {
                                            appModel.isPreferencesPresented = true
                                        } label: {
                                            Label(
                                                isEnglish ? "Preferences…" : "偏好设置…",
                                                systemImage: "gearshape"
                                            )
                                        }

                                        Button {
                                            appModel.isSettingsPresented = true
                                        } label: {
                                            Label(
                                                isEnglish ? "Models & Providers…" : "模型与渠道…",
                                                systemImage: "cpu"
                                            )
                                        }
                                    }

                                    if let current = appModel.store.currentIslandSummary {
                                        Divider()
                                        Button(role: .destructive) {
                                            appModel.requestDeleteIsland(current)
                                        } label: {
                                            Label(
                                                isEnglish ? "Delete Island…" : "删除小岛…",
                                                systemImage: "trash"
                                            )
                                        }
                                    }
                                } label: {
                                    Label(isEnglish ? "More" : "更多", systemImage: "ellipsis.circle")
                                }
                            }
                        }
                }
        }
        .sheet(
            isPresented: $appModel.isShaperPresented,
            onDismiss: {
                if pendingOpenSettings {
                    pendingOpenSettings = false
                    appModel.isSettingsPresented = true
                }
            }
        ) {
            let req = appModel.shaperRequest
            ShaperOverlayView(
                coordinator: appModel.shaper,
                store: appModel.store,
                modelHub: appModel.modelHub,
                islandId: appModel.activeShaperScope.islandId,
                targetIrNodeId: req?.targetIrNodeId,
                initialPrompt: req?.initialPrompt ?? "",
                draftScopePrefix: req?.draftScopePrefix,
                targetDisplayLabel: req?.targetDisplayLabel,
                isSelectionMode: appModel.pointToEdit.isSelectionMode,
                isShortcutSuppressed: appModel.isSyncOverlayPresented,
                agentController: appModel.agentController,
                onOpenHistoryRollback: {
                    appModel.isShaperPresented = false
                    appModel.isTimeMachinePresented = true
                },
                onNewConversation: {
                    Task {
                        await appModel.agentController.startNewConversation(
                            for: appModel.activeShaperScope.islandId
                        )
                    }
                },
                onOpenModelSettings: {
                    appModel.shaper.returnToShaperAfterSettings = true
                    pendingOpenSettings = true
                    appModel.isShaperPresented = false
                },
                onStartDemo: {
                    Task {
                        await appModel.runShaperDemo()
                    }
                },
                onApplyPreview: {
                    _ = try await appModel.applyShaperPreview()
                }
            ) {
                appModel.isShaperPresented = false
            }
            .presentationDetents([.medium, .large])
            .presentationDragIndicator(.visible)
        }
        .sheet(
            isPresented: $appModel.isSettingsPresented,
            onDismiss: {
                if appModel.returnToBatchImportAfterSettings {
                    appModel.returnToBatchImportAfterSettings = false
                    appModel.isBatchImportPresented = true
                } else if appModel.shaper.returnToShaperAfterSettings {
                    appModel.shaper.returnToShaperAfterSettings = false
                    appModel.isShaperPresented = true
                }
            }
        ) {
            ByokSettingsView(appModel: appModel)
        }
        .sheet(isPresented: $appModel.isPreferencesPresented) {
            PreferencesSettingsView(appModel: appModel)
        }
        .sheet(isPresented: $appModel.isSyncSettingsPresented) {
            if let syncCoordinator = appModel.syncCoordinator {
                SyncSettingsView(coordinator: syncCoordinator) {
                    appModel.isSyncSettingsPresented = false
                }
            }
        }
        .sheet(isPresented: $isTodaySpacePresented) {
            if let todayStore = todaySpaceStore {
                NavigationStack {
                    TodaySpaceView(
                        store: todayStore,
                        islands: appModel.store.islands.map {
                            SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage)
                        },
                        onSelectIsland: { islandId in
                            isTodaySpacePresented = false
                            Task {
                                await appModel.selectIsland(islandId)
                                navigationPath = [islandId]
                            }
                        },
                        onOpenRoutineInbox: {
                            isTodaySpacePresented = false
                            ensureV060Stores()
                            isRoutineInboxPresented = true
                        },
                        onCreateIsland: {
                            isTodaySpacePresented = false
                            Task { await appModel.openShaperForNewIsland() }
                        }
                    )
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(appModel.appLanguage.isEnglish() ? "Done" : "完成") {
                                isTodaySpacePresented = false
                            }
                        }
                    }
                }
            }
        }
        .sheet(isPresented: $isRoutineInboxPresented) {
            if let routineStore = routineInboxStore {
                RoutineInboxView(
                    store: routineStore,
                    islands: appModel.store.islands.map {
                        SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage)
                    },
                    onPreviewAdjustment: { run in
                        isRoutineInboxPresented = false
                        Task {
                            if let islandId = run.islandId {
                                await appModel.selectIsland(islandId)
                            }
                            await appModel.openShaperForCurrentIsland(suggestedPrompt: run.summaryMarkdown)
                        }
                    },
                    onOpenIsland: { islandId in
                        isRoutineInboxPresented = false
                        Task {
                            await appModel.selectIsland(islandId)
                            navigationPath = [islandId]
                        }
                    },
                    onClose: {
                        isRoutineInboxPresented = false
                    }
                )
            }
        }
        .task {
            ensureV060Stores()
            await routineInboxStore?.refresh()
        }
        .onChange(of: appModel.store.islands.map(\.islandId)) { _, _ in
            todaySpaceStore?.reconcileWithAvailableIslands(appModel.store.islands)
            Task { await appModel.reminderScheduler.reconcile(reason: .rulesChanged("islands")) }
        }
        .confirmationDialog(
            deleteIslandDialogTitle,
            isPresented: Binding(
                get: { appModel.pendingDeleteIsland != nil },
                set: { if !$0 { appModel.cancelDeleteIsland() } }
            ),
            titleVisibility: .visible,
            presenting: appModel.pendingDeleteIsland
        ) { target in
            Button(appModel.appLanguage.isEnglish() ? "Delete" : "删除", role: .destructive) {
                let doomed = target
                Task { await appModel.confirmDeleteIsland(doomed) }
            }
            Button(appModel.appLanguage.isEnglish() ? "Cancel" : "取消", role: .cancel) {
                appModel.cancelDeleteIsland()
            }
        } message: { target in
            let localized = SeedLocalizationOverlay.localizedSummary(target, language: appModel.appLanguage)
            Text(
                appModel.appLanguage.isEnglish()
                    ? "Delete \"\(localized.name)\" and all \(target.recordCount) records? This action cannot be undone."
                    : "将永久删除「\(localized.name)」及其全部 \(target.recordCount) 条记录，此操作不可撤销。"
            )
        }
        .onChange(of: appModel.store.islands.isEmpty) { _, isEmpty in
            if isEmpty {
                navigationPath.removeAll()
            }
        }
        .onChange(of: appModel.store.currentIslandId) { _, newId in
            if let newId, navigationPath.last != newId, !appModel.store.islands.isEmpty {
                navigationPath = [newId]
            }
        }
        .sensoryFeedback(trigger: appModel.store.latestHaptic) { _, newEvent in
            guard let style = newEvent?.style else { return nil }
            switch style {
            case .light: return .impact(weight: .light)
            case .medium: return .impact(weight: .medium)
            case .heavy: return .impact(weight: .heavy)
            case .success: return .success
            case .warning: return .warning
            case .error: return .error
            }
        }
    }
    private var deleteIslandDialogTitle: String {
        let name: String = {
            if let target = appModel.pendingDeleteIsland {
                return SeedLocalizationOverlay.localizedSummary(target, language: appModel.appLanguage).name
            }
            return appModel.lastPendingDeleteIslandName
        }()
        return appModel.appLanguage.isEnglish()
            ? "Delete \"\(name)\"?"
            : "确认删除「\(name)」？"
    }
}
#endif
