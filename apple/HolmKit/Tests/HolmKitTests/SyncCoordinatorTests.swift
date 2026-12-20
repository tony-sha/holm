import Foundation
import Synchronization
import Testing
@testable import HolmKit

// MARK: - Deterministic test doubles

private final class StubSyncTransport: SyncTransport, @unchecked Sendable {
    let kindDescription = "Stub"

    struct State: Sendable {
        var remoteBlobs: [String: Data] = [:]
        var uploadedBlobs: [(String, Data)] = []
        var downloadCalls: [String] = []
        var listCalls: Int = 0
        var prepareCalls: Int = 0
        var prepareError: (any Error)?
        var listError: (any Error)?
        var uploadError: (any Error)?
        var latency: Duration?
    }

    private let state = Mutex(State())

    func withState<R>(_ body: (inout State) -> R) -> R { state.withLock { body(&$0) } }
    var snapshot: State { state.withLock { $0 } }

    func prepare() async throws {
        let (err, lat) = state.withLock { s -> ((any Error)?, Duration?) in
            s.prepareCalls += 1
            return (s.prepareError, s.latency)
        }
        if let lat { try await Task.sleep(for: lat) }
        if let err { throw err }
    }

    func listBlobs() async throws -> SyncListing {
        let (err, blobs, lat) = state.withLock { s -> ((any Error)?, [RemoteBlobDescriptor], Duration?) in
            s.listCalls += 1
            let list = s.remoteBlobs.keys.sorted().map { RemoteBlobDescriptor(name: $0, sizeBytes: Int64(s.remoteBlobs[$0]?.count ?? 0)) }
            return (s.listError, list, s.latency)
        }
        if let lat { try await Task.sleep(for: lat) }
        if let err { throw err }
        return SyncListing(blobs: blobs)
    }

    func download(name: String) async throws -> Data {
        let (data, lat) = state.withLock { s -> (Data?, Duration?) in
            s.downloadCalls.append(name)
            return (s.remoteBlobs[name], s.latency)
        }
        if let lat { try await Task.sleep(for: lat) }
        guard let data else { throw SyncTransportError.notFound(name) }
        return data
    }

    func upload(name: String, data: Data) async throws -> SyncUploadOutcome {
        let (err, outcome, lat) = state.withLock { s -> ((any Error)?, SyncUploadOutcome, Duration?) in
            if let err = s.uploadError { return (err, .created, s.latency) }
            s.uploadedBlobs.append((name, data))
            if let existing = s.remoteBlobs[name], existing.count == data.count {
                return (nil, .alreadyExisted, s.latency)
            }
            s.remoteBlobs[name] = data
            return (nil, .created, s.latency)
        }
        if let lat { try await Task.sleep(for: lat) }
        if let err { throw err }
        return outcome
    }
}

private final class StubTransportFactory: SyncTransportMaking, Sendable {
    private let handler: @Sendable (SyncBackendConfig, SyncTransportEvents, SyncBackendCredentials?) throws -> any SyncTransport

    init(handler: @escaping @Sendable (SyncBackendConfig, SyncTransportEvents, SyncBackendCredentials?) throws -> any SyncTransport) {
        self.handler = handler
    }

    func makeTransport(
        for config: SyncBackendConfig,
        events: SyncTransportEvents,
        credentials: SyncBackendCredentials?
    ) throws -> any SyncTransport {
        try handler(config, events, credentials)
    }
}

private final class TestSecretStore: SecretStore, Sendable {
    private let values = Mutex<[String: String]>([:])

    var allEntries: [String: String] { values.withLock { $0 } }

    func saveSecret(_ value: String, for account: String) throws {
        values.withLock { $0[account] = value }
    }

    func loadSecret(for account: String) throws -> String? {
        values.withLock { $0[account] }
    }

    func deleteSecret(for account: String) throws {
        values.withLock { _ = $0.removeValue(forKey: account) }
    }
}

