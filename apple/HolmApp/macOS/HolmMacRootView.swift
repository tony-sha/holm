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
                            let isEnglish = appModel.appLanguage.isEnglish()
                            let hasIsland = appModel.store.currentIslandId != nil

                            if let syncCoordinator = appModel.syncCoordinator {
                                SyncStatusPillView(coordinator: syncCoordinator) {
                                    appModel.openSyncSettings()
                                }
                                .help(isEnglish ? "Cross-device E2EE sync status and settings (⇧⌘Y)" : "跨端 E2EE 同步状态与设置 (⇧⌘Y)")
                            }

                            Button {
                                appModel.toggleCommandPalette()
                            } label: {
                                Label(
                                    isEnglish ? "Commands" : "命令",
                                    systemImage: "magnifyingglass"
                                )
                            }
                            .help(isEnglish ? "Open Command Palette (⌘K)" : "打开快速命令面板 (⌘K)")

                            ModelQuickSwitcher(store: appModel.modelHub, compact: false) {
                                appModel.isSettingsPresented = true
                            }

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
                                    .labelStyle(.titleAndIcon)
                                }
                                .help(isEnglish ? "Add a new record to this island" : "向当前小岛快速新增一条记录")
                            }

                            PointToEditToggleButton(appModel: appModel)

                            Button {
                                Task { await appModel.toggleShaperForCurrentIsland() }
                            } label: {
                                Label(
                                    isEnglish ? "AI Shaper" : "AI 塑形",
                                    systemImage: "sparkles"
                                )
                                .labelStyle(.titleAndIcon)
                            }
                            .help(isEnglish ? "Toggle Shaper Inspector (⌘J)" : "打开或收起右侧 Shaper 演进面板 (⌘J)")

                            Menu {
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
                            } label: {
                                HStack(spacing: 4) {
                                    Image(systemName: "arrow.down.doc")
                                    Text(isEnglish ? "Import" : "导入")
                                }
                            }
                            .menuStyle(.borderlessButton)
                            .fixedSize(horizontal: true, vertical: false)
                            .help(isEnglish ? "Import records, islands, or blueprints" : "导入记录数据、小岛包或蓝图")

                            Menu {
                                Button {
                                    Task { await appModel.exportCurrentIsland() }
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
                                    Task { await appModel.exportCurrentIsland() }
                                } label: {
                                    Label(
                                        isEnglish
                                            ? "Export Template Package (.holm.json)…"
                                            : "导出纯模板包 (.holm.json)…",
                                        systemImage: "doc.badge.gearshape"
                                    )
                                }
                                .disabled(!hasIsland)

                                Button {
                                    // Blueprint poster entry reserved for Integrator wiring (WS-E).
                                } label: {
                                    Label(
                                        isEnglish
                                            ? "Create Blueprint Poster (PNG & QR)…"
                                            : "生成创意蓝图海报 (PNG & 二维码)…",
                                        systemImage: "qrcode.viewfinder"
                                    )
                                }
                                .disabled(true)
                            } label: {
                                HStack(spacing: 4) {
                                    Image(systemName: "square.and.arrow.up")
                                    Text(isEnglish ? "Share" : "分享")
                                }
                            }
                            .menuStyle(.borderlessButton)
                            .fixedSize(horizontal: true, vertical: false)
                            .help(isEnglish ? "Export offline HTML, template package, or blueprint poster" : "导出离线 HTML、纯模板包或创意蓝图海报")

                            Menu {
                                Button {
                                    // Theme Studio entry reserved for Integrator wiring (WS-D).
                                } label: {
                                    Label(
                                        isEnglish ? "Theme Studio…" : "外观主题 (Theme Studio)…",
                                        systemImage: "paintpalette"
                                    )
                                }
                                .disabled(true)

                                Button {
                                    // Reminders entry reserved for Integrator wiring (WS-C).
                                } label: {
                                    Label(
                                        isEnglish ? "Reminders & Rhythm…" : "提醒与节律…",
                                        systemImage: "bell.badge"
                                    )
                                }
                                .disabled(true)

                                Button {
                                    // Archipelago permissions entry reserved for Integrator wiring (WS-B).
                                } label: {
                                    Label(
                                        isEnglish ? "Cross-Island Links & Permissions…" : "跨岛联动与权限…",
                                        systemImage: "point.3.connected.trianglepath.dotted"
                                    )
                                }
                                .disabled(true)

                                Divider()

                                Button {
                                    appModel.isTimeMachinePresented = true
                                } label: {
                                    Label(
                                        isEnglish ? "Revision History (Time Machine)…" : "版本历史 (Time Machine)…",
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
                                    appModel.isSettingsPresented = true
                                } label: {
                                    Label(
                                        isEnglish ? "Models & Providers Settings…" : "模型与渠道设置…",
                                        systemImage: "cpu"
                                    )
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
                                Label(
                                    isEnglish ? "More" : "更多操作",
                                    systemImage: "ellipsis.circle"
                                )
                            }
                            .help(isEnglish ? "Appearance, reminders, history, sync, models, and island actions" : "外观主题、提醒规则、版本历史、同步、模型设置与小岛操作")
                        }
                    }
            }
            .inspector(isPresented: $appModel.isShaperPresented) {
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
                        appModel.isSettingsPresented = true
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
