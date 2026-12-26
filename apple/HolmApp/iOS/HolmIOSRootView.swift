#if os(iOS)
import HolmKit
import SwiftUI

/// iOS 18+ root shell powered by `NavigationStack`, half-screen Shaper `.sheet`,
/// and declarative `.sensoryFeedback` triggered by `ActionOutcome.haptic`.
public struct HolmIOSRootView: View {
    @Bindable public var appModel: HolmAppModel
    @AppStorage("holm.ios.lastActiveIslandId") private var lastActiveIslandId: String = ""
    @State private var isIslandSwitcherPresented: Bool = false
    @State private var pendingOpenSettings: Bool = false
    @State private var isTodaySpacePresented: Bool = false
    @State private var todaySpaceStore: TodaySpaceStore?

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    private var isEnglish: Bool {
        appModel.appLanguage.isEnglish()
    }

    private var currentLocalizedIslandName: String {
        if let summary = appModel.store.currentIslandSummary {
            return SeedLocalizationOverlay.localizedSummary(summary, language: appModel.appLanguage).name
        }
        return isEnglish ? "Holm" : "Holm"
    }

    private func ensureV060Stores() {
        if todaySpaceStore == nil {
            todaySpaceStore = TodaySpaceStore(engine: appModel.engineService.client)
        }
    }

    private func restoreInitialIslandIfNeeded() async {
        let islands = appModel.store.islands
        guard !islands.isEmpty else { return }
        if let current = appModel.store.currentIslandId,
           islands.contains(where: { $0.islandId == current }) {
            lastActiveIslandId = current
            return
        }
        if !lastActiveIslandId.isEmpty,
           islands.contains(where: { $0.islandId == lastActiveIslandId }) {
            await appModel.selectIsland(lastActiveIslandId)
            return
        }
        if let first = islands.first {
            lastActiveIslandId = first.islandId
            await appModel.selectIsland(first.islandId)
        }
    }