private final class ControlledClock: @unchecked Sendable {
    private let lock = NSLock()
    private var current: Date

    init(_ start: Date = Date(timeIntervalSince1970: 1_700_000_000)) {
        self.current = start
    }

    var now: Date {
        lock.lock()
        defer { lock.unlock() }
        return current
    }

    func advance(by seconds: TimeInterval) {
        lock.lock()
        current = current.addingTimeInterval(seconds)
        lock.unlock()
    }
}

private final class ManualSyncScheduler: SyncScheduler, @unchecked Sendable {
    struct Waiter {
        let id: UUID
        let duration: Duration
        let continuation: CheckedContinuation<Void, any Error>
    }

    private let lock = NSLock()
    private var waiters: [Waiter] = []
    private var _sleeps: [Duration] = []

    var recordedSleeps: [Duration] {
        lock.lock()
        defer { lock.unlock() }
        return _sleeps
    }

    var pendingCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return waiters.count
    }

    func sleep(for duration: Duration) async throws {
        let id = UUID()
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, any Error>) in
                lock.lock()
                _sleeps.append(duration)
                if Task.isCancelled {
                    lock.unlock()
                    cont.resume(throwing: CancellationError())
                    return
                }
                waiters.append(Waiter(id: id, duration: duration, continuation: cont))
                lock.unlock()
            }
        } onCancel: {
            lock.lock()
            let idx = waiters.firstIndex { $0.id == id }
            let removed = idx.map { waiters.remove(at: $0) }
            lock.unlock()
            removed?.continuation.resume(throwing: CancellationError())
        }
    }

    func resumeNext() -> Bool {
        lock.lock()
        guard !waiters.isEmpty else {
            lock.unlock()
            return false
        }
        let next = waiters.removeFirst()
        lock.unlock()
        next.continuation.resume()
        return true
    }

    func resumeAll() {
        lock.lock()
        let current = waiters
        waiters.removeAll()
        lock.unlock()
        for waiter in current {
            waiter.continuation.resume()
        }
    }
}

private final class FakeBookmarkResolver: BookmarkResolving, @unchecked Sendable {
    enum Mode: Sendable {
        case valid(url: URL, isStale: Bool, refreshedData: Data)
        case broken
    }

    private let mode: Mutex<Mode>

    init(mode: Mode) {
        self.mode = Mutex(mode)
    }

    func setMode(_ newMode: Mode) {
        mode.withLock { $0 = newMode }
    }

    func resolve(_ bookmark: Data) throws -> (url: URL, isStale: Bool) {
        switch mode.withLock({ $0 }) {
        case let .valid(url, isStale, _):
            return (url, isStale)
        case .broken:
            throw NSError(domain: NSCocoaErrorDomain, code: 257, userInfo: [NSLocalizedDescriptionKey: "Bookmark revoked"])
        }
    }

    func makeBookmark(for url: URL) throws -> Data {
        switch mode.withLock({ $0 }) {
        case let .valid(_, _, refreshedData):
            return refreshedData
        case .broken:
            throw NSError(domain: NSCocoaErrorDomain, code: 257)
        }
    }
}

// MARK: - SyncCoordinator Tests

@Suite("SyncCoordinator Tests")
struct SyncCoordinatorTests {
    @MainActor
    private func makeCoordinator(
        engine: MockHolmSyncEngineClient = MockHolmSyncEngineClient(),
        transport: StubSyncTransport = StubSyncTransport(),
        secretStore: TestSecretStore = TestSecretStore(),
        configStore: any SyncConfigStore = InMemorySyncConfigStore(),
        scheduler: any SyncScheduler = ContinuousClockScheduler(),
        options: SyncCoordinatorOptions? = nil,
        clock: ControlledClock = ControlledClock()
    ) -> (SyncCoordinator, MockHolmSyncEngineClient, StubSyncTransport, TestSecretStore) {
        var opts = options ?? SyncCoordinatorOptions()
        if options == nil {
            opts.pollInterval = nil
        }
        let keyService = MockSyncKeyService(fixedKey: Data(repeating: 0xAB, count: 32))
        let factory = StubTransportFactory { _, _, _ in transport }
        let coordinator = SyncCoordinator(
            engine: engine,
            keyService: keyService,
            secretStore: secretStore,
            configStore: configStore,
            transportFactory: factory,
            deviceId: "mac-test1",
            scheduler: scheduler,
            options: opts,
            now: { clock.now }
        )
        return (coordinator, engine, transport, secretStore)
    }

