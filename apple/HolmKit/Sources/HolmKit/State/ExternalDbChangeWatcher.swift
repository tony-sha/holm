import Darwin
import Foundation
import SQLite3

/// Watches a Holm SQLite database's **parent directory** (not only `-wal`) via
/// `DispatchSourceFileSystemObject` and verifies external commits with `PRAGMA data_version`.
///
/// Key guarantees (Design v2 §6.3.3):
/// - Survives SQLite `TRUNCATE` checkpoints that unlink/recreate `-wal`.
/// - Detects `.delete` / `.rename` on the parent directory (and DB/WAL files) and automatically
///   re-attaches once the directory or files are recreated.
/// - Debounces bursts of filesystem events (default `300ms`).
/// - Uses a dedicated read-only `SQLite3` handle (`SQLITE_OPEN_READONLY`) with zero open
///   transactions so it never blocks WAL checkpoints or concurrent writers.
/// - Exposes `checkNow()` for foreground activation checks and `syncBaseline()` to absorb
///   known in-process writes when desired.
@MainActor
public final class ExternalDbChangeWatcher {
    public typealias ChangeHandler = @MainActor @Sendable () -> Void

    public let databaseURL: URL
    public let parentDirectoryURL: URL
    public let debounceInterval: TimeInterval
    public let pollInterval: TimeInterval

    private let onExternalChange: ChangeHandler
    private var engine: MonitorEngine?

    public init(
        databaseURL: URL,
        debounceInterval: TimeInterval = 0.3,
        pollInterval: TimeInterval = 0.45,
        onExternalChange: @escaping ChangeHandler
    ) {
        let standardized = databaseURL.standardizedFileURL
        self.databaseURL = standardized
        self.parentDirectoryURL = standardized.deletingLastPathComponent()
        self.debounceInterval = max(0.01, debounceInterval)
        self.pollInterval = max(0.05, pollInterval)
        self.onExternalChange = onExternalChange
    }

    public var isRunning: Bool {
        engine != nil
    }

    /// Starts watching the parent directory and database files. Idempotent.
    public func start() {
        guard engine == nil else { return }
        let handler = onExternalChange
        let monitor = MonitorEngine(
            databaseURL: databaseURL,
            parentDirectoryURL: parentDirectoryURL,
            debounceInterval: debounceInterval,
            pollInterval: pollInterval,
            onChange: {
                Task { @MainActor in
                    handler()
                }
            }
        )
        engine = monitor
        monitor.start()
    }

    /// Stops all filesystem watchers and closes the read-only `SQLite3` handle. Idempotent.
    public func stop() {
        engine?.stop()
        engine = nil
    }

    /// Checks `PRAGMA data_version` immediately (e.g. when the app returns to foreground).
    public func checkNow() {
        engine?.triggerImmediateCheck()
    }

    /// Refreshes the watcher's baseline `data_version` and inode without firing `onExternalChange`.
    public func syncBaseline() {
        engine?.syncBaseline()
    }

    /// Exposes whether the parent directory watcher is currently attached (for tests/diagnostics).
    internal var isParentWatcherAttached: Bool {
        engine?.isParentAttachedSnapshot ?? false
    }

    /// Exposes the parent directory inode currently watched (for tests/diagnostics).
    internal var watchedParentInode: UInt64? {
        engine?.watchedParentInodeSnapshot
    }

    deinit {
        engine?.stop()
    }
}

/// Strictly serialized on `queue`. All mutable fields are accessed exclusively on `queue`
/// except the two atomic diagnostic snapshots exposed for unit tests.
private final class MonitorEngine: @unchecked Sendable {
    private let databaseURL: URL
    private let walURL: URL
    private let parentDirectoryURL: URL
    private let debounceInterval: TimeInterval
    private let pollInterval: TimeInterval
    private let onChange: @Sendable () -> Void

    private let queue = DispatchQueue(label: "app.holm.ExternalDbChangeWatcher")
    private let snapshotLock = NSLock()
    private var _isParentAttached = false
    private var _watchedParentInode: UInt64?

    private var stopped = false
    private var parentSource: DispatchSourceFileSystemObject?
    private var dbSource: DispatchSourceFileSystemObject?
    private var walSource: DispatchSourceFileSystemObject?
    private var debounceWorkItem: DispatchWorkItem?
    private var reattachWorkItem: DispatchWorkItem?
    private var pollTimer: DispatchSourceTimer?

    private var dbHandle: OpaquePointer?
    private var observedDbInode: UInt64?
    private var observedDataVersion: Int64?
    private var hasCapturedBaseline = false

    private let directoryEventMask: DispatchSource.FileSystemEvent = [
        .write, .extend, .attrib, .link, .delete, .rename,
    ]
    private let fileEventMask: DispatchSource.FileSystemEvent = [
        .write, .extend, .delete, .rename,
    ]

