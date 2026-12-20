import Darwin
import Foundation
import Synchronization

// MARK: - Folder access (Security-Scoped Bookmarks)

/// A resolved, access-scoped folder. `release` must be called exactly once (idempotent in practice).
public struct FolderAccess: Sendable {
    public let url: URL
    public let release: @Sendable () -> Void

    public init(url: URL, release: @escaping @Sendable () -> Void) {
        self.url = url
        self.release = release
    }
}

public protocol FolderLocationProviding: Sendable {
    /// Whether this location relies on a security-scoped bookmark (so permission errors map to re-authorization).
    var isSecurityScopedBookmark: Bool { get }
    /// Resolve the folder and start security-scoped access. Throws `SyncTransportError.bookmarkInvalid`
    /// or `.bookmarkAccessDenied` when the authorisation can no longer be recovered (user must pick the folder again).
    func beginAccess() throws -> FolderAccess
}

public extension FolderLocationProviding {
    var isSecurityScopedBookmark: Bool { false }
}

/// Direct, non-bookmarked folder (tests, or non-sandboxed macOS development builds).
public struct StaticFolderLocation: FolderLocationProviding {
    public let url: URL

    public init(url: URL) {
        self.url = url
    }

    public func beginAccess() throws -> FolderAccess {
        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir), isDir.boolValue else {
            throw SyncTransportError.folderUnavailable(url.lastPathComponent)
        }
        let started = url.startAccessingSecurityScopedResource()
        let target = url
        return FolderAccess(url: target) {
            if started { target.stopAccessingSecurityScopedResource() }
        }
    }
}

public protocol BookmarkResolving: Sendable {
    func resolve(_ bookmark: Data) throws -> (url: URL, isStale: Bool)
    /// Re-create bookmark data for an already-resolved (and scope-started) URL.
    func makeBookmark(for url: URL) throws -> Data
}

/// Platform bookmark resolver: `.withSecurityScope` on macOS, minimal bookmarks on iOS.
public struct SystemBookmarkResolver: BookmarkResolving {
    public init() {}

    public func resolve(_ bookmark: Data) throws -> (url: URL, isStale: Bool) {
        var stale = false
        #if os(macOS)
        let options: URL.BookmarkResolutionOptions = [.withSecurityScope, .withoutUI]
        #else
        let options: URL.BookmarkResolutionOptions = [.withoutUI]
        #endif
        let url = try URL(resolvingBookmarkData: bookmark, options: options, relativeTo: nil, bookmarkDataIsStale: &stale)
        return (url, stale)
    }

    public func makeBookmark(for url: URL) throws -> Data {
        #if os(macOS)
        try url.bookmarkData(options: [.withSecurityScope], includingResourceValuesForKeys: nil, relativeTo: nil)
        #else
        try url.bookmarkData(options: [.minimalBookmark], includingResourceValuesForKeys: nil, relativeTo: nil)
        #endif
    }

    /// Call from `.fileImporter` callbacks. Per §3.2 the security scope MUST be started *before*
    /// creating bookmark data (iOS otherwise fails with `NSCocoaErrorDomain Code=257`).
    public static func bookmarkForPickedFolder(_ url: URL) throws -> Data {
        let didStart = url.startAccessingSecurityScopedResource()
        defer { if didStart { url.stopAccessingSecurityScopedResource() } }
        guard url.isFileURL,
              try url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory == true else {
            throw SyncTransportError.folderUnavailable("请选择有效的文件夹")
        }
        return try SystemBookmarkResolver().makeBookmark(for: url)
    }
}

/// Resolves a persisted bookmark on demand; transparently refreshes stale bookmarks.
public final class BookmarkFolderLocation: FolderLocationProviding, Sendable {
    private let bookmark: Mutex<Data>
    private let resolver: any BookmarkResolving
    private let onBookmarkRefreshed: @Sendable (Data) -> Void

    public init(
        bookmark: Data,
        resolver: any BookmarkResolving = SystemBookmarkResolver(),
        onBookmarkRefreshed: @escaping @Sendable (Data) -> Void = { _ in }
    ) {
        self.bookmark = Mutex(bookmark)
        self.resolver = resolver
        self.onBookmarkRefreshed = onBookmarkRefreshed
    }

    public var isSecurityScopedBookmark: Bool { true }

    public var currentBookmark: Data { bookmark.withLock { $0 } }