    @Test("Debounces rapid local edits and enforces pushMaxWait ceiling")
    @MainActor
    func testPushDebounceAndMaxWait() async throws {
        let clock = ControlledClock()
        let scheduler = ManualSyncScheduler()
        var opts = SyncCoordinatorOptions()
        opts.pushDebounce = .seconds(2)
        opts.pushMaxWait = .seconds(5)
        opts.pollInterval = nil

        let (coord, engine, transport, _) = makeCoordinator(scheduler: scheduler, options: opts, clock: clock)
        _ = try coord.generateNewIdentity()
        try await coord.configureBackend(.webDAV(WebDAVSyncConfig(baseURL: "https://dav.example.com")), credentials: .webDAV(username: "u", password: "p"))
        await coord.waitForIdle()

        let pushesBefore = engine.snapshot.preparePushCalls
        engine.enqueuePendingBlob(EncryptedDeltaBlob(fileName: "0001-mac-test1.holmblob", bytes: Data("delta".utf8), opIds: ["op_1"]))

        // Continuous local changes at t=0, t=1.5, t=3.0, t=4.5
        coord.notifyLocalChange()
        for _ in 0..<20 where scheduler.pendingCount == 0 { await Task.yield() }
        clock.advance(by: 1.5)
        coord.notifyLocalChange()
        clock.advance(by: 1.5)
        coord.notifyLocalChange()
        clock.advance(by: 1.5)
        coord.notifyLocalChange() // elapsed=4.5s, remainingCap=0.5s (< 2s debounce!)
        // Superseded (cancelled) debounce tasks may record their full 2s sleep late, so wait for the
        // clamped sleep itself instead of relying on the order of `recordedSleeps`.
        func hasClampedSleep() -> Bool {
            scheduler.recordedSleeps.contains { $0.timeInterval <= 0.51 }
        }
        for _ in 0..<1000 where !hasClampedSleep() { await Task.yield() }

        // The final debounce must have been clamped to ~0.5s by pushMaxWait.
        #expect(hasClampedSleep())

        // Fire the debounced push sleep
        while scheduler.pendingCount > 0 {
            _ = scheduler.resumeNext()
            await Task.yield()
        }
        await coord.waitForIdle()

        #expect(engine.snapshot.preparePushCalls == pushesBefore + 1)
        #expect(engine.snapshot.pushedOpIds == ["op_1"])
        #expect(transport.snapshot.uploadedBlobs.map(\.0) == ["0001-mac-test1.holmblob"])
        coord.stop()
        _ = (engine, transport)
    }

