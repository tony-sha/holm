import Foundation
import Observation

// MARK: - Scheduling seam

public protocol SyncScheduler: Sendable {
    func sleep(for duration: Duration) async throws
}

public struct ContinuousClockScheduler: SyncScheduler {
    public init() {}

    public func sleep(for duration: Duration) async throws {
        try await Task.sleep(for: duration)
    }
}

// MARK: - Public state types

public enum SyncActivity: Sendable, Equatable {
    case pulling
    case pushing
}

public enum SyncFailureKind: String, Sendable, Equatable {
    case notConfigured
    case missingKey
    case bookmarkInvalid
    case unauthorized
    case badConfiguration
    case transport
    case engine
}

public struct SyncFailure: Error, LocalizedError, Sendable, Equatable {
    public let kind: SyncFailureKind
    public let message: String
    /// `true` when automatic retry with backoff is appropriate.
    public let isTransient: Bool

    public init(kind: SyncFailureKind, message: String, isTransient: Bool) {
        self.kind = kind
        self.message = message
        self.isTransient = isTransient
    }

    public var errorDescription: String? { message }

    /// The user must act (re-pick folder, fix credentials...) before sync can resume.
    public var needsUserAction: Bool { !isTransient }
}

public enum SyncPhase: Sendable, Equatable {
    case notConfigured
    case idle
    case syncing(SyncActivity)
    /// Waiting for exponential backoff before the next automatic attempt.
    case retrying(attempt: Int, failure: SyncFailure)
    /// Non-recoverable without user action (or retries exhausted).
    case failed(SyncFailure)
}

public enum SyncCoordinatorError: Error, LocalizedError, Sendable, Equatable {
    case keyAlreadyExists
    case noKey
    case notConfigured
    case invalidDeviceId(String)

    public var errorDescription: String? {
        switch self {
        case .keyAlreadyExists: "本机已有同步密钥，继续将替换并使旧云端数据不可读"
        case .noKey: "尚未创建或导入同步密钥"
        case .notConfigured: "尚未配置同步后端"
        case let .invalidDeviceId(id): "非法设备 ID：\(id)"
        }
    }
}

public struct SyncCoordinatorOptions: Sendable {
    /// Quiet period after the last local change before pushing.
    public var pushDebounce: Duration = .seconds(2)
    /// Upper bound: continuous edits still push after this long.
    public var pushMaxWait: Duration = .seconds(10)
    /// Quiet period after a remote-change hint (NSFilePresenter) before pulling.
    public var pullDebounce: Duration = .seconds(1)
    /// Periodic safety-net pull; `nil` disables.
    public var pollInterval: Duration? = .seconds(60)
    public var backoffBase: Duration = .seconds(2)
    public var backoffMax: Duration = .seconds(300)
    public var maxRetryAttempts: Int = 8
    /// Follow-up pull delay while iCloud placeholders are still downloading.
    public var awaitingDownloadRetry: Duration = .seconds(3)
    public var maxBlobsPerIngest: Int = 32
    public var maxBytesPerIngest: Int = 16 * 1024 * 1024

    public init() {}
}

// MARK: - Coordinator

/// Orchestrates push / pull between the Rust sync core (`HolmSyncEngineClient`) and a pluggable
/// `SyncTransport`. All state is `@MainActor`; engine/transport I/O is awaited off-actor.
/// Cycles are strictly serialised (single-flight with request coalescing), so the engine never sees
/// overlapping sync calls from this coordinator.
@Observable
@MainActor
public final class SyncCoordinator {
    private struct SyncRequest: OptionSet {
        let rawValue: Int
        static let pull = SyncRequest(rawValue: 1)
        static let push = SyncRequest(rawValue: 2)
    }

    // MARK: Observable state

    public private(set) var phase: SyncPhase = .notConfigured
    public private(set) var backendConfig: SyncBackendConfig?
    public private(set) var hasKey: Bool = false
    public private(set) var keyFingerprintHex: String?
    public private(set) var lastSyncedAt: Date?
    public private(set) var pendingPushCount: UInt64 = 0
    public private(set) var lastReport: SyncApplyReport?
    public private(set) var isConfiguringBackend: Bool = false
    public private(set) var isDisconnecting: Bool = false
    public private(set) var pendingConfigActionDescription: String?
    public private(set) var isModalOrFilePanelPresented: Bool = false

    /// Concurrent edits to an island's Revision DAG that are still unresolved.
    public private(set) var forkBranches: [RevisionBranchInfo] = []
    /// Remote revisions rejected by Gate 2/3 and kept out of `head_rev_id`.
    public private(set) var quarantinedBranches: [RevisionBranchInfo] = []
    public private(set) var schemaConflicts: [SchemaRecordConflict] = []
    /// Blobs authenticated with a different `MasterKey` (devices paired with mismatching keys).
    public private(set) var keyMismatchBlobCount: Int = 0
    /// Blobs that decrypted but could not be applied (quarantined in the ledger).
    public private(set) var corruptBlobCount: Int = 0
    /// Blobs with unreadable frames / failed authentication.
    public private(set) var unreadableBlobCount: Int = 0
    public private(set) var warnings: [String] = []

