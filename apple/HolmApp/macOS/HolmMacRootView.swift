#if os(macOS)
import AppKit
import HolmKit
import SwiftUI

/// macOS 15+ single-window shell using `NavigationSplitView`, right-side `⌘J` Shaper Inspector,
/// and `⌘K` Command Palette overlay.
public struct HolmMacRootView: View {
    @Bindable public var appModel: HolmAppModel

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    public var body: some View {
        ZStack {
            NavigationSplitView {
                HolmHubListView(appModel: appModel)
                    .navigationSplitViewColumnWidth(min: 220, ideal: 250, max: 320)
            } detail: {
                IslandDetailContainer(appModel: appModel)
                    .toolbar {
                        ToolbarItemGroup(placement: .automatic) {
                            if let syncCoordinator = appModel.syncCoordinator {
                                SyncStatusPillView(coordinator: syncCoordinator) {
                                    appModel.openSyncSettings()
                                }
                                .help("跨端 E2EE 同步状态与设置 (⇧⌘Y)")
                            }

                            Button {
                                appModel.toggleCommandPalette()
                            } label: {
                                Label(
                                    appModel.appLanguage.isEnglish() ? "Commands (⌘K)" : "命令面板 (⌘K)",
                                    systemImage: "magnifyingglass"
                                )
                            }
                            .help(appModel.appLanguage.isEnglish() ? "Open Command Palette (⌘K)" : "打开快速命令面板 (⌘K)")

                            ModelQuickSwitcher(store: appModel.modelHub, compact: false) {
                                appModel.isSettingsPresented = true
                            }

                            PointToEditToggleButton(appModel: appModel)

                            Button {
                                Task { await appModel.toggleShaperForCurrentIsland() }
                            } label: {
                                Label("Shaper (⌘J)", systemImage: "sparkles")
                            }
                            .help(appModel.appLanguage.isEnglish() ? "Toggle Shaper Inspector (⌘J)" : "打开或收起右侧 Shaper 演进面板 (⌘J)")

                            Button {
                                appModel.isTimeMachinePresented = true
                            } label: {
                                Label("Time Machine", systemImage: "clock.arrow.circlepath")
                            }
                            .disabled(appModel.store.currentIslandId == nil)
                            .help(appModel.appLanguage.isEnglish() ? "Browse revision history and roll back safely" : "查看版本历史并无损回滚")

                            Button {
                                Task {
                                    await appModel.openBatchImport()
                                }
                            } label: {
                                Label(
                                    appModel.appLanguage.isEnglish() ? "Import Records" : "批量导入",
                                    systemImage: "square.and.arrow.down.on.square"
                                )
                            }
                            .disabled(appModel.store.currentIslandId == nil)
                            .help(appModel.appLanguage.isEnglish() ? "Batch import CSV / TSV / JSON or pasted text" : "从 CSV / TSV / JSON 或粘贴文本批量导入记录")

                            Button {
                                appModel.isIslandImportFilePickerPresented = true
                            } label: {
                                Label(
                                    appModel.appLanguage.isEnglish() ? "Import Island" : "导入小岛",
                                    systemImage: "tray.and.arrow.down"
                                )
                            }
                            .help(appModel.appLanguage.isEnglish() ? "Import a .html or .holm.json island package" : "导入 .html 或 .holm.json 小岛包")

                            Button {
                                Task {
                                    await appModel.exportCurrentIsland()
                                }
                            } label: {
                                Label(
                                    appModel.appLanguage.isEnglish() ? "Share / Export" : "导出分享",
                                    systemImage: "square.and.arrow.up"
                                )
                            }
                            .disabled(appModel.store.currentIslandId == nil)
                            .help(appModel.appLanguage.isEnglish() ? "Export standalone offline HTML or JSON" : "导出单文件离线 HTML 或 JSON")

                            Button {
                                appModel.isSettingsPresented = true
                            } label: {
                                Label(
                                    appModel.appLanguage.isEnglish() ? "Models" : "模型与渠道",
                                    systemImage: "cpu"
                                )
                            }
                            .help(appModel.appLanguage.isEnglish() ? "Open Models & Providers hub" : "打开模型与渠道中心")
                        }
                    }
            }
            .inspector(isPresented: $appModel.isShaperPresented) {
                let req = appModel.shaperRequest
                ShaperOverlayView(
                    coordinator: appModel.shaper,
                    store: appModel.store,
                    modelHub: appModel.modelHub,
                    islandId: req?.islandId,
                    targetIrNodeId: req?.targetIrNodeId,
                    initialPrompt: req?.initialPrompt ?? "",
                    targetDisplayLabel: req?.targetDisplayLabel,
                    isSelectionMode: appModel.pointToEdit.isSelectionMode,
                    isShortcutSuppressed: appModel.isSyncOverlayPresented,
                    onOpenModelSettings: {
                        appModel.shaper.returnToShaperAfterSettings = true
                        appModel.isSettingsPresented = true
                    },
                    onStartDemo: {
                        Task {
                            await appModel.runShaperDemo()
                        }
                    }
                ) {
                    appModel.isShaperPresented = false
                }
                .inspectorColumnWidth(min: 300, ideal: 340, max: 440)
            }

            if appModel.isCommandPalettePresented {
                let localizedIslands = appModel.store.islands.map {
                    SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage)
                }
                let items = CommandPaletteMatcher.buildItems(
                    islands: localizedIslands,
                    currentIslandId: appModel.store.currentIslandId,
                    pinnedIslandId: appModel.pinnedIslandId,
                    isMenuBarEnabled: appModel.isMenuBarEnabled
                )
                CommandPaletteView(
                    items: items,
                    currentIslandId: appModel.store.currentIslandId,
                    defaultCreateFormViewId: appModel.currentIslandCreateFormViewId ?? "create",
                    onSelect: { item in
                        handleCommandPaletteAction(item.action)
                    },
                    onSelectRouteIntent: { intent in
                        handleRouteIntent(intent)
                    },
                    onDismiss: {
                        appModel.isCommandPalettePresented = false
                    }
                )
                .transition(.opacity)
                .zIndex(100)
            }
        }
        .background(WindowIdentifierSetter(identifier: HolmMacWindowController.mainWindowIdentifier))
        .onChange(of: appModel.isShaperPresented) { wasPresented, isPresented in
            if wasPresented && !isPresented {
                if !appModel.shaper.isPreviewReady {
                    appModel.pointToEdit.exitSelectionMode(clearSelection: true)
                    appModel.pointToEdit.releaseCommitted()
                    appModel.shaper.injectMemoriesForNextRequest = true
                }
                if appModel.isMenuBarEnabled {
                    Task {
                        await appModel.refreshMenuBarSnapshot()
                    }
                }
            }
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
                .frame(
                    minWidth: 600,
                    idealWidth: 720,
                    maxWidth: 820,
                    minHeight: 540,
                    idealHeight: 720,
                    maxHeight: 820
                )
        }
        .sheet(isPresented: $appModel.isSyncSettingsPresented) {
            if let syncCoordinator = appModel.syncCoordinator {
                SyncSettingsView(coordinator: syncCoordinator) {
                    appModel.isSyncSettingsPresented = false
                }
                .frame(minWidth: 580, minHeight: 540)
            }
        }
    }

    private func handleRouteIntent(_ intent: CommandPaletteRouteIntent) {
        switch intent {
        case let .quickLogCurrentIsland(suggestedFormViewId):
            Task {
                await appModel.store.loadSheetView(RouteDestination(viewId: suggestedFormViewId, params: [:]))
            }
        case let .shapeWithPrompt(instruction):
            Task {
                await appModel.openShaperForCurrentIsland(suggestedPrompt: instruction)
            }
        case let .createIslandWithPrompt(instruction):
            Task {
                await appModel.openShaperForNewIsland()
                appModel.shaper.setDraftText(instruction, for: "__create__#__root__")
            }
        }
    }

    private func handleCommandPaletteAction(_ action: CommandPaletteAction) {
        switch action {
        case let .switchIsland(islandId):
            Task {
                await appModel.selectIsland(islandId)
            }
        case .createNewIsland:
            Task { await appModel.openShaperForNewIsland() }
        case .toggleShaper:
            Task { await appModel.toggleShaperForCurrentIsland() }
        case .openModelHub:
            appModel.isSettingsPresented = true
        case .exportCurrentIslandJson:
            Task {
                await appModel.exportCurrentIsland()
            }
        case .openTimeMachine:
            appModel.isTimeMachinePresented = true
        case .togglePinCurrentIslandToMenuBar:
            appModel.togglePinCurrentIslandToMenuBar()
        case .runShaperDemo:
            Task {
                await appModel.runShaperDemo()
            }
        }
    }
}

private struct WindowIdentifierSetter: NSViewRepresentable {
    let identifier: NSUserInterfaceItemIdentifier

    func makeNSView(context: Context) -> IdentifierHostView {
        let view = IdentifierHostView()
        view.targetIdentifier = identifier
        return view
    }

    func updateNSView(_ nsView: IdentifierHostView, context: Context) {
        nsView.targetIdentifier = identifier
        nsView.applyIdentifierIfNeeded()
    }

    final class IdentifierHostView: NSView {
        var targetIdentifier: NSUserInterfaceItemIdentifier?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            applyIdentifierIfNeeded()
        }

        func applyIdentifierIfNeeded() {
            if let window, let targetIdentifier, window.identifier != targetIdentifier {
                window.identifier = targetIdentifier
            }
        }
    }
}
#endif
