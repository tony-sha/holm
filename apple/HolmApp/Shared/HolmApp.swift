#if os(macOS)
import AppKit
#endif
import Foundation
import HolmKit
import Observation
import SwiftUI

enum HolmSidebarSelection: Hashable, Sendable {
    case island(String)
    case newIsland
}

/// Shared application state coordinating `HolmEngineService`, `IslandStore`, `ShaperCoordinator`,
/// macOS Menu Bar micro-view state, `⌘K` Command Palette, and multi-profile Model Hub configuration.
@Observable
@MainActor
public final class HolmAppModel {
    private static let menuBarEnabledDefaultsKey = "holm.macos.menubar.enabled"
    private static let pinnedIslandDefaultsKey = "holm.macos.menubar.pinned_island_id"

    public let engineService: HolmEngineService
    public let store: IslandStore
    public let shaper: ShaperCoordinator
    public let secretStore: any SecretStore
    public let modelHub: ModelHubStore
    /// Shared Point-to-Edit state consumed by every `PointToEditHost` (Page / Push / Sheet).
    public let pointToEdit: PointToEditController
    /// E2EE cross-device sync coordinator; `nil` when running on a non-persistent / mock engine.
    public let syncCoordinator: SyncCoordinator?
    public let syncHotReloadAdapter: IslandSyncHotReloadAdapter
    private let activeSnapshotBox: ActiveProfileSnapshotBox

    public var shaperRequest: ShaperLaunchRequest?
    public var isShaperPresented: Bool = false
    public var isTimeMachinePresented: Bool = false
    public var isSettingsPresented: Bool = false
    public var isSyncSettingsPresented: Bool = false
    public var isCommandPalettePresented: Bool = false
    public var exportedJsonContent: String?
    public var isShareExportPresented: Bool = false
    public var isBatchImportPresented: Bool = false
    public var batchImportEntities: [BatchEntitySpecSummary] = []
    public var savedBatchImportSession: BatchImportSessionState?
    public var returnToBatchImportAfterSettings: Bool = false
    public var currentIslandCreateFormViewId: String?
    public var pendingIslandImportContent: String?
    public var pendingIslandImportPreview: IslandImportPreview?
    public var isIslandImportSheetPresented: Bool = false
    public var isIslandImportFilePickerPresented: Bool = false
    public var appLanguage: AppLanguage {
        didSet {
            guard oldValue != appLanguage else { return }
            appLanguage.saveOverride()
            if isMenuBarEnabled {
                Task { @MainActor [weak self] in
                    await self?.refreshMenuBarSnapshot()
                }
            }
        }
    }
    private var externalDbWatcher: ExternalDbChangeWatcher?

    public private(set) var menuBarSnapshot: MenuBarSnapshot?

    public var isMenuBarEnabled: Bool {
        didSet {
            guard oldValue != isMenuBarEnabled else { return }
            UserDefaults.standard.set(isMenuBarEnabled, forKey: Self.menuBarEnabledDefaultsKey)
            if isMenuBarEnabled {
                Task { @MainActor [weak self] in
                    await self?.refreshMenuBarSnapshot()
                }
            } else {
                menuBarRefreshTask?.cancel()
                menuBarRefreshTask = nil
            }
        }
    }

    public var pinnedIslandId: String? {
        didSet {
            guard oldValue != pinnedIslandId else { return }
            if let pinnedIslandId, !pinnedIslandId.isEmpty {
                UserDefaults.standard.set(pinnedIslandId, forKey: Self.pinnedIslandDefaultsKey)
            } else {
                UserDefaults.standard.removeObject(forKey: Self.pinnedIslandDefaultsKey)
            }
            if isMenuBarEnabled {
                Task { @MainActor [weak self] in
                    await self?.refreshMenuBarSnapshot()
                }
            }
        }
    }

    public var effectivePinnedIslandId: String? {
        if let pinnedIslandId,
           !pinnedIslandId.isEmpty,
           store.islands.contains(where: { $0.islandId == pinnedIslandId }) {
            return pinnedIslandId
        }
        if let current = store.currentIslandId,
           store.islands.contains(where: { $0.islandId == current }) {
            return current
        }
        return store.islands.first?.islandId
    }

    var sidebarSelection: HolmSidebarSelection? {
        if isShaperPresented, shaperRequest?.islandId == nil {
            return .newIsland
        }
        return store.currentIslandId.map(HolmSidebarSelection.island)
    }

    var isShaperPreviewVisible: Bool {
        #if os(macOS)
        // Hiding a creation draft returns to the retained island without discarding the draft.
        shaper.isPreviewReady && (isShaperPresented || shaper.targetIslandId != nil)
        #else
        shaper.isPreviewReady
        #endif
    }

    public struct ShaperLaunchRequest: Equatable, Sendable {
        public let islandId: String?
        public let targetIrNodeId: String?
        public let initialPrompt: String
        /// Human-readable name of the Point-to-Edit selection (scope badge only; never sent to the model).
        public let targetDisplayLabel: String?

