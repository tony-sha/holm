#if os(macOS)
import AppKit
import HolmKit
import SwiftUI

/// macOS 15+ single-window shell using `NavigationSplitView`, right-side `⌘J` Shaper Inspector,
/// and `⌘K` Command Palette overlay.
public struct HolmMacRootView: View {
    @Bindable public var appModel: HolmAppModel
    @State private var isShowingTodaySpace: Bool = false
    @State private var isShowingRecentDecisions: Bool = false
    @State private var todaySpaceStore: TodaySpaceStore?
    @Environment(\.openWindow) private var openWindow

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    private func ensureV060Stores() {
        if todaySpaceStore == nil {
            todaySpaceStore = TodaySpaceStore(engine: appModel.engineService.client)
        }
    }

    public var body: some View {
        ZStack {
            NavigationSplitView {
                HolmHubListView(
                    appModel: appModel,
                    isTodaySpaceActive: isShowingTodaySpace,
                    isRecentDecisionsActive: isShowingRecentDecisions,
                    unreadBriefingCount: appModel.routineInboxStore.unreadCount,
                    recentDecisionsCount: appModel.recentMcpDecisions.count,
                    onOpenTodaySpace: {
                        ensureV060Stores()
                        isShowingRecentDecisions = false
                        isShowingTodaySpace = true
                    },
                    onOpenRecentDecisions: {
                        isShowingTodaySpace = false
                        isShowingRecentDecisions = true
                    },
                    onOpenRoutineInbox: {
                        ensureV060Stores()
                        appModel.isRoutineInboxPresented = true
                    },
                    onSelectIsland: { _ in
                        isShowingTodaySpace = false
                        isShowingRecentDecisions = false
                    },
                    onLeaveTodaySpace: {
                        isShowingTodaySpace = false
                        isShowingRecentDecisions = false
                    }
                )
                .navigationSplitViewColumnWidth(min: 220, ideal: 250, max: 320)
            } detail: {
                if isShowingRecentDecisions {
                    RecentDecisionsView(
                        items: appModel.recentMcpDecisions,
                        isEnglish: appModel.appLanguage.isEnglish(),
                        onOpenWorkspace: { islandId in
                            isShowingRecentDecisions = false
                            isShowingTodaySpace = false
                            Task { await appModel.selectIsland(islandId) }
                        },
                        onTryLivePanel: {
                            appModel.launchLocalDemoPanel()
                        },
                        onRefresh: {
                            await appModel.refreshRecentMcpDecisions()
                        }
                    )
                } else if isShowingTodaySpace, let todayStore = todaySpaceStore {
                    TodaySpaceView(
                        store: todayStore,
                        islands: appModel.store.islands.map {
                            SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage)
                        },
                        agentController: appModel.agentController,
                        memoryCoordinator: appModel.shaper,
                        onSelectIsland: { islandId in
                            isShowingTodaySpace = false
                            Task { await appModel.selectIsland(islandId) }
                        },
                        onOpenRoutineInbox: {
                            ensureV060Stores()
                            appModel.isRoutineInboxPresented = true
                        },
                        onCreateIsland: {
                            isShowingTodaySpace = false
                            Task { await appModel.openShaperForNewIsland() }
                        },
                        isShaperPresented: appModel.isShaperPresented,
                        isBuiltInAIEnabled: appModel.showsBuiltInAIChrome
                    )
                } else {
                IslandDetailContainer(appModel: appModel)
                    .toolbar {
                        ToolbarItemGroup(placement: .automatic) {
                            let isEnglish = appModel.appLanguage.isEnglish()
                            let hasIsland = appModel.store.currentIslandId != nil

                            if appModel.showsBuiltInAIChrome {
                                ReasoningEffortPill(store: appModel.modelHub, compact: true)
                                ModelQuickSwitcher(store: appModel.modelHub, compact: true) {
                                    appModel.isSettingsPresented = true
                                }
                                .help(isEnglish ? "Switch AI model or open AI Settings" : "切换 AI 模型或打开 AI 设置")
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

                            if appModel.showsBuiltInAIChrome {
                                Button {
                                    Task { await appModel.toggleShaperForCurrentIsland() }
                                } label: {
                                    Label(
                                        isEnglish ? "Shape" : "塑岛",
                                        systemImage: "sparkles"
                                    )
                                    .labelStyle(.titleAndIcon)
                                }
                                .help(isEnglish ? "Toggle Shape panel (⌘J)" : "打开或收起塑岛抽屉 (⌘J)")
                            }

                            Menu {
                                Button {
                                    Task { await appModel.openBatchImport() }
                                } label: {
                                    Label(
                                        isEnglish
                                            ? "Batch Import Records…"
                                            : "批量导入记录…",
                                        systemImage: "tablecells.badge.ellipsis"
                                    )
                                }
                                .disabled(!hasIsland)

                                Button {
                                    appModel.isIslandImportFilePickerPresented = true
                                } label: {
                                    Label(
                                        isEnglish
                                            ? "Import Island or Blueprint…"
                                            : "导入小岛或蓝图…",
                                        systemImage: "square.stack.3d.down.forward"
                                    )
                                }
                            } label: {
                                Label(
                                    isEnglish ? "Import" : "导入",
                                    systemImage: "arrow.down.doc"
                                )
                                .labelStyle(.titleAndIcon)
                            }
                            .menuStyle(.borderlessButton)
                            .fixedSize(horizontal: true, vertical: false)
                            .help(isEnglish ? "Import records, islands, or blueprints" : "导入记录数据、小岛包或蓝图")

                            Menu {
                                Button {
                                    Task { await appModel.exportCurrentIsland(initialFormat: .htmlTemplate) }
                                } label: {
                                    Label(
                                        isEnglish
                                            ? "Export Offline HTML…"
                                            : "导出离线 HTML…",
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
                            } label: {
                                Label(
                                    isEnglish ? "Share" : "分享",
                                    systemImage: "square.and.arrow.up"
                                )
                                .labelStyle(.titleAndIcon)
                            }
                            .menuStyle(.borderlessButton)
                            .fixedSize(horizontal: true, vertical: false)
                            .help(isEnglish ? "Export offline HTML, data package, or blueprint poster" : "导出离线 HTML、数据包或创意蓝图海报")

                            Menu {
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
                                    appModel.isRoutineInboxPresented = true
                                } label: {
                                    Label(
                                        isEnglish ? "Routines…" : "自动任务…",
                                        systemImage: "repeat.circle"
                                    )
                                }

                                Button {
                                    Task { await appModel.openCrossIslandGrants() }
                                } label: {
                                    Label(
                                        isEnglish ? "Cross-Island Links…" : "跨岛联动…",
                                        systemImage: "point.3.connected.trianglepath.dotted"
                                    )
                                }

                                Divider()

                                Button {
                                    appModel.pointToEdit.toggleSelectionMode()
                                } label: {
                                    Label(
                                        appModel.pointToEdit.isSelectionMode
                                            ? (isEnglish ? "Exit Element Picker" : "退出点选组件")
                                            : (isEnglish ? "Pick Element to Edit" : "点选组件修改"),
                                        systemImage: "viewfinder"
                                    )
                                }
                                .disabled(!hasIsland)

                                Button {
                                    Task { await appModel.openShaperForNewIsland() }
                                } label: {
                                    Label(
                                        isEnglish ? "New Island…" : "新建小岛…",
                                        systemImage: "sparkles.rectangle.stack"
                                    )
                                }

                                Divider()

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
                                            isEnglish ? "Sync Settings…" : "同步设置…",
                                            systemImage: "arrow.triangle.2.circlepath.icloud"
                                        )
                                    }
                                }

                                if !appModel.showsBuiltInAIChrome {
                                    Button {
                                        Task { await appModel.toggleShaperForCurrentIsland() }
                                    } label: {
                                        Label(
                                            isEnglish ? "Shape Workspace…" : "塑岛调整…",
                                            systemImage: "sparkles"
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
                                    isEnglish ? "More" : "更多",
                                    systemImage: "ellipsis.circle"
                                )
                                .labelStyle(.iconOnly)
                            }
                            .menuStyle(.borderlessButton)
                            .fixedSize(horizontal: true, vertical: false)
                            .help(isEnglish ? "Appearance, reminders, links, history, sync, preferences, and island actions" : "外观主题、提醒设置、跨岛联动、版本历史、同步、偏好设置与小岛操作")
                        }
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
                    draftScopePrefix: req?.draftScopePrefix,
                    targetDisplayLabel: req?.targetDisplayLabel,
                    isSelectionMode: appModel.pointToEdit.isSelectionMode,
                    isShortcutSuppressed: appModel.isSyncOverlayPresented,
                    agentController: appModel.agentController,
                    onOpenHistoryRollback: {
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
                        appModel.isSettingsPresented = true
                    },
                    onStartDemo: {
                        Task {
                            await appModel.runShaperDemo()
                        }
                    },
                    onApplyPreview: {
                        _ = try await appModel.applyShaperPreview()
                    },
                    onDismiss: {
                        appModel.isShaperPresented = false
                    },
                    reasoningAccessory: AnyView(
                        ReasoningEffortPill(store: appModel.modelHub, compact: true)
                    )
                )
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
                    onQuickCapture: appModel.store.currentIslandId.map { islandId in
                        { text in
                            appModel.isCommandPalettePresented = false
                            Task {
                                await appModel.submitMenuBarQuickNote(text, for: islandId)
                            }
                        }
                    },
                    onDismiss: {
                        appModel.isCommandPalettePresented = false
                    }
                )
                .transition(.opacity)
                .zIndex(100)
            }

            if appModel.isQuickTalkOverlayPresented {
                let currentName = appModel.store.currentIslandSummary.map {
                    SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name
                }
                ZStack {
                    Color.black.opacity(0.22)
                        .ignoresSafeArea()
                        .onTapGesture {
                            appModel.isQuickTalkOverlayPresented = false
                        }

                    VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                        HStack {
                            Label(
                                appModel.appLanguage.isEnglish() ? "Quick Talk" : "快速对话",
                                systemImage: "sparkles"
                            )
                            .font(.subheadline.weight(.semibold))
                            Spacer()
                            Text("⌘⇧K")
                                .font(.caption2.monospaced())
                                .foregroundStyle(.tertiary)
                            Button {
                                appModel.isQuickTalkOverlayPresented = false
                            } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .foregroundStyle(.secondary)
                            }
                            .buttonStyle(.plain)
                            .keyboardShortcut(.escape, modifiers: [])
                        }

                        AgentTalkBarView(
                            controller: appModel.agentController,
                            islandId: appModel.store.currentIslandId,
                            islandName: currentName,
                            style: .compact,
                            onSubmitted: {
                                appModel.isQuickTalkOverlayPresented = false
                            }
                        )
                    }
                    .padding(DesignTokens.Spacing.md)
                    .frame(maxWidth: 520)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                    )
                    .shadow(color: Color.black.opacity(0.18), radius: 22, x: 0, y: 10)
                    .padding(.top, 72)
                    .padding(.horizontal, DesignTokens.Spacing.lg)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                }
                .transition(.opacity)
                .zIndex(110)
            }
        }
        .background(WindowIdentifierSetter(identifier: HolmMacWindowController.mainWindowIdentifier))
        .onChange(of: appModel.isShaperPresented) { wasPresented, isPresented in
            if wasPresented && !isPresented {
                if !appModel.shaper.isPreviewReady {
                    appModel.pointToEdit.exitSelectionMode(clearSelection: true)
                    appModel.pointToEdit.releaseCommitted()
                    appModel.shaper.injectMemoriesForNextRequest = true
                    // Keep the TalkBar capsule's request gate in sync with the reset coordinator flag (Item 80).
                    appModel.agentController.injectMemories = true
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
        .sheet(isPresented: $appModel.isPreferencesPresented) {
            PreferencesSettingsView(appModel: appModel)
                .frame(minWidth: 480, idealWidth: 520, minHeight: 360)
        }
        .sheet(isPresented: $appModel.isSyncSettingsPresented) {
            if let syncCoordinator = appModel.syncCoordinator {
                SyncSettingsView(coordinator: syncCoordinator) {
                    appModel.isSyncSettingsPresented = false
                }
                .frame(minWidth: 580, minHeight: 540)
            }
        }
        .sheet(isPresented: $appModel.isRoutineInboxPresented) {
            RoutineInboxView(
                store: appModel.routineInboxStore,
                islands: appModel.store.islands.map {
                    SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage)
                },
                onPreviewAdjustment: { run in
                    appModel.isRoutineInboxPresented = false
                    isShowingTodaySpace = false
                    Task {
                        if let islandId = run.islandId {
                            await appModel.selectIsland(islandId)
                        }
                        await appModel.openShaperForCurrentIsland(suggestedPrompt: run.summaryMarkdown)
                    }
                },
                onOpenIsland: { islandId in
                    appModel.isRoutineInboxPresented = false
                    isShowingTodaySpace = false
                    Task { await appModel.selectIsland(islandId) }
                },
                onClose: {
                    appModel.isRoutineInboxPresented = false
                }
            )
            .frame(minWidth: 520, minHeight: 500)
        }
        .task {
            ensureV060Stores()
            appModel.mainWindowActivator = { [openWindow] in
                HolmMacWindowController.bringMainWindowToFront(openWindow: openWindow)
            }
            await appModel.routineInboxStore.refresh()
            await appModel.refreshRecentMcpDecisions()
        }
        .onChange(of: appModel.store.islands.map(\.islandId)) { _, _ in
            todaySpaceStore?.reconcileWithAvailableIslands(appModel.store.islands)
            Task { await appModel.reminderScheduler.reconcile(reason: .rulesChanged("islands")) }
        }
        // Item 79: Today Space must not inherit the current island's request
        // context. Entering isolates the controller to nil; leaving restores the
        // captured island unless the user explicitly picked another island (which
        // already moved activeIslandId off nil). This single toggle hook covers
        // the sidebar selection, routine-inbox jumps, and close paths.
        .onChange(of: isShowingTodaySpace) { _, isShowing in
            Task { @MainActor in
                if isShowing {
                    await appModel.agentController.enterTodaySpaceContext()
                } else {
                    await appModel.agentController.leaveTodaySpaceContext()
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
                await appModel.openShaperForNewIsland(prefillPrompt: instruction)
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