    public let deviceId: String
    /// Opt-in E2EE sync for global Shaper Memory (`batch_version = 2`).
    /// Defaults to `false` so v0.1.0 peers are never alarmed before both devices upgrade (Design v2 §12 R1).
    public static let globalPrefsSyncDefaultsKey = "holm.sync.global_prefs_enabled"
    public var isGlobalPrefsSyncEnabled: Bool {
        didSet {
            guard oldValue != isGlobalPrefsSyncEnabled else { return }
            UserDefaults.standard.set(isGlobalPrefsSyncEnabled, forKey: Self.globalPrefsSyncDefaultsKey)
            if isGlobalPrefsSyncEnabled {
                notifyLocalChange()
            }
        }
    }

    public var hasAlerts: Bool {
        !forkBranches.isEmpty || !quarantinedBranches.isEmpty || !schemaConflicts.isEmpty
            || keyMismatchBlobCount > 0 || corruptBlobCount > 0
    }

    public var isConfigured: Bool { backendConfig != nil && hasKey }

    public func forks(for islandId: String) -> [RevisionBranchInfo] {
        forkBranches.filter { $0.islandId == islandId }
    }

    public func quarantined(for islandId: String) -> [RevisionBranchInfo] {
        quarantinedBranches.filter { $0.islandId == islandId }
    }

    /// `true` when the user has to re-pick / re-authorise the shared folder.
    public var needsFolderReauthorization: Bool {
        if case let .failed(failure) = phase, failure.kind == .bookmarkInvalid { return true }
        return false
    }

    // MARK: Dependencies

    @ObservationIgnored private let engine: any HolmSyncEngineClient
    @ObservationIgnored private let keyService: any HolmSyncKeyService
    @ObservationIgnored private let vault: SyncIdentityVault
    @ObservationIgnored private let configStore: any SyncConfigStore
    @ObservationIgnored private let transportFactory: any SyncTransportMaking
    @ObservationIgnored private let scheduler: any SyncScheduler
    @ObservationIgnored private let options: SyncCoordinatorOptions
    @ObservationIgnored private let now: @Sendable () -> Date
    @ObservationIgnored public var hotReloadSink: (any SyncHotReloadSink)?

    // MARK: Internal state

    @ObservationIgnored private var requested: SyncRequest = []
    @ObservationIgnored private var cycleTask: Task<Void, Never>?
    @ObservationIgnored private var pushDebounceTask: Task<Void, Never>?
    @ObservationIgnored private var pullDebounceTask: Task<Void, Never>?
    @ObservationIgnored private var retryTask: Task<Void, Never>?
    @ObservationIgnored private var pollTask: Task<Void, Never>?
    @ObservationIgnored private var firstPendingLocalChange: Date?
    @ObservationIgnored private var retryAttempt: Int = 0
    @ObservationIgnored private var activeTransport: (any SyncTransport)?
    @ObservationIgnored private var activeTransportToken: UUID?
    @ObservationIgnored private var transportPrepared = false
    @ObservationIgnored private var forceFullRescan = false
    @ObservationIgnored private var intentGeneration: UInt64 = 0
    @ObservationIgnored private var configGeneration: UInt64 = 0
    @ObservationIgnored private var isConfigTransitionInFlight = false
    @ObservationIgnored private var inFlightConfigOperations = 0
    @ObservationIgnored private var configOperationTail: Task<Void, Never>?
    @ObservationIgnored private var pendingCountTask: Task<Void, Never>?
    @ObservationIgnored private var needsPendingCountRefresh = false
    @ObservationIgnored private var visibleSettingsTokens: Set<UUID> = []
    @ObservationIgnored private var visibleFilePanelTokens: Set<UUID> = []
    @ObservationIgnored private var branchesByIsland: [String: [RevisionBranchInfo]] = [:]
    @ObservationIgnored private var keyMismatchNames: Set<String> = []
    @ObservationIgnored private var corruptNames: Set<String> = []
    @ObservationIgnored private var unreadableNames: Set<String> = []

    public init(
        engine: any HolmSyncEngineClient,
        keyService: any HolmSyncKeyService,
        secretStore: any SecretStore,
        configStore: any SyncConfigStore,
        transportFactory: any SyncTransportMaking,
        deviceId: String,
        hotReloadSink: (any SyncHotReloadSink)? = nil,
        scheduler: any SyncScheduler = ContinuousClockScheduler(),
        options: SyncCoordinatorOptions = SyncCoordinatorOptions(),
        now: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.engine = engine
        self.keyService = keyService
        self.vault = SyncIdentityVault(store: secretStore)
        self.configStore = configStore
        self.transportFactory = transportFactory
        self.deviceId = deviceId
        self.hotReloadSink = hotReloadSink
        self.scheduler = scheduler
        self.options = options
        self.now = now
        self.isGlobalPrefsSyncEnabled = UserDefaults.standard.bool(forKey: Self.globalPrefsSyncDefaultsKey)
    }

    // MARK: - Lifecycle

