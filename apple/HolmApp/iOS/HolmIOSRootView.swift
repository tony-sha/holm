#if os(iOS)
import HolmKit
import SwiftUI

/// iOS 18+ root shell powered by `NavigationStack`, half-screen Shaper `.sheet`,
/// and declarative `.sensoryFeedback` triggered by `ActionOutcome.haptic`.
public struct HolmIOSRootView: View {
    @Bindable public var appModel: HolmAppModel
    @State private var navigationPath: [String] = []
    @State private var pendingOpenSettings: Bool = false

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    public var body: some View {
        NavigationStack(path: $navigationPath) {
            HolmHubListView(appModel: appModel)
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
                                ModelQuickSwitcher(store: appModel.modelHub, compact: true) {
                                    appModel.isSettingsPresented = true
                                }

                                PointToEditToggleButton(appModel: appModel, compact: true)

                                Button {
                                    Task { await appModel.openShaperForCurrentIsland() }
                                } label: {
                                    Label("Shaper", systemImage: "sparkles")
                                }

                                Menu {
                                    Button {
                                        appModel.isTimeMachinePresented = true
                                    } label: {
                                        Label("Time Machine 版本历史", systemImage: "clock.arrow.circlepath")
                                    }

                                    Button {
                                        Task {
                                            await appModel.openBatchImport()
                                        }
                                    } label: {
                                        Label(
                                            appModel.appLanguage.isEnglish() ? "Batch Import Records" : "批量录入 / 导入 CSV",
                                            systemImage: "square.and.arrow.down.on.square"
                                        )
                                    }

                                    Button {
                                        appModel.isIslandImportFilePickerPresented = true
                                    } label: {
                                        Label(
                                            appModel.appLanguage.isEnglish() ? "Import Island (.html / .json)" : "导入小岛 (.html / .json)",
                                            systemImage: "tray.and.arrow.down"
                                        )
                                    }

                                    Button {
                                        Task {
                                            await appModel.exportCurrentIsland()
                                        }
                                    } label: {
                                        Label(
                                            appModel.appLanguage.isEnglish() ? "Share / Export (HTML / JSON)" : "导出分享 (HTML / JSON)",
                                            systemImage: "square.and.arrow.up"
                                        )
                                    }

                                    Divider()

                                    if appModel.syncCoordinator != nil {
                                        Button {
                                            appModel.openSyncSettings()
                                        } label: {
                                            Label("跨端同步设置", systemImage: "arrow.triangle.2.circlepath.icloud")
                                        }
                                    }

                                    Button {
                                        appModel.isSettingsPresented = true
                                    } label: {
                                        Label("模型与渠道设置", systemImage: "cpu")
                                    }

                                    if let current = appModel.store.currentIslandSummary {
                                        Divider()
                                        Button(role: .destructive) {
                                            appModel.requestDeleteIsland(current)
                                        } label: {
                                            Label(
                                                appModel.appLanguage.isEnglish() ? "Delete Island…" : "删除小岛…",
                                                systemImage: "trash"
                                            )
                                        }
                                    }
                                } label: {
                                    Image(systemName: "ellipsis.circle")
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
                targetDisplayLabel: req?.targetDisplayLabel,
                isSelectionMode: appModel.pointToEdit.isSelectionMode,
                isShortcutSuppressed: appModel.isSyncOverlayPresented,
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
        .sheet(isPresented: $appModel.isSyncSettingsPresented) {
            if let syncCoordinator = appModel.syncCoordinator {
                SyncSettingsView(coordinator: syncCoordinator) {
                    appModel.isSyncSettingsPresented = false
                }
            }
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
