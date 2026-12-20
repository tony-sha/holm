import Darwin
import Foundation
import Synchronization

public enum FileSecretStoreError: Error, LocalizedError, Sendable, Equatable {
    case encodingFailed
    case decodingFailed(String)
    case posixFailure(operation: String, errnoValue: Int32)

    public var errorDescription: String? {
        switch self {
        case .encodingFailed:
            return "无法编码密钥存储数据"
        case let .decodingFailed(detail):
            return "密钥存储文件格式无效：\(detail)"
        case let .posixFailure(operation, errnoValue):
            let message = String(cString: strerror(errnoValue))
            return "密钥文件操作 \(operation) 失败：\(message) (\(errnoValue))"
        }
    }
}

/// Zero-prompt, atomic POSIX file-backed `SecretStore` for ad-hoc / unsigned macOS builds.
///
/// Security invariants:
/// - Parent directory is enforced to `0o700`.
/// - Writes create a temp inode directly with `O_WRONLY | O_CREAT | O_EXCL` and `0o600` (`S_IRUSR | S_IWUSR`),
///   then atomically replace `secrets.json` via POSIX `rename` (zero `0o644` race window).
/// - Reads detect any permission drift looser than `0o600` and immediately tighten via `chmod`.
/// - State access is synchronized via Swift 6 `Synchronization.Mutex`.
public final class FileSecretStore: SecretStore, Sendable {
    private struct Payload: Codable {
        var version: Int
        var secrets: [String: String]
    }

    public let baseDirectory: URL
    public var fileURL: URL {
        baseDirectory.appendingPathComponent("secrets.json", isDirectory: false)
    }

    private let mutex: Mutex<Void> = Mutex(())

    public init(baseDirectory: URL? = nil) {
        if let baseDirectory {
            self.baseDirectory = baseDirectory
        } else {
            self.baseDirectory = Self.defaultBaseDirectory()
        }
    }

    public static func defaultBaseDirectory() -> URL {
        if let appSupport = FileManager.default.urls(
            for: .applicationSupportDirectory,
            in: .userDomainMask
        ).first {
            return appSupport.appendingPathComponent("Holm", isDirectory: true)
        }
        return URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true)
            .appendingPathComponent("Holm", isDirectory: true)
    }

    public func saveSecret(_ value: String, for account: String) throws {
        try mutex.withLock { _ in
            try ensureDirectoryPermissionsLocked()
            var payload = try loadPayloadLocked() ?? Payload(version: 1, secrets: [:])
            payload.version = 1
            payload.secrets[account] = value
            try writePayloadAtomicallyLocked(payload)
        }
    }

    public func loadSecret(for account: String) throws -> String? {
        try mutex.withLock { _ in
            guard let payload = try loadPayloadLocked() else {
                return nil
            }
            return payload.secrets[account]
        }
    }

    public func deleteSecret(for account: String) throws {
        try mutex.withLock { _ in
            guard var payload = try loadPayloadLocked() else {
                return
            }
            guard payload.secrets.removeValue(forKey: account) != nil else {
                return
            }
            try ensureDirectoryPermissionsLocked()
            try writePayloadAtomicallyLocked(payload)
        }
    }

    // MARK: - Locked Helpers

    private func ensureDirectoryPermissionsLocked() throws {
        let dirPath = baseDirectory.path
        var st = stat()
        if stat(dirPath, &st) != 0 {
            try FileManager.default.createDirectory(
                at: baseDirectory,
                withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700]
            )
        }
        if stat(dirPath, &st) == 0 {
            let perms = st.st_mode & 0o777
            if perms != 0o700 {
                guard Darwin.chmod(dirPath, S_IRWXU) == 0 else {
                    throw FileSecretStoreError.posixFailure(operation: "chmod_dir", errnoValue: errno)
                }
            }
        }
    }

    private func loadPayloadLocked() throws -> Payload? {
        let targetPath = fileURL.path
        var st = stat()
        if stat(targetPath, &st) != 0 {
            if errno == ENOENT {
                return nil
            }
            throw FileSecretStoreError.posixFailure(operation: "stat", errnoValue: errno)
        }

        let mode = st.st_mode & 0o777
        if mode != 0o600 {
            guard Darwin.chmod(targetPath, S_IRUSR | S_IWUSR) == 0 else {
                throw FileSecretStoreError.posixFailure(operation: "chmod_file", errnoValue: errno)
            }
        }

        let data = try Data(contentsOf: fileURL)
        do {
            return try JSONDecoder().decode(Payload.self, from: data)
        } catch {
            throw FileSecretStoreError.decodingFailed(error.localizedDescription)
        }
    }

    private func writePayloadAtomicallyLocked(_ payload: Payload) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data: Data
        do {
            data = try encoder.encode(payload)
        } catch {
            throw FileSecretStoreError.encodingFailed
        }

        let tempURL = baseDirectory.appendingPathComponent(
            ".secrets.tmp.\(UUID().uuidString)",
            isDirectory: false
        )
        let tmpPath = tempURL.path
        let targetPath = fileURL.path

        let fd = Darwin.open(
            tmpPath,
            O_WRONLY | O_CREAT | O_EXCL,
            S_IRUSR | S_IWUSR
        )
        guard fd >= 0 else {
            throw FileSecretStoreError.posixFailure(operation: "open", errnoValue: errno)
        }

        var closed = false
        defer {
            if !closed {
                _ = Darwin.close(fd)
            }
        }

        do {
            try data.withUnsafeBytes { rawBuffer in
                guard let basePtr = rawBuffer.baseAddress else { return }
                var totalWritten = 0
                let count = rawBuffer.count
                while totalWritten < count {
                    let ptr = basePtr.advanced(by: totalWritten)
                    let written = Darwin.write(fd, ptr, count - totalWritten)
                    if written < 0 {
                        if errno == EINTR {
                            continue
                        }
                        throw FileSecretStoreError.posixFailure(operation: "write", errnoValue: errno)
                    }
                    totalWritten += written
                }
            }

            _ = Darwin.fsync(fd)
            guard Darwin.close(fd) == 0 else {
                closed = true
                throw FileSecretStoreError.posixFailure(operation: "close", errnoValue: errno)
            }
            closed = true

            guard Darwin.rename(tmpPath, targetPath) == 0 else {
                throw FileSecretStoreError.posixFailure(operation: "rename", errnoValue: errno)
            }
        } catch {
            _ = Darwin.unlink(tmpPath)
            throw error
        }
    }
}
