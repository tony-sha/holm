import CryptoKit
import Foundation
import Synchronization

// MARK: - Secret account names (all credentials live in `SecretStore`, never in config files)

public enum SyncSecretAccounts {
    public static let masterKey = "holm.sync.master_key.v1"
    public static let mnemonic = "holm.sync.mnemonic.v1"
    public static let deviceId = "holm.sync.device_id.v1"
    /// Non-secret SHA-256 identifier of the last configured remote location, preserved across
    /// `disconnect()` so reconnecting to the original backend skips redundant re-baselining while
    /// switching to a different empty backend triggers a full idempotent baseline.
    public static let lastLocationId = "holm.sync.last_location_id.v1"
    public static let webDAVUsername = "holm.sync.webdav.username.v1"
    public static let webDAVPassword = "holm.sync.webdav.password.v1"
    public static let s3AccessKeyId = "holm.sync.s3.access_key_id.v1"
    public static let s3SecretAccessKey = "holm.sync.s3.secret_access_key.v1"
    public static let s3SessionToken = "holm.sync.s3.session_token.v1"

    public static let allBackendCredentialAccounts = [
        webDAVUsername, webDAVPassword, s3AccessKeyId, s3SecretAccessKey, s3SessionToken,
    ]
}

// MARK: - Backend configuration (non-secret, persisted)

public struct FolderSyncConfig: Codable, Sendable, Equatable, Hashable {
    /// Security-scoped bookmark data (not a secret, but opaque and device specific).
    public var bookmark: Data
    public var displayName: String

    public init(bookmark: Data, displayName: String) {
        self.bookmark = bookmark
        self.displayName = displayName
    }
}

public enum SyncBackendKind: String, Codable, Sendable, CaseIterable, Identifiable {
    case folder
    case webDAV
    case s3

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .folder: "文件夹 / iCloud Drive"
        case .webDAV: "WebDAV"
        case .s3: "S3 / Cloudflare R2"
        }
    }
}

public enum SyncBackendConfig: Codable, Sendable, Equatable {
    case folder(FolderSyncConfig)
    case webDAV(WebDAVSyncConfig)
    case s3(S3SyncConfig)

    public var kind: SyncBackendKind {
        switch self {
        case .folder: .folder
        case .webDAV: .webDAV
        case .s3: .s3
        }
    }

    /// Short, secret-free description for the settings UI.
    public var summary: String {
        switch self {
        case let .folder(c): c.displayName
        case let .webDAV(c): c.baseURL + "/" + c.remotePath
        case let .s3(c): "\(c.bucket)/\(c.normalizedPrefix)"
        }
    }

    /// Identity of the remote *location*. The coordinator keeps its in-memory config in sync with
    /// refreshed (stale) bookmarks, so a bookmark refresh never looks like a backend switch.
    func sameLocation(as other: SyncBackendConfig) -> Bool {
        switch (self, other) {
        case let (.folder(a), .folder(b)): a.bookmark == b.bookmark
        case let (.webDAV(a), .webDAV(b)): a == b
        case let (.s3(a), .s3(b)): a == b
        default: false
        }
    }

    /// Secret-free canonical location digest used when bookmark resolution is unavailable.
    public var fallbackLocationIdentifier: String {
        switch self {
        case let .folder(c):
            return "folder-bm:" + Self.sha256Hex(c.bookmark)
        case let .webDAV(c):
            return "webdav:" + Self.sha256Hex(Data("\(c.baseURL)|\(c.remotePath)|\(c.allowLANPlaintextHTTP)".utf8))
        case let .s3(c):
            return "s3:" + Self.sha256Hex(Data("\(c.endpoint)|\(c.region)|\(c.bucket)|\(c.normalizedPrefix)|\(c.usesPathStyle)|\(c.allowLANPlaintextHTTP)".utf8))
        }
    }

    static func sha256Hex(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }
}

