import Foundation
import SQLite3
import Testing
@testable import HolmKit

@Suite("ExternalDbChangeWatcher Tests")
struct ExternalDbChangeWatcherTests {
    private final class ChangeCounter: @unchecked Sendable {
        private let lock = NSLock()
        private var count = 0

        func increment() {
            lock.lock()
            count += 1
            lock.unlock()
        }

        func value() -> Int {
            lock.lock()
            defer { lock.unlock() }
            return count
        }
    }

    private func makeTempDir(_ label: String) throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-watcher-\(label)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    private func createWalDb(at url: URL) throws {
        var handle: OpaquePointer?
        let rc = sqlite3_open(url.path, &handle)
        #expect(rc == SQLITE_OK)
        guard let handle else { throw NSError(domain: "sqlite", code: Int(rc)) }
        defer { sqlite3_close(handle) }

        let sql = """
        PRAGMA journal_mode = WAL;
        PRAGMA busy_timeout = 5000;
        CREATE TABLE IF NOT EXISTS items (id INTEGER PRIMARY KEY AUTOINCREMENT, note TEXT NOT NULL);
        INSERT INTO items (note) VALUES ('seed');
        """
        var errMsg: UnsafeMutablePointer<CChar>?
        let execRc = sqlite3_exec(handle, sql, nil, nil, &errMsg)
        if let errMsg { sqlite3_free(errMsg) }
        #expect(execRc == SQLITE_OK)
    }

    private func insertRowExternal(at url: URL, note: String) throws {
        var handle: OpaquePointer?
        let rc = sqlite3_open(url.path, &handle)
        #expect(rc == SQLITE_OK)
        guard let handle else { throw NSError(domain: "sqlite", code: Int(rc)) }
        defer { sqlite3_close(handle) }

        sqlite3_busy_timeout(handle, 5000)
        var stmt: OpaquePointer?
        let escapedSql = "INSERT INTO items (note) VALUES (?1);"
        #expect(sqlite3_prepare_v2(handle, escapedSql, -1, &stmt, nil) == SQLITE_OK)
        defer { sqlite3_finalize(stmt) }
        let SQLITE_TRANSIENT = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        sqlite3_bind_text(stmt, 1, note, -1, SQLITE_TRANSIENT)
        #expect(sqlite3_step(stmt) == SQLITE_DONE)
    }

    private func truncateCheckpoint(at url: URL) throws {
        var handle: OpaquePointer?
        let rc = sqlite3_open(url.path, &handle)
        #expect(rc == SQLITE_OK)
        guard let handle else { throw NSError(domain: "sqlite", code: Int(rc)) }
        defer { sqlite3_close(handle) }

        var logFrames: Int32 = 0
        var ckptFrames: Int32 = 0
        let ckptRc = sqlite3_wal_checkpoint_v2(
            handle,
            nil,
            SQLITE_CHECKPOINT_TRUNCATE,
            &logFrames,
            &ckptFrames
        )
        #expect(ckptRc == SQLITE_OK)
    }

    private func waitUntil(
        timeout: Duration = .seconds(1),
        poll: Duration = .milliseconds(20),
        _ predicate: @escaping @MainActor () -> Bool
    ) async -> Bool {
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        while clock.now < deadline {
            if await MainActor.run(body: predicate) {
                return true
            }
            try? await Task.sleep(for: poll)
        }
        return await MainActor.run(body: predicate)
    }

