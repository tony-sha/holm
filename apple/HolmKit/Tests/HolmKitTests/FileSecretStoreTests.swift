import Darwin
import Foundation
import Synchronization
import Testing
@testable import HolmKit

private struct StubSigningStatusProvider: SigningStatusProvider {
    let mode: CodeSigningMode

    func currentSigningMode() -> CodeSigningMode {
        mode
    }
}

private final class SpySecretStore: SecretStore, Sendable {
    struct CallLog: Sendable {
        var saves: [(String, String)] = []
        var loads: [String] = []
        var deletes: [String] = []
        var storage: [String: String] = [:]
    }

    private let state = Mutex(CallLog())

    var callCount: Int {
        state.withLock { $0.saves.count + $0.loads.count + $0.deletes.count }
    }

    func saveSecret(_ value: String, for account: String) throws {
        state.withLock {
            $0.saves.append((account, value))
            $0.storage[account] = value
        }
    }

    func loadSecret(for account: String) throws -> String? {
        state.withLock {
            $0.loads.append(account)
            return $0.storage[account]
        }
    }

    func deleteSecret(for account: String) throws {
        state.withLock {
            $0.deletes.append(account)
            _ = $0.storage.removeValue(forKey: account)
        }
    }
}

@Suite("FileSecretStore & PlatformSecretStore Tests")
struct FileSecretStoreTests {
    private func makeTempDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-file-secret-tests-\(UUID().uuidString)", isDirectory: true)
        return dir
    }

    private func posixMode(of path: String) throws -> mode_t {
        var st = stat()
        let rc = stat(path, &st)
        #expect(rc == 0)
        return st.st_mode & 0o777
    }

    @Test("Enforces 0o700 directory and 0o600 file permissions on write and tightens 0o644 on read")
    func testPermissionsAndAutoTighten() throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let store = FileSecretStore(baseDirectory: tempDir)
        try store.saveSecret("sk-secret-alpha", for: "holm.profile.alpha")

        #expect(try posixMode(of: tempDir.path) == 0o700)
        #expect(try posixMode(of: store.fileURL.path) == 0o600)
        #expect(try store.loadSecret(for: "holm.profile.alpha") == "sk-secret-alpha")

        // Simulate external permission drift to 0o644 and verify read auto-tightens back to 0o600.
        let chmodResult = Darwin.chmod(store.fileURL.path, S_IRUSR | S_IWUSR | S_IRGRP | S_IROTH)
        #expect(chmodResult == 0)
        #expect(try posixMode(of: store.fileURL.path) == 0o644)

        let loaded = try store.loadSecret(for: "holm.profile.alpha")
        #expect(loaded == "sk-secret-alpha")
        #expect(try posixMode(of: store.fileURL.path) == 0o600)

        try store.deleteSecret(for: "holm.profile.alpha")
        #expect(try store.loadSecret(for: "holm.profile.alpha") == nil)
        #expect(try posixMode(of: store.fileURL.path) == 0o600)
    }

    @Test("Concurrent reads and writes remain race-free under Swift 6 Mutex")
    func testConcurrentReadWriteSafety() async throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let store = FileSecretStore(baseDirectory: tempDir)

        try await withThrowingTaskGroup(of: Void.self) { group in
            for idx in 0..<24 {
                group.addTask {
                    let account = "holm.profile.\(idx)"
                    let secret = "sk-concurrent-\(idx)"
                    try store.saveSecret(secret, for: account)
                    let readBack = try store.loadSecret(for: account)
                    #expect(readBack == secret)
                }
            }
            try await group.waitForAll()
        }

        for idx in 0..<24 {
            #expect(try store.loadSecret(for: "holm.profile.\(idx)") == "sk-concurrent-\(idx)")
        }
        #expect(try posixMode(of: store.fileURL.path) == 0o600)
    }

    @Test("PlatformSecretStore routes adHocOrUnsigned to FileSecretStore with zero Keychain calls")
    func testPlatformRoutingAdHoc() throws {
        let tempDir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let keychainSpy = SpySecretStore()
        let fileStore = FileSecretStore(baseDirectory: tempDir)

        let platformStore = PlatformSecretStore(
            signingStatusProvider: StubSigningStatusProvider(mode: .adHocOrUnsigned),
            keychainBackend: keychainSpy,
            fileBackend: fileStore
        )

        #expect(platformStore.backendKind == .file)
        try platformStore.saveSecret("sk-ant-123456", for: "acct.1")
        #expect(try platformStore.loadSecret(for: "acct.1") == "sk-ant-123456")
        try platformStore.deleteSecret(for: "acct.1")
        #expect(try platformStore.loadSecret(for: "acct.1") == nil)

        #expect(keychainSpy.callCount == 0)
    }

    @Test("PlatformSecretStore routes stableTeamSigned to Keychain backend with zero FileSecretStore calls")
    func testPlatformRoutingTeamSigned() throws {
        let keychainSpy = SpySecretStore()
        let fileSpy = SpySecretStore()

        let platformStore = PlatformSecretStore(
            signingStatusProvider: StubSigningStatusProvider(mode: .stableTeamSigned(teamId: "TEAM999")),
            keychainBackend: keychainSpy,
            fileBackend: fileSpy
        )

        #expect(platformStore.backendKind == .keychain)
        try platformStore.saveSecret("sk-team-secret", for: "acct.team")
        #expect(try platformStore.loadSecret(for: "acct.team") == "sk-team-secret")
        try platformStore.deleteSecret(for: "acct.team")
        #expect(try platformStore.loadSecret(for: "acct.team") == nil)

        #expect(keychainSpy.callCount == 4)
        #expect(fileSpy.callCount == 0)
    }
}