/// Secrets accompanying a backend. Only ever handed to `SyncIdentityVault`, never persisted elsewhere.
public enum SyncBackendCredentials: Sendable, Equatable {
    case none
    case webDAV(username: String, password: String)
    case s3(accessKeyId: String, secretAccessKey: String, sessionToken: String?)
}

// MARK: - Config persistence

public protocol SyncConfigStore: Sendable {
    func load() throws -> SyncBackendConfig?
    func save(_ config: SyncBackendConfig) throws
    func clear() throws
}

public final class InMemorySyncConfigStore: SyncConfigStore, Sendable {
    private let value: Mutex<SyncBackendConfig?>

    public init(initial: SyncBackendConfig? = nil) {
        value = Mutex(initial)
    }

    public func load() throws -> SyncBackendConfig? { value.withLock { $0 } }
    public func save(_ config: SyncBackendConfig) throws { value.withLock { $0 = config } }
    public func clear() throws { value.withLock { $0 = nil } }
}

/// JSON file store (`0600`, atomic). Holds only non-secret location data.
public struct FileSyncConfigStore: SyncConfigStore {
    public let fileURL: URL

    public init(fileURL: URL) {
        self.fileURL = fileURL
    }

    public static func defaultStore() -> FileSyncConfigStore {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return FileSyncConfigStore(
            fileURL: base.appendingPathComponent("Holm", isDirectory: true).appendingPathComponent("sync-config.json")
        )
    }

    public func load() throws -> SyncBackendConfig? {
        guard FileManager.default.fileExists(atPath: fileURL.path) else { return nil }
        let data = try Data(contentsOf: fileURL)
        return try JSONDecoder().decode(SyncBackendConfig.self, from: data)
    }

    public func save(_ config: SyncBackendConfig) throws {
        let dir = fileURL.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let data = try JSONEncoder().encode(config)
        // Prefer complete data protection on iOS. Some locked-down / sandboxed macOS execution
        // contexts reject the protection-class temp-file operation (`_amkrtemp` -> EPERM); fall back
        // to a plain atomic write so config persistence still works. This JSON holds non-secret
        // location data only — credentials and the master key live in the Keychain-backed store.
        do {
            try data.write(to: fileURL, options: [.atomic, .completeFileProtection])
        } catch {
            try data.write(to: fileURL, options: .atomic)
        }
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: fileURL.path)
    }

    public func clear() throws {
        if FileManager.default.fileExists(atPath: fileURL.path) {
            try FileManager.default.removeItem(at: fileURL)
        }
    }
}

// MARK: - Identity & credential vault over `SecretStore`

public struct SyncIdentityVault: Sendable {
    private let store: any SecretStore

    public struct CredentialsSnapshot: Sendable, Equatable {
        fileprivate let values: [String: String?]

        fileprivate init(values: [String: String?]) {
            self.values = values
        }
    }

    public init(store: any SecretStore) {
        self.store = store
    }

    /// Loads (or creates and persists) the stable per-install `device_id`. Must be called
    /// BEFORE opening `HolmEngine` so `HlcClock.node_id` is stable across restarts.
    public func loadOrCreateDeviceId() throws -> String {
        if let existing = try store.loadSecret(for: SyncSecretAccounts.deviceId),
           SyncBlobName.isValidDeviceId(existing) {
            return existing
        }
        #if os(iOS)
        let prefix = "ios"
        #else
        let prefix = "mac"
        #endif
        let suffix = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased().prefix(12)
        let id = "\(prefix)-\(suffix)"
        try store.saveSecret(id, for: SyncSecretAccounts.deviceId)
        return id
    }

    public func loadMasterKey() throws -> Data? {
        guard let text = try store.loadSecret(for: SyncSecretAccounts.masterKey),
              let data = Data(base64Encoded: text), data.count == 32
        else { return nil }
        return data
    }

    public func loadMnemonic() throws -> String? {
        try store.loadSecret(for: SyncSecretAccounts.mnemonic)
    }

