import HolmKit
import SwiftUI
import UniformTypeIdentifiers

/// Renders the currently selected island's live Arena (or Shadow-DB Ghost Preview Arena when active),
/// along with Push/Sheet navigation for sub-views and Escape-Hatch JSON Export / Time Machine sheets.
public struct IslandDetailContainer: View {
    @Bindable public var appModel: HolmAppModel
    @State private var isHoldComparingOriginal: Bool = false
    @State private var isCompareLocked: Bool = false

    /// iOS modal exclusion: a form `.sheet` and the Shaper `.sheet` must never be on screen together.
    /// The request is parked here until the form sheet's `onDismiss` fires, then the Shaper opens.
    @State private var pendingShaperLaunch: PendingShaperLaunch?
    @State private var quickCaptureTarget: (entity: String, hints: [QuickCaptureFieldHint])?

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

    private var isNewIslandPreviewInteractive: Bool {
        appModel.isShaperPreviewVisible
            && appModel.shaper.targetIslandId == nil
            && !isHoldComparingOriginal
            && !isCompareLocked
    }

    private var shouldBlockPreviewPointToEdit: Bool {
        isGhostPreviewActive && !isNewIslandPreviewInteractive
    }

    /// Container that currently receives Point-to-Edit gestures: preview home > sheet > pushed page > main page.
    private var topmostViewId: String {
        if isNewIslandPreviewInteractive {
            return "home"
        }
        return appModel.store.presentedSheet?.viewId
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
        if isNewIslandPreviewInteractive {
            appModel.pointToEdit.exitSelectionMode(clearSelection: true)
            appModel.shaper.setPreviewTarget(irNodeId: irNodeId, displayLabel: displayLabel)
            appModel.isShaperPresented = true
            return
        }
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

    private var effectiveDisplayTheme: HolmThemeSpec {
        let previewTheme: HolmThemeSpec?
        let isComparingOriginal: Bool
        if appModel.isShaperPreviewVisible,
           case let .preview(_, _, _, previewArena) = appModel.shaper.phase {
            previewTheme = previewArena.theme
            let canCompareOriginal = (appModel.shaper.targetIslandId != nil && appModel.store.arena != nil)
            isComparingOriginal = canCompareOriginal && (isHoldComparingOriginal || isCompareLocked)
        } else {
            previewTheme = nil
            isComparingOriginal = false
        }
        return HolmThemePreviewPolicy.resolveDisplayTheme(
            activeTheme: appModel.activeThemeSpec,
            previewTheme: previewTheme,
            isPreviewVisible: appModel.isShaperPreviewVisible,
            isComparingOriginal: isComparingOriginal
        )
    }

    private var isOverlayShortcutSuppressed: Bool {
        SyncShortcutSuppressionPolicy.shouldSuppressOverlayShortcuts(
            isShaperPreviewReady: appModel.shaper.isPreviewReady,
            isFormSheetPresented: appModel.store.presentedSheet != nil,
            isConfirmationPresented: appModel.store.pendingConfirmation != nil,
            isCommandPalettePresented: appModel.isCommandPalettePresented,
            isModelSettingsPresented: appModel.isSettingsPresented,
            isTimeMachinePresented: appModel.isTimeMachinePresented,
            isJsonExportPresented: appModel.isShareExportPresented,
            isShaperPresented: appModel.isShaperPresented,
            isSyncOverlayPresented: appModel.isPointToEditModalBlocked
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
            isJsonExportPresented: appModel.isShareExportPresented,
            isSyncOverlayPresented: appModel.isPointToEditModalBlocked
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

            storeErrorBanner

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

                    let previewAiModifyHandler: (@MainActor (String, String?) -> Void)? = {
                        if isNewIslandPreviewInteractive {
                            return { irNodeId, suggestedPrompt in
                                requestAiModify(irNodeId: irNodeId, suggestedPrompt: suggestedPrompt)
                            }
                        }
                        return nil
                    }()
                    ArenaRootView(
                        arena: displayedArena,
                        store: appModel.store,
                        viewId: "home",
                        accentColor: accentColor,
                        isPreviewMode: true,
                        allowPointToEditInPreview: isNewIslandPreviewInteractive,
                        isShortcutSuppressed: !isNewIslandPreviewInteractive,
                        onRequestAiModify: previewAiModifyHandler,
                        pointToEdit: isNewIslandPreviewInteractive ? appModel.pointToEdit : nil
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
                    degradationNote: appModel.shaper.degradationNote,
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
                            appModel.pointToEdit.exitSelectionMode(clearSelection: true)
                            appModel.pointToEdit.releaseCommitted()
                            await appModel.shaper.discardOrCancel()
                        }
                    }
                )
            } else if let arena = appModel.store.arena {
                if let islandId = appModel.store.currentIslandId,
                   let qc = quickCaptureTarget,
                   !appModel.isShaperPreviewVisible {
                    QuickCaptureBarView(
                        islandId: islandId,
                        entity: qc.entity,
                        islandName: appModel.store.currentIslandSummary?.name,
                        islandSummaries: appModel.store.islands,
                        fieldHints: qc.hints,
                        engine: appModel.engineService,
                        aiProvider: makeQuickCaptureAiProvider(),
                        isEnglish: appModel.appLanguage.isEnglish(),
                        compact: true,
                        onSave: { fields, toastReq in
                            await appModel.saveQuickCaptureFields(
                                fields,
                                islandId: islandId,
                                entity: qc.entity,
                                toastRequest: toastReq
                            )
                        },
                        onOpenForm: { fields in
                            Task {
                                if let createFormViewId = appModel.currentIslandCreateFormViewId {
                                    await appModel.store.loadSheetView(
                                        RouteDestination(viewId: createFormViewId, params: [:])
                                    )
                                    if let sheetArena = appModel.store.sheetArena {
                                        for node in sheetArena.nodes {
                                            if case .form = node.kind {
                                                let key = FormDraftKey(viewId: createFormViewId, formNodeId: node.irNodeId)
                                                for (field, value) in fields {
                                                    appModel.store.formDraftStore.setValue(value, for: key, field: field)
                                                }
                                                break
                                            }
                                        }
                                    }
                                }
                            }
                        },
                        onSwitchIsland: { targetId in
                            Task { await appModel.selectIsland(targetId) }
                        },
                        onShape: { instruction in
                            Task {
                                await appModel.openShaperForCurrentIsland(
                                    suggestedPrompt: instruction
                                )
                            }
                        },
                        onPolishAnswer: { payload in
                            await polishTalkAnswer(payload)
                        }
                    )
                    .padding(.horizontal, DesignTokens.Spacing.md)

                    DirectLayoutToolbarBar(
                        state: appModel.layoutEditorState,
                        islandId: islandId,
                        viewId: appModel.store.currentViewId,
                        engine: IslandDirectLayoutAdapter(appModel: appModel)
                    )
                    .padding(.horizontal, DesignTokens.Spacing.md)
                    .padding(.top, DesignTokens.Spacing.sm)
                }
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
                    onOpenBatchImport: {
                        Task { await appModel.openBatchImport() }
                    },
                    pointToEdit: appModel.pointToEdit
                )
                .task(id: appModel.store.currentIslandId) {
                    if let islandId = appModel.store.currentIslandId {
                        quickCaptureTarget = await appModel.quickCaptureTarget(for: islandId)
                    } else {
                        quickCaptureTarget = nil
                    }
                }
            } else if appModel.store.isLoading {
                ProgressView(appModel.appLanguage.isEnglish() ? "Loading island..." : "正在加载小岛...")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if appModel.store.islands.isEmpty {
                ContentUnavailableView {
                    Label(
                        appModel.appLanguage.isEnglish() ? "No Islands Yet" : "还没有小岛",
                        systemImage: "circle.hexagongrid"
                    )
                } description: {
                    Text(
                        appModel.appLanguage.isEnglish()
                            ? "Ask Shaper to create a custom island, or restore the 3 built-in starter islands."
                            : "让 Shaper 为你新建一座专属小岛，或一键恢复 3 座内置小岛。"
                    )
                } actions: {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Button {
                            Task { await appModel.openShaperForNewIsland() }
                        } label: {
                            Label(
                                appModel.appLanguage.isEnglish() ? "New Island" : "新建小岛",
                                systemImage: "sparkles"
                            )
                        }
                        .buttonStyle(.borderedProminent)

                        Button {
                            Task { await appModel.restoreBuiltInSeeds() }
                        } label: {
                            Text(
                                appModel.appLanguage.isEnglish()
                                    ? "Restore 3 Built-in Islands"
                                    : "恢复 3 座内置小岛"
                            )
                        }
                        .buttonStyle(.bordered)
                        .disabled(appModel.isRestoringSeeds)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView(
                    appModel.appLanguage.isEnglish() ? "Select or Create an Island" : "选择或创建一个小岛",
                    systemImage: "circle.hexagongrid",
                    description: Text(
                        appModel.appLanguage.isEnglish()
                            ? "Pick a built-in seed island from the sidebar, or ask Shaper to build a new one."
                            : "从列表选择一个内置种子岛，或让 Shaper 帮你新建一座。"
                    )
                )
            }
        }
        .onChange(of: shouldBlockPreviewPointToEdit, initial: true) { _, isBlocked in
            appModel.pointToEdit.setPreviewBlocked(isBlocked)
        }
        .onChange(of: appModel.store.currentIslandId) { _, newId in
            appModel.pointToEdit.exitSelectionMode(clearSelection: true)
            appModel.pointToEdit.releaseCommitted()
            if let newId {
                Task { await appModel.refreshActiveTheme(for: newId) }
            } else {
                appModel.activeThemeSpec = .default
            }
        }
        .holmTheme(effectiveDisplayTheme)
        .onChange(of: appModel.isPointToEditModalBlocked, initial: true) { _, isBlocked in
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
                VStack(spacing: 0) {
                    storeErrorBanner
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
                }
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(appModel.appLanguage.isEnglish() ? "Cancel" : "取消") {
                            appModel.store.dismissSheet()
                        }
                        .holmCancelEscapeShortcut(isEnabled: !isFormSheetShortcutSuppressed)
                    }
                }
            }
            #if os(macOS)
            .frame(minWidth: 420, idealWidth: 480, minHeight: 540, idealHeight: 580)
            #endif
        }
        .sheet(isPresented: $appModel.isTimeMachinePresented) {
            TimeMachineView(
                store: appModel.store,
                syncCoordinator: appModel.syncCoordinator,
                onForkedIsland: { newIslandId in
                    await appModel.store.refreshIslandsSummaryOnly()
                    await appModel.selectIsland(newIslandId)
                }
            ) {
                appModel.isTimeMachinePresented = false
            }
            #if os(macOS)
            .frame(minWidth: 520, minHeight: 460)
            #endif
        }
        .sheet(isPresented: $appModel.isShareExportPresented) {
            if let islandId = appModel.store.currentIslandId {
                let displayName = appModel.store.currentIslandSummary
                    .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
                    ?? islandId
                IslandShareExportSheet(
                    islandName: displayName,
                    islandId: islandId,
                    preferredLocaleTag: appModel.appLanguage.resolvedCode(),
                    initialFormat: appModel.shareExportInitialFormat,
                    openPosterInitially: appModel.shareExportOpenPosterInitially,
                    blueprintData: appModel.currentIslandBlueprintData,
                    handlers: appModel.makeShareExportHandlers(for: islandId)
                ) {
                    appModel.isShareExportPresented = false
                    appModel.shareExportInitialFormat = .defaultFormat
                    appModel.shareExportOpenPosterInitially = false
                }
                #if os(macOS)
                .frame(minWidth: 540, minHeight: 460)
                #endif
            }
        }
        .sheet(isPresented: $appModel.isThemeStudioPresented) {
            let displayName = appModel.store.currentIslandSummary
                .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
                ?? (appModel.store.currentIslandId ?? "Holm")
            ThemeStudioView(
                islandName: displayName,
                initialTheme: appModel.activeThemeSpec,
                onOpenThemePacks: {
                    appModel.isThemeStudioPresented = false
                    appModel.isThemePacksPresented = true
                },
                onSave: { spec in
                    try await appModel.saveActiveTheme(spec)
                }
            )
        }
        .modifier(V050SheetsModifier(
            appModel: appModel,
            dataToIslandCallbacks: makeDataToIslandCallbacks(),
            markdownEntity: quickCaptureTarget?.entity ?? "entries",
            makeMarkdownCallbacks: { id, entity in makeMarkdownSyncCallbacks(islandId: id, entity: entity) }
        ))
        .sheet(isPresented: $appModel.isRemindersPresented) {
            let currentId = appModel.store.currentIslandId
            let displayName = appModel.store.currentIslandSummary
                .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
            ReminderSettingsView(
                engine: appModel.engineService,
                scheduler: appModel.reminderScheduler,
                islandId: currentId,
                islandName: displayName,
                language: appModel.appLanguage
            ) {
                appModel.isRemindersPresented = false
            }
        }
        .sheet(isPresented: $appModel.isCrossIslandGrantsPresented) {
            let names = Dictionary(
                uniqueKeysWithValues: appModel.store.islands.map {
                    ($0.islandId, SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name)
                }
            )
            CrossIslandGrantsView(
                grants: appModel.crossIslandGrants,
                islandNames: names,
                onToggleGrant: { grant, enabled in
                    Task { await appModel.toggleCrossIslandGrant(grant, enabled: enabled) }
                },
                onAddLinkToCurrentIsland: appModel.store.currentIslandId != nil ? {
                    Task { await appModel.startCrossIslandLinkOnCurrentIsland() }
                } : nil,
                onCreateCrossIslandDashboard: {
                    Task { await appModel.startCreateCrossIslandOverview() }
                },
                onClose: {
                    appModel.isCrossIslandGrantsPresented = false
                }
            )
        }
        .sheet(item: $appModel.pendingCrossIslandGrantRequest) { request in
            CrossIslandGrantPromptSheet(
                request: request,
                onAllow: {
                    Task { await appModel.allowPendingCrossIslandGrant() }
                },
                onDeny: {
                    appModel.pendingCrossIslandGrantRequest = nil
                }
            )
        }
        .sheet(isPresented: $appModel.isBlueprintClonePreviewPresented) {
            if let preview = appModel.pendingBlueprintPreview {
                BlueprintClonePreviewView(
                    preview: preview.info,
                    isEnglish: appModel.appLanguage.isEnglish(),
                    onConfirm: {
                        Task { await appModel.commitPendingBlueprintClone() }
                    },
                    onCancel: {
                        appModel.isBlueprintClonePreviewPresented = false
                        appModel.pendingBlueprintPayload = nil
                        appModel.pendingBlueprintPreview = nil
                    }
                )
            }
        }
        .sheet(isPresented: $appModel.isBatchImportPresented) {
            if let islandId = appModel.store.currentIslandId {
                let displayName = appModel.store.currentIslandSummary
                    .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
                    ?? islandId
                BatchRecordImportSheet(
                    islandName: displayName,
                    entities: appModel.batchImportEntities,
                    selectedModelName: appModel.modelHub.activeProfile?.modelId,
                    initialState: appModel.savedBatchImportSession,
                    callbacks: appModel.makeBatchImportCallbacks(for: islandId),
                    onSessionChanged: { updated in
                        appModel.savedBatchImportSession = updated
                    },
                    onImported: { count in
                        appModel.savedBatchImportSession = nil
                        appModel.isBatchImportPresented = false
                        Task {
                            await appModel.store.reloadCurrentIsland()
                            await appModel.store.refreshIslandsSummaryOnly()
                            appModel.syncCoordinator?.notifyLocalChange()
                            appModel.store.activeToast = ToastMessage(
                                message: appModel.appLanguage.isEnglish()
                                    ? "Imported \(count) records"
                                    : "已导入 \(count) 条记录",
                                tone: .positive
                            )
                        }
                    }
                ) {
                    if !appModel.returnToBatchImportAfterSettings {
                        appModel.savedBatchImportSession = nil
                    }
                    appModel.isBatchImportPresented = false
                }
                #if os(macOS)
                .frame(minWidth: 720, minHeight: 540)
                #endif
            }
        }
        .sheet(isPresented: $appModel.isIslandImportSheetPresented) {
            if let preview = appModel.pendingIslandImportPreview {
                NavigationStack {
                    Form {
                        Section(appModel.appLanguage.isEnglish() ? "Island Package Preview" : "小岛包导入预览") {
                            LabeledContent(appModel.appLanguage.isEnglish() ? "Name" : "名称", value: preview.islandName)
                            LabeledContent(appModel.appLanguage.isEnglish() ? "Original ID" : "原始 ID", value: preview.originalIslandId)
                            LabeledContent(
                                appModel.appLanguage.isEnglish() ? "Target ID" : "导入后 ID",
                                value: preview.renamedDueToConflict ? "\(preview.resolvedIslandId) (auto-renamed)" : preview.resolvedIslandId
                            )
                            LabeledContent(appModel.appLanguage.isEnglish() ? "Entities" : "实体数", value: "\(preview.entityCount)")
                            LabeledContent(appModel.appLanguage.isEnglish() ? "Views" : "视图数", value: "\(preview.viewCount)")
                        }
                        if !preview.diagnostics.isEmpty {
                            Section(appModel.appLanguage.isEnglish() ? "Validation Errors" : "校验未通过") {
                                ForEach(preview.diagnostics) { diag in
                                    let diagText = "[\(diag.gate) · \(diag.errorCode)] \(diag.path): \(diag.message)"
                                    Text(diagText)
                                        .font(.caption)
                                        .foregroundStyle(.red)
                                }
                            }
                        }
                    }
                    .formStyle(.grouped)
                    .navigationTitle(appModel.appLanguage.isEnglish() ? "Import Island" : "导入小岛")
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(appModel.appLanguage.isEnglish() ? "Cancel" : "取消") {
                                appModel.isIslandImportSheetPresented = false
                            }
                        }
                        ToolbarItem(placement: .confirmationAction) {
                            Button(appModel.appLanguage.isEnglish() ? "Import" : "确认导入") {
                                Task { await appModel.commitPendingIslandImport() }
                            }
                            .disabled(!preview.isValid)
                        }
                    }
                }
                #if os(macOS)
                .frame(minWidth: 460, minHeight: 360)
                #endif
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let url = urls.first else { return false }
            let ext = url.pathExtension.lowercased()
            guard ext == "html" || ext == "json" else { return false }
            let access = url.startAccessingSecurityScopedResource()
            defer { if access { url.stopAccessingSecurityScopedResource() } }
            guard let content = try? String(contentsOf: url, encoding: .utf8) else { return false }
            Task { await appModel.previewImportIslandFileContent(content) }
            return true
        }
        .fileImporter(
            isPresented: $appModel.isIslandImportFilePickerPresented,
            allowedContentTypes: [.html, .json]
        ) { result in
            guard case let .success(url) = result else { return }
            let access = url.startAccessingSecurityScopedResource()
            defer { if access { url.stopAccessingSecurityScopedResource() } }
            guard let content = try? String(contentsOf: url, encoding: .utf8) else { return }
            Task { await appModel.previewImportIslandFileContent(content) }
        }
    }

    private func makeQuickCaptureAiProvider() -> OnDeviceLightAiProvider {
        let modelHub = appModel.modelHub
        let fallbackReady: Bool = {
            guard let profile = modelHub.activeProfile else { return false }
            let trimmedModel = profile.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmedModel.isEmpty else { return false }
            return modelHub.evaluateReadiness(for: profile).isReady
        }()
        return OnDeviceLightAiProvider(
            isEnabled: true,
            timeout: .seconds(12),
            generator: HybridQuickCaptureAiGenerator(
                fallbackLlm: modelHub.httpClient,
                fallbackAvailable: fallbackReady
            )
        )
    }

    /// Sends ONLY the strictly sanitized aggregate payload (`TalkPolishPayload`) — zero notes, `_id`, or attachments.
    private func polishTalkAnswer(_ payload: TalkPolishPayload) async -> String? {
        guard let profile = appModel.modelHub.activeProfile,
              appModel.modelHub.evaluateReadiness(for: profile).isReady,
              let data = try? JSONEncoder().encode(payload),
              let sanitizedJson = String(data: data, encoding: .utf8) else {
            return nil
        }
        let isEn = appModel.appLanguage.isEnglish()
        let systemPrompt = isEn
            ? "Rewrite the provided aggregate statistics JSON into one concise, friendly sentence. Do not invent any numbers."
            : "将提供的脱敏统计汇总 JSON 润色为一句简短自然的话，禁止编造任何数字。"
        do {
            return try await appModel.modelHub.httpClient.complete(
                system: systemPrompt,
                user: sanitizedJson
            )
        } catch {
            return nil
        }
    }

    private func makeDataToIslandCallbacks() -> DataToIslandDropCallbacks {
        let engine = appModel.engineService
        let tzOffset = Int32(TimeZone.current.secondsFromGMT())
        return DataToIslandDropCallbacks(
            preview: { input, themeOverride, primitiveOverride, nameOverride in
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                let preview: HolmDataToIslandDetailedPreview
                switch input {
                case let .bytes(data, format, titleHint):
                    preview = try await engine.previewDataToIsland(
                        rawBytes: data,
                        format: Self.mapBridgeDropFormat(format),
                        titleHint: titleHint,
                        themeOverride: themeOverride,
                        primitiveOverride: primitiveOverride,
                        islandNameOverride: nameOverride,
                        nowMs: nowMs,
                        tzOffsetSecs: tzOffset
                    )
                case let .markdownFolder(folderPath):
                    preview = try await engine.previewMarkdownFolderToIsland(
                        folderPath: folderPath,
                        themeOverride: themeOverride,
                        primitiveOverride: primitiveOverride,
                        islandNameOverride: nameOverride,
                        nowMs: nowMs,
                        tzOffsetSecs: tzOffset
                    )
                }
                return DropDataPreviewPayload(
                    detectedFormat: Self.mapDropFormatFromBridge(preview.detectedFormat),
                    suggestedName: preview.suggestedName,
                    suggestedTheme: preview.suggestedTheme,
                    suggestedPrimitive: preview.suggestedPrimitive,
                    rowCount: preview.rowCount,
                    columnHeaders: preview.columnHeaders,
                    fields: preview.fields.map {
                        DropInferredFieldItem(
                            fieldName: $0.fieldName,
                            displayLabel: $0.displayLabel,
                            fieldTypeLabel: $0.fieldType,
                            sampleValues: $0.sampleValues
                        )
                    },
                    previewRows: preview.previewRows.map {
                        DropPreviewRowItem(rowIndex: $0.rowIndex, displayCells: $0.displayCells)
                    },
                    warnings: preview.warnings
                )
            },
            commit: { input, themeOverride, primitiveOverride, nameOverride in
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                let res: HolmDataToIslandCommitResult
                switch input {
                case let .bytes(data, format, titleHint):
                    res = try await engine.createIslandFromData(
                        rawBytes: data,
                        format: Self.mapBridgeDropFormat(format),
                        titleHint: titleHint,
                        themeOverride: themeOverride,
                        primitiveOverride: primitiveOverride,
                        islandNameOverride: nameOverride,
                        nowMs: nowMs,
                        tzOffsetSecs: tzOffset
                    )
                case let .markdownFolder(folderPath):
                    res = try await engine.createIslandFromMarkdownFolder(
                        folderPath: folderPath,
                        themeOverride: themeOverride,
                        primitiveOverride: primitiveOverride,
                        islandNameOverride: nameOverride,
                        nowMs: nowMs,
                        tzOffsetSecs: tzOffset
                    )
                }
                return DropDataCommitOutcome(
                    islandId: res.islandId,
                    islandName: res.islandName,
                    insertedCount: res.insertedCount,
                    warnings: res.warnings
                )
            }
        )
    }

    private func makeMarkdownSyncCallbacks(islandId: String, entity: String) -> MarkdownSyncCallbacks {
        let engine = appModel.engineService
        return MarkdownSyncCallbacks(
            exportFolder: { folderPath in
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                let report = try await engine.exportIslandToMarkdownFolder(
                    islandId: islandId,
                    entity: entity,
                    folderPath: folderPath,
                    nowMs: nowMs
                )
                return MarkdownSyncSummary(
                    exportedCount: report.exportedCount,
                    importedCount: report.importedCount,
                    updatedCount: report.updatedCount,
                    skippedCount: report.skippedCount,
                    conflictPaths: report.conflictPaths,
                    warnings: report.warnings
                )
            },
            syncFolder: { folderPath, choice in
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                let policy: HolmMarkdownConflictPolicy = switch choice {
                case .preferFile: .preferFile
                case .preferHolm: .preferHolm
                case .skip: .skip
                }
                let report = try await engine.syncIslandWithMarkdownFolder(
                    islandId: islandId,
                    entity: entity,
                    folderPath: folderPath,
                    policy: policy,
                    nowMs: nowMs
                )
                return MarkdownSyncSummary(
                    exportedCount: report.exportedCount,
                    importedCount: report.importedCount,
                    updatedCount: report.updatedCount,
                    skippedCount: report.skippedCount,
                    conflictPaths: report.conflictPaths,
                    warnings: report.warnings
                )
            }
        )
    }

    nonisolated private static func mapBridgeDropFormat(_ format: DropDataSourceFormat) -> HolmDropDataFormat {
        switch format {
        case .auto: .auto
        case .csv: .csv
        case .tsv: .tsv
        case .jsonArray: .jsonArray
        case .markdownFolder: .markdownFolder
        }
    }

    nonisolated private static func mapDropFormatFromBridge(_ format: HolmDropDataFormat) -> DropDataSourceFormat {
        switch format {
        case .auto: .auto
        case .csv: .csv
        case .tsv: .tsv
        case .jsonArray: .jsonArray
        case .markdownFolder: .markdownFolder
        }
    }

    @ViewBuilder
    private var storeErrorBanner: some View {
        if let message = appModel.store.errorMessage, !message.isEmpty {
            HStack(alignment: .center, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                Text(message)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.primary)
                    .lineLimit(3)
                Spacer(minLength: 0)
                Button {
                    appModel.store.dismissErrorMessage()
                } label: {
                    Image(systemName: "xmark")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(appModel.appLanguage.isEnglish() ? "Dismiss error" : "关闭错误提示")
            }
            .padding(.horizontal, DesignTokens.Spacing.md)
            .padding(.vertical, DesignTokens.Spacing.sm)
            .background(Color.red.opacity(0.09))
            .overlay(alignment: .bottom) {
                Divider()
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
        let canSelectInNewIslandPreview = appModel.shaper.isNewIslandPreviewReady && !appModel.pointToEdit.isPreviewBlocked
        return (appModel.store.currentIslandId == nil && !canSelectInNewIslandPreview)
            || appModel.pointToEdit.isPreviewBlocked
            || appModel.pointToEdit.isModalBlocked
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

private extension View {
    @ViewBuilder
    func holmCancelEscapeShortcut(isEnabled: Bool) -> some View {
        if isEnabled {
            self.keyboardShortcut(.cancelAction)
        } else {
            self
        }
    }
}

private struct IslandDirectLayoutAdapter: DirectLayoutEditingEngine, @unchecked Sendable {
    let appModel: HolmAppModel

    func applyLayoutTweak(
        islandId: String,
        viewId: String,
        action: DirectLayoutTweakAction
    ) async throws -> DirectLayoutTweakOutcome {
        let engine = await MainActor.run { appModel.engineService }
        let outcome = try await engine.applyLayoutTweak(
            islandId: islandId,
            viewId: viewId,
            action: action
        )
        await MainActor.run {
            let store = appModel.store
            let isEn = appModel.appLanguage.isEnglish()
            let msg = isEn ? outcome.summaryEn : outcome.summaryZh
            let undoLabel = isEn ? "Undo" : "撤回"
            let prevRevId = outcome.previousRevId
            Task { await store.reloadCurrentIsland() }
            store.showToast(
                ToastMessage(message: msg, tone: .positive),
                actionLabel: undoLabel,
                duration: IslandStore.layoutUndoDuration
            ) {
                _ = try? await engine.rollbackToRevision(islandId: islandId, revId: prevRevId)
                await store.reloadCurrentIsland()
            }
        }
        return outcome
    }

    func undoLayoutTweak(islandId: String, previousRevId: String) async throws {
        let engine = await MainActor.run { appModel.engineService }
        _ = try await engine.rollbackToRevision(islandId: islandId, revId: previousRevId)
        await MainActor.run {
            let store = appModel.store
            Task { await store.reloadCurrentIsland() }
        }
    }
}

private struct V050SheetsModifier: ViewModifier {
    @Bindable var appModel: HolmAppModel
    let dataToIslandCallbacks: DataToIslandDropCallbacks
    let markdownEntity: String
    let makeMarkdownCallbacks: (String, String) -> MarkdownSyncCallbacks

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: $appModel.isThemePacksPresented) {
                themePacksSheet
            }
            .sheet(isPresented: $appModel.isDataToIslandPresented) {
                DataToIslandDropSheet(
                    callbacks: dataToIslandCallbacks,
                    onCreated: { outcome in
                        appModel.isDataToIslandPresented = false
                        Task {
                            await appModel.store.refreshIslandsSummaryOnly()
                            await appModel.selectIsland(outcome.islandId)
                        }
                    },
                    onDismiss: {
                        appModel.isDataToIslandPresented = false
                    }
                )
                #if os(macOS)
                .frame(minWidth: 560, minHeight: 520)
                #endif
            }
            .sheet(isPresented: $appModel.isMarkdownSyncPresented) {
                markdownSyncSheet
            }
    }

    @ViewBuilder
    private var themePacksSheet: some View {
        let islandId = appModel.store.currentIslandId
        let engine = appModel.engineService
        let clearAction: (@Sendable () async throws -> Void)? = islandId.map { targetId in
            { @Sendable in
                _ = try await engine.clearIslandThemePack(islandId: targetId)
                await appModel.store.reloadCurrentIsland()
            }
        }
        ThemePackLibraryView(
            listPacks: { try await engine.listThemePacks() },
            validatePack: { rawJson in try await engine.validateThemePackJson(rawJson: rawJson) },
            importPack: { rawJson, nowMs in try await engine.importThemePack(rawJson: rawJson, nowMs: nowMs) },
            deletePack: { packId in try await engine.deleteThemePack(packId: packId) },
            applyPack: { packId in
                guard let islandId else { return }
                _ = try await engine.applyThemePackToIsland(islandId: islandId, packId: packId)
                await appModel.store.reloadCurrentIsland()
            },
            clearAppliedPack: clearAction,
            onDismiss: { appModel.isThemePacksPresented = false }
        )
        #if os(macOS)
        .frame(minWidth: 520, minHeight: 480)
        #endif
    }

    @ViewBuilder
    private var markdownSyncSheet: some View {
        if let islandId = appModel.store.currentIslandId {
            let displayName = appModel.store.currentIslandSummary
                .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
                ?? islandId
            MarkdownSyncSheet(
                islandName: displayName,
                callbacks: makeMarkdownCallbacks(islandId, markdownEntity),
                onSynced: { _ in
                    Task { await appModel.store.reloadCurrentIsland() }
                },
                onDismiss: {
                    appModel.isMarkdownSyncPresented = false
                }
            )
            #if os(macOS)
            .frame(minWidth: 500, minHeight: 420)
            #endif
        }
    }
}