    public func beginAccess() throws -> FolderAccess {
        let data = currentBookmark
        let resolved: (url: URL, isStale: Bool)
        do {
            resolved = try resolver.resolve(data)
        } catch {
            let nsError = error as NSError
            if nsError.domain == NSCocoaErrorDomain,
               nsError.code == NSFileReadNoPermissionError || nsError.code == NSFileWriteNoPermissionError {
                throw SyncTransportError.bookmarkAccessDenied(code: nsError.code, detail: nsError.localizedDescription)
            }
            throw SyncTransportError.bookmarkInvalid(error.localizedDescription)
        }
        let url = resolved.url
        let started = url.startAccessingSecurityScopedResource()
        let release: @Sendable () -> Void = {
            if started { url.stopAccessingSecurityScopedResource() }
        }

        do {
            let values = try url.resourceValues(forKeys: [.isDirectoryKey])
            guard values.isDirectory == true else {
                release()
                throw SyncTransportError.bookmarkInvalid("目录已被移动或删除")
            }
        } catch let transport as SyncTransportError {
            release()
            throw transport
        } catch {
            let nsError = error as NSError
            if nsError.domain == NSCocoaErrorDomain,
               nsError.code == NSFileReadNoPermissionError || nsError.code == NSFileWriteNoPermissionError {
                release()
                throw SyncTransportError.bookmarkAccessDenied(code: nsError.code, detail: nsError.localizedDescription)
            }
            // Fall back to direct existence check for local/alias paths where resourceValues is unavailable.
            var isDir: ObjCBool = false
            guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir), isDir.boolValue else {
                release()
                throw SyncTransportError.bookmarkInvalid("目录已被移动或删除")
            }
        }

        if resolved.isStale {
            // Stale bookmarks still resolve; refresh them while we hold the scope so the next
            // launch does not lose access. If refresh fails we keep using the old data.
            if let fresh = try? resolver.makeBookmark(for: url) {
                bookmark.withLock { $0 = fresh }
                onBookmarkRefreshed(fresh)
            }
        }
        return FolderAccess(url: url, release: release)
    }
}

// MARK: - NSFilePresenter (lifecycle-explicit)

/// Observes the shared folder so the coordinator can pull soon after iCloud delivers a new blob.
/// `startObserving()` / `stopObserving()` are explicit; `deinit` defensively unregisters.
public final class FolderFilePresenter: NSObject, NSFilePresenter, @unchecked Sendable {
    private let lock = NSLock()
    private var observedURL: URL?
    private var registered = false
    private var access: FolderAccess?
    private let onChange: @Sendable () -> Void
    private let operationQueue: OperationQueue

    public init(onChange: @escaping @Sendable () -> Void) {
        self.onChange = onChange
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 1
        queue.name = "dev.holm.sync.file-presenter"
        self.operationQueue = queue
        super.init()
    }

    deinit {
        // Defensive: never leave a dangling presenter registered with the system.
        if registered { NSFileCoordinator.removeFilePresenter(self) }
        access?.release()
    }

    public var presentedItemURL: URL? {
        lock.lock()
        defer { lock.unlock() }
        return observedURL
    }

    public var presentedItemOperationQueue: OperationQueue { operationQueue }

    public var isObserving: Bool {
        lock.lock()
        defer { lock.unlock() }
        return registered
    }

    public func startObserving(location: any FolderLocationProviding) throws {
        lock.lock()
        defer { lock.unlock() }
        guard !registered else { return }
        let granted = try location.beginAccess()
        access = granted
        observedURL = granted.url
        registered = true
        NSFileCoordinator.addFilePresenter(self)
    }

    public func stopObserving() {
        lock.lock()
        let wasRegistered = registered
        registered = false
        let held = access
        access = nil
        lock.unlock()
        if wasRegistered { NSFileCoordinator.removeFilePresenter(self) }
        held?.release()
        lock.lock()
        observedURL = nil
        lock.unlock()
    }

    public func presentedSubitemDidAppear(at url: URL) { notifyIfBlob(url) }
    public func presentedSubitemDidChange(at url: URL) { notifyIfBlob(url) }
    public func presentedItemDidChange() { onChange() }

    private func notifyIfBlob(_ url: URL) {
        let name = url.lastPathComponent
        if SyncBlobName.isValid(name) || FolderSyncTransport.placeholderRealName(for: name) != nil {
            onChange()
        }
    }
}

// MARK: - Transport

/// Optional capability: transports that can push "remote changed" hints.
public protocol SyncChangeObservingTransport: SyncTransport {
    func startObserving(onChange: @escaping @Sendable () -> Void) throws
    func stopObserving()
}