    /// Loads persisted config + key state, then kicks off a first pull/push (not awaited).
    public func start() async {
        backendConfig = (try? configStore.load()) ?? nil
        reloadKeyState()
        refreshPhaseForConfiguration()
        await refreshPendingPushCount()
        _ = try? await engine.syncRescanQuarantinedV2Once()
        if isConfigured {
            beginObservingRemote()
            startPolling()
            requestSync([.pull, .push])
        }
    }

    /// Cancels all scheduled work and releases file presenters. Safe to call repeatedly.
    public func stop() {
        configGeneration &+= 1
        activeTransportToken = nil
        cancelScheduledWork()
        cycleTask?.cancel()
        cycleTask = nil
        requested = []
        tearDownTransport()
    }

    // MARK: - Modal / file panel shortcut-suppression tracking

    public func setSettingsSurfaceVisible(_ visible: Bool, token: UUID) {
        if visible {
            visibleSettingsTokens.insert(token)
        } else {
            visibleSettingsTokens.remove(token)
        }
        isModalOrFilePanelPresented = !visibleSettingsTokens.isEmpty || !visibleFilePanelTokens.isEmpty
    }

    public func setFilePanelVisible(_ visible: Bool, token: UUID) {
        if visible {
            visibleFilePanelTokens.insert(token)
        } else {
            visibleFilePanelTokens.remove(token)
        }
        isModalOrFilePanelPresented = !visibleSettingsTokens.isEmpty || !visibleFilePanelTokens.isEmpty
    }

    /// Call when the app returns to foreground.
    public func handleAppBecameActive() {
        guard isConfigured else { return }
        requestSync([.pull, .push])
    }

    /// Await the in-flight cycle (and anything coalesced into it).
    public func waitForIdle() async {
        await cycleTask?.value
    }

    // MARK: - Triggers

    /// A local write happened. Refreshes pending push count promptly (without overlapping sync cycles)
    /// and debounces (with a max-wait cap) before pushing.
    public func notifyLocalChange() {
        guard isConfigured else { return }
        schedulePendingPushCountRefresh()
        let first = firstPendingLocalChange ?? now()
        firstPendingLocalChange = first
        let elapsed = now().timeIntervalSince(first)
        let maxWait = options.pushMaxWait.timeInterval
        let remainingCap = max(0, maxWait - elapsed)
        let delay = min(options.pushDebounce.timeInterval, remainingCap)

        pushDebounceTask?.cancel()
        let scheduler = self.scheduler
        pushDebounceTask = Task { [weak self] in
            do { try await scheduler.sleep(for: .seconds(delay)) } catch { return }
            guard let self, !Task.isCancelled else { return }
            self.pushDebounceTask = nil
            self.firstPendingLocalChange = nil
            self.requestSync(.push)
        }
    }

    private func schedulePendingPushCountRefresh() {
        needsPendingCountRefresh = true
        guard cycleTask == nil, pendingCountTask == nil else { return }
        pendingCountTask = Task { @MainActor [weak self] in
            while let self, self.needsPendingCountRefresh, self.cycleTask == nil, !Task.isCancelled {
                self.needsPendingCountRefresh = false
                await self.refreshPendingPushCount()
            }
            self?.pendingCountTask = nil
        }
    }

    /// The remote location may have new blobs (NSFilePresenter / push hint). Debounced pull.
    public func notifyRemoteChange() {
        guard isConfigured, !isConfigTransitionInFlight else { return }
        pullDebounceTask?.cancel()
        let scheduler = self.scheduler
        let delay = options.pullDebounce
        let expectedGeneration = configGeneration
        pullDebounceTask = Task { [weak self] in
            do { try await scheduler.sleep(for: delay) } catch { return }
            guard let self, !Task.isCancelled, self.configGeneration == expectedGeneration else { return }
            self.pullDebounceTask = nil
            self.requestSync(.pull)
        }
    }

    private func notifyRemoteChange(generation: UInt64, transportToken: UUID) {
        guard generation == configGeneration,
              transportToken == activeTransportToken,
              !isConfigTransitionInFlight,
              activeTransport != nil
        else { return }
        notifyRemoteChange()
    }

    /// Immediate full cycle; returns when the coalesced cycle(s) finished.
    public func syncNow() async {
        guard isConfigured else {
            refreshPhaseForConfiguration()
            return
        }
        retryTask?.cancel()
        retryAttempt = 0
        requestSync([.pull, .push])
        await cycleTask?.value
    }

    /// Settings action "清空下载缓存并重试": ignores the downloaded ledger once and re-ingests every
    /// remote blob (safe: ingestion is idempotent via `op_id`), re-evaluating corrupt/unreadable blobs.
    public func rescanAllRemoteBlobs() async {
        forceFullRescan = true
        corruptNames.removeAll()
        unreadableNames.removeAll()
        keyMismatchNames.removeAll()
        publishBlobCounters()
        await syncNow()
    }

    // MARK: - Key management

    public func generateNewIdentity(allowReplace: Bool = false) throws -> SyncKeyBundle {
        if hasKey, !allowReplace { throw SyncCoordinatorError.keyAlreadyExists }
        let bundle = try keyService.generateIdentity()
        try adoptKey(bundle)
        return bundle
    }