    @Test("Concurrent syncNow, notifyLocalChange, and handleAppBecameActive serialize strictly (maxInFlight == 1)")
    @MainActor
    func testSingleFlightConcurrencySerialization() async throws {
        let engine = MockHolmSyncEngineClient()
        engine.withState { $0.latency = .milliseconds(15) }
        engine.enqueuePendingBlob(EncryptedDeltaBlob(fileName: "0010-mac-test1.holmblob", bytes: Data("x".utf8), opIds: ["op_a"]))

        let transport = StubSyncTransport()
        transport.withState {
            $0.latency = .milliseconds(15)
            $0.remoteBlobs["0005-ios-other.holmblob"] = Data("r".utf8)
        }

        var opts = SyncCoordinatorOptions()
        opts.pushDebounce = .milliseconds(5)
        opts.pullDebounce = .milliseconds(5)
        opts.pollInterval = nil

        let (coord, _, _, _) = makeCoordinator(engine: engine, transport: transport, options: opts)
        _ = try coord.generateNewIdentity()
        try await coord.configureBackend(.webDAV(WebDAVSyncConfig(baseURL: "https://dav.example.com")), credentials: .webDAV(username: "u", password: "p"))

        let t1 = Task { @MainActor in await coord.syncNow() }
        let t2 = Task { @MainActor in coord.handleAppBecameActive() }
        let t3 = Task { @MainActor in coord.notifyLocalChange() }
        let t4 = Task { @MainActor in coord.notifyRemoteChange() }
        let t5 = Task { @MainActor in await coord.syncNow() }
        await t1.value
        _ = await t2.value
        _ = await t3.value
        _ = await t4.value
        await t5.value
        await coord.waitForIdle()

        #expect(engine.snapshot.maxInFlight == 1)
        #expect(engine.snapshot.pushedOpIds == ["op_a"])
        #expect(engine.snapshot.ingestCalls.flatMap { $0 }.map(\.name) == ["0005-ios-other.holmblob"])
        coord.stop()
    }

    @Test("Transient failure backs off and recovers; non-transient unauthorized stops immediately")
    @MainActor
    func testErrorBackoffAndRecovery() async throws {
        let scheduler = ManualSyncScheduler()
        var opts = SyncCoordinatorOptions()
        opts.backoffBase = .seconds(2)
        opts.backoffMax = .seconds(16)
        opts.maxRetryAttempts = 3
        opts.pollInterval = nil

        let transport = StubSyncTransport()
        transport.withState { $0.listError = SyncTransportError.network("offline") }

        let (coord, _, _, _) = makeCoordinator(transport: transport, scheduler: scheduler, options: opts)
        _ = try coord.generateNewIdentity()
        try await coord.configureBackend(.webDAV(WebDAVSyncConfig(baseURL: "https://dav.example.com")), credentials: .webDAV(username: "u", password: "p"))
        await coord.waitForIdle()

        guard case let .retrying(attempt, failure) = coord.phase else {
            Issue.record("Expected retrying phase, got \(coord.phase)")
            return
        }
        #expect(attempt == 1)
        #expect(failure.isTransient)

        // Recover network and fire scheduled retry
        transport.withState { $0.listError = nil }
        for _ in 0..<20 where scheduler.pendingCount == 0 {
            await Task.yield()
        }
        #expect(scheduler.resumeNext())
        for _ in 0..<20 where coord.phase != .idle {
            await Task.yield()
            await coord.waitForIdle()
        }
        #expect(coord.phase == .idle)

        // Non-transient 401 fails immediately without scheduling retry
        transport.withState { $0.listError = SyncTransportError.unauthorized("bad token") }
        await coord.syncNow()
        guard case let .failed(authFail) = coord.phase else {
            Issue.record("Expected failed phase, got \(coord.phase)")
            return
        }
        #expect(authFail.kind == .unauthorized)
        #expect(authFail.needsUserAction)
        #expect(scheduler.pendingCount == 0)
        coord.stop()
    }