    public func saveKey(_ bundle: SyncKeyBundle) throws {
        try store.saveSecret(bundle.masterKey.base64EncodedString(), for: SyncSecretAccounts.masterKey)
        if let mnemonic = bundle.mnemonic {
            try store.saveSecret(mnemonic, for: SyncSecretAccounts.mnemonic)
        } else {
            try store.deleteSecret(for: SyncSecretAccounts.mnemonic)
        }
    }

    public func clearKey() throws {
        try store.deleteSecret(for: SyncSecretAccounts.masterKey)
        try store.deleteSecret(for: SyncSecretAccounts.mnemonic)
    }

    public func loadLastLocationId() throws -> String? {
        try store.loadSecret(for: SyncSecretAccounts.lastLocationId)
    }

    public func saveLastLocationId(_ identifier: String) throws {
        try store.saveSecret(identifier, for: SyncSecretAccounts.lastLocationId)
    }

    public func clearLastLocationId() throws {
        try store.deleteSecret(for: SyncSecretAccounts.lastLocationId)
    }

    public func saveCredentials(_ credentials: SyncBackendCredentials) throws {
        let previous = try captureCredentials()
        do {
            try clearCredentials()
            switch credentials {
            case .none:
                break
            case let .webDAV(username, password):
                try store.saveSecret(username, for: SyncSecretAccounts.webDAVUsername)
                try store.saveSecret(password, for: SyncSecretAccounts.webDAVPassword)
            case let .s3(accessKeyId, secretAccessKey, sessionToken):
                try store.saveSecret(accessKeyId, for: SyncSecretAccounts.s3AccessKeyId)
                try store.saveSecret(secretAccessKey, for: SyncSecretAccounts.s3SecretAccessKey)
                if let sessionToken, !sessionToken.isEmpty {
                    try store.saveSecret(sessionToken, for: SyncSecretAccounts.s3SessionToken)
                }
            }
        } catch {
            try? restoreCredentials(previous)
            throw error
        }
    }

    public func captureCredentials() throws -> CredentialsSnapshot {
        var values: [String: String?] = [:]
        for account in SyncSecretAccounts.allBackendCredentialAccounts {
            values[account] = try store.loadSecret(for: account)
        }
        return CredentialsSnapshot(values: values)
    }

    public func restoreCredentials(_ snapshot: CredentialsSnapshot) throws {
        for account in SyncSecretAccounts.allBackendCredentialAccounts {
            if let value = snapshot.values[account] ?? nil {
                try store.saveSecret(value, for: account)
            } else {
                try store.deleteSecret(for: account)
            }
        }
    }

    public func clearCredentials() throws {
        for account in SyncSecretAccounts.allBackendCredentialAccounts {
            try store.deleteSecret(for: account)
        }
    }

    public func hasCredentials(for kind: SyncBackendKind) -> Bool {
        switch kind {
        case .folder: true
        case .webDAV: ((try? store.loadSecret(for: SyncSecretAccounts.webDAVPassword)) ?? nil) != nil
        case .s3:
            ((try? store.loadSecret(for: SyncSecretAccounts.s3AccessKeyId)) ?? nil) != nil
                && ((try? store.loadSecret(for: SyncSecretAccounts.s3SecretAccessKey)) ?? nil) != nil
        }
    }
}

// MARK: - Transport factory

public struct SyncTransportEvents: Sendable {
    /// A stale folder bookmark was refreshed; persist the new data.
    public var bookmarkRefreshed: @Sendable (Data) -> Void
    /// Remote folder content changed (NSFilePresenter).
    public var remoteChanged: @Sendable () -> Void

    public init(
        bookmarkRefreshed: @escaping @Sendable (Data) -> Void = { _ in },
        remoteChanged: @escaping @Sendable () -> Void = {}
    ) {
        self.bookmarkRefreshed = bookmarkRefreshed
        self.remoteChanged = remoteChanged
    }
}