    public func importKey(_ input: String, allowReplace: Bool = false) throws -> SyncKeyBundle {
        if hasKey, !allowReplace { throw SyncCoordinatorError.keyAlreadyExists }
        let bundle = try keyService.importKeyMaterial(input)
        try adoptKey(bundle)
        return bundle
    }

    /// The stored key re-described for display / export (recovery code, mnemonic, pairing QR).
    public func currentKeyBundle() throws -> SyncKeyBundle? {
        guard let key = try vault.loadMasterKey() else { return nil }
        let described = try keyService.describeMasterKey(key)
        let storedMnemonic = try vault.loadMnemonic()
        return SyncKeyBundle(
            masterKey: described.masterKey,
            mnemonic: described.mnemonic ?? storedMnemonic,
            recoveryCode: described.recoveryCode,
            pairingURI: described.pairingURI,
            keyFingerprintHex: described.keyFingerprintHex
        )
    }

    private func adoptKey(_ bundle: SyncKeyBundle) throws {
        try vault.saveKey(bundle)
        keyMismatchNames.removeAll()
        publishBlobCounters()
        hasKey = true
        keyFingerprintHex = bundle.keyFingerprintHex
        forceFullRescan = true
        refreshPhaseForConfiguration()
        if isConfigured {
            beginObservingRemote()
            startPolling()
            requestSync([.pull, .push])
        }
    }

    // MARK: - Backend configuration

    /// Persist and activate a backend. Credentials go to `SecretStore` only.
    /// Serialized across Sheet, Settings window, and programmatic callers; superseded requests throw
    /// `CancellationError` without overwriting newer intent, and save failures roll back both config and credentials.
    /// - Parameter rebaseline: force (`true`) / forbid (`false`) re-synthesising the oplog baseline.
    ///   Default: re-baseline when switching to a different location or when history was previously
    ///   pushed or downloaded from another backend.
    public func configureBackend(
        _ config: SyncBackendConfig,
        credentials: SyncBackendCredentials,
        rebaseline: Bool? = nil
    ) async throws {
        // Fail fast on invalid configuration before touching any stored state or cancelling active sync.
        _ = try transportFactory.makeTransport(for: config, events: SyncTransportEvents(), credentials: credentials)

        intentGeneration &+= 1
        let myIntent = intentGeneration
        configGeneration &+= 1
        activeTransportToken = nil
        isConfigTransitionInFlight = true
        beginConfigOperation(description: "正在保存并启用同步后端…", disconnecting: false)

        let priorCycle = cycleTask
        cancelScheduledWork()
        priorCycle?.cancel()
        requested = []
        tearDownTransport()

        let previousTail = configOperationTail
        let operation = Task { @MainActor [weak self] () throws -> Void in
            await previousTail?.value
            await priorCycle?.value
            guard let self else { throw CancellationError() }
            await self.pendingCountTask?.value
            guard myIntent == self.intentGeneration else { throw CancellationError() }

            let previousConfig = self.backendConfig
            let previousConfigOnDisk = try self.configStore.load()
            let previousCredentials = try self.vault.captureCredentials()
            let previousLocationId = previousConfig.map { self.transportFactory.locationIdentifier(for: $0) }
            let savedLastLocationId = try? self.vault.loadLastLocationId()
            let configLocationId = self.transportFactory.locationIdentifier(for: config)

            let needsBaseline: Bool
            if let rebaseline {
                needsBaseline = rebaseline
            } else if let previousLocationId {
                needsBaseline = previousLocationId != configLocationId
            } else if let savedLastLocationId {
                needsBaseline = savedLastLocationId != configLocationId
            } else {
                let hasDownloaded = !(try await self.engine.syncListDownloadedBlobs()).isEmpty
                guard myIntent == self.intentGeneration else { throw CancellationError() }
                let hasPushed = try await self.engine.syncHasPushedOplog()
                needsBaseline = hasDownloaded || hasPushed
            }
            guard myIntent == self.intentGeneration else { throw CancellationError() }

            var savedNewConfig = false
            do {
                try self.vault.saveCredentials(credentials)
                do {
                    try self.configStore.save(config)
                    savedNewConfig = true
                } catch {
                    try? self.vault.restoreCredentials(previousCredentials)
                    throw error
                }

                if needsBaseline {
                    _ = try await self.engine.syncSynthesizeFullOplogBaseline(nowMs: self.nowMs())
                    guard myIntent == self.intentGeneration else {
                        throw CancellationError()
                    }
                    self.forceFullRescan = true
                }
                guard myIntent == self.intentGeneration else {
                    throw CancellationError()
                }
                try? self.vault.saveLastLocationId(configLocationId)
            } catch is CancellationError {
                // Superseded by a newer intent (e.g. disconnect or another configureBackend):
                // never restore old state or revive this backend.
                throw CancellationError()
            } catch {
                if savedNewConfig {
                    if let previousConfigOnDisk {
                        try? self.configStore.save(previousConfigOnDisk)
                    } else {
                        try? self.configStore.clear()
                    }
                }
                try? self.vault.restoreCredentials(previousCredentials)
                if myIntent == self.intentGeneration {
                    self.backendConfig = previousConfig
                    self.isConfigTransitionInFlight = false
                    self.refreshPhaseForConfiguration()
                    if self.isConfigured {
                        self.beginObservingRemote()
                        self.startPolling()
                    }
                }
                throw error
            }

            self.cycleTask = nil
            self.backendConfig = config
            self.retryAttempt = 0
            self.isConfigTransitionInFlight = false
            self.refreshPhaseForConfiguration()
            await self.refreshPendingPushCount()
            guard myIntent == self.intentGeneration else { throw CancellationError() }

            if self.isConfigured {
                self.beginObservingRemote()
                self.startPolling()
                self.requestSync([.pull, .push])
            }
        }

        configOperationTail = Task { @MainActor in
            _ = try? await operation.value
        }

        defer {
            endConfigOperation(forIntent: myIntent)
        }
        try await operation.value
    }