/// Folder / iCloud Drive transport. All `NSFileCoordinator` calls run on a dedicated serial
/// `DispatchQueue` bridged with checked continuations, so the Swift cooperative pool never blocks.
public final class FolderSyncTransport: SyncChangeObservingTransport, Sendable {
    /// Source-compatible alias for the shared ceiling (`SyncBlobLimits.maxBlobBytes`).
    public static let maxBlobBytes: Int = Int(SyncBlobLimits.maxBlobBytes)

    public let kindDescription = "Folder / iCloud Drive"

    private let location: any FolderLocationProviding
    private let coordinatorQueue: DispatchQueue
    private let placeholderDownloader: @Sendable (URL) throws -> Void
    private let presenterBox = Mutex<FolderFilePresenter?>(nil)

    public init(
        location: any FolderLocationProviding,
        coordinatorQueue: DispatchQueue = DispatchQueue(label: "dev.holm.sync.file-coordinator", qos: .utility),
        placeholderDownloader: @escaping @Sendable (URL) throws -> Void = { url in
            try FileManager.default.startDownloadingUbiquitousItem(at: url)
        }
    ) {
        self.location = location
        self.coordinatorQueue = coordinatorQueue
        self.placeholderDownloader = placeholderDownloader
    }

    // MARK: Placeholder helpers

    /// `.name.holmblob.icloud` → `name.holmblob` (nil when `fileName` is not a placeholder).
    public static func placeholderRealName(for fileName: String) -> String? {
        guard fileName.hasPrefix("."), fileName.hasSuffix(".icloud") else { return nil }
        let inner = String(fileName.dropFirst().dropLast(".icloud".count))
        return SyncBlobName.isValid(inner) ? inner : nil
    }

    // MARK: SyncTransport

    public func prepare() async throws {
        let isBookmarked = location.isSecurityScopedBookmark
        try await coordinated(itemName: nil, writing: false) { context in
            var st = stat()
            guard fstat(context.dirFD, &st) == 0, Self.isDirectory(st) else {
                throw SyncTransportError.folderUnavailable(context.safeURL.lastPathComponent)
            }
            if faccessat(context.dirFD, ".", W_OK, 0) != 0 {
                let err = errno
                if isBookmarked, err == EACCES || err == EPERM {
                    throw SyncTransportError.bookmarkAccessDenied(
                        code: NSFileWriteNoPermissionError,
                        detail: Self.posixMessage(err)
                    )
                }
                throw SyncTransportError.folderUnavailable("\(context.safeURL.lastPathComponent) 不可写")
            }
        }
    }