public protocol SyncTransportMaking: Sendable {
    /// - Parameter credentials: when non-nil the transport reads these (in-memory only) instead of the
    ///   persisted `SecretStore` — used by "test connection" so a trial never overwrites stored secrets.
    func makeTransport(
        for config: SyncBackendConfig,
        events: SyncTransportEvents,
        credentials: SyncBackendCredentials?
    ) throws -> any SyncTransport

    /// Canonical, secret-free location identifier used to distinguish reconnecting to the same
    /// backend from switching to a fresh backend (including re-picked bookmarks for the same folder).
    func locationIdentifier(for config: SyncBackendConfig) -> String
}

public extension SyncTransportMaking {
    func locationIdentifier(for config: SyncBackendConfig) -> String {
        config.fallbackLocationIdentifier
    }
}

/// In-memory `SecretStore` (never touches disk). Used for trial credentials.
public final class EphemeralSecretStore: SecretStore, Sendable {
    private let values: Mutex<[String: String]>

    public init(_ initial: [String: String] = [:]) {
        values = Mutex(initial)
    }

    public convenience init(credentials: SyncBackendCredentials) {
        var map: [String: String] = [:]
        switch credentials {
        case .none: break
        case let .webDAV(username, password):
            map[SyncSecretAccounts.webDAVUsername] = username
            map[SyncSecretAccounts.webDAVPassword] = password
        case let .s3(id, secret, token):
            map[SyncSecretAccounts.s3AccessKeyId] = id
            map[SyncSecretAccounts.s3SecretAccessKey] = secret
            if let token, !token.isEmpty { map[SyncSecretAccounts.s3SessionToken] = token }
        }
        self.init(map)
    }

    public func saveSecret(_ value: String, for account: String) throws { values.withLock { $0[account] = value } }
    public func loadSecret(for account: String) throws -> String? { values.withLock { $0[account] } }
    public func deleteSecret(for account: String) throws { values.withLock { _ = $0.removeValue(forKey: account) } }
}

public struct DefaultSyncTransportFactory: SyncTransportMaking {
    private let secretStore: any SecretStore
    private let http: any SyncHTTPClient
    private let bookmarkResolver: any BookmarkResolving

    public init(
        secretStore: any SecretStore,
        http: any SyncHTTPClient = URLSessionSyncHTTPClient(),
        bookmarkResolver: any BookmarkResolving = SystemBookmarkResolver()
    ) {
        self.secretStore = secretStore
        self.http = http
        self.bookmarkResolver = bookmarkResolver
    }

    public func makeTransport(
        for config: SyncBackendConfig,
        events: SyncTransportEvents,
        credentials: SyncBackendCredentials?
    ) throws -> any SyncTransport {
        let secretStore: any SecretStore = credentials.map { EphemeralSecretStore(credentials: $0) } ?? self.secretStore
        switch config {
        case let .folder(folder):
            let location = BookmarkFolderLocation(
                bookmark: folder.bookmark,
                resolver: bookmarkResolver,
                onBookmarkRefreshed: events.bookmarkRefreshed
            )
            return FolderSyncTransport(location: location)
        case let .webDAV(dav):
            try dav.validate()
            return WebDAVSyncTransport(config: dav, secretStore: secretStore, http: http)
        case let .s3(s3):
            try s3.validate()
            return S3CompatibleSyncTransport(config: s3, secretStore: secretStore, http: http)
        }
    }

    public func locationIdentifier(for config: SyncBackendConfig) -> String {
        if case let .folder(folder) = config,
           !folder.bookmark.isEmpty,
           let resolved = try? bookmarkResolver.resolve(folder.bookmark),
           resolved.url.isFileURL {
            let realPath = resolved.url.resolvingSymlinksInPath().standardizedFileURL.path
            return "folder-path:" + SyncBackendConfig.sha256Hex(Data(realPath.utf8))
        }
        return config.fallbackLocationIdentifier
    }
}