    /// Verify a candidate backend without persisting anything (credentials stay in memory).
    public func testConnection(_ config: SyncBackendConfig, credentials: SyncBackendCredentials) async -> Result<Void, SyncFailure> {
        do {
            let transport = try transportFactory.makeTransport(for: config, events: SyncTransportEvents(), credentials: credentials)
            try await transport.prepare()
            _ = try await transport.listBlobs()
            return .success(())
        } catch {
            return .failure(Self.classify(error))
        }
    }

    public func disconnect(clearCredentials: Bool = true) async {
        intentGeneration &+= 1
        let myIntent = intentGeneration
        configGeneration &+= 1
        activeTransportToken = nil
        isConfigTransitionInFlight = true
        beginConfigOperation(description: "正在断开同步后端…", disconnecting: true)

        let priorCycle = cycleTask
        cancelScheduledWork()
        priorCycle?.cancel()
        cycleTask = nil
        requested = []
        tearDownTransport()

        backendConfig = nil
        retryAttempt = 0
        refreshPhaseForConfiguration()

        let previousTail = configOperationTail
        let operation = Task { @MainActor [weak self] in
            await previousTail?.value
            await priorCycle?.value
            guard let self else { return }
            await self.pendingCountTask?.value
            guard myIntent == self.intentGeneration else { return }

            try? self.configStore.clear()
            if clearCredentials { try? self.vault.clearCredentials() }
            self.backendConfig = nil
            self.retryAttempt = 0
            self.isConfigTransitionInFlight = false
            self.refreshPhaseForConfiguration()
            await self.refreshPendingPushCount()
        }

        configOperationTail = operation
        defer {
            endConfigOperation(forIntent: myIntent)
        }
        await operation.value
    }

    /// Wipes the key too (leave-sync). Cloud data stays encrypted and unreadable without the key.
    public func resetIdentity() async {
        await disconnect()
        guard !isConfiguringBackend else { return }
        try? vault.clearKey()
        try? vault.clearLastLocationId()
        hasKey = false
        keyFingerprintHex = nil
        refreshPhaseForConfiguration()
    }

    private func beginConfigOperation(description: String, disconnecting: Bool) {
        inFlightConfigOperations += 1
        isConfiguringBackend = true
        isDisconnecting = disconnecting
        pendingConfigActionDescription = description
    }

    private func endConfigOperation(forIntent intent: UInt64) {
        inFlightConfigOperations = max(0, inFlightConfigOperations - 1)
        if inFlightConfigOperations == 0 {
            isConfiguringBackend = false
            isDisconnecting = false
            isConfigTransitionInFlight = false
            pendingConfigActionDescription = nil
        } else if intent == intentGeneration {
            pendingConfigActionDescription = nil
        }
    }

    // MARK: - Fork / conflict state

    /// Reload fork + quarantine state for islands (e.g. at launch with `islands.map(\.islandId)`).
    public func refreshForkState(islandIds: [String]) async {
        await refreshBranches(for: Set(islandIds))
    }

    /// Mark a fork resolved after the user chose a branch (e.g. via Time Machine).
    public func resolveFork(_ branch: RevisionBranchInfo) async throws {
        try await engine.syncResolveRevisionBranch(branchRevId: branch.branchRevId)
        await refreshBranches(for: [branch.islandId])
        requestSync(.push)
    }

    public func dismissSchemaConflicts() {
        schemaConflicts = []
    }

    public func refreshPendingPushCount() async {
        if let count = try? await engine.syncPendingPushCount() {
            pendingPushCount = count
        }
    }

    // MARK: - Cycle machinery

    private func requestSync(_ request: SyncRequest) {
        guard isConfigured, !isConfigTransitionInFlight else { return }
        requested.formUnion(request)
        guard cycleTask == nil else { return }
        let generation = configGeneration
        cycleTask = Task { [weak self] in
            await self?.drain(generation: generation)
        }
    }

    private func drain(generation: UInt64) async {
        await pendingCountTask?.value
        while !requested.isEmpty, !Task.isCancelled, generation == configGeneration {
            let request = requested
            requested = []
            await runCycle(request, generation: generation)
        }
        if needsPendingCountRefresh, !Task.isCancelled, generation == configGeneration {
            needsPendingCountRefresh = false
            await refreshPendingPushCount()
        }
        if generation == configGeneration {
            cycleTask = nil
        }
    }