        public init(
            islandId: String?,
            targetIrNodeId: String? = nil,
            initialPrompt: String = "",
            targetDisplayLabel: String? = nil
        ) {
            self.islandId = islandId
            self.targetIrNodeId = targetIrNodeId
            self.initialPrompt = initialPrompt
            self.targetDisplayLabel = targetDisplayLabel
        }
    }

    private let liveClient: LiveHolmEngineClient?
    private var menuBarViewStates: [String: [String: HolmValue]] = [:]
    private var latestMenuBarSnapshotSeq: UInt64 = 0
    private var bootstrapTask: Task<Void, Never>?
    private var hasBootstrapped: Bool = false
    private var menuBarRefreshTask: Task<Void, Never>?

    public var isSyncOverlayPresented: Bool {
        isSyncSettingsPresented || (syncCoordinator?.isModalOrFilePanelPresented ?? false)
    }

    public var isAnyImportExportPresented: Bool {
        isShareExportPresented || isBatchImportPresented || isIslandImportSheetPresented || isIslandImportFilePickerPresented
    }

    public var isPointToEditModalBlocked: Bool {
        isSyncOverlayPresented || isAnyImportExportPresented
    }

    public func openSyncSettings() {
        guard syncCoordinator != nil else { return }
        isSyncSettingsPresented = true
    }

    public init(
        engineClient: (any HolmEngineClient)? = nil,
        shaperLlmClient: (any LlmCompleting)? = nil
    ) {
        // 1. Secret store + stable per-install sync device id MUST exist before the engine opens, so the
        //    HLC `node_id` of every oplog entry is stable across launches.
        let resolvedSecretStore = PlatformSecretStore.makeDefault()
        let vault = SyncIdentityVault(store: resolvedSecretStore)
        let resolvedClient: any HolmEngineClient
        var syncEngine: (any HolmSyncEngineClient)?
        var syncDeviceId: String?
        if let engineClient {
            resolvedClient = engineClient
            self.liveClient = engineClient as? LiveHolmEngineClient
            if let injected = engineClient as? any HolmSyncEngineClient {
                syncEngine = injected
                syncDeviceId = try? vault.loadOrCreateDeviceId()
            }
        } else {
            let deviceId = try? vault.loadOrCreateDeviceId()
            let opened = Self.makeDefaultLiveClient(deviceId: deviceId)
            resolvedClient = opened.client ?? PreviewMockEngineClient()
            self.liveClient = opened.client
            if let live = opened.client, let persistentDeviceId = opened.syncDeviceId {
                syncEngine = live
                syncDeviceId = persistentDeviceId
            }
        }

        let snapshotBox = ActiveProfileSnapshotBox()
        let hub = ModelHubStore(
            secretStore: resolvedSecretStore,
            activeSnapshotBox: snapshotBox
        )

        self.pointToEdit = PointToEditController()
        self.secretStore = resolvedSecretStore
        self.activeSnapshotBox = snapshotBox
        self.modelHub = hub

        let defaults = UserDefaults.standard
        if defaults.object(forKey: Self.menuBarEnabledDefaultsKey) == nil {
            self.isMenuBarEnabled = true
        } else {
            self.isMenuBarEnabled = defaults.bool(forKey: Self.menuBarEnabledDefaultsKey)
        }
        let storedPin = defaults.string(forKey: Self.pinnedIslandDefaultsKey)
        self.pinnedIslandId = (storedPin?.isEmpty == false) ? storedPin : nil
        self.appLanguage = AppLanguage.loadOverride(from: defaults)

        let service = HolmEngineService(client: resolvedClient)
        self.engineService = service
        let islandStore = IslandStore(engine: service)
        self.store = islandStore
        let shaperCoordinator = ShaperCoordinator(
            engine: service,
            llmClient: shaperLlmClient ?? hub.httpClient
        )
        self.shaper = shaperCoordinator

        // 2. Sync stack: coordinator + hot-reload adapter bound to the IslandStore.
        let adapter = IslandSyncHotReloadAdapter(target: islandStore)
        self.syncHotReloadAdapter = adapter
        if let syncEngine, let syncDeviceId {
            let coordinator = SyncCoordinator(
                engine: syncEngine,
                keyService: LiveSyncKeyService(),
                secretStore: resolvedSecretStore,
                configStore: FileSyncConfigStore.defaultStore(),
                transportFactory: DefaultSyncTransportFactory(secretStore: resolvedSecretStore),
                deviceId: syncDeviceId,
                hotReloadSink: adapter
            )
            self.syncCoordinator = coordinator
            // Local writes (actions, rollback, Shaper commits) schedule a debounced push.
            islandStore.onLocalMutated = { [weak coordinator] in coordinator?.notifyLocalChange() }
            shaperCoordinator.onCommitted = { [weak coordinator] in coordinator?.notifyLocalChange() }
        } else {
            self.syncCoordinator = nil
        }
        // Deferred remote refreshes flush as soon as the user stops dragging / typing.
        islandStore.onInteractionEnded = { [weak adapter] in
            Task { @MainActor in
                await adapter?.flushPendingRefreshIfIdle()
            }
        }

        self.store.onDidChangeIslandState = { [weak self] changedIslandId in
            guard let self, self.isMenuBarEnabled else { return }
            let effectiveId = self.effectivePinnedIslandId
            if effectiveId == changedIslandId || self.menuBarSnapshot?.islandId != effectiveId {
                Task { @MainActor [weak self] in
                    await self?.refreshMenuBarSnapshot()
                }
            }
        }
    }