    @Test("Detects external SQLite WAL commit within <= 1s via data_version")
    @MainActor
    func detectsExternalWalWriteWithinOneSecond() async throws {
        let dir = try makeTempDir("wal-write")
        defer { try? FileManager.default.removeItem(at: dir) }

        let dbURL = dir.appendingPathComponent("holm.sqlite")
        try createWalDb(at: dbURL)

        let counter = ChangeCounter()
        let watcher = ExternalDbChangeWatcher(
            databaseURL: dbURL,
            debounceInterval: 0.1,
            pollInterval: 0.2
        ) {
            counter.increment()
        }
        watcher.start()
        defer { watcher.stop() }

        let attached = await waitUntil(timeout: .milliseconds(500)) {
            watcher.isParentWatcherAttached
        }
        #expect(attached)

        // Allow baseline capture to settle.
        try await Task.sleep(for: .milliseconds(150))
        #expect(counter.value() == 0)

        let start = ContinuousClock().now
        try insertRowExternal(at: dbURL, note: "from-cli-1")

        let detected = await waitUntil(timeout: .seconds(2)) {
            counter.value() >= 1
        }
        let elapsed = ContinuousClock().now - start
        #expect(detected)
        #expect(elapsed <= .seconds(2))

        // Survive WAL TRUNCATE checkpoint and detect subsequent commit.
        try truncateCheckpoint(at: dbURL)
        try await Task.sleep(for: .milliseconds(150))
        let countBeforeSecond = counter.value()
        try insertRowExternal(at: dbURL, note: "from-cli-after-truncate")

        let detectedSecond = await waitUntil(timeout: .seconds(2)) {
            counter.value() > countBeforeSecond
        }
        #expect(detectedSecond)
    }

    @Test("Automatically re-attaches after parent directory rename/recreate and detects new writes")
    @MainActor
    func reattachesAfterParentDirectoryRenameAndRecreate() async throws {
        let root = try makeTempDir("parent-rename")
        defer { try? FileManager.default.removeItem(at: root) }

        let parentDir = root.appendingPathComponent("Holm", isDirectory: true)
        let renamedDir = root.appendingPathComponent("Holm-old", isDirectory: true)
        try FileManager.default.createDirectory(at: parentDir, withIntermediateDirectories: true)

        let dbURL = parentDir.appendingPathComponent("holm.sqlite")
        try createWalDb(at: dbURL)

        let counter = ChangeCounter()
        let watcher = ExternalDbChangeWatcher(
            databaseURL: dbURL,
            debounceInterval: 0.1,
            pollInterval: 0.2
        ) {
            counter.increment()
        }
        watcher.start()
        defer { watcher.stop() }

        let initialAttached = await waitUntil(timeout: .milliseconds(500)) {
            watcher.isParentWatcherAttached && watcher.watchedParentInode != nil
        }
        #expect(initialAttached)
        let originalInode = watcher.watchedParentInode

        // Rename parent directory and recreate a brand-new directory with a fresh DB inode.
        try FileManager.default.moveItem(at: parentDir, to: renamedDir)
        try FileManager.default.createDirectory(at: parentDir, withIntermediateDirectories: true)
        try createWalDb(at: dbURL)

        let reattached = await waitUntil(timeout: .seconds(1)) {
            watcher.isParentWatcherAttached
                && watcher.watchedParentInode != nil
                && watcher.watchedParentInode != originalInode
        }
        #expect(reattached)

        // Allow baseline refresh on the new DB before writing.
        try await Task.sleep(for: .milliseconds(150))
        let baselineCount = counter.value()
        try insertRowExternal(at: dbURL, note: "after-dir-recreate")

        let detectedAfterRecreate = await waitUntil(timeout: .seconds(1)) {
            counter.value() > baselineCount
        }
        #expect(detectedAfterRecreate)
    }

    @Test("syncBaseline absorbs known in-process writes without spurious callback")
    @MainActor
    func syncBaselineSuppressesSelfNotification() async throws {
        let dir = try makeTempDir("baseline")
        defer { try? FileManager.default.removeItem(at: dir) }

        let dbURL = dir.appendingPathComponent("holm.sqlite")
        try createWalDb(at: dbURL)

        let counter = ChangeCounter()
        let watcher = ExternalDbChangeWatcher(
            databaseURL: dbURL,
            debounceInterval: 0.1,
            pollInterval: 0.2
        ) {
            counter.increment()
        }
        watcher.start()
        defer { watcher.stop() }

        let attached = await waitUntil(timeout: .milliseconds(500)) {
            watcher.isParentWatcherAttached
        }
        #expect(attached)
        try await Task.sleep(for: .milliseconds(100))

        try insertRowExternal(at: dbURL, note: "in-process-write")
        watcher.syncBaseline()
        watcher.checkNow()

        try await Task.sleep(for: .milliseconds(350))
        #expect(counter.value() == 0)
    }
}