    private func runCycle(_ request: SyncRequest, generation: UInt64) async {
        guard generation == configGeneration, !isConfigTransitionInFlight else { return }
        guard let config = backendConfig else {
            refreshPhaseForConfiguration()
            return
        }
        guard let key = (try? vault.loadMasterKey()) ?? nil else {
            phase = .failed(SyncFailure(kind: .missingKey, message: SyncCoordinatorError.noKey.localizedDescription, isTransient: false))
            return
        }
        do {
            let (transport, transportToken) = try obtainTransport(for: config, generation: generation)
            if !transportPrepared {
                try await transport.prepare()
                guard generation == configGeneration, transportToken == activeTransportToken, !Task.isCancelled else { return }
                transportPrepared = true
            }
            var followUpPull = false
            if request.contains(.pull) {
                phase = .syncing(.pulling)
                followUpPull = try await pull(transport: transport, key: key, generation: generation, transportToken: transportToken)
            }
            if request.contains(.push) {
                guard generation == configGeneration, transportToken == activeTransportToken, !Task.isCancelled else { return }
                phase = .syncing(.pushing)
                try await push(transport: transport, key: key, generation: generation, transportToken: transportToken)
            }
            try Task.checkCancellation()
            guard generation == configGeneration, transportToken == activeTransportToken else { return }
            phase = .idle
            lastSyncedAt = now()
            retryAttempt = 0
            if followUpPull { scheduleAwaitingDownloadPull() }
        } catch is CancellationError {
            return
        } catch {
            guard generation == configGeneration else { return }
            handleFailure(error, request: request)
        }
    }

    private func obtainTransport(for config: SyncBackendConfig, generation: UInt64) throws -> (any SyncTransport, UUID) {
        if let activeTransport, let activeTransportToken {
            return (activeTransport, activeTransportToken)
        }
        let token = UUID()
        let events = SyncTransportEvents(
            bookmarkRefreshed: { [weak self] data in
                Task { @MainActor in
                    self?.applyRefreshedBookmark(data, generation: generation, transportToken: token)
                }
            },
            remoteChanged: { [weak self] in
                Task { @MainActor in
                    self?.notifyRemoteChange(generation: generation, transportToken: token)
                }
            }
        )
        let transport = try transportFactory.makeTransport(for: config, events: events, credentials: nil)
        activeTransport = transport
        activeTransportToken = token
        transportPrepared = false
        return (transport, token)
    }

    private func applyRefreshedBookmark(_ data: Data, generation: UInt64, transportToken: UUID) {
        guard generation == configGeneration,
              transportToken == activeTransportToken,
              !isConfigTransitionInFlight,
              activeTransport != nil,
              case let .folder(folder)? = backendConfig
        else { return }
        let refreshed = SyncBackendConfig.folder(FolderSyncConfig(bookmark: data, displayName: folder.displayName))
        backendConfig = refreshed
        try? configStore.save(refreshed)
    }

    // MARK: Pull

    /// - Returns: `true` when iCloud placeholders were still downloading (caller schedules a follow-up).
    private func pull(
        transport: any SyncTransport,
        key: Data,
        generation: UInt64,
        transportToken: UUID
    ) async throws -> Bool {
        let listing = try await transport.listBlobs()
        guard generation == configGeneration, transportToken == activeTransportToken, !Task.isCancelled else {
            throw CancellationError()
        }
        let rescan = forceFullRescan
        let ledger: Set<String> = rescan ? [] : Set(try await engine.syncListDownloadedBlobs())
        guard generation == configGeneration, transportToken == activeTransportToken, !Task.isCancelled else {
            throw CancellationError()
        }

        var queue = listing.blobs
            .filter { !ledger.contains($0.name) && !SyncBlobName.isOwnBlob($0.name, deviceId: deviceId) }
            .sorted { $0.name < $1.name }

        var firstDownloadError: (any Error)?
        while !queue.isEmpty {
            try Task.checkCancellation()
            guard generation == configGeneration, transportToken == activeTransportToken else {
                throw CancellationError()
            }
            var batch: [RemoteSyncBlobInput] = []
            var batchBytes = 0
            while let next = queue.first, batch.count < options.maxBlobsPerIngest, batchBytes < options.maxBytesPerIngest {
                queue.removeFirst()
                do {
                    let data = try await transport.download(name: next.name)
                    guard generation == configGeneration, transportToken == activeTransportToken, !Task.isCancelled else {
                        throw CancellationError()
                    }
                    batch.append(RemoteSyncBlobInput(name: next.name, bytes: data, etag: next.etag))
                    batchBytes += data.count
                } catch is CancellationError {
                    throw CancellationError()
                } catch let error as SyncTransportError {
                    if case .notFound = error { continue } // deleted between list and download
                    if !error.isTransient { throw error }
                    firstDownloadError = firstDownloadError ?? error
                }
            }
            guard !batch.isEmpty else { continue }

            let report = try await engine.syncIngestRemoteBlobs(
                blobs: batch,
                masterKey: key,
                nowMs: nowMs(),
                tzOffsetSecs: Int32(TimeZone.current.secondsFromGMT())
            )
            guard generation == configGeneration, transportToken == activeTransportToken, !Task.isCancelled else {
                throw CancellationError()
            }
            try await recordLedger(batch: batch, report: report)
            await apply(report)
        }
        if rescan, generation == configGeneration { forceFullRescan = false }
        if let firstDownloadError { throw firstDownloadError }
        return listing.awaitingDownloadCount > 0
    }

