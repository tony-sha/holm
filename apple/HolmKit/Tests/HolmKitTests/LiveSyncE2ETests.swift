import Foundation
import Testing
@testable import HolmKit

private actor ScriptedLlmClient: LlmCompleting {
    private var responses: [String]

    init(responses: [String]) {
        self.responses = responses
    }

    func complete(system: String, user: String) async throws -> String {
        responses.isEmpty ? "{}" : responses.removeFirst()
    }
}

/// Always hands out a `FolderSyncTransport` over one shared directory (a stand-in for iCloud Drive / Syncthing).
private struct SharedFolderTransportFactory: SyncTransportMaking {
    let directory: URL

    func makeTransport(
        for config: SyncBackendConfig,
        events: SyncTransportEvents,
        credentials: SyncBackendCredentials?
    ) throws -> any SyncTransport {
        FolderSyncTransport(location: StaticFolderLocation(url: directory))
    }
}

/// One simulated install: its own SQLite file + `LiveHolmEngineClient` (real Rust core) + `SyncCoordinator`.
@MainActor
private struct SimulatedDevice {
    let deviceId: String
    let client: LiveHolmEngineClient
    let service: HolmEngineService
    let coordinator: SyncCoordinator

    nonisolated static let nowMs: Int64 = 1_800_000_000_000
    nonisolated static let tzOffsetSecs: Int32 = 8 * 3600