    public func listBlobs() async throws -> SyncListing {
        let downloader = placeholderDownloader
        return try await coordinated(itemName: nil, writing: false) { context in
            let dir = context.safeURL
            let dirFD = context.dirFD
            let fm = FileManager.default
            let items = try fm.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil, options: [])
            var present: [String: Int64] = [:]
            var placeholders: Set<String> = []
            for item in items {
                let fileName = item.lastPathComponent
                if SyncBlobName.isValid(fileName) {
                    var st = stat()
                    guard fstatat(dirFD, fileName, &st, AT_SYMLINK_NOFOLLOW) == 0,
                          Self.isRegularFile(st),
                          st.st_size >= 0
                    else { continue }
                    present[fileName] = Int64(st.st_size)
                } else if let real = Self.placeholderRealName(for: fileName) {
                    var st = stat()
                    guard fstatat(dirFD, fileName, &st, AT_SYMLINK_NOFOLLOW) == 0,
                          Self.isRegularFile(st)
                    else { continue }
                    placeholders.insert(real)
                }
            }
            var awaiting = 0
            for real in placeholders.sorted() where present[real] == nil {
                awaiting += 1
                // Best-effort wake-up; a failure just means we retry on the next listing.
                try? downloader(dir.appendingPathComponent(real))
            }
            let blobs = present.keys.sorted().map { RemoteBlobDescriptor(name: $0, sizeBytes: present[$0] ?? 0) }
            return SyncListing(blobs: blobs, awaitingDownloadCount: awaiting)
        }
    }

    public func download(name: String) async throws -> Data {
        guard SyncBlobName.isValid(name) else { throw SyncTransportError.invalidBlobName(name) }
        let downloader = placeholderDownloader
        let isBookmarked = location.isSecurityScopedBookmark
        return try await coordinated(itemName: name, writing: false) { context in
            let dirFD = context.dirFD
            let fd = openat(dirFD, name, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
            if fd < 0 {
                let err = errno
                if err == ENOENT {
                    let placeholderName = ".\(name).icloud"
                    var phSt = stat()
                    if fstatat(dirFD, placeholderName, &phSt, AT_SYMLINK_NOFOLLOW) == 0,
                       Self.isRegularFile(phSt) {
                        try? downloader(context.safeURL)
                        throw SyncTransportError.folderUnavailable("\(name) 正在从 iCloud 下载")
                    }
                    throw SyncTransportError.notFound(name)
                }
                if err == ELOOP || err == EISDIR {
                    throw SyncTransportError.invalidBlobName(name)
                }
                throw Self.mapPOSIXError(err, isBookmarked: isBookmarked, writing: false, detail: name)
            }
            defer { close(fd) }

            var st = stat()
            guard fstat(fd, &st) == 0 else {
                throw Self.mapPOSIXError(errno, isBookmarked: isBookmarked, writing: false, detail: name)
            }
            guard Self.isRegularFile(st), st.st_size >= 0 else {
                throw SyncTransportError.invalidBlobName(name)
            }
            guard st.st_size <= Int64(Self.maxBlobBytes) else {
                throw SyncTransportError.invalidResponse("\(name) 超过 \(Self.maxBlobBytes) 字节上限")
            }
            return try Self.readUpTo(fd: fd, maxBytes: Self.maxBlobBytes, itemName: name, isBookmarked: isBookmarked)
        }
    }

    public func upload(name: String, data: Data) async throws -> SyncUploadOutcome {
        guard SyncBlobName.isValid(name) else { throw SyncTransportError.invalidBlobName(name) }
        let isBookmarked = location.isSecurityScopedBookmark
        return try await coordinated(itemName: name, writing: true) { context in
            let dirFD = context.dirFD
            let existingFD = openat(dirFD, name, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
            if existingFD >= 0 {
                defer { close(existingFD) }
                var st = stat()
                guard fstat(existingFD, &st) == 0 else {
                    throw Self.mapPOSIXError(errno, isBookmarked: isBookmarked, writing: true, detail: name)
                }
                guard Self.isRegularFile(st), st.st_size >= 0 else {
                    throw SyncTransportError.invalidBlobName(name)
                }
                if st.st_size == Int64(data.count) {
                    let existing = try Self.readUpTo(
                        fd: existingFD,
                        maxBytes: data.count,
                        itemName: name,
                        isBookmarked: isBookmarked
                    )
                    if existing == data {
                        return .alreadyExisted
                    }
                }
            } else {
                let err = errno
                if err == ELOOP || err == EISDIR {
                    throw SyncTransportError.invalidBlobName(name)
                }
                if err != ENOENT {
                    throw Self.mapPOSIXError(err, isBookmarked: isBookmarked, writing: true, detail: name)
                }
            }

            // Hidden temp file never matches `SyncBlobName.isValid`, so concurrent listings ignore it.
            let tmpName = ".tmp.\(UUID().uuidString)"
            let tmpFD = openat(dirFD, tmpName, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
            if tmpFD < 0 {
                throw Self.mapPOSIXError(errno, isBookmarked: isBookmarked, writing: true, detail: "无法创建临时文件")
            }

            var tmpClosed = false
            do {
                try Self.writeAll(fd: tmpFD, data: data, isBookmarked: isBookmarked)
                if fsync(tmpFD) != 0 {
                    throw Self.mapPOSIXError(errno, isBookmarked: isBookmarked, writing: true, detail: name)
                }
                if close(tmpFD) != 0 {
                    tmpClosed = true
                    throw Self.mapPOSIXError(errno, isBookmarked: isBookmarked, writing: true, detail: name)
                }
                tmpClosed = true

                // Re-verify destination boundary without following symlinks right before atomic rename.
                var destSt = stat()
                if fstatat(dirFD, name, &destSt, AT_SYMLINK_NOFOLLOW) == 0 {
                    guard Self.isRegularFile(destSt) else {
                        throw SyncTransportError.invalidBlobName(name)
                    }
                } else {
                    let err = errno
                    if err != ENOENT {
                        throw Self.mapPOSIXError(err, isBookmarked: isBookmarked, writing: true, detail: name)
                    }
                }

                if renameat(dirFD, tmpName, dirFD, name) != 0 {
                    throw Self.mapPOSIXError(errno, isBookmarked: isBookmarked, writing: true, detail: name)
                }
                _ = fsync(dirFD)
            } catch {
                if !tmpClosed { _ = close(tmpFD) }
                _ = unlinkat(dirFD, tmpName, 0)
                throw error
            }
            return .created
        }
    }

    // MARK: SyncChangeObservingTransport

    public func startObserving(onChange: @escaping @Sendable () -> Void) throws {
        let presenter = presenterBox.withLock { box -> FolderFilePresenter in
            if let existing = box { return existing }
            let created = FolderFilePresenter(onChange: onChange)
            box = created
            return created
        }
        try presenter.startObserving(location: location)
    }

    public func stopObserving() {
        let presenter = presenterBox.withLock { box -> FolderFilePresenter? in
            let current = box
            box = nil
            return current
        }
        presenter?.stopObserving()
    }

    // MARK: Coordination bridge

    private struct CoordinatedContext {
        let safeURL: URL
        let dirFD: Int32
    }

    /// Runs `work` inside `NSFileCoordinator` on the dedicated queue, verifying the real parent
    /// directory boundary and opening the directory with `O_DIRECTORY | O_NOFOLLOW` so symlinks
    /// cannot escape the authorised folder while OS path aliases (e.g. `/var` -> `/private/var`) stay valid.
    private func coordinated<T: Sendable>(
        itemName: String?,
        writing: Bool,
        _ work: @escaping @Sendable (CoordinatedContext) throws -> T
    ) async throws -> T {
        let location = self.location
        let isBookmarked = location.isSecurityScopedBookmark
        let presenter = presenterBox.withLock { $0 }
        return try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<T, any Error>) in
            coordinatorQueue.async {
                let access: FolderAccess
                do {
                    access = try location.beginAccess()
                } catch {
                    continuation.resume(throwing: Self.mapIOError(error, isBookmarked: isBookmarked, writing: writing))
                    return
                }
                defer { access.release() }

                let expectedRootRealPath: String
                switch Self.resolveRealPath(access.url.path) {
                case let .success(real):
                    expectedRootRealPath = real
                case let .failure(err):
                    continuation.resume(throwing: Self.mapPOSIXError(err.code, isBookmarked: isBookmarked, writing: writing, detail: access.url.lastPathComponent))
                    return
                }

                let target: URL
                if let itemName {
                    target = access.url.appendingPathComponent(itemName, isDirectory: false)
                    guard target.deletingLastPathComponent().standardizedFileURL.path
                        == access.url.standardizedFileURL.path
                    else {
                        continuation.resume(throwing: SyncTransportError.invalidBlobName(itemName))
                        return
                    }
                } else {
                    target = access.url
                }

                let runVerifiedWork: (URL) -> Result<T, any Error> = { safeURL in
                    Result {
                        let parentURL: URL
                        if let itemName {
                            guard safeURL.lastPathComponent == itemName else {
                                throw SyncTransportError.invalidBlobName(itemName)
                            }
                            parentURL = safeURL.deletingLastPathComponent()
                        } else {
                            parentURL = safeURL
                        }

                        let actualParentRealPath: String
                        switch Self.resolveRealPath(parentURL.path) {
                        case let .success(real):
                            actualParentRealPath = real
                        case let .failure(err):
                            throw Self.mapPOSIXError(err.code, isBookmarked: isBookmarked, writing: writing, detail: parentURL.lastPathComponent)
                        }
                        guard actualParentRealPath == expectedRootRealPath else {
                            if let itemName {
                                throw SyncTransportError.invalidBlobName(itemName)
                            }
                            throw SyncTransportError.folderUnavailable("同步目录路径已变更")
                        }

                        let dirFD = open(actualParentRealPath, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
                        if dirFD < 0 {
                            throw Self.mapPOSIXError(errno, isBookmarked: isBookmarked, writing: writing, detail: parentURL.lastPathComponent)
                        }
                        defer { close(dirFD) }

                        var dirSt = stat()
                        guard fstat(dirFD, &dirSt) == 0, Self.isDirectory(dirSt) else {
                            throw SyncTransportError.folderUnavailable(parentURL.lastPathComponent)
                        }

                        do {
                            return try work(CoordinatedContext(safeURL: safeURL, dirFD: dirFD))
                        } catch {
                            throw Self.mapIOError(error, isBookmarked: isBookmarked, writing: writing)
                        }
                    }
                }

                let coordinator = NSFileCoordinator(filePresenter: presenter)
                var coordinationError: NSError?
                var outcome: Result<T, any Error>?
                if writing {
                    coordinator.coordinate(
                        writingItemAt: target,
                        options: .forReplacing,
                        error: &coordinationError
                    ) { safeURL in
                        outcome = runVerifiedWork(safeURL)
                    }
                } else {
                    coordinator.coordinate(
                        readingItemAt: target,
                        options: .withoutChanges,
                        error: &coordinationError
                    ) { safeURL in
                        outcome = runVerifiedWork(safeURL)
                    }
                }
                if let coordinationError {
                    continuation.resume(throwing: Self.mapIOError(coordinationError, isBookmarked: isBookmarked, writing: writing))
                    return
                }
                continuation.resume(with: outcome ?? .failure(SyncTransportError.coordinationCancelled))
            }
        }
    }

    // MARK: POSIX & error helpers

    private static func isRegularFile(_ st: stat) -> Bool {
        (st.st_mode & S_IFMT) == S_IFREG
    }

    private static func isDirectory(_ st: stat) -> Bool {
        (st.st_mode & S_IFMT) == S_IFDIR
    }

    private struct PosixErrno: Error {
        let code: Int32
    }

    private static func resolveRealPath(_ path: String) -> Result<String, PosixErrno> {
        var buffer = [CChar](repeating: 0, count: Int(PATH_MAX))
        guard let ptr = realpath(path, &buffer) else {
            return .failure(PosixErrno(code: errno))
        }
        return .success(String(cString: ptr))
    }

    private static func posixMessage(_ code: Int32) -> String {
        String(cString: strerror(code))
    }

    static func mapIOError(_ error: any Error, isBookmarked: Bool, writing: Bool) -> any Error {
        if error is SyncTransportError { return error }
        let nsError = error as NSError
        if nsError.domain == NSCocoaErrorDomain,
           nsError.code == NSFileReadNoPermissionError || nsError.code == NSFileWriteNoPermissionError {
            return SyncTransportError.bookmarkAccessDenied(code: nsError.code, detail: nsError.localizedDescription)
        }
        if nsError.domain == NSPOSIXErrorDomain {
            return mapPOSIXError(Int32(nsError.code), isBookmarked: isBookmarked, writing: writing, detail: nsError.localizedDescription)
        }
        return error
    }

    private static func mapPOSIXError(_ code: Int32, isBookmarked: Bool, writing: Bool, detail: String) -> SyncTransportError {
        if code == EACCES || code == EPERM {
            if isBookmarked {
                let cocoaCode = writing ? NSFileWriteNoPermissionError : NSFileReadNoPermissionError
                return .bookmarkAccessDenied(code: cocoaCode, detail: "\(detail): \(posixMessage(code))")
            }
            return .folderUnavailable("\(detail): \(posixMessage(code))")
        }
        if code == ENOENT {
            return .notFound(detail)
        }
        return .folderUnavailable("\(detail): \(posixMessage(code))")
    }

    private static func readUpTo(fd: Int32, maxBytes: Int, itemName: String, isBookmarked: Bool) throws -> Data {
        var result = Data()
        let chunkSize = 64 * 1024
        var buffer = [UInt8](repeating: 0, count: chunkSize)
        while true {
            let remaining = maxBytes - result.count + 1
            let toRead = min(chunkSize, remaining)
            let count = Darwin.read(fd, &buffer, toRead)
            if count > 0 {
                result.append(buffer, count: count)
                if result.count > maxBytes {
                    throw SyncTransportError.invalidResponse("\(itemName) 超过 \(maxBytes) 字节上限")
                }
            } else if count == 0 {
                break
            } else if errno == EINTR {
                continue
            } else {
                throw mapPOSIXError(errno, isBookmarked: isBookmarked, writing: false, detail: itemName)
            }
        }
        return result
    }

    private static func writeAll(fd: Int32, data: Data, isBookmarked: Bool) throws {
        try data.withUnsafeBytes { rawBuffer in
            guard let baseAddress = rawBuffer.baseAddress else { return }
            var written = 0
            while written < rawBuffer.count {
                let n = Darwin.write(fd, baseAddress.advanced(by: written), rawBuffer.count - written)
                if n > 0 {
                    written += n
                } else if n < 0 && errno == EINTR {
                    continue
                } else {
                    throw mapPOSIXError(errno, isBookmarked: isBookmarked, writing: true, detail: "写入同步文件失败")
                }
            }
        }
    }
}