    /// Ledger rules (§3.4): `InvalidFrame` / `KeyFingerprintMismatch` / `AuthenticationFailed` are NOT
    /// recorded (a corrected key may retry them); `CorruptPayload` is recorded as quarantined so
    /// background polling never re-downloads it in a loop.
    private func recordLedger(batch: [RemoteSyncBlobInput], report: SyncApplyReport) async throws {
        let failures = Dictionary(grouping: report.blobFailures, by: \.blobName)
        var records: [DownloadedBlobRecord] = []
        for blob in batch {
            let size = Int64(blob.bytes.count)
            guard let failureList = failures[blob.name], !failureList.isEmpty else {
                records.append(DownloadedBlobRecord(blobName: blob.name, etag: blob.etag, sizeBytes: size, status: .ingested))
                keyMismatchNames.remove(blob.name)
                unreadableNames.remove(blob.name)
                corruptNames.remove(blob.name)
                continue
            }
            if let retryable = failureList.first(where: { $0.kind.isRetryableAfterFix }) {
                if retryable.kind == .keyFingerprintMismatch {
                    keyMismatchNames.insert(blob.name)
                } else {
                    unreadableNames.insert(blob.name)
                }
            } else {
                corruptNames.insert(blob.name)
                records.append(
                    DownloadedBlobRecord(blobName: blob.name, etag: blob.etag, sizeBytes: size, status: .corruptQuarantined)
                )
            }
        }
        publishBlobCounters()
        if !records.isEmpty {
            try await engine.syncMarkBlobsDownloaded(records, nowMs: nowMs())
        }
    }

    private func publishBlobCounters() {
        keyMismatchBlobCount = keyMismatchNames.count
        corruptBlobCount = corruptNames.count
        unreadableBlobCount = unreadableNames.count
    }

    private func apply(_ report: SyncApplyReport) async {
        lastReport = report
        if !report.schemaRecordConflicts.isEmpty {
            var merged = Dictionary(uniqueKeysWithValues: schemaConflicts.map { ($0.id, $0) })
            for conflict in report.schemaRecordConflicts { merged[conflict.id] = conflict }
            schemaConflicts = merged.values.sorted { $0.id < $1.id }
        }
        if !report.warnings.isEmpty {
            warnings = Array((warnings + report.warnings).suffix(20))
        }
        let touched = Set(report.affectedIslandIds + report.newIslandIds + report.schemaUpdatedIslandIds)
        await refreshBranches(for: touched)
        await hotReloadSink?.applySyncReport(report)
    }

    private func refreshBranches(for islandIds: Set<String>) async {
        for islandId in islandIds.sorted() {
            do {
                branchesByIsland[islandId] = try await engine.syncListRevisionBranches(islandId: islandId)
            } catch {
                warnings = Array((warnings + ["读取分支状态失败：\(error.localizedDescription)"]).suffix(20))
            }
        }
        let all = branchesByIsland.values.flatMap { $0 }
        forkBranches = all.filter { $0.status == .activeFork }.sorted { $0.detectedAtMs > $1.detectedAtMs }
        quarantinedBranches = all.filter { $0.status == .quarantined }.sorted { $0.detectedAtMs > $1.detectedAtMs }
    }

    // MARK: Push

    private func push(
        transport: any SyncTransport,
        key: Data,
        generation: UInt64,
        transportToken: UUID
    ) async throws {
        let blobs = try await engine.syncPreparePushWithOptions(
            deviceId: deviceId,
            masterKey: key,
            includeGlobalPrefs: isGlobalPrefsSyncEnabled
        )
        guard generation == configGeneration, transportToken == activeTransportToken, !Task.isCancelled else {
            throw CancellationError()
        }
        for blob in blobs {
            try Task.checkCancellation()
            guard generation == configGeneration, transportToken == activeTransportToken else {
                throw CancellationError()
            }
            guard SyncBlobName.isValid(blob.fileName) else {
                throw SyncTransportError.invalidBlobName(blob.fileName)
            }
            _ = try await transport.upload(name: blob.fileName, data: blob.bytes)
            guard generation == configGeneration, transportToken == activeTransportToken else {
                throw CancellationError()
            }
            // Mark per blob so a later failure never re-sends (or loses) already confirmed ops.
            _ = try await engine.syncMarkPushed(opIds: blob.opIds, nowMs: nowMs())
        }
        guard generation == configGeneration, transportToken == activeTransportToken else {
            throw CancellationError()
        }
        pendingPushCount = (try? await engine.syncPendingPushCount()) ?? pendingPushCount
    }

    // MARK: Failure & retry