    init(deviceId: String, rootDir: URL, sharedFolder: URL) async throws {
        self.deviceId = deviceId
        let dbPath = rootDir.appendingPathComponent("\(deviceId).sqlite").path
        let client = try LiveHolmEngineClient(
            dbPath: dbPath,
            deviceId: deviceId,
            nowMsProvider: { Self.nowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        // Like the real app: every install seeds the same deterministic bundled islands before syncing.
        _ = try await client.installBundledSeedsIfEmpty()
        self.client = client
        self.service = HolmEngineService(client: client)

        var options = SyncCoordinatorOptions()
        options.pollInterval = nil
        self.coordinator = SyncCoordinator(
            engine: client,
            keyService: LiveSyncKeyService(),
            secretStore: EphemeralSecretStore(),
            configStore: InMemorySyncConfigStore(),
            transportFactory: SharedFolderTransportFactory(directory: sharedFolder),
            deviceId: deviceId,
            options: options
        )
    }

    func connect() async throws {
        let config = SyncBackendConfig.folder(FolderSyncConfig(bookmark: Data(), displayName: "E2E Shared Folder"))
        try await coordinator.configureBackend(config, credentials: .none)
        await coordinator.waitForIdle()
    }

    func sync() async {
        await coordinator.syncNow()
        await coordinator.waitForIdle()
    }

    func addCaffeineEntry(_ drink: String, mg: Double = 100) async throws {
        let outcome = try await service.executeAction(
            islandId: "caffeine_tracker",
            actionId: "create_entry",
            formDraft: [
                "drink": .text(drink),
                "mg": .float(mg),
                "size_ml": .float(250),
                "taken_at": .timestampMs(Self.nowMs),
                "note": .text("e2e"),
            ],
            viewId: "home",
            nowMs: Self.nowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(outcome.succeeded)
        #expect(outcome.mutated)
    }

    func entryTitles() async throws -> [String] {
        let arena = try await service.loadIslandSnapshot(
            islandId: "caffeine_tracker",
            viewId: "home",
            nowMs: Self.nowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        return arena.nodes.filter { $0.irNodeId == "row_today_entry" }.compactMap { node in
            if case let .recordRow(props) = node.kind { props.title } else { nil }
        }.sorted()
    }

    func headRevId() async throws -> String? {
        try await service.listIslands().first { $0.islandId == "caffeine_tracker" }?.headRevId
    }

    /// Commits a Shaper patch (real Rust step loop with a scripted LLM) -> a new local revision.
    func shapeCardTone(_ tone: String) async throws {
        let patch = """
        {"kind":"patch","summary":"tone-\(tone)","ops":[{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"tone":"\(tone)"}}]}
        """
        let shaper = ShaperCoordinator(engine: service, llmClient: ScriptedLlmClient(responses: [patch]))
        let task = shaper.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "set tone \(tone)"
        )
        await task.value
        guard case .preview = shaper.phase else {
            Issue.record("Expected Shaper preview, got \(shaper.phase)")
            return
        }
        _ = try await shaper.applyPreview()
    }
}

@Suite("Live Sync E2E: Swift <-> Rust <-> SQLite, two devices over FolderSyncTransport")
@MainActor
struct LiveSyncE2ETests {
    private func makeDirs() throws -> (root: URL, shared: URL) {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_sync_e2e_\(UUID().uuidString)", isDirectory: true)
        let shared = root.appendingPathComponent("shared", isDirectory: true)
        try FileManager.default.createDirectory(at: shared, withIntermediateDirectories: true)
        return (root, shared)
    }

    private func blobFiles(in directory: URL) throws -> [URL] {
        try FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == SyncBlobName.fileExtension }
    }

    @Test("LiveSyncKeyService round-trips identity, recovery code, pairing URI and key description")
    func keyServiceRoundTrip() throws {
        let service = LiveSyncKeyService()
        let bundle = try service.generateIdentity()
        #expect(bundle.masterKey.count == 32)
        #expect(bundle.mnemonic?.split(separator: " ").count == 12)
        #expect(bundle.recoveryCode.hasPrefix("HLMK1-"))
        #expect(bundle.pairingURI.hasPrefix("holm://pair/v1?k="))

        let fromMnemonic = try service.importKeyMaterial(try #require(bundle.mnemonic))
        let fromCode = try service.importKeyMaterial(bundle.recoveryCode)
        let fromURI = try service.importKeyMaterial(bundle.pairingURI)
        for imported in [fromMnemonic, fromCode, fromURI] {
            #expect(imported.masterKey == bundle.masterKey)
            #expect(imported.keyFingerprintHex == bundle.keyFingerprintHex)
        }
        #expect(fromCode.mnemonic == nil)

        let described = try service.describeMasterKey(bundle.masterKey)
        #expect(described.recoveryCode == bundle.recoveryCode)

        #expect(throws: SyncKeyError.self) { try service.importKeyMaterial("not a key") }
        #expect(throws: SyncKeyError.self) { try service.describeMasterKey(Data(repeating: 1, count: 7)) }
    }

    @Test("Persistent device id: engine is bound to it, validates it, and the DB reopens")
    func openWithDeviceId() async throws {
        let (root, shared) = try makeDirs()
        defer { try? FileManager.default.removeItem(at: root) }
        let dbPath = root.appendingPathComponent("persist.sqlite").path

        do {
            let client = try LiveHolmEngineClient(dbPath: dbPath, deviceId: "mac-persist01")
            _ = try await client.installBundledSeedsIfEmpty()
            #expect(try await client.syncPendingPushCount() > 0)
        }
        let reopened = try LiveHolmEngineClient(dbPath: dbPath, deviceId: "mac-persist01")
        #expect(try await reopened.listIslands().count == 3)

        #expect(throws: HolmEngineError.self) {
            _ = try LiveHolmEngineClient(dbPath: dbPath, deviceId: "bad id/with*chars")
        }
        _ = shared
    }

    @Test("Two devices: E2EE push/pull roundtrip, bidirectional merge, ciphertext at rest, idempotent re-pull")
    func twoDeviceRoundTrip() async throws {
        let (root, shared) = try makeDirs()
        defer { try? FileManager.default.removeItem(at: root) }

        let deviceA = try await SimulatedDevice(deviceId: "mac-aaaaaaaa", rootDir: root, sharedFolder: shared)
        let deviceB = try await SimulatedDevice(deviceId: "ios-bbbbbbbb", rootDir: root, sharedFolder: shared)

        // Pair: A generates the identity; B imports A's HLMK1 recovery code.
        let identity = try deviceA.coordinator.generateNewIdentity()
        _ = try deviceB.coordinator.importKey(identity.recoveryCode)
        #expect(deviceA.coordinator.keyFingerprintHex == deviceB.coordinator.keyFingerprintHex)

        try await deviceA.addCaffeineEntry("A-Latte-Secret", mg: 120)
        #expect(try await deviceA.client.syncPendingPushCount() > 0)

        try await deviceA.connect()
        try await deviceB.connect()
        await deviceA.sync()
        await deviceB.sync()
        // Wait for any background auto-sync pull triggered while the sibling device synced.
        await deviceA.coordinator.waitForIdle()
        await deviceB.coordinator.waitForIdle()

        #expect(deviceA.coordinator.phase == .idle)
        #expect(deviceB.coordinator.phase == .idle)
        #expect(try await deviceA.client.syncPendingPushCount() == 0)

        // Ciphertext at rest: blobs exist, are named {hlc}-{device}.holmblob, and leak no plaintext.
        let blobs = try blobFiles(in: shared)
        #expect(!blobs.isEmpty)
        #expect(blobs.contains { $0.lastPathComponent.hasSuffix("-mac-aaaaaaaa.holmblob") })
        for blob in blobs {
            let bytes = try Data(contentsOf: blob)
            #expect(bytes.range(of: Data("A-Latte-Secret".utf8)) == nil)
            #expect(bytes.range(of: Data("caffeine_tracker".utf8)) == nil)
        }

        // B sees A's record (real SQLite + Rust ingest), and its own HEAD matches A's.
        #expect(try await deviceB.entryTitles() == ["A-Latte-Secret"])
        #expect(try await deviceA.headRevId() == deviceB.headRevId())
        #expect(deviceB.coordinator.lastReport != nil)

        // Reverse direction: B writes, A pulls; both converge on the two records.
        try await deviceB.addCaffeineEntry("B-Mocha", mg: 90)
        await deviceB.sync()
        await deviceA.sync()
        #expect(try await deviceA.entryTitles() == ["A-Latte-Secret", "B-Mocha"])
        #expect(try await deviceB.entryTitles() == ["A-Latte-Secret", "B-Mocha"])

        // Idempotent: re-pulling with an unchanged remote applies nothing new.
        await deviceA.coordinator.rescanAllRemoteBlobs()
        #expect(try await deviceA.entryTitles() == ["A-Latte-Secret", "B-Mocha"])
        #expect(deviceA.coordinator.lastReport?.appliedOpsCount == 0)
        #expect(deviceA.coordinator.forkBranches.isEmpty)
    }

    @Test("Two devices: concurrent Shaper edits fork the Revision DAG, then the fork is resolved")
    func concurrentShaperEditsFork() async throws {
        let (root, shared) = try makeDirs()
        defer { try? FileManager.default.removeItem(at: root) }

        let deviceA = try await SimulatedDevice(deviceId: "mac-aaaaaaaa", rootDir: root, sharedFolder: shared)
        let deviceB = try await SimulatedDevice(deviceId: "ios-bbbbbbbb", rootDir: root, sharedFolder: shared)
        let identity = try deviceA.coordinator.generateNewIdentity()
        _ = try deviceB.coordinator.importKey(identity.recoveryCode)
        try await deviceA.connect()
        try await deviceB.connect()
        await deviceA.sync()
        await deviceB.sync()
        let baseHead = try await deviceA.headRevId()
        #expect(baseHead != nil)
        #expect(try await deviceB.headRevId() == baseHead)

        // Offline-concurrent edits to the same island from the same base revision.
        try await deviceA.shapeCardTone("warning")
        try await deviceB.shapeCardTone("positive")
        #expect(try await deviceA.headRevId() != baseHead)
        #expect(try await deviceB.headRevId() != baseHead)

        // Cross-sync: at least one side must detect the divergence as an active fork.
        await deviceA.sync()
        await deviceB.sync()
        await deviceA.sync()
        let forks = deviceA.coordinator.forkBranches + deviceB.coordinator.forkBranches
        #expect(!forks.isEmpty)
        #expect(forks.allSatisfy { $0.islandId == "caffeine_tracker" && $0.status == .activeFork })
        #expect(deviceA.coordinator.hasAlerts || deviceB.coordinator.hasAlerts)

        // Both devices converge on the same deterministic HEAD (HLC last-writer-wins).
        #expect(try await deviceA.headRevId() == deviceB.headRevId())

        // Resolution: marking the fork resolved clears the alert on that device and persists in SQLite.
        for device in [deviceA, deviceB] where !device.coordinator.forkBranches.isEmpty {
            let branch = try #require(device.coordinator.forkBranches.first)
            try await device.coordinator.resolveFork(branch)
            #expect(device.coordinator.forks(for: "caffeine_tracker").isEmpty)
            let persisted = try await device.client.syncListRevisionBranches(islandId: "caffeine_tracker")
            #expect(persisted.first { $0.branchRevId == branch.branchRevId }?.status == .resolved)
        }
    }

    @Test("A device with a different master key cannot read the data (key mismatch, nothing applied)")
    func wrongKeyCannotRead() async throws {
        let (root, shared) = try makeDirs()
        defer { try? FileManager.default.removeItem(at: root) }

        let deviceA = try await SimulatedDevice(deviceId: "mac-aaaaaaaa", rootDir: root, sharedFolder: shared)
        let stranger = try await SimulatedDevice(deviceId: "ios-cccccccc", rootDir: root, sharedFolder: shared)
        _ = try deviceA.coordinator.generateNewIdentity()
        _ = try stranger.coordinator.generateNewIdentity()
        try await deviceA.addCaffeineEntry("Private-Latte")
        try await deviceA.connect()
        try await stranger.connect()
        await deviceA.sync()
        await stranger.sync()

        #expect(stranger.coordinator.keyMismatchBlobCount > 0)
        #expect(try await stranger.entryTitles().isEmpty)
    }
}