    public func bootstrapAndLoad() async {
        if hasBootstrapped {
            return
        }
        if let existingTask = bootstrapTask {
            await existingTask.value
            return
        }

        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            Task { @MainActor [modelHub = self.modelHub] in
                await modelHub.bootstrapAndDiscover()
            }
            if let liveClient = self.liveClient {
                do {
                    _ = try await liveClient.installBundledSeedsIfEmpty()
                } catch {
                    self.store.activeToast = ToastMessage(
                        message: "内置种子初始化失败：\(error.localizedDescription)",
                        tone: .critical
                    )
                }
            }
            await self.store.loadIslands()
            if let syncCoordinator = self.syncCoordinator {
                await syncCoordinator.refreshForkState(islandIds: self.store.islands.map(\.islandId))
                await syncCoordinator.start()
            }
            if self.isMenuBarEnabled {
                await self.refreshMenuBarSnapshot()
            }
            #if os(macOS)
            if self.liveClient != nil, self.externalDbWatcher == nil,
               let dbPath = try? Self.defaultDatabasePath() {
                let watcher = ExternalDbChangeWatcher(databaseURL: URL(fileURLWithPath: dbPath)) { [weak self] in
                    guard let self else { return }
                    Task { @MainActor in
                        await self.store.loadIslands(selectFirstIfNeeded: false)
                        await self.store.reloadCurrentIsland()
                        self.syncCoordinator?.notifyLocalChange()
                    }
                }
                watcher.start()
                self.externalDbWatcher = watcher
            }
            #endif
            self.hasBootstrapped = true
        }
        bootstrapTask = task
        await task.value
        bootstrapTask = nil
    }

    /// Opens the persistent database. `syncDeviceId` is non-`nil` only when the engine is bound to the
    /// persistent sync device id (so sync may run); the in-memory fallback never syncs.
    private static func makeDefaultLiveClient(
        deviceId: String?
    ) -> (client: LiveHolmEngineClient?, syncDeviceId: String?) {
        do {
            let dbPath = try defaultDatabasePath()
            if let deviceId, let client = try? LiveHolmEngineClient(dbPath: dbPath, deviceId: deviceId) {
                return (client, deviceId)
            }
            return (try LiveHolmEngineClient(dbPath: dbPath), nil)
        } catch {
            return (try? LiveHolmEngineClient.inMemory(), nil)
        }
    }

    public nonisolated static func defaultDatabasePath() throws -> String {
        let fm = FileManager.default
        let baseDir = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? fm.temporaryDirectory
        let holmDir = baseDir.appendingPathComponent("Holm", isDirectory: true)
        try fm.createDirectory(at: holmDir, withIntermediateDirectories: true)
        return holmDir.appendingPathComponent("holm.sqlite").path
    }

    public func toggleCommandPalette() {
        isCommandPalettePresented.toggle()
        if isCommandPalettePresented, let islandId = store.currentIslandId {
            Task { @MainActor [weak self] in
                await self?.refreshCreateFormViewId(for: islandId)
            }
        }
    }

    public func refreshCreateFormViewId(for islandId: String) async {
        guard let pkgJson = try? await engineService.exportIslandPackageJson(islandId: islandId) else {
            return
        }
        guard store.currentIslandId == islandId else { return }
        currentIslandCreateFormViewId = CommandPaletteMatcher.resolveCreateFormViewId(fromPackageJson: pkgJson)
    }

    public func togglePinCurrentIslandToMenuBar() {
        guard let currentId = store.currentIslandId else { return }
        if pinnedIslandId == currentId {
            pinnedIslandId = nil
            store.activeToast = ToastMessage(message: "已取消菜单栏钉选，跟随当前小岛", tone: .neutral)
        } else {
            pinnedIslandId = currentId
            if !isMenuBarEnabled {
                isMenuBarEnabled = true
            }
            let name = store.currentIslandSummary?.name ?? currentId
            store.activeToast = ToastMessage(message: "已在菜单栏钉选「\(name)」", tone: .positive)
        }
    }

    public func openShaperForCurrentIsland(
        targetIrNodeId: String? = nil,
        suggestedPrompt: String = "",
        targetDisplayLabel: String? = nil
    ) async {
        // Opening the Shaper always leaves selection mode (the selection itself stays persisted).
        pointToEdit.exitSelectionMode()
        await prepareShaperTarget(store.currentIslandId)
        shaperRequest = ShaperLaunchRequest(
            islandId: store.currentIslandId,
            targetIrNodeId: targetIrNodeId,
            initialPrompt: suggestedPrompt,
            targetDisplayLabel: targetDisplayLabel
        )
        isShaperPresented = true
    }

    public func toggleShaperForCurrentIsland() async {
        if isShaperPresented {
            isShaperPresented = false
        } else if shaperRequest != nil, shaper.isRunning || shaper.isPreviewReady {
            // The shortcut resumes the retained workflow, including a hidden creation draft.
            isShaperPresented = true
        } else {
            await openShaperForCurrentIsland()
        }
    }

    public func checkExternalDatabaseChangesNow() {
        externalDbWatcher?.checkNow()
    }

    public func openShaperForNewIsland() async {
        pointToEdit.exitSelectionMode()
        await prepareShaperTarget(nil)
        shaperRequest = ShaperLaunchRequest(islandId: nil, targetIrNodeId: nil, initialPrompt: "")
        isShaperPresented = true
    }

    private func prepareShaperTarget(_ islandId: String?) async {
        guard shaper.targetIslandId != islandId else { return }
        await shaper.discardOrCancel()
        // Canceling a follow-up first restores its previous preview. A target change leaves
        // that workflow entirely, just as explicitly selecting another island does.
        if shaper.isPreviewReady {
            await shaper.discardOrCancel()
        }
    }

    public func selectIsland(_ islandId: String) async {
        pointToEdit.exitSelectionMode(clearSelection: true)
        pointToEdit.releaseCommitted()
        if shaper.isRunning || shaper.isPreviewReady || shaper.targetIslandId != islandId {
            await shaper.discardOrCancel()
            if shaper.isPreviewReady {
                await shaper.discardOrCancel()
            }
        }
        if shaperRequest?.islandId != islandId {
            shaperRequest = ShaperLaunchRequest(islandId: islandId)
        }
        if store.currentIslandId != islandId || store.arena == nil {
            await store.selectIsland(islandId)
        }
        await refreshCreateFormViewId(for: islandId)
    }

    /// Commits the staged Shaper preview, refreshes island metadata and active Arena,
    /// resets the Shaper coordinator, closes the Inspector, and syncs the Menu Bar snapshot.
    @discardableResult
    public func applyShaperPreview() async throws -> RevisionInfo {
        let wasCreate = (shaper.targetIslandId == nil)
        pointToEdit.exitSelectionMode(clearSelection: true)
        pointToEdit.releaseCommitted()
        let rev = try await shaper.applyPreview()
        await store.loadIslands(selectFirstIfNeeded: false)
        if wasCreate,
           let newIslandId = rev.islandId ?? store.islands.max(by: { $0.updatedAtMs < $1.updatedAtMs })?.islandId {
            await selectIsland(newIslandId)
        } else {
            await store.reloadCurrentIsland()
        }
        store.activeToast = ToastMessage(message: "已应用新版本 v\(rev.schemaRev)", tone: .positive)
        shaper.resetToIdle()
        isShaperPresented = false
        if isMenuBarEnabled {
            await refreshMenuBarSnapshot()
        }
        return rev
    }

    /// Unified 0-Key Interactive Demo orchestrator: switches to `caffeine_tracker`, clears any
    /// manual `daily_limit_mg` state override, forces `FullL2` context (`targetIrNodeId = nil`),
    /// opens the Shaper Inspector, and starts `DemoScriptedLlmClient` through real Rust Gates.
    public func runShaperDemo() async {
        if store.currentIslandId != "caffeine_tracker" || store.arena == nil {
            await selectIsland("caffeine_tracker")
        } else if shaper.isRunning || shaper.isPreviewReady {
            await shaper.discardOrCancel()
        }

        if store.viewState["daily_limit_mg"] != nil {
            var nextState = store.viewState
            nextState.removeValue(forKey: "daily_limit_mg")
            store.syncExternalViewState(nextState)
            await store.reloadCurrentIsland()
        }

        shaperRequest = ShaperLaunchRequest(
            islandId: "caffeine_tracker",
            targetIrNodeId: nil,
            initialPrompt: ""
        )
        isShaperPresented = true
        shaper.startDemoShaping(islandId: "caffeine_tracker")
    }

    // MARK: - macOS Menu Bar Sync

    public func refreshMenuBarSnapshot() async {
        guard isMenuBarEnabled, let targetId = effectivePinnedIslandId else {
            if !isMenuBarEnabled {
                menuBarRefreshTask?.cancel()
                menuBarRefreshTask = nil
            }
            return
        }

        let activeViewState = (targetId == store.currentIslandId)
            ? store.viewState
            : (menuBarViewStates[targetId] ?? [:])

        do {
            let snapshot = try await engineService.loadMenuBarSnapshot(
                islandId: targetId,
                viewState: activeViewState
            )
            guard effectivePinnedIslandId == targetId else { return }
            guard snapshot.arena.snapshotSeq > latestMenuBarSnapshotSeq else { return }
            latestMenuBarSnapshotSeq = snapshot.arena.snapshotSeq
            menuBarSnapshot = SeedLocalizationOverlay.localizedMenuBarSnapshot(
                snapshot,
                language: appLanguage
            )
            syncMenuBarMinuteRefresh(policy: snapshot.refreshPolicy)
        } catch {
            // Keep existing snapshot visible if a transient refresh fails.
        }
    }

    public func executeMenuBarAction(
        _ invocation: ActionInvocation,
        onRequireMainWindow: (@MainActor () -> Void)? = nil
    ) async {
        guard let targetId = effectivePinnedIslandId else { return }

        if invocation.confirm != nil {
            onRequireMainWindow?()
            await selectIsland(targetId)
            await store.triggerAction(invocation)
            return
        }

        let isSameAsCurrent = (targetId == store.currentIslandId)
        let activeViewState = isSameAsCurrent
            ? store.viewState
            : (menuBarViewStates[targetId] ?? [:])

        do {
            let outcome = try await store.executeAction(
                invocation,
                islandId: targetId,
                viewId: "home",
                params: [:],
                viewState: activeViewState
            )

            if outcome.navigation != nil && !outcome.mutated {
                onRequireMainWindow?()
                await selectIsland(targetId)
                await store.triggerAction(invocation)
                return
            }

            if let updatedState = outcome.viewState {
                if targetId == store.currentIslandId {
                    store.syncExternalViewState(updatedState)
                } else {
                    menuBarViewStates[targetId] = updatedState
                }
            }

            await refreshMenuBarSnapshot()

            if targetId == store.currentIslandId {
                if let updatedArena = outcome.arena {
                    _ = store.applySnapshotIfNewer(updatedArena)
                } else if outcome.mutated {
                    await store.reloadCurrentIsland()
                }
                if let toast = outcome.toast {
                    store.activeToast = toast
                }
            }

            await store.refreshIslandsSummaryOnly()

            if outcome.navigation != nil {
                onRequireMainWindow?()
                await selectIsland(targetId)
            }
        } catch {
            store.activeToast = ToastMessage(message: error.localizedDescription, tone: .critical)
        }
    }

    private func syncMenuBarMinuteRefresh(policy: RefreshPolicy) {
        guard isMenuBarEnabled, policy == .onMinuteTick else {
            menuBarRefreshTask?.cancel()
            menuBarRefreshTask = nil
            return
        }
        guard menuBarRefreshTask == nil else { return }
        menuBarRefreshTask = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                do {
                    try await Task.sleep(for: .seconds(60))
                } catch {
                    break
                }
                guard let self, self.isMenuBarEnabled,
                      self.menuBarSnapshot?.refreshPolicy == .onMinuteTick else {
                    break
                }
                await self.refreshMenuBarSnapshot()
            }
            self?.menuBarRefreshTask = nil
        }
    }

    public func exportCurrentIsland() async {
        guard store.currentIslandId != nil else { return }
        pointToEdit.exitSelectionMode()
        isShareExportPresented = true
    }

    public func makeShareExportHandlers(for islandId: String) -> IslandShareExportHandlers {
        let service = engineService
        return IslandShareExportHandlers(
            exportHtml: { mode, locale in
                try await service.exportIslandHtml(islandId: islandId, mode: mode, locale: locale)
            },
            exportPackageJson: {
                try await service.exportIslandPackageJson(islandId: islandId)
            },
            exportRawJsonBackup: {
                try await service.exportIslandJson(islandId: islandId)
            }
        )
    }

    public func previewImportIslandFileContent(_ content: String) async {
        pointToEdit.exitSelectionMode()
        do {
            let preview = try await engineService.previewImportIslandFile(fileContent: content)
            pendingIslandImportContent = content
            pendingIslandImportPreview = preview
            isIslandImportSheetPresented = true
        } catch {
            store.activeToast = ToastMessage(message: error.localizedDescription, tone: .critical)
        }
    }

    public func commitPendingIslandImport() async {
        guard let content = pendingIslandImportContent else { return }
        do {
            let created = try await engineService.commitImportIslandFile(fileContent: content)
            isIslandImportSheetPresented = false
            pendingIslandImportContent = nil
            pendingIslandImportPreview = nil
            await store.loadIslands(selectFirstIfNeeded: false)
            await selectIsland(created.islandId)
            store.activeToast = ToastMessage(
                message: appLanguage.isEnglish()
                    ? "Imported island \"\(created.name)\""
                    : "已导入小岛「\(created.name)」",
                tone: .positive
            )
            syncCoordinator?.notifyLocalChange()
        } catch {
            store.activeToast = ToastMessage(message: error.localizedDescription, tone: .critical)
        }
    }

    public func openBatchImport() async {
        guard let islandId = store.currentIslandId else { return }
        pointToEdit.exitSelectionMode()
        do {
            let pkgJson = try await engineService.exportIslandPackageJson(islandId: islandId)
            batchImportEntities = Self.extractEntitySummaries(fromPackageJson: pkgJson)
            guard !batchImportEntities.isEmpty else {
                store.activeToast = ToastMessage(
                    message: appLanguage.isEnglish()
                        ? "This island has no entities available for batch import."
                        : "当前小岛没有可导入记录的实体定义",
                    tone: .warning
                )
                return
            }
            isBatchImportPresented = true
        } catch {
            store.activeToast = ToastMessage(message: error.localizedDescription, tone: .critical)
        }
    }

    public func makeBatchImportCallbacks(for islandId: String) -> BatchImportCallbacks {
        let service = engineService
        let llm = modelHub.httpClient.makeSessionClient()

        // Always provide non-nil AI handlers so buttons remain visible even before a model is selected;
        // `BatchRecordImportSheet` checks `hasSelectedModel` and routes to Model Hub with draft preserved.
        let smartMapHandler: BatchImportCallbacks.SmartMapColumnsHandler = { req in
            let headerLine = req.headers.joined(separator: ",")
            let sampleLines = req.sampleRows.map { row in
                req.headers.map { col in
                    let v = row[col] ?? ""
                    return "\"\(v.replacingOccurrences(of: "\"", with: "\"\""))\""
                }.joined(separator: ",")
            }
            let rawSample = ([headerLine] + sampleLines).joined(separator: "\n")
            let prompt = try await service.buildSmartColumnMappingPrompt(
                islandId: islandId,
                entity: req.entitySpec.entityName,
                rawInput: rawSample,
                format: .csv
            )
            let reply = try await llm.complete(system: "Return strictly valid JSON.", user: prompt)
            return try await service.parseSmartColumnMappingResponse(
                islandId: islandId,
                entity: req.entitySpec.entityName,
                llmRawResponse: reply
            )
        }

        let extractHandler: BatchImportCallbacks.ExtractFreeTextHandler = { req in
            let prompt = try await service.buildBatchExtractPrompt(
                islandId: islandId,
                entity: req.entitySpec.entityName,
                rawText: req.rawText
            )
            let reply = try await llm.complete(system: "Return strictly valid JSON.", user: prompt)
            return try await service.parseBatchExtractResponse(
                islandId: islandId,
                entity: req.entitySpec.entityName,
                llmRawResponse: reply
            )
        }

        let repairHandler: BatchImportCallbacks.RepairInvalidRowsHandler = { req in
            let payload = req.invalidRows.map { row -> [String: Any] in
                [
                    "row_index": Int(row.rowIndex),
                    "fields": row.fields,
                    "field_errors": row.fieldErrors,
                ]
            }
            let errData = try JSONSerialization.data(withJSONObject: payload)
            let errJson = String(data: errData, encoding: .utf8) ?? "[]"
            let prompt = try await service.buildRepairRowsPrompt(
                islandId: islandId,
                entity: req.entitySpec.entityName,
                errorRowsJson: errJson
            )
            let reply = try await llm.complete(system: "Return strictly valid JSON.", user: prompt)
            return try await service.parseRepairRowsResponse(
                islandId: islandId,
                entity: req.entitySpec.entityName,
                llmRawResponse: reply
            )
        }

        return BatchImportCallbacks(
            onParse: { entity, rawInput, format, columnOverrides in
                try await service.parseBatchRecords(
                    islandId: islandId,
                    entity: entity,
                    rawInput: rawInput,
                    format: format,
                    columnOverrides: columnOverrides
                )
            },
            onRevalidateRow: { entity, rowIndex, editedFields in
                let jsonData = try JSONSerialization.data(withJSONObject: [editedFields])
                let jsonStr = String(data: jsonData, encoding: .utf8) ?? "[]"
                let parsed = try await service.parseBatchRecords(
                    islandId: islandId,
                    entity: entity,
                    rawInput: jsonStr,
                    format: .jsonArray
                )
                guard let first = parsed.rows.first else {
                    return BatchImportRowPreview(
                        rowIndex: rowIndex,
                        valid: false,
                        fields: editedFields,
                        fieldErrors: ["_row": "校验失败"]
                    )
                }
                return BatchImportRowPreview(
                    rowIndex: rowIndex,
                    valid: first.valid,
                    fields: first.fields,
                    fieldErrors: first.fieldErrors,
                    defaultedFields: first.defaultedFields
                )
            },
            onSmartMapColumns: smartMapHandler,
            onExtractFreeText: extractHandler,
            onRepairInvalidRows: repairHandler,
            onCommitBatch: { entity, approvedRows in
                let rowDicts = approvedRows.map(\.fields)
                let data = try JSONSerialization.data(withJSONObject: rowDicts)
                let json = String(data: data, encoding: .utf8) ?? "[]"
                return try await service.commitBatchRecords(
                    islandId: islandId,
                    entity: entity,
                    approvedRowsJson: json
                )
            },
            onOpenModelHub: { [weak self] in
                self?.returnToBatchImportAfterSettings = true
                self?.isBatchImportPresented = false
                self?.isSettingsPresented = true
            }
        )
    }

    private static func extractEntitySummaries(fromPackageJson json: String) -> [BatchEntitySpecSummary] {
        guard let data = json.data(using: .utf8),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let ir = (root["ir"] as? [String: Any]) ?? Optional(root),
              let schema = ir["schema"] as? [String: Any],
              let entities = schema["entities"] as? [String: [String: Any]] else {
            return []
        }
        return entities.keys.sorted().compactMap { name in
            guard let spec = entities[name],
                  let fieldsObj = spec["fields"] as? [String: [String: Any]] else { return nil }
            let fields = fieldsObj.keys.sorted().compactMap { fname -> BatchEntityFieldSummary? in
                guard let fspec = fieldsObj[fname] else { return nil }
                let typeStr = fspec["field_type"] as? String ?? "text"
                let required = fspec["required"] as? Bool ?? false
                let enumVals = fspec["enum_values"] as? [String]
                let minVal = fspec["min"] as? Double
                let maxVal = fspec["max"] as? Double
                let defaultStr: String? = if let d = fspec["default"] {
                    "\(d)"
                } else {
                    nil
                }
                return BatchEntityFieldSummary(
                    name: fname,
                    fieldType: typeStr,
                    required: required,
                    enumValues: enumVals,
                    minValue: minVal,
                    maxValue: maxVal,
                    defaultValue: defaultStr
                )
            }
            return BatchEntitySpecSummary(
                entityName: name,
                displayLabel: spec["label"] as? String,
                fields: fields
            )
        }
    }

    public func applyPreset(_ preset: OpenAIProviderPreset) {
        let mappedId: String
        switch preset {
        case .openAI: mappedId = "openai"
        case .deepSeek: mappedId = "deepseek"
        case .openRouter: mappedId = "openrouter"
        case .ollama: mappedId = "ollama"
        }
        guard let spec = modelHub.preset(for: mappedId) else { return }
        let activeProfile = modelHub.activeProfile
        var draft = activeProfile.map(ModelProfileDraft.init(profile:))
            ?? ModelProfileDraft(preset: spec)
        if activeProfile?.providerId != spec.providerId {
            draft.modelId = ""
        }
        draft.providerId = spec.providerId
        draft.protocolFamily = spec.protocolFamily
        draft.baseURL = spec.defaultBaseURL
        draft.requiresAPIKey = spec.requiresAPIKey
        _ = try? modelHub.upsertProfile(draft, apiKeyInput: nil)
    }

    public func loadStoredApiKey() -> String {
        let account = modelHub.activeProfile?.secretAccount ?? OpenAICompatibleClient.defaultSecretAccount
        return modelHub.loadSecret(for: account) ?? ""
    }

    public func saveApiKey(_ key: String) throws {
        if let active = modelHub.activeProfile {
            _ = try modelHub.upsertProfile(ModelProfileDraft(profile: active), apiKeyInput: key)
        } else if let defaultPreset = modelHub.officialPresets.first {
            _ = try modelHub.upsertProfile(ModelProfileDraft(preset: defaultPreset), apiKeyInput: key)
        } else {
            let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty {
                try secretStore.deleteSecret(for: OpenAICompatibleClient.defaultSecretAccount)
            } else {
                try secretStore.saveSecret(trimmed, for: OpenAICompatibleClient.defaultSecretAccount)
            }
        }
    }
}