    @Test("Ledger records CorruptPayload as quarantined, skips KeyMismatch so key fix retries, and rescanAllRemoteBlobs clears")
    @MainActor
    func testLedgerQuarantineAndKeyMismatchRetry() async throws {
        let engine = MockHolmSyncEngineClient()
        let transport = StubSyncTransport()
        transport.withState {
            $0.remoteBlobs["0001-ios-1.holmblob"] = Data("wrong-key".utf8)
            $0.remoteBlobs["0002-ios-1.holmblob"] = Data("corrupt-zip".utf8)
            $0.remoteBlobs["0003-ios-1.holmblob"] = Data("good-blob".utf8)
        }
        engine.withState {
            $0.reportProvider = { blobs in
                var failures: [SyncBlobFailure] = []
                for b in blobs {
                    if b.name == "0001-ios-1.holmblob" {
                        failures.append(SyncBlobFailure(blobName: b.name, kind: .keyFingerprintMismatch, message: "wrong key"))
                    } else if b.name == "0002-ios-1.holmblob" {
                        failures.append(SyncBlobFailure(blobName: b.name, kind: .corruptPayload, message: "zip bomb"))
                    }
                }
                return SyncApplyReport(appliedOpsCount: 1, blobFailures: failures)
            }
        }

        let (coord, _, _, _) = makeCoordinator(engine: engine, transport: transport)
        _ = try coord.generateNewIdentity()
        try await coord.configureBackend(.webDAV(WebDAVSyncConfig(baseURL: "https://dav.example.com")), credentials: .webDAV(username: "u", password: "p"))
        await coord.waitForIdle()

        // 0002 -> corruptQuarantined, 0003 -> ingested, 0001 -> NOT recorded in ledger!
        let ledger = engine.snapshot.downloadedLedger
        #expect(ledger["0003-ios-1.holmblob"]?.status == .ingested)
        #expect(ledger["0002-ios-1.holmblob"]?.status == .corruptQuarantined)
        #expect(ledger["0001-ios-1.holmblob"] == nil)
        #expect(coord.keyMismatchBlobCount == 1)
        #expect(coord.corruptBlobCount == 1)
        #expect(coord.hasAlerts)

        // Next syncNow skips 0002 and 0003, only retries 0001
        transport.withState { $0.downloadCalls.removeAll() }
        await coord.syncNow()
        #expect(transport.snapshot.downloadCalls == ["0001-ios-1.holmblob"])

        // Rescan forces re-download of all blobs including quarantined 0002
        engine.withState { $0.reportProvider = { blobs in SyncApplyReport(appliedOpsCount: UInt64(blobs.count)) } }
        transport.withState { $0.downloadCalls.removeAll() }
        await coord.rescanAllRemoteBlobs()
        #expect(transport.snapshot.downloadCalls.sorted() == ["0001-ios-1.holmblob", "0002-ios-1.holmblob", "0003-ios-1.holmblob"])
        #expect(coord.keyMismatchBlobCount == 0)
        #expect(coord.corruptBlobCount == 0)
        coord.stop()
    }

    @Test("Fork, quarantine, and schema conflict alerts populate and resolve cleanly")
    @MainActor
    func testForkAndQuarantineAlertState() async throws {
        let engine = MockHolmSyncEngineClient()
        let forkBranch = RevisionBranchInfo(
            branchRevId: "rev_fork_2b",
            islandId: "caffeine_tracker",
            baseRevId: "rev_1",
            hlcTs: "0001-ios",
            deviceId: "ios-1",
            summary: "离线新增备注字段",
            status: .activeFork,
            detectedAtMs: 2000
        )
        let quarantinedBranch = RevisionBranchInfo(
            branchRevId: "rev_bad_3",
            islandId: "caffeine_tracker",
            baseRevId: "rev_1",
            hlcTs: "0002-ios",
            deviceId: "ios-1",
            summary: "不兼容枚举变更",
            status: .quarantined,
            diagnosticJson: #"[{"gate":"Gate 3","path":"$.fields[0]","errorCode":"ENUM_INCOMPATIBLE","message":"旧记录含已删枚举值"}]"#,
            detectedAtMs: 3000
        )
        engine.setBranches([forkBranch, quarantinedBranch], islandId: "caffeine_tracker")
        engine.withState {
            $0.reportProvider = { _ in
                SyncApplyReport(
                    appliedOpsCount: 2,
                    affectedIslandIds: ["caffeine_tracker"],
                    quarantinedRevIds: ["rev_bad_3"],
                    newForkBranchRevIds: ["rev_fork_2b"],
                    schemaRecordConflicts: [
                        SchemaRecordConflict(
                            islandId: "caffeine_tracker",
                            entity: "intake",
                            fieldName: "brew_method",
                            code: "UNKNOWN_ENUM",
                            hint: "请在 Shaper 补回旧选项"
                        ),
                    ]
                )
            }
        }

        let transport = StubSyncTransport()
        transport.withState { $0.remoteBlobs["0001-ios-1.holmblob"] = Data("blob".utf8) }

        let (coord, _, _, _) = makeCoordinator(engine: engine, transport: transport)
        _ = try coord.generateNewIdentity()
        try await coord.configureBackend(.webDAV(WebDAVSyncConfig(baseURL: "https://dav.example.com")), credentials: .webDAV(username: "u", password: "p"))
        await coord.waitForIdle()

        #expect(coord.hasAlerts)
        #expect(coord.forks(for: "caffeine_tracker").map(\.branchRevId) == ["rev_fork_2b"])
        #expect(coord.quarantined(for: "caffeine_tracker").map(\.branchRevId) == ["rev_bad_3"])
        #expect(coord.schemaConflicts.count == 1)

        try await coord.resolveFork(forkBranch)
        #expect(engine.snapshot.resolvedBranchRevIds == ["rev_fork_2b"])
        #expect(coord.forks(for: "caffeine_tracker").isEmpty)

        coord.dismissSchemaConflicts()
        #expect(coord.schemaConflicts.isEmpty)
        coord.stop()
    }

