import Foundation
import Synchronization
import Testing
@testable import HolmKit

// MARK: - Test helpers

private final class BarrierGate: Sendable {
    private struct State {
        var opened = false
        var waiters: [CheckedContinuation<Void, Never>] = []
        var reached = false
        var reachedWaiters: [CheckedContinuation<Void, Never>] = []
    }

    private let state = Mutex(State())

    func markReachedAndWait() async {
        await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
            let alreadyOpen = state.withLock { s -> Bool in
                s.reached = true
                let notify = s.reachedWaiters
                s.reachedWaiters.removeAll()
                for w in notify { w.resume() }
                if s.opened { return true }
                s.waiters.append(cont)
                return false
            }
            if alreadyOpen { cont.resume() }
        }
    }

    func waitUntilReached() async {
        await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
            let alreadyReached = state.withLock { s -> Bool in
                if s.reached { return true }
                s.reachedWaiters.append(cont)
                return false
            }
            if alreadyReached { cont.resume() }
        }
    }

    func open() {
        let waiters = state.withLock { s -> [CheckedContinuation<Void, Never>] in
            s.opened = true
            let w = s.waiters
            s.waiters.removeAll()
            return w
        }
        for w in waiters { w.resume() }
    }
}

private final class FlakySyncConfigStore: SyncConfigStore, Sendable {
    private struct State {
        var value: SyncBackendConfig?
        var failNextSave: (any Error)?
    }

    private let state = Mutex(State())

    init(initial: SyncBackendConfig? = nil) {
        state.withLock { $0.value = initial }
    }

    func setFailNextSave(_ error: (any Error)?) {
        state.withLock { $0.failNextSave = error }
    }

    func load() throws -> SyncBackendConfig? { state.withLock { $0.value } }

    func save(_ config: SyncBackendConfig) throws {
        try state.withLock { s in
            if let error = s.failNextSave {
                s.failNextSave = nil
                throw error
            }
            s.value = config
        }
    }

    func clear() throws { state.withLock { $0.value = nil } }
}

private final class FlakySecretStore: SecretStore, Sendable {
    private struct State {
        var values: [String: String] = [:]
        var failSaveForAccount: String?
    }

    private let state = Mutex(State())

    var allEntries: [String: String] { state.withLock { $0.values } }

    func setFailSave(for account: String?) {
        state.withLock { $0.failSaveForAccount = account }
    }

    func saveSecret(_ value: String, for account: String) throws {
        try state.withLock { s in
            if s.failSaveForAccount == account {
                s.failSaveForAccount = nil
                throw NSError(domain: "TestKeychain", code: -25299, userInfo: [NSLocalizedDescriptionKey: "injected save failure"])
            }
            s.values[account] = value
        }
    }

    func loadSecret(for account: String) throws -> String? { state.withLock { $0.values[account] } }
    func deleteSecret(for account: String) throws { state.withLock { _ = $0.values.removeValue(forKey: account) } }
}

private final class GatedEngineClient: HolmSyncEngineClient, Sendable {
    private let base = MockHolmSyncEngineClient()
    private let listDownloadedGate = Mutex<BarrierGate?>(nil)
    private let preparePushGate = Mutex<BarrierGate?>(nil)
    private let synthesizeGate = Mutex<BarrierGate?>(nil)
    private let listDownloadedOnce = Mutex<Bool>(true)
    private let preparePushOnce = Mutex<Bool>(true)

    func setListDownloadedGate(_ gate: BarrierGate?, oneShot: Bool = true) {
        listDownloadedGate.withLock { $0 = gate }
        listDownloadedOnce.withLock { $0 = oneShot }
    }

    func setPreparePushGate(_ gate: BarrierGate?, oneShot: Bool = true) {
        preparePushGate.withLock { $0 = gate }
        preparePushOnce.withLock { $0 = oneShot }
    }

    func setSynthesizeGate(_ gate: BarrierGate?) {
        synthesizeGate.withLock { $0 = gate }
    }

    var underlying: MockHolmSyncEngineClient { base }

    func syncPreparePush(deviceId: String, masterKey: Data) async throws -> [EncryptedDeltaBlob] {
        let gate: BarrierGate? = preparePushGate.withLock { g in
            guard let current = g else { return nil }
            if preparePushOnce.withLock({ $0 }) { g = nil }
            return current
        }
        if let gate {
            await gate.markReachedAndWait()
        }
        return try await base.syncPreparePush(deviceId: deviceId, masterKey: masterKey)
    }

    func syncMarkPushed(opIds: [String], nowMs: Int64) async throws -> UInt64 {
        try await base.syncMarkPushed(opIds: opIds, nowMs: nowMs)
    }

