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
    /// Dedicated Shaper coordinator for creating a brand-new island (L3). Never cleared by switching islands.
    public let newIslandShaper: ShaperCoordinator
    /// Per-island Shaper coordinator pool so editing an island never loses progress when switching islands.
    public private(set) var islandShapers: [String: ShaperCoordinator] = [:]
    /// Currently presented/focused Shaper scope (`.newIsland` or `.island(id)`).
    public private(set) var activeShaperScope: ShaperScopeKey = .newIsland
    /// Remembers a scope whose panel was closed while running/previewing so `⌘J` resumes it seamlessly.
    private var lastHiddenShaperScope: ShaperScopeKey?
    /// Active coordinator for `activeShaperScope`.
    public var shaper: ShaperCoordinator {
        coordinator(for: activeShaperScope)
    }
    public let secretStore: any SecretStore
    public let modelHub: ModelHubStore
    /// Shared Point-to-Edit state consumed by every `PointToEditHost` (Page / Push / Sheet).
    public let pointToEdit: PointToEditController
    /// E2EE cross-device sync coordinator; `nil` when running on a non-persistent / mock engine.
    public let syncCoordinator: SyncCoordinator?
    public let syncHotReloadAdapter: IslandSyncHotReloadAdapter
    private let activeSnapshotBox: ActiveProfileSnapshotBox
    private let shaperLlmClientOverride: (any LlmCompleting)?

    public var shaperRequest: ShaperLaunchRequest?
    public var isShaperPresented: Bool = false {
        didSet {
            if oldValue && !isShaperPresented {
                if coordinator(for: activeShaperScope).hasActiveSession {
                    lastHiddenShaperScope = activeShaperScope
                }
            }
        }
    }
    public var pendingDeleteIsland: IslandSummary?
    public private(set) var lastPendingDeleteIslandName: String = ""
    public var isRestoringSeeds: Bool = false
    private var isDeletingIsland: Bool = false
    public var isTimeMachinePresented: Bool = false
    public var isSettingsPresented: Bool = false
    public var isSyncSettingsPresented: Bool = false
    public var isCommandPalettePresented: Bool = false
    public var exportedJsonContent: String?
    public var isShareExportPresented: Bool = false
    public var shareExportInitialFormat: IslandShareFormat = .defaultFormat
    public var shareExportOpenPosterInitially: Bool = false
    public var currentIslandBlueprintData: BlueprintCardData?
    public var isThemeStudioPresented: Bool = false
    public var activeThemeSpec: HolmThemeSpec = .default
    public var isRemindersPresented: Bool = false
    public var isCrossIslandGrantsPresented: Bool = false
    public var crossIslandGrants: [CrossIslandGrantRecord] = []
    public var pendingCrossIslandGrantRequest: CrossIslandGrantRequest?
    public var pendingBlueprintPayload: String?
    public var pendingBlueprintPreview: BlueprintImportPreviewResult?
    public var isBlueprintClonePreviewPresented: Bool = false
    public let reminderScheduler: ReminderScheduler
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
        if isShaperPresented, activeShaperScope == .newIsland {
            return .newIsland
        }
        return store.currentIslandId.map(HolmSidebarSelection.island)
    }

    var isShaperPreviewVisible: Bool {
        switch activeShaperScope {
        case .newIsland:
            return newIslandShaper.isPreviewReady && isShaperPresented
        case let .island(id):
            return store.currentIslandId == id && (islandShapers[id]?.isPreviewReady ?? false)
        }
    }

    public func coordinator(for scope: ShaperScopeKey) -> ShaperCoordinator {
        switch scope {
        case .newIsland:
            return newIslandShaper
        case let .island(id):
            if let existing = islandShapers[id] {
                return existing
            }
            let created = ShaperCoordinator(
                engine: engineService,
                llmClient: shaperLlmClientOverride ?? modelHub.httpClient
            )
            if let coordinator = syncCoordinator {
                created.onCommitted = { [weak coordinator] in coordinator?.notifyLocalChange() }
            }
            islandShapers[id] = created
            return created
        }
    }

    public func shaperStatus(for scope: ShaperScopeKey) -> ShaperCoordinator.SidebarStatus {
        switch scope {
        case .newIsland:
            return newIslandShaper.sidebarStatus
        case let .island(id):
            return islandShapers[id]?.sidebarStatus ?? .idle
        }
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
        let scheduler = ReminderScheduler(engine: service)
        self.reminderScheduler = scheduler
        let islandStore = IslandStore(engine: service)
        self.store = islandStore
        self.shaperLlmClientOverride = shaperLlmClient
        let creationShaper = ShaperCoordinator(
            engine: service,
            llmClient: shaperLlmClient ?? hub.httpClient
        )
        self.newIslandShaper = creationShaper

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
            creationShaper.onCommitted = { [weak coordinator] in coordinator?.notifyLocalChange() }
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
            guard let self else { return }
            Task { @MainActor [weak self] in
                await self?.reminderScheduler.handleMutation(islandId: changedIslandId)
            }
            guard self.isMenuBarEnabled else { return }
            let effectiveId = self.effectivePinnedIslandId
            if effectiveId == changedIslandId || self.menuBarSnapshot?.islandId != effectiveId {
                Task { @MainActor [weak self] in
                    await self?.refreshMenuBarSnapshot()
                }
            }
        }
        self.store.onCrossIslandNavigate = { [weak self] target in
            guard let self else { return }
            Task { @MainActor [weak self] in
                await self?.handleCrossIslandNavigate(target)
            }
        }
        self.store.onCrossIslandGrantRequired = { [weak self] request in
            self?.pendingCrossIslandGrantRequest = request
        }
        self.reminderScheduler.onNavigate = { [weak self] deepLink in
            guard let self else { return }
            Task { @MainActor [weak self] in
                await self?.selectIsland(deepLink.islandId)
                if deepLink.viewId != "home" {
                    await self?.store.pushDestination(RouteDestination(viewId: deepLink.viewId, params: [:]))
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
            if let currentId = self.store.currentIslandId {
                await self.refreshActiveTheme(for: currentId)
            }
            self.reminderScheduler.startTimeZoneObserver()
            await self.reminderScheduler.refreshPermissionStatus()
            await self.reminderScheduler.reconcile(reason: .appLaunch)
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
                        guard !self.isDeletingIsland else { return }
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
        guard let currentId = store.currentIslandId else {
            await openShaperForNewIsland()
            return
        }
        lastHiddenShaperScope = nil
        activeShaperScope = .island(currentId)
        shaperRequest = ShaperLaunchRequest(
            islandId: currentId,
            targetIrNodeId: targetIrNodeId,
            initialPrompt: suggestedPrompt,
            targetDisplayLabel: targetDisplayLabel
        )
        isShaperPresented = true
    }

    public func toggleShaperForCurrentIsland() async {
        if isShaperPresented {
            isShaperPresented = false
        } else if let resumeScope = lastHiddenShaperScope,
                  coordinator(for: resumeScope).isRunning || coordinator(for: resumeScope).isPreviewReady {
            // The shortcut resumes the retained workflow, including a hidden creation draft.
            activeShaperScope = resumeScope
            shaperRequest = ShaperLaunchRequest(islandId: resumeScope.islandId)
            lastHiddenShaperScope = nil
            isShaperPresented = true
        } else if shaper.isRunning || shaper.isPreviewReady {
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
        lastHiddenShaperScope = nil
        activeShaperScope = .newIsland
        shaperRequest = ShaperLaunchRequest(islandId: nil, targetIrNodeId: nil, initialPrompt: "")
        isShaperPresented = true
    }

    public func selectIsland(_ islandId: String) async {
        pointToEdit.exitSelectionMode(clearSelection: true)
        pointToEdit.releaseCommitted()
        // Zero-loss invariant: NEVER cancel or discard `newIslandShaper` or any other island's Shaper session.
        let wasCreating = (activeShaperScope == .newIsland && isShaperPresented)
        lastHiddenShaperScope = nil
        activeShaperScope = .island(islandId)
        if wasCreating && !coordinator(for: .island(islandId)).hasActiveSession {
            isShaperPresented = false
        }
        if shaperRequest?.islandId != islandId {
            shaperRequest = ShaperLaunchRequest(islandId: islandId)
        }
        if store.currentIslandId != islandId || store.arena == nil {
            await store.selectIsland(islandId)
        }
        await refreshCreateFormViewId(for: islandId)
        await refreshActiveTheme(for: islandId)
    }

    /// Commits the staged Shaper preview for `activeShaperScope`, refreshes island metadata and active Arena,
    /// clears only that scope's session and prompt draft, closes the Inspector, and syncs the Menu Bar snapshot.
    /// - For a newly created island: automatically selects and highlights the new island.
    /// - For an existing island: shows a 5-second toast with a one-click rollback to the previous revision.
    @discardableResult
    public func applyShaperPreview() async throws -> RevisionInfo {
        let scope = activeShaperScope
        let targetShaper = coordinator(for: scope)
        let draftScopeKey = "\(scope.draftPrefix)#\(targetShaper.targetIrNodeId ?? "__root__")"
        let previousRevId: String? = {
            if case let .island(id) = scope {
                return store.islands.first(where: { $0.islandId == id })?.headRevId
            }
            return nil
        }()

        pointToEdit.exitSelectionMode(clearSelection: true)
        pointToEdit.releaseCommitted()
        let rev = try await targetShaper.applyPreview()
        targetShaper.clearDraftText(for: draftScopeKey)
        targetShaper.clearDraftText(for: "\(scope.draftPrefix)#__root__")
        targetShaper.resetToIdle()
        lastHiddenShaperScope = nil

        await store.loadIslands(selectFirstIfNeeded: false)
        switch scope {
        case .newIsland:
            if let newIslandId = rev.islandId ?? store.islands.max(by: { $0.updatedAtMs < $1.updatedAtMs })?.islandId {
                await selectIsland(newIslandId)
                let name = store.islands.first(where: { $0.islandId == newIslandId })?.name ?? newIslandId
                store.showToast(
                    ToastMessage(
                        message: appLanguage.isEnglish()
                            ? "Created island \"\(name)\""
                            : "已创建新小岛「\(name)」",
                        tone: .positive
                    ),
                    duration: .seconds(3)
                )
            }
        case let .island(editedIslandId):
            if store.currentIslandId == editedIslandId {
                await store.reloadCurrentIsland()
            }
            let message = appLanguage.isEnglish()
                ? "Applied v\(rev.schemaRev)"
                : "已应用新版本 v\(rev.schemaRev)"
            if let previousRevId, !previousRevId.isEmpty {
                let rollbackLabel = appLanguage.isEnglish() ? "Undo" : "回退上一版"
                store.showToast(
                    ToastMessage(message: message, tone: .positive),
                    actionLabel: rollbackLabel,
                    duration: .seconds(5)
                ) { [weak self] in
                    guard let self else { return }
                    _ = try? await self.store.rollbackToRevision(previousRevId, for: editedIslandId)
                }
            } else {
                store.showToast(ToastMessage(message: message, tone: .positive), duration: .seconds(4))
            }
        }
        isShaperPresented = false
        if isMenuBarEnabled {
            await refreshMenuBarSnapshot()
        }
        return rev
    }

    // MARK: - Island Deletion & Seed Recovery

    public func requestDeleteIsland(_ island: IslandSummary) {
        let localized = SeedLocalizationOverlay.localizedSummary(island, language: appLanguage)
        lastPendingDeleteIslandName = localized.name
        pendingDeleteIsland = island
    }

    public func cancelDeleteIsland() {
        pendingDeleteIsland = nil
    }

    public func confirmDeleteIsland(_ target: IslandSummary? = nil) async {
        // Capture `target` from SwiftUI's `presenting:` closure because `.confirmationDialog`
        // dismisses via `set(false)` -> `cancelDeleteIsland()` before an async `Task` body runs.
        let resolved = target ?? pendingDeleteIsland
        pendingDeleteIsland = nil
        guard let resolved else { return }
        await deleteIsland(resolved)
    }

    /// Safely cancels any background Shaper session for `target`, deletes it atomically,
    /// preserves current selection when deleting a different island, smoothly selects an adjacent
    /// neighbor when deleting the active island, and enters the 0-island empty state if none remain.
    public func deleteIsland(_ target: IslandSummary) async {
        isDeletingIsland = true
        defer { isDeletingIsland = false }

        let wasCurrent = (store.currentIslandId == target.islandId)
        let neighborIslandId: String? = {
            guard wasCurrent, let idx = store.islands.firstIndex(where: { $0.islandId == target.islandId }) else {
                return nil
            }
            if idx + 1 < store.islands.count {
                return store.islands[idx + 1].islandId
            }
            if idx > 0 {
                return store.islands[idx - 1].islandId
            }
            return nil
        }()

        // 1. Cleanly cancel & remove any background Shaper session scoped to the deleted island.
        if let doomedShaper = islandShapers.removeValue(forKey: target.islandId) {
            await doomedShaper.discardOrCancel()
        }
        menuBarViewStates.removeValue(forKey: target.islandId)
        if lastHiddenShaperScope == .island(target.islandId) {
            lastHiddenShaperScope = nil
        }
        if activeShaperScope == .island(target.islandId) {
            pointToEdit.exitSelectionMode(clearSelection: true)
            pointToEdit.releaseCommitted()
            isShaperPresented = false
        }

        // 2. Delete from storage + notify sync + clear stale reminders.
        do {
            try await engineService.deleteIsland(islandId: target.islandId)
            syncCoordinator?.notifyLocalChange()
            await reminderScheduler.handleIslandDeleted(islandId: target.islandId)
        } catch {
            store.showToast(
                ToastMessage(
                    message: appLanguage.isEnglish()
                        ? "Delete failed: \(error.localizedDescription)"
                        : "删除小岛失败：\(error.localizedDescription)",
                    tone: .critical
                ),
                duration: .seconds(5)
            )
            return
        }

        if pinnedIslandId == target.islandId {
            pinnedIslandId = nil
        }

        await store.loadIslands(selectFirstIfNeeded: false, reconcileSelection: false)

        // 3. Reconcile selection with zero unintended jumps.
        if wasCurrent {
            if let neighborIslandId, store.islands.contains(where: { $0.islandId == neighborIslandId }) {
                await selectIsland(neighborIslandId)
            } else if let first = store.islands.first {
                await selectIsland(first.islandId)
            } else {
                store.clearSelectionForEmptyIslands()
                activeShaperScope = .newIsland
                shaperRequest = ShaperLaunchRequest(islandId: nil)
            }
        }

        if isMenuBarEnabled {
            await refreshMenuBarSnapshot()
        }

        let localized = SeedLocalizationOverlay.localizedSummary(target, language: appLanguage)
        store.showToast(
            ToastMessage(
                message: appLanguage.isEnglish()
                    ? "Deleted \"\(localized.name)\""
                    : "已删除小岛「\(localized.name)」",
                tone: .neutral
            ),
            duration: .seconds(3)
        )
    }

    public func restoreBuiltInSeeds() async {
        guard !isRestoringSeeds else { return }
        isRestoringSeeds = true
        defer { isRestoringSeeds = false }
        do {
            let restored = try await engineService.restoreBuiltInSeeds()
            await store.loadIslands(selectFirstIfNeeded: true)
            if store.currentIslandId == nil, let first = store.islands.first {
                await selectIsland(first.islandId)
            }
            syncCoordinator?.notifyLocalChange()
            if isMenuBarEnabled {
                await refreshMenuBarSnapshot()
            }
            store.showToast(
                ToastMessage(
                    message: appLanguage.isEnglish()
                        ? "Restored \(max(restored.count, store.islands.count)) built-in islands"
                        : "已恢复内置小岛",
                    tone: .positive
                ),
                duration: .seconds(3)
            )
        } catch {
            store.showToast(ToastMessage(message: error.localizedDescription, tone: .critical))
        }
    }

    public func openExport(for islandId: String) async {
        if store.currentIslandId != islandId {
            await selectIsland(islandId)
        }
        await exportCurrentIsland()
    }

    public func openBatchImport(for islandId: String) async {
        if store.currentIslandId != islandId {
            await selectIsland(islandId)
        }
        await openBatchImport()
    }

    public func openTimeMachine(for islandId: String) async {
        if store.currentIslandId != islandId {
            await selectIsland(islandId)
        }
        isTimeMachinePresented = true
    }

    /// Unified 0-Key Interactive Demo orchestrator: switches to `caffeine_tracker`, clears any
    /// manual `daily_limit_mg` state override, forces `FullL2` context (`targetIrNodeId = nil`),
    /// opens the Shaper Inspector, and starts `DemoScriptedLlmClient` through real Rust Gates.
    public func runShaperDemo() async {
        if store.currentIslandId != "caffeine_tracker" || store.arena == nil {
            await selectIsland("caffeine_tracker")
        }
        let targetShaper = coordinator(for: .island("caffeine_tracker"))
        if targetShaper.isRunning || targetShaper.isPreviewReady {
            await targetShaper.discardOrCancel()
        }

        if store.viewState["daily_limit_mg"] != nil {
            var nextState = store.viewState
            nextState.removeValue(forKey: "daily_limit_mg")
            store.syncExternalViewState(nextState)
            await store.reloadCurrentIsland()
        }

        activeShaperScope = .island("caffeine_tracker")
        shaperRequest = ShaperLaunchRequest(
            islandId: "caffeine_tracker",
            targetIrNodeId: nil,
            initialPrompt: ""
        )
        isShaperPresented = true
        targetShaper.startDemoShaping(islandId: "caffeine_tracker")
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

    public func exportCurrentIsland(
        initialFormat: IslandShareFormat = .defaultFormat,
        openPosterInitially: Bool = false
    ) async {
        guard let islandId = store.currentIslandId else { return }
        pointToEdit.exitSelectionMode()
        shareExportInitialFormat = initialFormat
        shareExportOpenPosterInitially = openPosterInitially
        await refreshBlueprintData(for: islandId)
        isShareExportPresented = true
    }

    // MARK: - v0.3.0 Integration (Theme Studio / Reminders / Archipelago / Blueprints)

    public func refreshActiveTheme(for islandId: String) async {
        if let theme = try? await engineService.getIslandTheme(islandId: islandId) {
            if store.currentIslandId == islandId {
                activeThemeSpec = theme
            }
        } else if store.currentIslandId == islandId {
            activeThemeSpec = .default
        }
    }

    public func saveActiveTheme(_ spec: HolmThemeSpec) async throws {
        guard let islandId = store.currentIslandId else { return }
        _ = try await engineService.setIslandTheme(islandId: islandId, theme: spec)
        activeThemeSpec = spec
        await store.refreshIslandsSummaryOnly()
        syncCoordinator?.notifyLocalChange()
        store.activeToast = ToastMessage(
            message: appLanguage.isEnglish() ? "Theme saved as new revision" : "外观主题已保存为新版本",
            tone: .positive
        )
    }

    public func openCrossIslandGrants() async {
        await refreshCrossIslandGrants()
        isCrossIslandGrantsPresented = true
    }

    public func refreshCrossIslandGrants() async {
        if let list = try? await engineService.listCrossIslandGrants(sourceIslandId: nil) {
            crossIslandGrants = list
        }
    }

    public func toggleCrossIslandGrant(_ grant: CrossIslandGrantRecord, enabled: Bool) async {
        do {
            try await engineService.setCrossIslandGrant(
                sourceIslandId: grant.sourceIslandId,
                targetIslandId: grant.targetIslandId,
                capability: grant.capability,
                enabled: enabled,
                note: grant.note
            )
            await refreshCrossIslandGrants()
        } catch {
            store.activeToast = ToastMessage(message: error.localizedDescription, tone: .critical)
        }
    }

    public func allowPendingCrossIslandGrant() async {
        guard let req = pendingCrossIslandGrantRequest else { return }
        pendingCrossIslandGrantRequest = nil
        do {
            try await engineService.setCrossIslandGrant(
                sourceIslandId: req.sourceIslandId,
                targetIslandId: req.targetIslandId,
                capability: req.capability,
                enabled: true,
                note: req.targetEntityOrAction
            )
            await refreshCrossIslandGrants()
            store.activeToast = ToastMessage(
                message: appLanguage.isEnglish() ? "Cross-island permission granted" : "已授权跨岛联动",
                tone: .positive
            )
        } catch {
            store.activeToast = ToastMessage(message: error.localizedDescription, tone: .critical)
        }
    }

    public func handleCrossIslandNavigate(_ target: CrossIslandNavigationTarget) async {
        guard store.islands.contains(where: { $0.islandId == target.targetIslandId }) else {
            store.activeToast = ToastMessage(
                message: appLanguage.isEnglish()
                    ? "Target island '\(target.targetIslandId)' not found"
                    : "未找到目标小岛「\(target.targetIslandId)」",
                tone: .warning
            )
            return
        }
        await selectIsland(target.targetIslandId)
        if let viewId = target.viewId, viewId != "home" {
            await store.pushDestination(RouteDestination(viewId: viewId, params: target.params))
        }
    }

    public func refreshBlueprintData(for islandId: String) async {
        do {
            let encoded = try await engineService.encodeIslandBlueprint(
                islandId: islandId,
                gallerySlug: nil,
                stripCrossIslandWrites: true
            )
            let summary = store.islands.first { $0.islandId == islandId }
            currentIslandBlueprintData = encoded.makeCardData(
                subtitle: summary?.description ?? "",
                entityCount: 0,
                viewCount: 0,
                reminderCount: 0
            )
        } catch {
            currentIslandBlueprintData = nil
        }
    }

    public func handleIncomingURL(_ url: URL) async {
        guard url.scheme?.lowercased() == "holm" else { return }
        let host = url.host?.lowercased() ?? ""
        if host == "island" {
            if let deepLink = reminderScheduler.handleDeepLinkURL(url) {
                await selectIsland(deepLink.islandId)
                if deepLink.viewId != "home" {
                    await store.pushDestination(RouteDestination(viewId: deepLink.viewId, params: [:]))
                }
            }
            return
        }
        if host == "blueprint" || host == "gallery" {
            await previewBlueprintPayload(url.absoluteString)
        }
    }

    public func previewBlueprintPayload(_ payload: String) async {
        do {
            let preview = try await engineService.previewImportBlueprint(payload: payload)
            pendingBlueprintPayload = payload
            pendingBlueprintPreview = preview
            isBlueprintClonePreviewPresented = true
        } catch {
            store.activeToast = ToastMessage(message: error.localizedDescription, tone: .critical)
        }
    }

    public func commitPendingBlueprintClone() async {
        guard let payload = pendingBlueprintPayload else { return }
        do {
            let created = try await engineService.commitImportBlueprint(payload: payload)
            isBlueprintClonePreviewPresented = false
            pendingBlueprintPayload = nil
            pendingBlueprintPreview = nil
            await store.loadIslands(selectFirstIfNeeded: false)
            await selectIsland(created.islandId)
            await reminderScheduler.reconcile(reason: .rulesChanged(created.islandId))
            syncCoordinator?.notifyLocalChange()
            store.activeToast = ToastMessage(
                message: appLanguage.isEnglish()
                    ? "Cloned \"\(created.name)\""
                    : "已克隆小岛「\(created.name)」",
                tone: .positive
            )
        } catch {
            store.activeToast = ToastMessage(message: error.localizedDescription, tone: .critical)
        }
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
                .onOpenURL { url in
                    Task { await appModel.handleIncomingURL(url) }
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
                .onOpenURL { url in
                    Task { await appModel.handleIncomingURL(url) }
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