    @Test("Bookmark stale refresh persists new bookmark without re-baselining; invalid bookmark enters recovery state")
    @MainActor
    func testBookmarkStaleRefreshAndInvalidRecovery() async throws {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-bookmark-test-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let oldBookmark = Data("old-bookmark".utf8)
        let refreshedBookmark = Data("refreshed-bookmark".utf8)
        let resolver = FakeBookmarkResolver(mode: .valid(url: tempDir, isStale: true, refreshedData: refreshedBookmark))

        let configStore = InMemorySyncConfigStore()
        let secrets = TestSecretStore()
        let engine = MockHolmSyncEngineClient()
        let factory = DefaultSyncTransportFactory(secretStore: secrets, bookmarkResolver: resolver)
        var opts = SyncCoordinatorOptions()
        opts.pollInterval = nil

        let coord = SyncCoordinator(
            engine: engine,
            keyService: MockSyncKeyService(fixedKey: Data(repeating: 0x33, count: 32)),
            secretStore: secrets,
            configStore: configStore,
            transportFactory: factory,
            deviceId: "mac-bm",
            options: opts
        )

        _ = try coord.generateNewIdentity()
        try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: oldBookmark, displayName: "HolmSync")), credentials: .none)
        await coord.waitForIdle()
        // Allow @MainActor bookmarkRefreshed callback Task to run.
        await Task.yield()

        #expect(coord.phase == .idle)
        if case let .folder(saved)? = try configStore.load() {
            #expect(saved.bookmark == refreshedBookmark)
        } else {
            Issue.record("Expected refreshed folder bookmark saved")
        }
        #expect(engine.snapshot.baselineCalls == 0)

        // Revoke bookmark -> next sync enters .failed(.bookmarkInvalid) with needsFolderReauthorization == true
        resolver.setMode(.broken)
        await coord.syncNow()

        #expect(coord.needsFolderReauthorization)
        guard case let .failed(fail) = coord.phase else {
            Issue.record("Expected failed phase, got \(coord.phase)")
            return
        }
        #expect(fail.kind == .bookmarkInvalid)
        #expect(fail.needsUserAction)

        // Re-pick valid bookmark -> recovers cleanly
        let recoveredBookmark = Data("recovered-bookmark".utf8)
        resolver.setMode(.valid(url: tempDir, isStale: false, refreshedData: recoveredBookmark))
        try await coord.configureBackend(.folder(FolderSyncConfig(bookmark: recoveredBookmark, displayName: "HolmSync")), credentials: .none)
        await coord.waitForIdle()

        #expect(coord.phase == .idle)
        #expect(!coord.needsFolderReauthorization)
        coord.stop()
    }

    @Test("Credentials and masterKey never touch FileSyncConfigStore JSON; testConnection stays ephemeral; backend switch re-baselines")
    @MainActor
    func testCredentialsNeverPersistedInPlaintextConfigAndBackendSwitchRebaselines() async throws {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-config-test-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let configURL = tempDir.appendingPathComponent("sync-config.json")
        let configStore = FileSyncConfigStore(fileURL: configURL)
        let secrets = TestSecretStore()
        let engine = MockHolmSyncEngineClient()
        let transport = StubSyncTransport()

        let (coord, _, _, _) = makeCoordinator(engine: engine, transport: transport, secretStore: secrets, configStore: configStore)
        let keyBundle = try coord.generateNewIdentity()

        // testConnection must not write trial credentials to SecretStore or FileSyncConfigStore
        let trialCreds = SyncBackendCredentials.s3(
            accessKeyId: "TRIAL_KEY_ID",
            secretAccessKey: "TRIAL_SUPER_SECRET",
            sessionToken: "TRIAL_SESSION_TOKEN"
        )
        let probe = await coord.testConnection(
            .s3(S3SyncConfig(endpoint: "https://r2.example.com", bucket: "b")),
            credentials: trialCreds
        )
        if case .failure = probe { Issue.record("Expected testConnection success") }
        #expect(secrets.allEntries[SyncSecretAccounts.s3AccessKeyId] == nil)
        #expect(!FileManager.default.fileExists(atPath: configURL.path))

        // Configure WebDAV with real credentials
        let davCreds = SyncBackendCredentials.webDAV(username: "alice-secret-user", password: "dav-super-password-123")
        try await coord.configureBackend(
            .webDAV(WebDAVSyncConfig(baseURL: "https://dav.example.com", remotePath: "holm/sync")),
            credentials: davCreds
        )
        await coord.waitForIdle()

        // Inspect raw config JSON on disk: zero credentials, zero masterKey, zero mnemonic
        let rawConfigText = try String(contentsOf: configURL, encoding: .utf8)
        #expect(!rawConfigText.contains("alice-secret-user"))
        #expect(!rawConfigText.contains("dav-super-password-123"))
        #expect(!rawConfigText.contains(keyBundle.recoveryCode))
        #expect(!rawConfigText.contains(keyBundle.masterKey.base64EncodedString()))
        #expect(secrets.allEntries[SyncSecretAccounts.webDAVPassword] == "dav-super-password-123")

        // Switch backend to S3/R2 -> must trigger P1-9 baseline synthesis and wipe old WebDAV creds
        let s3Creds = SyncBackendCredentials.s3(
            accessKeyId: "PROD_ACCESS_KEY",
            secretAccessKey: "PROD_SECRET_KEY_XYZ",
            sessionToken: nil
        )
        try await coord.configureBackend(
            .s3(S3SyncConfig(endpoint: "https://r2.example.com", region: "auto", bucket: "holm-r2")),
            credentials: s3Creds
        )
        await coord.waitForIdle()

        #expect(engine.snapshot.baselineCalls == 1)
        #expect(secrets.allEntries[SyncSecretAccounts.webDAVPassword] == nil)
        #expect(secrets.allEntries[SyncSecretAccounts.s3SecretAccessKey] == "PROD_SECRET_KEY_XYZ")

        let rawConfigAfter = try String(contentsOf: configURL, encoding: .utf8)
        #expect(!rawConfigAfter.contains("PROD_ACCESS_KEY"))
        #expect(!rawConfigAfter.contains("PROD_SECRET_KEY_XYZ"))

        await coord.resetIdentity()
        #expect(!coord.hasKey)
        #expect(secrets.allEntries[SyncSecretAccounts.masterKey] == nil)
        #expect(secrets.allEntries[SyncSecretAccounts.s3SecretAccessKey] == nil)
    }
}