    init(
        databaseURL: URL,
        parentDirectoryURL: URL,
        debounceInterval: TimeInterval,
        pollInterval: TimeInterval,
        onChange: @escaping @Sendable () -> Void
    ) {
        self.databaseURL = databaseURL
        self.walURL = URL(fileURLWithPath: databaseURL.path + "-wal")
        self.parentDirectoryURL = parentDirectoryURL
        self.debounceInterval = debounceInterval
        self.pollInterval = pollInterval
        self.onChange = onChange
    }

    var isParentAttachedSnapshot: Bool {
        snapshotLock.lock()
        defer { snapshotLock.unlock() }
        return _isParentAttached
    }

    var watchedParentInodeSnapshot: UInt64? {
        snapshotLock.lock()
        defer { snapshotLock.unlock() }
        return _watchedParentInode
    }

    private func setParentSnapshot(attached: Bool, inode: UInt64?) {
        snapshotLock.lock()
        _isParentAttached = attached
        _watchedParentInode = inode
        snapshotLock.unlock()
    }

    func start() {
        queue.async { [weak self] in
            guard let self, !self.stopped else { return }
            self.captureBaselineLocked()
            self.attachParentWatcherLocked()
            self.attachFileWatchersLocked()
            self.startPollTimerLocked()
        }
    }

    func stop() {
        queue.async { [weak self] in
            guard let self else { return }
            self.stopped = true
            self.debounceWorkItem?.cancel()
            self.debounceWorkItem = nil
            self.reattachWorkItem?.cancel()
            self.reattachWorkItem = nil
            self.pollTimer?.cancel()
            self.pollTimer = nil
            self.cancelParentWatcherLocked()
            self.cancelFileWatchersLocked()
            self.closeDbHandleLocked()
        }
    }

    func triggerImmediateCheck() {
        queue.async { [weak self] in
            guard let self, !self.stopped else { return }
            self.ensureWatchersHealthyLocked()
            self.checkDataVersionLocked(fireOnChange: true)
        }
    }

    func syncBaseline() {
        queue.async { [weak self] in
            guard let self, !self.stopped else { return }
            self.captureBaselineLocked()
        }
    }

    private func startPollTimerLocked() {
        pollTimer?.cancel()
        let timer = DispatchSource.makeTimerSource(queue: queue)
        let intervalMs = max(50, Int((pollInterval * 1000.0).rounded()))
        timer.schedule(
            deadline: .now() + .milliseconds(intervalMs),
            repeating: .milliseconds(intervalMs),
            leeway: .milliseconds(min(50, intervalMs / 2))
        )
        timer.setEventHandler { [weak self] in
            guard let self, !self.stopped else { return }
            self.ensureWatchersHealthyLocked()
            self.checkDataVersionLocked(fireOnChange: true)
        }
        pollTimer = timer
        timer.resume()
    }

    private func ensureWatchersHealthyLocked() {
        let currentParentInode = Self.inode(of: parentDirectoryURL.path)
        if parentSource == nil || currentParentInode != watchedParentInodeSnapshot {
            attachParentWatcherLocked()
            attachFileWatchersLocked()
        } else if dbSource == nil || walSource == nil {
            attachFileWatchersLocked()
        }
    }

    private func attachParentWatcherLocked() {
        cancelParentWatcherLocked()

        let fd = open(parentDirectoryURL.path, O_EVTONLY)
        guard fd >= 0 else {
            scheduleReattachLocked()
            return
        }

        let inode = Self.inode(ofFd: fd)
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: fd,
            eventMask: directoryEventMask,
            queue: queue
        )

        source.setEventHandler { [weak self, weak source] in
            guard let self, !self.stopped, let source else { return }
            let flags = source.data
            if flags.contains(.delete) || flags.contains(.rename) {
                self.cancelParentWatcherLocked()
                self.cancelFileWatchersLocked()
                self.closeDbHandleLocked()
                self.scheduleReattachLocked()
            } else {
                // Directory contents changed (e.g. -wal created, unlinked, or DB replaced).
                self.attachFileWatchersLocked()
                self.scheduleDebouncedCheckLocked()
            }
        }

        source.setCancelHandler {
            close(fd)
        }