#if os(macOS)
@MainActor
public enum HolmMacWindowController {
    public static let mainWindowIdentifier = NSUserInterfaceItemIdentifier("holm.main")

    public static func bringMainWindowToFront(openWindow: OpenWindowAction) {
        NSApplication.shared.activate()
        if let mainWindow = NSApplication.shared.windows.first(where: { window in
            window.identifier == mainWindowIdentifier && (window.isVisible || window.isMiniaturized)
        }) {
            if mainWindow.isMiniaturized {
                mainWindow.deminiaturize(nil)
            }
            mainWindow.makeKeyAndOrderFront(nil)
        } else {
            openWindow(id: "main")
            Task { @MainActor in
                if let mainWindow = NSApplication.shared.windows.first(where: {
                    $0.identifier == mainWindowIdentifier
                }) {
                    mainWindow.makeKeyAndOrderFront(nil)
                }
            }
        }
    }
}

@MainActor
private func applyMacApplicationIconIfAvailable() {
    if let appIcon = NSImage(named: "AppIcon") {
        NSApplication.shared.applicationIconImage = appIcon
    }
}

@MainActor
final class HolmMacAppDelegate: NSObject, NSApplicationDelegate {
    func applicationWillFinishLaunching(_ notification: Notification) {
        NSApplication.shared.setActivationPolicy(.regular)
        applyMacApplicationIconIfAvailable()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApplication.shared.setActivationPolicy(.regular)
        applyMacApplicationIconIfAvailable()
        NSApplication.shared.activate()
        Task { @MainActor in
            for window in NSApplication.shared.windows
            where window.identifier == HolmMacWindowController.mainWindowIdentifier && window.canBecomeKey {
                window.makeKeyAndOrderFront(nil)
            }
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }
}
#endif

@main
public struct HolmApp: App {
    #if os(macOS)
    @NSApplicationDelegateAdaptor(HolmMacAppDelegate.self) private var appDelegate
    #endif
    @State private var appModel = HolmAppModel()
    @Environment(\.scenePhase) private var scenePhase