    func syncIngestRemoteBlobs(blobs: [RemoteSyncBlobInput], masterKey: Data, nowMs: Int64, tzOffsetSecs: Int32) async throws -> SyncApplyReport {
        try await base.syncIngestRemoteBlobs(blobs: blobs, masterKey: masterKey, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    func syncListDownloadedBlobs() async throws -> [String] {
        let gate: BarrierGate? = listDownloadedGate.withLock { g in
            guard let current = g else { return nil }
            if listDownloadedOnce.withLock({ $0 }) { g = nil }
            return current
        }
        if let gate {
            await gate.markReachedAndWait()
        }
        return try await base.syncListDownloadedBlobs()
    }

    func syncMarkBlobsDownloaded(_ records: [DownloadedBlobRecord], nowMs: Int64) async throws {
        try await base.syncMarkBlobsDownloaded(records, nowMs: nowMs)
    }

    func syncListRevisionBranches(islandId: String) async throws -> [RevisionBranchInfo] {
        try await base.syncListRevisionBranches(islandId: islandId)
    }

    func syncResolveRevisionBranch(branchRevId: String) async throws {
        try await base.syncResolveRevisionBranch(branchRevId: branchRevId)
    }

    func syncPendingPushCount() async throws -> UInt64 {
        try await base.syncPendingPushCount()
    }

    func syncHasPushedOplog() async throws -> Bool {
        try await base.syncHasPushedOplog()
    }

    func syncSynthesizeFullOplogBaseline(nowMs: Int64) async throws -> UInt64 {
        if let gate = synthesizeGate.withLock({ $0 }) {
            await gate.markReachedAndWait()
        }
        return try await base.syncSynthesizeFullOplogBaseline(nowMs: nowMs)
    }
}

private final class CapturingTransport: SyncChangeObservingTransport, @unchecked Sendable {
    let kindDescription = "Capturing"
    private struct State {
        var events: SyncTransportEvents
        var observing = false
        var uploaded: [(String, Data)] = []
        var listError: (any Error)?
    }

    private let state: Mutex<State>

    init(events: SyncTransportEvents) {
        self.state = Mutex(State(events: events))
    }

    var isObserving: Bool { state.withLock { $0.observing } }
    var uploadedBlobs: [(String, Data)] { state.withLock { $0.uploaded } }

    func emitBookmarkRefreshed(_ data: Data) {
        let cb = state.withLock { $0.events.bookmarkRefreshed }
        cb(data)
    }

    func setListError(_ error: (any Error)?) {
        state.withLock { $0.listError = error }
    }

    func prepare() async throws {}

    func listBlobs() async throws -> SyncListing {
        if let err = state.withLock({ $0.listError }) { throw err }
        return SyncListing(blobs: [])
    }

    func download(name: String) async throws -> Data {
        throw SyncTransportError.notFound(name)
    }

    func upload(name: String, data: Data) async throws -> SyncUploadOutcome {
        state.withLock { $0.uploaded.append((name, data)) }
        return .created
    }

    func startObserving(onChange: @escaping @Sendable () -> Void) throws {
        state.withLock { $0.observing = true }
    }

    func stopObserving() {
        state.withLock { $0.observing = false }
    }
}

private struct CapturingTransportFactory: SyncTransportMaking {
    let onCreate: @Sendable (SyncBackendConfig, SyncTransportEvents, SyncBackendCredentials?) throws -> any SyncTransport

    func makeTransport(
        for config: SyncBackendConfig,
        events: SyncTransportEvents,
        credentials: SyncBackendCredentials?
    ) throws -> any SyncTransport {
        try onCreate(config, events, credentials)
    }
}

private final class StubBookmarkResolver: BookmarkResolving, Sendable {
    private let map: Mutex<[Data: (URL, Bool)]>

    init(_ map: [Data: (URL, Bool)] = [:]) {
        self.map = Mutex(map)
    }

    func resolve(_ bookmark: Data) throws -> (url: URL, isStale: Bool) {
        guard let entry = map.withLock({ $0[bookmark] }) else {
            throw NSError(domain: NSCocoaErrorDomain, code: 257, userInfo: [NSLocalizedDescriptionKey: "Bookmark missing"])
        }
        return entry
    }

    func makeBookmark(for url: URL) throws -> Data {
        Data(url.path.utf8)
    }
}

private final class ReadOnlyActionClient: HolmEngineClient, @unchecked Sendable {
    private let inner: PreviewMockEngineClient
    private let mode = Mutex<Mode>(.normal)

    enum Mode: Sendable {
        case normal
        case readOnly
        case failThrow
        case failOutcome
    }

    init(inner: PreviewMockEngineClient = PreviewMockEngineClient()) {
        self.inner = inner
    }

    func setMode(_ mode: Mode) {
        self.mode.withLock { $0 = mode }
    }

    func listIslands() async throws -> [IslandSummary] { try await inner.listIslands() }
    func loadIslandSnapshot(islandId: String, viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ResolvedArena {
        try await inner.loadIslandSnapshot(islandId: islandId, viewId: viewId, params: params, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }
    func loadMenuBarSnapshot(islandId: String, viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> MenuBarSnapshot {
        try await inner.loadMenuBarSnapshot(islandId: islandId, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }
    func executeAction(islandId: String, actionId: String, args: [String: HolmValue], formDraft: [String: HolmValue], viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ActionOutcome {
        switch mode.withLock({ $0 }) {
        case .normal:
            return try await inner.executeAction(islandId: islandId, actionId: actionId, args: args, formDraft: formDraft, viewId: viewId, params: params, viewState: viewState, snapshotSeq: snapshotSeq, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
        case .readOnly:
            return ActionOutcome(succeeded: true, mutated: false)
        case .failThrow:
            throw HolmEngineError.invalidInput("forced action failure")
        case .failOutcome:
            return ActionOutcome(succeeded: false, mutated: false)
        }
    }
    func getActionConfirm(islandId: String, actionId: String) async throws -> ConfirmSpec? { try await inner.getActionConfirm(islandId: islandId, actionId: actionId) }
    func listRevisions(islandId: String) async throws -> [RevisionInfo] { try await inner.listRevisions(islandId: islandId) }
    func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo { try await inner.rollbackToRevision(islandId: islandId, revId: revId) }
    func exportIslandJson(islandId: String) async throws -> String { try await inner.exportIslandJson(islandId: islandId) }
    func deleteIsland(islandId: String, nowMs: Int64) async throws { try await inner.deleteIsland(islandId: islandId, nowMs: nowMs) }
    func reorderIslands(orderedIslandIds: [String]) async throws { try await inner.reorderIslands(orderedIslandIds: orderedIslandIds) }
    func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws { try await inner.deleteRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs) }
    func restoreBuiltInSeeds() async throws -> [String] { try await inner.restoreBuiltInSeeds() }
    func beginShape(islandId: String?, targetIrNodeId: String?, userInstruction: String) async throws -> ShapeStep { try await inner.beginShape(islandId: islandId, targetIrNodeId: targetIrNodeId, userInstruction: userInstruction) }
    func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep { try await inner.stepShape(sessionId: sessionId, rawLlmOutput: rawLlmOutput) }
    func refineShape(sessionId: String, followUpInstruction: String, targetIrNodeId: String?) async throws -> ShapeStep { try await inner.refineShape(sessionId: sessionId, followUpInstruction: followUpInstruction, targetIrNodeId: targetIrNodeId) }
    func cancelRefine(sessionId: String) async throws { try await inner.cancelRefine(sessionId: sessionId) }
    func commitShape(sessionId: String) async throws -> RevisionInfo { try await inner.commitShape(sessionId: sessionId) }
    func discardShape(sessionId: String) async throws { try await inner.discardShape(sessionId: sessionId) }
    func restoreDeletedRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws { try await inner.restoreDeletedRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs) }
    func classifyTalkIntent(islandId: String, rawInput: String, lockedMode: TalkMode?) async throws -> TalkIntentResult { try await inner.classifyTalkIntent(islandId: islandId, rawInput: rawInput, lockedMode: lockedMode) }
    func answerLocalDataQuestion(islandId: String, rawQuestion: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> LocalQaAnswer { try await inner.answerLocalDataQuestion(islandId: islandId, rawQuestion: rawQuestion, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs) }
    func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord { try await inner.getMcpIslandPermission(islandId: islandId) }
    func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord] { try await inner.listMcpIslandPermissions() }
    func setMcpIslandPermission(islandId: String, canRead: Bool, canWriteData: Bool, canShapeIsland: Bool, updatedAt: Int64, note: String?) async throws -> McpIslandPermissionRecord { try await inner.setMcpIslandPermission(islandId: islandId, canRead: canRead, canWriteData: canWriteData, canShapeIsland: canShapeIsland, updatedAt: updatedAt, note: note) }
    func listMcpAuditLogs(islandId: String?, limit: UInt32) async throws -> [McpAuditLogRecord] { try await inner.listMcpAuditLogs(islandId: islandId, limit: limit) }
    func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult { try await inner.validateThemePackJson(rawJson: rawJson) }
    func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord { try await inner.importThemePack(rawJson: rawJson, nowMs: nowMs) }
    func listThemePacks() async throws -> [StoredThemePackRecord] { try await inner.listThemePacks() }
    func deleteThemePack(packId: String) async throws -> Bool { try await inner.deleteThemePack(packId: packId) }
    func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] { try await inner.listEvolutionFrames(islandId: islandId) }
    func extractDominantColor(rgba32x32: Data, defaultAccentHex: String, einkMode: Bool) async throws -> ExtractedPaletteRecord { try await inner.extractDominantColor(rgba32x32: rgba32x32, defaultAccentHex: defaultAccentHex, einkMode: einkMode) }
}

private actor ScriptedTestLlm: LlmCompleting {
    private let response: String
    init(_ response: String) { self.response = response }
    func complete(system: String, user: String) async throws -> String { response }
}

// MARK: - Tests

@Suite("Sync Lifecycle Regression Tests")
struct SyncLifecycleRegressionTests {
    @Test("Item 1: Menu bar mutations notify sync under default policy, auto-upload, and peer pulls; failures and read-only ops stay silent")
    @MainActor
    func testMenuBarMutationAutoUploadsAndIgnoresReadOnlyOrFailure() async throws {
        // Part A: Failed and read-only actions never fire onLocalMutated.
        let mockClient = ReadOnlyActionClient()
        let mockStore = IslandStore(engine: HolmEngineService(client: mockClient))
        await mockStore.loadIslands()
        var notifyCount = 0
        mockStore.onLocalMutated = { notifyCount += 1 }

        mockClient.setMode(.readOnly)
        let roOutcome = try await mockStore.executeAction(
            ActionInvocation(actionId: "noop"),
            islandId: "caffeine_tracker",
            viewState: [:]
        )
        #expect(!roOutcome.mutated)
        #expect(notifyCount == 0)

        mockClient.setMode(.failOutcome)
        let failOutcome = try await mockStore.executeAction(
            ActionInvocation(actionId: "bad"),
            islandId: "caffeine_tracker",
            viewState: [:]
        )
        #expect(!failOutcome.mutated)
        #expect(notifyCount == 0)

        mockClient.setMode(.failThrow)
        await #expect(throws: (any Error).self) {
            _ = try await mockStore.executeAction(
                ActionInvocation(actionId: "throw"),
                islandId: "caffeine_tracker",
                viewState: [:]
            )
        }
        #expect(notifyCount == 0)

        // Part B: Real two-device test with default SyncCoordinatorOptions (2s push debounce).
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_reg_menubar_\(UUID().uuidString)", isDirectory: true)
        let shared = root.appendingPathComponent("shared", isDirectory: true)
        try FileManager.default.createDirectory(at: shared, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tz = Int32(TimeZone.current.secondsFromGMT())
        let clientA = try LiveHolmEngineClient(dbPath: root.appendingPathComponent("a.sqlite").path, deviceId: "mac-menu01", nowMsProvider: { nowMs }, tzOffsetProvider: { tz })
        let clientB = try LiveHolmEngineClient(dbPath: root.appendingPathComponent("b.sqlite").path, deviceId: "ios-menu02", nowMsProvider: { nowMs }, tzOffsetProvider: { tz })
        _ = try await clientA.installBundledSeedsIfEmpty()
        _ = try await clientB.installBundledSeedsIfEmpty()

        let storeA = IslandStore(engine: HolmEngineService(client: clientA))
        let secretsA = FlakySecretStore()
        let secretsB = FlakySecretStore()
        let sharedBookmark = try SystemBookmarkResolver.bookmarkForPickedFolder(shared)
        let config = SyncBackendConfig.folder(FolderSyncConfig(bookmark: sharedBookmark, displayName: "Shared"))

        let coordA = SyncCoordinator(
            engine: clientA,
            keyService: LiveSyncKeyService(),
            secretStore: secretsA,
            configStore: InMemorySyncConfigStore(),
            transportFactory: DefaultSyncTransportFactory(secretStore: secretsA),
            deviceId: "mac-menu01",
            options: SyncCoordinatorOptions()
        )
        let coordB = SyncCoordinator(
            engine: clientB,
            keyService: LiveSyncKeyService(),
            secretStore: secretsB,
            configStore: InMemorySyncConfigStore(),
            transportFactory: DefaultSyncTransportFactory(secretStore: secretsB),
            deviceId: "ios-menu02",
            options: SyncCoordinatorOptions()
        )
        storeA.onLocalMutated = { [weak coordA] in coordA?.notifyLocalChange() }

        let identity = try coordA.generateNewIdentity()
        _ = try coordB.importKey(identity.recoveryCode)
        try await coordA.configureBackend(config, credentials: .none)
        try await coordB.configureBackend(config, credentials: .none)
        await coordA.syncNow()
        await coordB.syncNow()
        #expect(coordA.pendingPushCount == 0)

        // Stay active and ONLY execute a menu bar quick_add (no manual syncNow()!).
        let added = try await storeA.executeAction(
            ActionInvocation(actionId: "quick_add", args: ["drink": .text("MenuBar-Cortado"), "mg": .int(130)]),
            islandId: "caffeine_tracker",
            viewState: [:]
        )
        #expect(added.succeeded && added.mutated)

        // Pending push state updates promptly before debounce finishes.
        for _ in 0..<100 where coordA.pendingPushCount == 0 {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(coordA.pendingPushCount > 0)

        // Default 2s debounce automatically uploads without syncNow().
        let deadline = ContinuousClock.now + .seconds(8)
        while ContinuousClock.now < deadline {
            if try await clientA.syncPendingPushCount() == 0 {
                break
            }
            try await Task.sleep(for: .milliseconds(100))
        }
        #expect(try await clientA.syncPendingPushCount() == 0)

        // Peer B pulls and observes the menu bar mutation.
        await coordB.syncNow()
        let serviceB = HolmEngineService(client: clientB)
        let arenaB = try await serviceB.loadIslandSnapshot(islandId: "caffeine_tracker", viewId: "home", nowMs: nowMs, tzOffsetSecs: tz)
        let titlesB = arenaB.nodes.filter { $0.irNodeId == "row_today_entry" }.compactMap { node -> String? in
            if case let .recordRow(props) = node.kind { props.title } else { nil }
        }
        #expect(titlesB.contains("MenuBar-Cortado"))
        coordA.stop()
        coordB.stop()
    }

    @Test("Item 2: Local-only data pushed to A, disconnected, switched to empty B reaches fresh client C; restart & reconnect stay idempotent")
    @MainActor
    func testLocalOnlySwitchFromAToEmptyB() async throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_reg_switch_\(UUID().uuidString)", isDirectory: true)
        let folderA = root.appendingPathComponent("A", isDirectory: true)
        let folderB = root.appendingPathComponent("B", isDirectory: true)
        try FileManager.default.createDirectory(at: folderA, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: folderB, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        let nowMs: Int64 = 1_800_000_000_000
        let tz: Int32 = 8 * 3600
        let dbA = root.appendingPathComponent("devA.sqlite").path
        let dbC = root.appendingPathComponent("devC.sqlite").path

        let clientA = try LiveHolmEngineClient(dbPath: dbA, deviceId: "mac-local01", nowMsProvider: { nowMs }, tzOffsetProvider: { tz })
        _ = try await clientA.installBundledSeedsIfEmpty()
        let serviceA = HolmEngineService(client: clientA)

        // Local create + delete + Shaper revision change (never pulled from any remote).
        let addKept = try await serviceA.executeAction(
            islandId: "caffeine_tracker",
            actionId: "quick_add",
            args: ["drink": .text("LocalOnly-Espresso"), "mg": .int(95)],
            viewId: "home",
            nowMs: nowMs,
            tzOffsetSecs: tz
        )
        #expect(addKept.succeeded && addKept.mutated)
        let addDeleted = try await serviceA.executeAction(
            islandId: "caffeine_tracker",
            actionId: "quick_add",
            args: ["drink": .text("LocalOnly-Deleted"), "mg": .int(40)],
            viewId: "home",
            nowMs: nowMs + 100,
            tzOffsetSecs: tz
        )
        #expect(addDeleted.succeeded && addDeleted.mutated)
        let exportJSON = try await serviceA.exportIslandJson(islandId: "caffeine_tracker")
        let parsed = try JSONSerialization.jsonObject(with: Data(exportJSON.utf8)) as? [String: Any]
        let records = parsed?["records"] as? [[String: Any]] ?? []
        let deletedId = try #require(records.first { ($0["payload"] as? [String: Any])?["drink"] as? String == "LocalOnly-Deleted" }?["record_id"] as? String)
        let delOutcome = try await serviceA.executeAction(
            islandId: "caffeine_tracker",
            actionId: "delete_entry",
            args: ["record_id": .text(deletedId)],
            viewId: "home",
            nowMs: nowMs + 200,
            tzOffsetSecs: tz
        )
        #expect(delOutcome.succeeded && delOutcome.mutated)

        let patch = #"{"kind":"patch","summary":"local-rev","ops":[{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"tone":"warning"}}]}"#
        let shaper = ShaperCoordinator(engine: serviceA, llmClient: ScriptedTestLlm(patch))
        let shapeTask = shaper.startShaping(islandId: "caffeine_tracker", targetIrNodeId: "card_active_mg", instruction: "warning")
        await shapeTask.value
        _ = try await shaper.applyPreview()
        let revA = try await serviceA.listIslands().first { $0.islandId == "caffeine_tracker" }?.headRevId

        let bookmarkA = try SystemBookmarkResolver.bookmarkForPickedFolder(folderA)
        let bookmarkB = try SystemBookmarkResolver.bookmarkForPickedFolder(folderB)
        let secretsA = FlakySecretStore()
        let configStoreA = FileSyncConfigStore(fileURL: root.appendingPathComponent("configA.json"))
        var opts = SyncCoordinatorOptions()
        opts.pollInterval = nil

        let coordA = SyncCoordinator(
            engine: clientA,
            keyService: LiveSyncKeyService(),
            secretStore: secretsA,
            configStore: configStoreA,
            transportFactory: DefaultSyncTransportFactory(secretStore: secretsA),
            deviceId: "mac-local01",
            options: opts
        )
        let identity = try coordA.generateNewIdentity()
        try await coordA.configureBackend(.folder(FolderSyncConfig(bookmark: bookmarkA, displayName: "A")), credentials: .none)
        await coordA.syncNow()
        #expect(try await clientA.syncPendingPushCount() == 0)
        #expect(try await clientA.syncHasPushedOplog())
        #expect(try await clientA.syncListDownloadedBlobs().isEmpty)

        // Disconnect from A and switch to brand-new empty folder B.
        await coordA.disconnect()
        try await coordA.configureBackend(.folder(FolderSyncConfig(bookmark: bookmarkB, displayName: "B")), credentials: .none)
        await coordA.syncNow()
        #expect(try await clientA.syncPendingPushCount() == 0)

        let blobsAfterSwitch = try FileManager.default.contentsOfDirectory(at: folderB, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == SyncBlobName.fileExtension }
        #expect(!blobsAfterSwitch.isEmpty)

        // Fresh client C connects to B with the same master key -> gets full history (kept, delete tombstone, revision).
        let clientC = try LiveHolmEngineClient(dbPath: dbC, deviceId: "ios-fresh02", nowMsProvider: { nowMs }, tzOffsetProvider: { tz })
        let secretsC = FlakySecretStore()
        let coordC = SyncCoordinator(
            engine: clientC,
            keyService: LiveSyncKeyService(),
            secretStore: secretsC,
            configStore: InMemorySyncConfigStore(),
            transportFactory: DefaultSyncTransportFactory(secretStore: secretsC),
            deviceId: "ios-fresh02",
            options: opts
        )
        _ = try coordC.importKey(identity.recoveryCode)
        try await coordC.configureBackend(.folder(FolderSyncConfig(bookmark: bookmarkB, displayName: "B")), credentials: .none)
        await coordC.syncNow()

        let serviceC = HolmEngineService(client: clientC)
        let arenaC = try await serviceC.loadIslandSnapshot(islandId: "caffeine_tracker", viewId: "home", nowMs: nowMs, tzOffsetSecs: tz)
        let titlesC = arenaC.nodes.filter { $0.irNodeId == "row_today_entry" }.compactMap { node -> String? in
            if case let .recordRow(props) = node.kind { props.title } else { nil }
        }
        #expect(titlesC.contains("LocalOnly-Espresso"))
        #expect(!titlesC.contains("LocalOnly-Deleted"))
        let revC = try await serviceC.listIslands().first { $0.islandId == "caffeine_tracker" }?.headRevId
        #expect(revC == revA)

        // Repeated pull on C is idempotent.
        await coordC.rescanAllRemoteBlobs()
        #expect(coordC.lastReport?.appliedOpsCount == 0)

        // Normal restart on B does NOT synthesize or upload extra blobs.
        coordA.stop()
        let blobCountBeforeRestart = try FileManager.default.contentsOfDirectory(at: folderB, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == SyncBlobName.fileExtension }.count
        let restartedA = SyncCoordinator(
            engine: clientA,
            keyService: LiveSyncKeyService(),
            secretStore: secretsA,
            configStore: configStoreA,
            transportFactory: DefaultSyncTransportFactory(secretStore: secretsA),
            deviceId: "mac-local01",
            options: opts
        )
        await restartedA.start()
        await restartedA.waitForIdle()
        let blobCountAfterRestart = try FileManager.default.contentsOfDirectory(at: folderB, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == SyncBlobName.fileExtension }.count
        #expect(blobCountAfterRestart == blobCountBeforeRestart)

        // Disconnect and reconnect to ORIGINAL folder B (new bookmark bytes for same path) -> no redundant upload.
        await restartedA.disconnect()
        let freshBookmarkB = try SystemBookmarkResolver.bookmarkForPickedFolder(folderB)
        try await restartedA.configureBackend(.folder(FolderSyncConfig(bookmark: freshBookmarkB, displayName: "B")), credentials: .none)
        await restartedA.syncNow()
        let blobCountAfterReconnect = try FileManager.default.contentsOfDirectory(at: folderB, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == SyncBlobName.fileExtension }.count
        #expect(blobCountAfterReconnect == blobCountBeforeRestart)

        restartedA.stop()
        coordC.stop()
    }

    @Test("Item 3: Stale bookmark refresh from A arriving during and after B switch never overwrites B")
    @MainActor
    func testStaleBookmarkRefreshIgnoredAfterSwitch() async throws {
        let bmA = Data("bookmark-A".utf8)
        let bmAStale = Data("bookmark-A-refreshed".utf8)
        let bmB = Data("bookmark-B".utf8)

        let transportA = Mutex<CapturingTransport?>(nil)
        let configStore = FlakySyncConfigStore()
        let secrets = FlakySecretStore()
        let engine = GatedEngineClient()
        var opts = SyncCoordinatorOptions()
        opts.pollInterval = nil

        let factory = CapturingTransportFactory { config, events, _ in
            let t = CapturingTransport(events: events)
            if case let .folder(folder) = config, folder.bookmark == bmA {
                transportA.withLock { $0 = t }
            }
            return t
        }

        let coord = SyncCoordinator(
            engine: engine,
            keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x42, count: 32)),
            secretStore: secrets,
            configStore: configStore,
            transportFactory: factory,
            deviceId: "mac-bmrace",
            options: opts
        )
        _ = try coord.generateNewIdentity()
        try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: bmA, displayName: "A")), credentials: .none)
        await coord.waitForIdle()
        let capturedA = try #require(transportA.withLock { $0 })

        // Pause B inside configureBackend's synthesize baseline step (after config invalidation, before enable).
        let gate = BarrierGate()
        engine.setSynthesizeGate(gate)
        let switchTask = Task { @MainActor in
            try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: bmB, displayName: "B")), credentials: .none)
        }
        await gate.waitUntilReached()

        // Emit A's stale refresh callback DURING B's save.
        capturedA.emitBookmarkRefreshed(bmAStale)
        for _ in 0..<20 { await Task.yield() }

        engine.setSynthesizeGate(nil)
        gate.open()
        try await switchTask.value
        await coord.waitForIdle()

        // Emit A's stale refresh callback AFTER B is enabled.
        capturedA.emitBookmarkRefreshed(bmAStale)
        for _ in 0..<20 { await Task.yield() }

        let expectedB = SyncBackendConfig.folder(FolderSyncConfig(bookmark: bmB, displayName: "B"))
        #expect(coord.backendConfig == expectedB)
        #expect(try configStore.load() == expectedB)

        // Restart fresh coordinator -> must load B, not A's refreshed bookmark.
        let restarted = SyncCoordinator(
            engine: MockHolmSyncEngineClient(),
            keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x42, count: 32)),
            secretStore: secrets,
            configStore: configStore,
            transportFactory: factory,
            deviceId: "mac-bmrace",
            options: opts
        )
        await restarted.start()
        #expect(restarted.backendConfig == expectedB)
        coord.stop()
        restarted.stop()
    }

    @Test("Item 4: Slow folder selection followed immediately by disconnect never revives or writes")
    @MainActor
    func testSlowConfigureFollowedByDisconnect() async throws {
        let bmA = Data("bm-slow-A".utf8)
        let configStore = FlakySyncConfigStore()
        let secrets = FlakySecretStore()
        let engine = GatedEngineClient()
        let transportRef = Mutex<CapturingTransport?>(nil)
        var opts = SyncCoordinatorOptions()
        opts.pollInterval = nil

        let factory = CapturingTransportFactory { _, events, _ in
            let t = CapturingTransport(events: events)
            transportRef.withLock { $0 = t }
            return t
        }

        let coord = SyncCoordinator(
            engine: engine,
            keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x55, count: 32)),
            secretStore: secrets,
            configStore: configStore,
            transportFactory: factory,
            deviceId: "mac-slow",
            options: opts
        )
        _ = try coord.generateNewIdentity()
        engine.underlying.enqueuePendingBlob(EncryptedDeltaBlob(fileName: "0001-mac-slow.holmblob", bytes: Data("x".utf8), opIds: ["op1"]))

        let gate = BarrierGate()
        engine.setListDownloadedGate(gate, oneShot: true)
        let selectError = Mutex<(any Error)?>(nil)
        let selectTask = Task { @MainActor in
            do {
                try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: bmA, displayName: "A")), credentials: .none)
            } catch {
                selectError.withLock { $0 = error }
            }
        }
        await gate.waitUntilReached()
        #expect(coord.isConfiguringBackend)

        let disconnectTask = Task { @MainActor in
            await coord.disconnect()
        }
        // Let disconnect enter synchronously and supersede selectTask while gate is still closed.
        for _ in 0..<20 where !coord.isDisconnecting { await Task.yield() }
        #expect(coord.isDisconnecting)

        gate.open()
        await selectTask.value
        await disconnectTask.value
        await coord.waitForIdle()

        #expect(selectError.withLock { $0 } is CancellationError)
        #expect(coord.backendConfig == nil)
        #expect(coord.phase == .notConfigured)
        #expect(!coord.isConfiguringBackend)
        #expect(!coord.isDisconnecting)
        #expect(try configStore.load() == nil)
        let uploaded = transportRef.withLock { $0 }?.uploadedBlobs ?? []
        #expect(uploaded.isEmpty)
        coord.stop()
    }

    @Test("Item 4: Simultaneous Sheet A and Settings B commits serialize; latest intent B wins")
    @MainActor
    func testSimultaneousABLatestIntentWins() async throws {
        let bmA = Data("bm-sheet-A".utf8)
        let bmB = Data("bm-settings-B".utf8)
        let configStore = FlakySyncConfigStore()
        let secrets = FlakySecretStore()
        let engine = GatedEngineClient()
        var opts = SyncCoordinatorOptions()
        opts.pollInterval = nil

        let factory = CapturingTransportFactory { _, events, _ in CapturingTransport(events: events) }
        let coord = SyncCoordinator(
            engine: engine,
            keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x66, count: 32)),
            secretStore: secrets,
            configStore: configStore,
            transportFactory: factory,
            deviceId: "mac-ab",
            options: opts
        )
        _ = try coord.generateNewIdentity()

        let gate = BarrierGate()
        engine.setListDownloadedGate(gate, oneShot: true)
        let errA = Mutex<(any Error)?>(nil)
        let taskA = Task { @MainActor in
            do {
                try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: bmA, displayName: "Sheet-A")), credentials: .none)
            } catch {
                errA.withLock { $0 = error }
            }
        }
        await gate.waitUntilReached()
        #expect(coord.isConfiguringBackend)

        let taskB = Task { @MainActor in
            try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: bmB, displayName: "Settings-B")), credentials: .none)
        }
        for _ in 0..<20 { await Task.yield() }
        gate.open()

        await taskA.value
        try await taskB.value
        await coord.waitForIdle()

        #expect(errA.withLock { $0 } is CancellationError)
        let expectedB = SyncBackendConfig.folder(FolderSyncConfig(bookmark: bmB, displayName: "Settings-B"))
        #expect(coord.backendConfig == expectedB)
        #expect(try configStore.load() == expectedB)
        #expect(!coord.isConfiguringBackend)
        coord.stop()
    }

    @Test("Item 4: Disconnect during preparePush prevents upload from firing")
    @MainActor
    func testDisconnectDuringPreparePushBlocksUpload() async throws {
        let configStore = FlakySyncConfigStore()
        let secrets = FlakySecretStore()
        let engine = GatedEngineClient()
        let transportRef = Mutex<CapturingTransport?>(nil)
        var opts = SyncCoordinatorOptions()
        opts.pollInterval = nil

        let factory = CapturingTransportFactory { _, events, _ in
            let t = CapturingTransport(events: events)
            transportRef.withLock { $0 = t }
            return t
        }
        let coord = SyncCoordinator(
            engine: engine,
            keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x67, count: 32)),
            secretStore: secrets,
            configStore: configStore,
            transportFactory: factory,
            deviceId: "mac-preppush",
            options: opts
        )
        _ = try coord.generateNewIdentity()
        try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: Data("bm-p".utf8), displayName: "P")), credentials: .none)
        await coord.waitForIdle()

        engine.underlying.enqueuePendingBlob(EncryptedDeltaBlob(fileName: "0001-mac-preppush.holmblob", bytes: Data("secret".utf8), opIds: ["op_p1"]))
        let gate = BarrierGate()
        engine.setPreparePushGate(gate, oneShot: true)

        let syncTask = Task { @MainActor in await coord.syncNow() }
        await gate.waitUntilReached()

        let disconnectTask = Task { @MainActor in await coord.disconnect() }
        for _ in 0..<20 where !coord.isDisconnecting { await Task.yield() }
        gate.open()

        await syncTask.value
        await disconnectTask.value
        let uploaded = transportRef.withLock { $0 }?.uploadedBlobs ?? []
        #expect(uploaded.isEmpty)
        coord.stop()
    }

    @Test("Item 5 P2-1: Failed folder switch preserves old WebDAV and S3 config and credentials across restart")
    @MainActor
    func testFailedFolderSwitchPreservesWebDAVAndS3() async throws {
        // WebDAV case
        do {
            let configStore = FlakySyncConfigStore()
            let secrets = FlakySecretStore()
            let engine = MockHolmSyncEngineClient()
            var opts = SyncCoordinatorOptions()
            opts.pollInterval = nil
            let factory = CapturingTransportFactory { _, events, _ in CapturingTransport(events: events) }
            let coord = SyncCoordinator(
                engine: engine,
                keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x77, count: 32)),
                secretStore: secrets,
                configStore: configStore,
                transportFactory: factory,
                deviceId: "mac-atomic-dav",
                options: opts
            )
            _ = try coord.generateNewIdentity()

            let davConfig = SyncBackendConfig.webDAV(WebDAVSyncConfig(baseURL: "https://dav.example.com", remotePath: "holm/sync"))
            let davCreds = SyncBackendCredentials.webDAV(username: "alice", password: "secret-dav-password")
            try await coord.configureBackend(davConfig, credentials: davCreds)
            await coord.waitForIdle()

            configStore.setFailNextSave(NSError(domain: "TestDisk", code: 28, userInfo: [NSLocalizedDescriptionKey: "Disk full"]))
            await #expect(throws: (any Error).self) {
                try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: Data("folder-bm".utf8), displayName: "Broken")), credentials: .none)
            }

            #expect(coord.backendConfig == davConfig)
            #expect(try configStore.load() == davConfig)
            #expect(secrets.allEntries[SyncSecretAccounts.webDAVUsername] == "alice")
            #expect(secrets.allEntries[SyncSecretAccounts.webDAVPassword] == "secret-dav-password")
            coord.stop()

            // Restart still loads WebDAV and syncs cleanly.
            let restarted = SyncCoordinator(
                engine: engine,
                keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x77, count: 32)),
                secretStore: secrets,
                configStore: configStore,
                transportFactory: factory,
                deviceId: "mac-atomic-dav",
                options: opts
            )
            await restarted.start()
            await restarted.waitForIdle()
            #expect(restarted.backendConfig == davConfig)
            #expect(restarted.phase == .idle)
            restarted.stop()
        }

        // S3 case + partial SecretStore failure rollback
        do {
            let configStore = FlakySyncConfigStore()
            let secrets = FlakySecretStore()
            let engine = MockHolmSyncEngineClient()
            var opts = SyncCoordinatorOptions()
            opts.pollInterval = nil
            let factory = CapturingTransportFactory { _, events, _ in CapturingTransport(events: events) }
            let coord = SyncCoordinator(
                engine: engine,
                keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x78, count: 32)),
                secretStore: secrets,
                configStore: configStore,
                transportFactory: factory,
                deviceId: "mac-atomic-s3",
                options: opts
            )
            _ = try coord.generateNewIdentity()

            let s3Config = SyncBackendConfig.s3(S3SyncConfig(endpoint: "https://r2.example.com", region: "auto", bucket: "holm-test"))
            let s3Creds = SyncBackendCredentials.s3(accessKeyId: "AKIA_TEST", secretAccessKey: "SECRET_TEST", sessionToken: "TOK_TEST")
            try await coord.configureBackend(s3Config, credentials: s3Creds)
            await coord.waitForIdle()

            // Fail saving WebDAV password halfway through credential replacement.
            secrets.setFailSave(for: SyncSecretAccounts.webDAVPassword)
            await #expect(throws: (any Error).self) {
                try await coord.configureBackend(
                    .webDAV(WebDAVSyncConfig(baseURL: "https://dav2.example.com")),
                    credentials: .webDAV(username: "bob", password: "pw")
                )
            }

            #expect(coord.backendConfig == s3Config)
            #expect(try configStore.load() == s3Config)
            #expect(secrets.allEntries[SyncSecretAccounts.s3AccessKeyId] == "AKIA_TEST")
            #expect(secrets.allEntries[SyncSecretAccounts.s3SecretAccessKey] == "SECRET_TEST")
            #expect(secrets.allEntries[SyncSecretAccounts.s3SessionToken] == "TOK_TEST")
            #expect(secrets.allEntries[SyncSecretAccounts.webDAVUsername] == nil)
            coord.stop()
        }
    }

    @Test("Item 5 P2-2: FolderSyncTransport enforces parent boundary, O_NOFOLLOW, regular files, aliases, and content equality")
    func testFolderSameSizeCorruptionAndSymlink() async throws {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_reg_fs_\(UUID().uuidString)", isDirectory: true)
        let dir = root.appendingPathComponent("sync", isDirectory: true)
        let alias = root.appendingPathComponent("sync-alias", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(at: alias, withDestinationURL: dir)
        defer { try? FileManager.default.removeItem(at: root) }

        // Legitimate OS / path alias and legitimate first write must succeed.
        let aliasTransport = FolderSyncTransport(location: StaticFolderLocation(url: alias))
        try await aliasTransport.prepare()
        let firstData = Data("FIRST-BLOB-12345".utf8)
        #expect(try await aliasTransport.upload(name: "0000-alias.holmblob", data: firstData) == .created)
        #expect(try await aliasTransport.upload(name: "0000-alias.holmblob", data: firstData) == .alreadyExisted)
        #expect(try await aliasTransport.download(name: "0000-alias.holmblob") == firstData)

        let transport = FolderSyncTransport(location: StaticFolderLocation(url: dir))
        try await transport.prepare()

        // 1. Same-size corrupted regular file must NOT return .alreadyExisted.
        let goodData = Data("GOOD-DATA-123456".utf8)
        let badData = Data("CORR-DATA-654321".utf8)
        #expect(goodData.count == badData.count)
        let blobName = "0001-mac_1.holmblob"
        try badData.write(to: dir.appendingPathComponent(blobName))

        let uploadOutcome = try await transport.upload(name: blobName, data: goodData)
        #expect(uploadOutcome == .created)
        #expect(try await transport.download(name: blobName) == goodData)

        // 2. Same-size symlink must be rejected on both upload and download without modifying outside file.
        let outside = root.appendingPathComponent("outside.secret")
        try badData.write(to: outside)
        let linkName = "0002-link_1.holmblob"
        try FileManager.default.createSymbolicLink(at: dir.appendingPathComponent(linkName), withDestinationURL: outside)

        await #expect(throws: (any Error).self) {
            _ = try await transport.upload(name: linkName, data: goodData)
        }
        await #expect(throws: (any Error).self) {
            _ = try await transport.download(name: linkName)
        }
        #expect(try Data(contentsOf: outside) == badData)

        // 3. Directory masquerading as blob name is skipped in listBlobs and rejected in download/upload.
        let dirBlobName = "0003-dir_1.holmblob"
        try FileManager.default.createDirectory(at: dir.appendingPathComponent(dirBlobName), withIntermediateDirectories: true)
        let listedNames = try await transport.listBlobs().blobs.map(\.name)
        #expect(listedNames == ["0000-alias.holmblob", "0001-mac_1.holmblob"])
        await #expect(throws: (any Error).self) {
            _ = try await transport.download(name: dirBlobName)
        }
        await #expect(throws: (any Error).self) {
            _ = try await transport.upload(name: dirBlobName, data: goodData)
        }
    }

    @Test("Item 5 P2-3: Cocoa 257/513 triggers non-transient reauthorization, releases presenter, distinguishes transient, and keeps local paths working")
    @MainActor
    func testBookmarkAccessDeniedReleasesPresenter() async throws {
        let configStore = FlakySyncConfigStore()
        let secrets = FlakySecretStore()
        let engine = MockHolmSyncEngineClient()
        let transportRef = Mutex<CapturingTransport?>(nil)
        var opts = SyncCoordinatorOptions()
        opts.pollInterval = nil

        let factory = CapturingTransportFactory { _, events, _ in
            let t = CapturingTransport(events: events)
            transportRef.withLock { $0 = t }
            return t
        }
        let coord = SyncCoordinator(
            engine: engine,
            keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x88, count: 32)),
            secretStore: secrets,
            configStore: configStore,
            transportFactory: factory,
            deviceId: "mac-perm",
            options: opts
        )
        _ = try coord.generateNewIdentity()
        try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: Data("bm-ok".utf8), displayName: "Shared")), credentials: .none)
        await coord.waitForIdle()

        let active = try #require(transportRef.withLock { $0 })
        #expect(active.isObserving)

        // Transient error retries and does NOT claim bookmark revocation.
        active.setListError(SyncTransportError.folderUnavailable("iCloud busy"))
        await coord.syncNow()
        if case .retrying = coord.phase {} else {
            Issue.record("Expected retrying phase for transient error, got \(coord.phase)")
        }
        #expect(!coord.needsFolderReauthorization)

        // Cocoa 257 stops retrying, marks needsFolderReauthorization, and releases presenter.
        active.setListError(NSError(domain: NSCocoaErrorDomain, code: NSFileReadNoPermissionError, userInfo: [NSLocalizedDescriptionKey: "Read denied"]))
        await coord.syncNow()
        #expect(coord.needsFolderReauthorization)
        #expect(!active.isObserving)

        // Re-authorize recovers, then Cocoa 513 also triggers reauthorization + presenter release.
        try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: Data("bm-reauth".utf8), displayName: "Shared")), credentials: .none)
        await coord.waitForIdle()
        #expect(!coord.needsFolderReauthorization)
        let active2 = try #require(transportRef.withLock { $0 })
        #expect(active2.isObserving)

        active2.setListError(NSError(domain: NSCocoaErrorDomain, code: NSFileWriteNoPermissionError, userInfo: [NSLocalizedDescriptionKey: "Write denied"]))
        await coord.syncNow()
        #expect(coord.needsFolderReauthorization)
        #expect(!active2.isObserving)
        coord.stop()

        // Local BookmarkFolderLocation error mapping distinguishes Cocoa 257/513.
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_reg_bm_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let localBm = try SystemBookmarkResolver.bookmarkForPickedFolder(root)
        let resolved = try BookmarkFolderLocation(bookmark: localBm).beginAccess()
        defer { resolved.release() }
        let raw257 = NSError(domain: NSCocoaErrorDomain, code: NSFileReadNoPermissionError)
        let mapped257 = FolderSyncTransport.mapIOError(raw257, isBookmarked: true, writing: false)
        if case let .bookmarkAccessDenied(code, detail)? = mapped257 as? SyncTransportError {
            #expect(code == 257)
            #expect(detail == raw257.localizedDescription)
        } else {
            Issue.record("Expected bookmarkAccessDenied(257), got \(mapped257)")
        }
    }

    @Test("Item 5 P2-4: Sync modal and file panel suppress Command-Return and Command-N across main, push, and form sheet")
    @MainActor
    func testShortcutSuppressionForSyncModalAndFilePanel() {
        #expect(HolmShortcutParser.parse("cmd+n") != nil)
        #expect(HolmShortcutParser.parse("cmd+enter") != nil)

        let coord = SyncCoordinator(
            engine: MockHolmSyncEngineClient(),
            keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x99, count: 32)),
            secretStore: FlakySecretStore(),
            configStore: InMemorySyncConfigStore(),
            transportFactory: CapturingTransportFactory { _, events, _ in CapturingTransport(events: events) },
            deviceId: "mac-keys"
        )

        #expect(!coord.isModalOrFilePanelPresented)

        let sheetToken = UUID()
        let settingsToken = UUID()
        let filePanelToken = UUID()

        // Overlapping Sheet + Settings window tokens never leak.
        coord.setSettingsSurfaceVisible(true, token: sheetToken)
        coord.setSettingsSurfaceVisible(true, token: settingsToken)
        #expect(coord.isModalOrFilePanelPresented)
        coord.setSettingsSurfaceVisible(false, token: sheetToken)
        #expect(coord.isModalOrFilePanelPresented)
        coord.setSettingsSurfaceVisible(false, token: settingsToken)
        #expect(!coord.isModalOrFilePanelPresented)

        // File panel alone suppresses shortcuts across main, push, and form sheet.
        coord.setFilePanelVisible(true, token: filePanelToken)
        #expect(coord.isModalOrFilePanelPresented)
        let overlaySuppressed = SyncShortcutSuppressionPolicy.shouldSuppressOverlayShortcuts(
            isShaperPreviewReady: false,
            isFormSheetPresented: false,
            isConfirmationPresented: false,
            isCommandPalettePresented: false,
            isModelSettingsPresented: false,
            isTimeMachinePresented: false,
            isJsonExportPresented: false,
            isShaperPresented: false,
            isSyncOverlayPresented: coord.isModalOrFilePanelPresented
        )
        #expect(overlaySuppressed)
        #expect(SyncShortcutSuppressionPolicy.shouldSuppressBaseShortcuts(isOverlaySuppressed: overlaySuppressed, hasPushedDestination: false))
        #expect(SyncShortcutSuppressionPolicy.shouldSuppressFormSheetShortcuts(
            isConfirmationPresented: false,
            isCommandPalettePresented: false,
            isModelSettingsPresented: false,
            isTimeMachinePresented: false,
            isJsonExportPresented: false,
            isSyncOverlayPresented: coord.isModalOrFilePanelPresented
        ))

        coord.setFilePanelVisible(false, token: filePanelToken)
        #expect(!coord.isModalOrFilePanelPresented)
    }
}