        parentSource = source
        setParentSnapshot(attached: true, inode: inode)
        source.resume()
    }

    private func cancelParentWatcherLocked() {
        if let src = parentSource {
            parentSource = nil
            src.cancel()
        }
        setParentSnapshot(attached: false, inode: nil)
    }

    private func attachFileWatchersLocked() {
        let dbPath = databaseURL.path
        if dbSource == nil {
            dbSource = makeFileSourceLocked(path: dbPath, kind: .database)
        }
        if walSource == nil {
            walSource = makeFileSourceLocked(path: walURL.path, kind: .wal)
        }
    }

    private enum WatchedFileKind {
        case database
        case wal
    }

    private func makeFileSourceLocked(path: String, kind: WatchedFileKind) -> DispatchSourceFileSystemObject? {
        let fd = open(path, O_EVTONLY)
        guard fd >= 0 else { return nil }

        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: fd,
            eventMask: fileEventMask,
            queue: queue
        )
        source.setEventHandler { [weak self, weak source] in
            guard let self, !self.stopped, let source else { return }
            let flags = source.data
            if flags.contains(.delete) || flags.contains(.rename) {
                switch kind {
                case .database:
                    self.dbSource = nil
                    self.closeDbHandleLocked()
                case .wal:
                    self.walSource = nil
                }
                source.cancel()
                self.scheduleReattachLocked()
            }
            self.scheduleDebouncedCheckLocked()
        }
        source.setCancelHandler {
            close(fd)
        }
        source.resume()
        return source
    }

    private func cancelFileWatchersLocked() {
        if let src = dbSource {
            dbSource = nil
            src.cancel()
        }
        if let src = walSource {
            walSource = nil
            src.cancel()
        }
    }

    private func scheduleReattachLocked() {
        reattachWorkItem?.cancel()
        let item = DispatchWorkItem { [weak self] in
            guard let self, !self.stopped else { return }
            self.reattachWorkItem = nil
            if self.parentSource == nil {
                self.attachParentWatcherLocked()
            }
            self.attachFileWatchersLocked()
            self.checkDataVersionLocked(fireOnChange: true)
        }
        reattachWorkItem = item
        queue.asyncAfter(deadline: .now() + .milliseconds(100), execute: item)
    }

    private func scheduleDebouncedCheckLocked() {
        debounceWorkItem?.cancel()
        let delayMs = max(10, Int((debounceInterval * 1000.0).rounded()))
        let item = DispatchWorkItem { [weak self] in
            guard let self, !self.stopped else { return }
            self.debounceWorkItem = nil
            self.checkDataVersionLocked(fireOnChange: true)
        }
        debounceWorkItem = item
        queue.asyncAfter(deadline: .now() + .milliseconds(delayMs), execute: item)
    }

    private func captureBaselineLocked() {
        let inode = Self.inode(of: databaseURL.path)
        guard let inode else {
            closeDbHandleLocked()
            observedDbInode = nil
            observedDataVersion = nil
            hasCapturedBaseline = true
            return
        }
        if observedDbInode != inode || dbHandle == nil {
            reopenDbHandleLocked()
            observedDbInode = inode
        }
        observedDataVersion = queryDataVersionLocked()
        hasCapturedBaseline = true
    }

    private func checkDataVersionLocked(fireOnChange: Bool) {
        let currentInode = Self.inode(of: databaseURL.path)

        guard let currentInode else {
            if observedDbInode != nil {
                closeDbHandleLocked()
                observedDbInode = nil
                observedDataVersion = nil
            }
            hasCapturedBaseline = true
            return
        }

        // If database file appeared or was replaced (new inode), reopen handle and notify.
        if observedDbInode != currentInode || dbHandle == nil {
            let hadPriorDb = hasCapturedBaseline && observedDbInode != currentInode
            reopenDbHandleLocked()
            observedDbInode = currentInode
            observedDataVersion = queryDataVersionLocked()
            hasCapturedBaseline = true
            if fireOnChange && hadPriorDb {
                onChange()
            }
            return
        }

        guard let newVersion = queryDataVersionLocked() else { return }
        if !hasCapturedBaseline {
            observedDataVersion = newVersion
            hasCapturedBaseline = true
            return
        }

        if let prevVersion = observedDataVersion, newVersion != prevVersion {
            observedDataVersion = newVersion
            if fireOnChange {
                onChange()
            }
        } else if observedDataVersion == nil {
            observedDataVersion = newVersion
        }
    }

    private func reopenDbHandleLocked() {
        closeDbHandleLocked()
        var handle: OpaquePointer?
        let flags = SQLITE_OPEN_READONLY | SQLITE_OPEN_NOMUTEX
        let rc = sqlite3_open_v2(databaseURL.path, &handle, flags, nil)
        guard rc == SQLITE_OK, let handle else {
            if let handle {
                sqlite3_close(handle)
            }
            return
        }
        sqlite3_busy_timeout(handle, 500)
        dbHandle = handle
    }

    private func closeDbHandleLocked() {
        if let handle = dbHandle {
            sqlite3_close(handle)
            dbHandle = nil
        }
    }

    private func queryDataVersionLocked() -> Int64? {
        guard let handle = dbHandle else { return nil }
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(handle, "PRAGMA data_version;", -1, &stmt, nil) == SQLITE_OK,
              let stmt else {
            return nil
        }
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_step(stmt) == SQLITE_ROW else { return nil }
        return sqlite3_column_int64(stmt, 0)
    }

    private static func inode(of path: String) -> UInt64? {
        var st = stat()
        guard stat(path, &st) == 0 else { return nil }
        return st.st_ino
    }

    private static func inode(ofFd fd: Int32) -> UInt64? {
        var st = stat()
        guard fstat(fd, &st) == 0 else { return nil }
        return st.st_ino
    }
}