    nonisolated static func classify(_ error: any Error) -> SyncFailure {
        if let transport = error as? SyncTransportError {
            let kind: SyncFailureKind
            switch transport {
            case .bookmarkInvalid, .bookmarkAccessDenied: kind = .bookmarkInvalid
            case .unauthorized, .credentialsMissing: kind = .unauthorized
            case .badConfiguration, .invalidBlobName: kind = .badConfiguration
            default: kind = .transport
            }
            return SyncFailure(
                kind: kind,
                message: transport.localizedDescription,
                isTransient: transport.isTransient
            )
        }
        let nsError = error as NSError
        if nsError.domain == NSCocoaErrorDomain,
           nsError.code == NSFileReadNoPermissionError || nsError.code == NSFileWriteNoPermissionError {
            let denied = SyncTransportError.bookmarkAccessDenied(code: nsError.code, detail: nsError.localizedDescription)
            return SyncFailure(kind: .bookmarkInvalid, message: denied.localizedDescription, isTransient: false)
        }
        return SyncFailure(kind: .engine, message: error.localizedDescription, isTransient: true)
    }

    private func handleFailure(_ error: any Error, request: SyncRequest) {
        let failure = Self.classify(error)
        if failure.isTransient, retryAttempt < options.maxRetryAttempts {
            retryAttempt += 1
            phase = .retrying(attempt: retryAttempt, failure: failure)
            scheduleRetry(request: request)
        } else {
            phase = .failed(failure)
        }
        // A broken transport (e.g. revoked bookmark) must be rebuilt on the next attempt.
        if failure.kind == .bookmarkInvalid || failure.kind == .unauthorized {
            tearDownTransport()
        }
    }

    func backoffDelay(forAttempt attempt: Int) -> Duration {
        let exponent = max(0, attempt - 1)
        let seconds = options.backoffBase.timeInterval * pow(2, Double(exponent))
        return .seconds(min(seconds, options.backoffMax.timeInterval))
    }

    private func scheduleRetry(request: SyncRequest) {
        retryTask?.cancel()
        let delay = backoffDelay(forAttempt: retryAttempt)
        let scheduler = self.scheduler
        let expectedGeneration = configGeneration
        retryTask = Task { [weak self] in
            do { try await scheduler.sleep(for: delay) } catch { return }
            guard let self, !Task.isCancelled, self.configGeneration == expectedGeneration else { return }
            self.retryTask = nil
            self.requestSync(request)
        }
    }

    private func scheduleAwaitingDownloadPull() {
        pullDebounceTask?.cancel()
        let scheduler = self.scheduler
        let delay = options.awaitingDownloadRetry
        let expectedGeneration = configGeneration
        pullDebounceTask = Task { [weak self] in
            do { try await scheduler.sleep(for: delay) } catch { return }
            guard let self, !Task.isCancelled, self.configGeneration == expectedGeneration else { return }
            self.pullDebounceTask = nil
            self.requestSync(.pull)
        }
    }

    // MARK: Observation / polling / teardown

    private func beginObservingRemote() {
        guard let config = backendConfig else { return }
        let generation = configGeneration
        let transport: any SyncTransport
        let token: UUID
        if let existing = activeTransport, let existingToken = activeTransportToken {
            transport = existing
            token = existingToken
        } else {
            guard let obtained = try? obtainTransport(for: config, generation: generation) else { return }
            transport = obtained.0
            token = obtained.1
        }
        if let observing = transport as? any SyncChangeObservingTransport {
            try? observing.startObserving { [weak self] in
                Task { @MainActor in
                    self?.notifyRemoteChange(generation: generation, transportToken: token)
                }
            }
        }
    }

    private func startPolling() {
        pollTask?.cancel()
        guard let interval = options.pollInterval else { return }
        let scheduler = self.scheduler
        let generation = configGeneration
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                do { try await scheduler.sleep(for: interval) } catch { return }
                guard let self, !Task.isCancelled, self.configGeneration == generation else { return }
                self.requestSync(.pull)
            }
        }
    }

    private func cancelScheduledWork() {
        pushDebounceTask?.cancel()
        pushDebounceTask = nil
        pullDebounceTask?.cancel()
        pullDebounceTask = nil
        retryTask?.cancel()
        retryTask = nil
        pollTask?.cancel()
        pollTask = nil
        firstPendingLocalChange = nil
    }

    private func tearDownTransport() {
        if let observing = activeTransport as? any SyncChangeObservingTransport {
            observing.stopObserving()
        }
        activeTransport = nil
        activeTransportToken = nil
        transportPrepared = false
    }

    private func reloadKeyState() {
        if let key = (try? vault.loadMasterKey()) ?? nil {
            hasKey = true
            keyFingerprintHex = (try? keyService.describeMasterKey(key))?.keyFingerprintHex
        } else {
            hasKey = false
            keyFingerprintHex = nil
        }
    }

    private func refreshPhaseForConfiguration() {
        if isConfigured {
            if case .notConfigured = phase { phase = .idle }
            if case .failed = phase { phase = .idle }
        } else {
            phase = .notConfigured
        }
    }

    private func nowMs() -> Int64 {
        Int64(now().timeIntervalSince1970 * 1000)
    }
}

extension Duration {
    /// Seconds as `Double` (sub-second precision preserved).
    var timeInterval: Double {
        let parts = components
        return Double(parts.seconds) + Double(parts.attoseconds) / 1e18
    }
}