    public init() {
        #if os(macOS)
        NSApplication.shared.setActivationPolicy(.regular)
        applyMacApplicationIconIfAvailable()
        #endif
    }

    public var body: some Scene {
        #if os(macOS)
        Window("Holm", id: "main") {
            HolmMacRootView(appModel: appModel)
                .environment(\.locale, appModel.appLanguage.effectiveLocale)
                .task {
                    await appModel.bootstrapAndLoad()
                }
                .onChange(of: scenePhase) { _, phase in
                    if phase == .active {
                        appModel.syncCoordinator?.handleAppBecameActive()
                        appModel.checkExternalDatabaseChangesNow()
                    }
                }
        }
        .defaultSize(width: 1080, height: 720)
        .commands {
            CommandGroup(replacing: .newItem) {}
            CommandGroup(after: .toolbar) {
                Button("快速命令面板") {
                    appModel.toggleCommandPalette()
                }
                .keyboardShortcut("k", modifiers: .command)
                .disabled(appModel.isSyncOverlayPresented)

                Button("切换 Shaper 面板") {
                    Task { await appModel.toggleShaperForCurrentIsland() }
                }
                .keyboardShortcut("j", modifiers: .command)
                .disabled(appModel.isSyncOverlayPresented)

                Button("新建自定义小岛 (AI)") {
                    Task { await appModel.openShaperForNewIsland() }
                }
                .keyboardShortcut("n", modifiers: [.command, .shift])
                .disabled(appModel.isSyncOverlayPresented)

                Divider()

                Button("Time Machine 版本历史") {
                    appModel.isTimeMachinePresented = true
                }
                .keyboardShortcut("t", modifiers: [.command, .shift])
                .disabled(appModel.store.currentIslandId == nil || appModel.isSyncOverlayPresented)

                Button("跨端同步设置…") {
                    appModel.openSyncSettings()
                }
                .keyboardShortcut("y", modifiers: [.command, .shift])
                .disabled(appModel.syncCoordinator == nil || appModel.isSyncOverlayPresented)
            }
        }

        Settings {
            TabView {
                ByokSettingsView(appModel: appModel)
                    .tabItem { Label("模型与渠道", systemImage: "cpu") }
                if let syncCoordinator = appModel.syncCoordinator {
                    SyncSettingsView(coordinator: syncCoordinator)
                        .tabItem { Label("跨端同步", systemImage: "arrow.triangle.2.circlepath.icloud") }
                }
            }
            .frame(minWidth: 580, minHeight: 540)
            .environment(\.locale, appModel.appLanguage.effectiveLocale)
        }

        MenuBarExtra(isInserted: $appModel.isMenuBarEnabled) {
            HolmMenuBarExtraView(appModel: appModel)
                .environment(\.locale, appModel.appLanguage.effectiveLocale)
                .task {
                    await appModel.bootstrapAndLoad()
                }
        } label: {
            menuBarLabel
        }
        .menuBarExtraStyle(.window)
        #else
        WindowGroup {
            HolmIOSRootView(appModel: appModel)
                .environment(\.locale, appModel.appLanguage.effectiveLocale)
                .task {
                    await appModel.bootstrapAndLoad()
                }
                .onChange(of: scenePhase) { _, phase in
                    if phase == .active {
                        appModel.syncCoordinator?.handleAppBecameActive()
                        appModel.checkExternalDatabaseChangesNow()
                    }
                }
        }
        #endif
    }

    #if os(macOS)
    @ViewBuilder
    private var menuBarLabel: some View {
        if let snapshot = appModel.menuBarSnapshot {
            if let pillIcon = snapshot.pillIcon, !pillIcon.isEmpty {
                Text("\(pillIcon) \(snapshot.pillText)")
            } else {
                Label(snapshot.pillText, systemImage: IconRegistry.symbolName(for: snapshot.sfSymbol))
                    .labelStyle(.titleAndIcon)
            }
        } else {
            Label("Holm", systemImage: "circle.hexagongrid.fill")
        }
    }
    #endif
}