    public var body: some View {
        NavigationStack {
            IslandDetailContainer(appModel: appModel)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .principal) {
                        if !appModel.store.islands.isEmpty {
                            Button {
                                isIslandSwitcherPresented = true
                            } label: {
                                HStack(spacing: 5) {
                                    Text(currentLocalizedIslandName)
                                        .font(.headline)
                                        .foregroundStyle(.primary)
                                        .lineLimit(1)
                                        .minimumScaleFactor(0.82)
                                        .allowsTightening(true)
                                    Image(systemName: "chevron.down")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.secondary)
                                }
                                .padding(.horizontal, 9)
                                .padding(.vertical, 5)
                                .background(.ultraThinMaterial, in: Capsule())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(
                                isEnglish
                                    ? "Switch island: \(currentLocalizedIslandName)"
                                    : "换岛：\(currentLocalizedIslandName)"
                            )
                            .accessibilityHint(
                                isEnglish
                                    ? "Opens your island list, Today Space, and Routines"
                                    : "打开小岛列表、今天与自动任务"
                            )
                        } else {
                            Text(isEnglish ? "Holm" : "Holm")
                                .font(.headline)
                        }
                    }

                    ToolbarItemGroup(placement: .topBarTrailing) {
                        let hasIsland = appModel.store.currentIslandId != nil

                        ReasoningEffortPill(store: appModel.modelHub, compact: true)

                        if let syncCoordinator = appModel.syncCoordinator {
                            SyncStatusPillView(coordinator: syncCoordinator) {
                                appModel.openSyncSettings()
                            }
                        }

                        if hasIsland {
                            Button {
                                Task { await appModel.openShaperForCurrentIsland() }
                            } label: {
                                Label(isEnglish ? "Shape" : "塑岛", systemImage: "sparkles")
                            }
                            .accessibilityLabel(isEnglish ? "Shape" : "塑岛")
                        }

                        Menu {
                            Button {
                                isIslandSwitcherPresented = true
                            } label: {
                                Label(
                                    isEnglish ? "Switch Island…" : "切换小岛…",
                                    systemImage: "rectangle.stack"
                                )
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
                                }
                            }

                            Section(isEnglish ? "Overview" : "总览") {
                                Button {
                                    ensureV060Stores()
                                    isTodaySpacePresented = true
                                } label: {
                                    Label(isEnglish ? "Today" : "今天", systemImage: "square.grid.2x2")
                                }

                                Button {
                                    ensureV060Stores()
                                    appModel.isRoutineInboxPresented = true
                                } label: {
                                    Label(isEnglish ? "Routines…" : "自动任务…", systemImage: "repeat.circle")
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
                                        isEnglish ? "AI Settings…" : "AI 设置…",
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
        .scrollDismissesKeyboard(.immediately)
        .holmDismissKeyboardOnOutsideTap()
        .sheet(isPresented: $isIslandSwitcherPresented) {
            iosIslandSwitcherSheet
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
        }
        .sheet(
            isPresented: rootShaperPresentationBinding,
            onDismiss: { handleShaperSheetDismiss() }
        ) {
            shaperSheetContent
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
        .sheet(
            isPresented: $isTodaySpacePresented,
            onDismiss: {
                // Item 79: covers Done, swipe-to-dismiss, and programmatic dismiss.
                // The controller only restores the captured island when no explicit
                // island selection already moved the context (see leaveTodaySpaceContext).
                Task { @MainActor in
                    await appModel.agentController.leaveTodaySpaceContext()
                }
            }
        ) {
            if let todayStore = todaySpaceStore {
                NavigationStack {
                    TodaySpaceView(
                        store: todayStore,
                        islands: appModel.store.islands.map {
                            SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage)
                        },
                        agentController: appModel.agentController,
                        memoryCoordinator: appModel.shaper,
                        onSelectIsland: { islandId in
                            isTodaySpacePresented = false
                            lastActiveIslandId = islandId
                            Task {
                                await appModel.selectIsland(islandId)
                            }
                        },
                        onOpenRoutineInbox: {
                            isTodaySpacePresented = false
                            ensureV060Stores()
                            appModel.isRoutineInboxPresented = true
                        },
                        onCreateIsland: {
                            isTodaySpacePresented = false
                            Task { await appModel.openShaperForNewIsland() }
                        },
                        isShaperPresented: appModel.isShaperPresented
                    )
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(appModel.appLanguage.isEnglish() ? "Done" : "完成") {
                                isTodaySpacePresented = false
                            }
                        }
                    }
                    // Item103 P1: Today Space is itself a root sheet, so the
                    // Shaper sheet has to be nested here to present above it.
                    // The Today talk bar is hidden while Shaper is presented
                    // (CanvasTalkBarVisibilityPolicy), so this nested sheet is
                    // the sole input/run surface in this flow.
                    .sheet(
                        isPresented: $appModel.isShaperPresented,
                        onDismiss: { handleShaperSheetDismiss() }
                    ) {
                        shaperSheetContent
                    }
                }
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
                    Task {
                        if let islandId = run.islandId {
                            await appModel.selectIsland(islandId)
                        }
                        await appModel.openShaperForCurrentIsland(suggestedPrompt: run.summaryMarkdown)
                    }
                },
                onOpenIsland: { islandId in
                    appModel.isRoutineInboxPresented = false
                    lastActiveIslandId = islandId
                    Task {
                        await appModel.selectIsland(islandId)
                    }
                },
                onClose: {
                    appModel.isRoutineInboxPresented = false
                }
            )
        }
        .task {
            ensureV060Stores()
            await restoreInitialIslandIfNeeded()
            await appModel.routineInboxStore.refresh()
        }
        .onChange(of: appModel.store.islands.map(\.islandId)) { _, _ in
            todaySpaceStore?.reconcileWithAvailableIslands(appModel.store.islands)
            Task {
                await restoreInitialIslandIfNeeded()
                await appModel.reminderScheduler.reconcile(reason: .rulesChanged("islands"))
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
        .onChange(of: appModel.store.currentIslandId) { _, newId in
            if let newId, !newId.isEmpty {
                lastActiveIslandId = newId
            }
        }
        // Item 79: isolate Today Space's talk bar from the current island context
        // as soon as the sheet is presented. Restoration is handled by the sheet's
        // onDismiss (above), which also covers the swipe-down gesture.
        .onChange(of: isTodaySpacePresented) { _, isPresented in
            guard isPresented else { return }
            Task { @MainActor in
                await appModel.agentController.enterTodaySpaceContext()
            }
        }
        // Item103 P1: a successful Apply from the Today-nested Shaper has
        // already selected the committed island before the flag settles false.
        // When that island differs from the one Today captured on entry, close
        // Today too so the user lands on the new island. Plain close/cancel
        // and same-island Apply keep Today open. The Today onDismiss still
        // runs leaveTodaySpaceContext(), which does not rebind because
        // selectIsland already switched the controller to the new island.
        .onChange(of: appModel.isShaperPresented) { oldValue, newValue in
            guard TodaySpaceShaperPresentationPolicy.shouldDismissTodayAfterShaperClose(
                oldValue: oldValue,
                newValue: newValue,
                currentIslandId: appModel.store.currentIslandId,
                todaySpaceReturnIslandId: appModel.agentController.todaySpaceReturnIslandId
            ) else { return }
            isTodaySpacePresented = false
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

    /// Item103 P1: identical Shaper sheet body for both presentation sites
    /// (root sheet when Today Space is closed, nested sheet inside Today when
    /// it is open). All parameters and callbacks are preserved verbatim.
    @ViewBuilder
    private var shaperSheetContent: some View {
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
            },
            onDismiss: {
                appModel.isShaperPresented = false
            },
            reasoningAccessory: AnyView(
                ReasoningEffortPill(store: appModel.modelHub, compact: true)
            )
        )
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
    }

    /// Derived binding for the root Shaper sheet. It responds to the shared
    /// flag only when Today Space is not presented; the setter always writes
    /// the shared flag so swipe/button dismissal keeps working.
    private var rootShaperPresentationBinding: Binding<Bool> {
        Binding(
            get: {
                TodaySpaceShaperPresentationPolicy.rootShaperSheetShouldPresent(
                    isShaperPresented: appModel.isShaperPresented,
                    isTodaySpacePresented: isTodaySpacePresented
                )
            },
            set: { appModel.isShaperPresented = $0 }
        )
    }

    /// Shared dismiss handoff for either Shaper site: opening model settings
    /// defers the settings sheet until the Shaper sheet has dismissed.
    private func handleShaperSheetDismiss() {
        if pendingOpenSettings {
            pendingOpenSettings = false
            appModel.isSettingsPresented = true
        }
    }

    private var iosIslandSwitcherSheet: some View {
        let unreadCount = appModel.routineInboxStore.unreadCount
        return NavigationStack {
            List {
                Section {
                    Button {
                        isIslandSwitcherPresented = false
                        ensureV060Stores()
                        isTodaySpacePresented = true
                    } label: {
                        HStack(spacing: DesignTokens.Spacing.sm) {
                            Image(systemName: "square.grid.2x2.fill")
                                .foregroundStyle(Color.accentColor)
                                .frame(width: 24)
                            Text(isEnglish ? "Today" : "今天")
                                .foregroundStyle(.primary)
                            Spacer()
                        }
                    }

                    Button {
                        isIslandSwitcherPresented = false
                        ensureV060Stores()
                        appModel.isRoutineInboxPresented = true
                    } label: {
                        HStack(spacing: DesignTokens.Spacing.sm) {
                            Image(systemName: "repeat.circle")
                                .foregroundStyle(unreadCount > 0 ? Color.accentColor : Color.secondary)
                                .frame(width: 24)
                            Text(isEnglish ? "Routines" : "自动任务")
                                .foregroundStyle(.primary)
                            Spacer()
                            if unreadCount > 0 {
                                Text("\(unreadCount)")
                                    .font(.caption2.weight(.bold).monospacedDigit())
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Color.accentColor, in: Capsule())
                                    .foregroundStyle(.white)
                            }
                        }
                    }
                }

                Section(isEnglish ? "My Islands" : "我的小岛") {
                    ForEach(appModel.store.islands) { island in
                        let display = SeedLocalizationOverlay.localizedSummary(island, language: appModel.appLanguage)
                        let isCurrent = appModel.store.currentIslandId == island.islandId
                        Button {
                            isIslandSwitcherPresented = false
                            lastActiveIslandId = island.islandId
                            Task { await appModel.selectIsland(island.islandId) }
                        } label: {
                            HStack(spacing: DesignTokens.Spacing.sm) {
                                Image(systemName: IconRegistry.symbolName(for: display.icon))
                                    .foregroundStyle(DesignTokens.accentColor(named: display.accent))
                                    .frame(width: 26, height: 26)
                                    .background(
                                        DesignTokens.accentColor(named: display.accent).opacity(0.14),
                                        in: RoundedRectangle(cornerRadius: 7)
                                    )
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(display.name)
                                        .font(.body.weight(isCurrent ? .semibold : .regular))
                                        .foregroundStyle(.primary)
                                        .lineLimit(1)
                                    Text(isEnglish ? "\(display.recordCount) records" : "\(display.recordCount) 条记录")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                Spacer()
                                if isCurrent {
                                    Image(systemName: "checkmark")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(Color.accentColor)
                                }
                            }
                        }
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            Button(role: .destructive) {
                                appModel.requestDeleteIsland(island)
                            } label: {
                                Label(isEnglish ? "Delete" : "删除", systemImage: "trash")
                            }
                        }
                        .accessibilityLabel(display.name)
                        .accessibilityValue(
                            isCurrent
                                ? (isEnglish ? "Current island, \(display.recordCount) records" : "当前小岛，\(display.recordCount) 条记录")
                                : (isEnglish ? "\(display.recordCount) records" : "\(display.recordCount) 条记录")
                        )
                    }
                    .onMove { source, destination in
                        Task { await appModel.moveIslands(fromOffsets: source, toOffset: destination) }
                    }
                }

                Section {
                    Button {
                        isIslandSwitcherPresented = false
                        Task { await appModel.openShaperForNewIsland() }
                    } label: {
                        Label(isEnglish ? "New Island" : "新建小岛", systemImage: "sparkles")
                    }

                    Button {
                        isIslandSwitcherPresented = false
                        appModel.isSettingsPresented = true
                    } label: {
                        Label(isEnglish ? "AI Settings" : "AI 设置", systemImage: "cpu")
                    }
                }
            }
            .scrollDismissesKeyboard(.immediately)
            .holmDismissKeyboardOnOutsideTap()
            .navigationTitle(isEnglish ? "Switch Island" : "换岛")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEnglish ? "Done" : "完成") {
                        isIslandSwitcherPresented = false
                    }
                }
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
