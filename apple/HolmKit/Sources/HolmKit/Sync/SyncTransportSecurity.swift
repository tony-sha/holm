import Foundation
import Synchronization

// MARK: - Shared blob size ceiling

/// Single source of truth for the maximum size of one encrypted sync blob.
///
/// Folder / iCloud Drive enforcement historically lived in
/// `FolderSyncTransport.maxBlobBytes` (64 MiB). WebDAV and S3 downloads reuse the same ceiling so
/// every backend rejects an oversized object before it can exhaust memory.
public enum SyncBlobLimits {
    public static let maxBlobBytes: Int64 = 64 * 1024 * 1024
}

// MARK: - Connection policy (HTTPS by default, explicit LAN plaintext opt-in)

/// Connection security policy shared by the credential-bearing WebDAV and S3 transports.
///
/// Default (`allowLANPlaintextHTTP == false`) requires HTTPS for every request and every redirect
/// hop. Cleartext HTTP is only retained as a deliberate compatibility path for self-hosted NAS /
/// MinIO-style servers on a trusted LAN: it must be explicitly enabled per backend and the target
/// host is validated against loopback / private / link-local ranges.
public struct SyncConnectionPolicy: Sendable, Equatable {
    /// Permit `http://` only when the host is a LAN / loopback / link-local address.
    public var allowLANPlaintextHTTP: Bool

    public init(allowLANPlaintextHTTP: Bool = false) {
        self.allowLANPlaintextHTTP = allowLANPlaintextHTTP
    }

    /// Secure default: HTTPS only.
    public static let httpsOnly = SyncConnectionPolicy(allowLANPlaintextHTTP: false)
}

/// Pure, unit-testable network classification and policy decisions. No networking is performed.
public enum SyncNetworkPolicy {
    /// Whether a host literal is a loopback, RFC1918 private, or link-local address, or a
    /// loopback / mDNS (`.local`) name. Plain hostnames that cannot be range-verified are rejected
    /// for the cleartext path.
    public static func isLANHost(_ rawHost: String) -> Bool {
        var host = rawHost.trimmingCharacters(in: .whitespaces)
        if host.hasPrefix("["), host.hasSuffix("]"), host.count >= 2 {
            host = String(host.dropFirst().dropLast())
        }
        let lower = host.lowercased()
        if lower == "localhost" || lower.hasSuffix(".local") { return true }

        var v4 = in_addr()
        if host.withCString({ inet_pton(AF_INET, $0, &v4) }) == 1 {
            let bytes = withUnsafeBytes(of: &v4) { Array($0) }
            return isPrivateIPv4(bytes)
        }

        var v6 = in6_addr()
        if host.withCString({ inet_pton(AF_INET6, $0, &v6) }) == 1 {
            let bytes = withUnsafeBytes(of: &v6) { Array($0) }
            if bytes.count == 16 {
                // IPv4-mapped IPv6 (::ffff:a.b.c.d): classify the embedded IPv4.
                if bytes[0...9].allSatisfy({ $0 == 0 }), bytes[10] == 0xFF, bytes[11] == 0xFF {
                    return isPrivateIPv4(Array(bytes[12...15]))
                }
                return isPrivateIPv6(bytes)
            }
        }
        return false
    }

    /// Whether `url` may be contacted under `policy` (used for the initial request and every
    /// redirect target alike).
    public static func allows(_ url: URL?, policy: SyncConnectionPolicy) -> Bool {
        guard let url, let scheme = url.scheme?.lowercased(), let host = url.host(), !host.isEmpty else {
            return false
        }
        switch scheme {
        case "https":
            return true
        case "http":
            return policy.allowLANPlaintextHTTP && isLANHost(host)
        default:
            return false
        }
    }

    /// Throwing variant used by configuration validation and the HTTP seam.
    public static func requireAllowed(_ url: URL?, policy: SyncConnectionPolicy) throws {
        guard allows(url, policy: policy) else {
            throw SyncTransportError.badConfiguration(rejectionReason(for: url, policy: policy))
        }
    }

    /// Actionable, secret-free reason for a denied URL.
    public static func rejectionReason(for url: URL?, policy: SyncConnectionPolicy) -> String {
        guard let url, let scheme = url.scheme?.lowercased() else {
            return "同步地址必须是 http(s) URL"
        }
        if scheme == "http" {
            if !policy.allowLANPlaintextHTTP {
                return "凭据型同步默认要求 HTTPS；如确为局域网 NAS，请显式开启“允许局域网明文 HTTP”"
            }
            let host = url.host() ?? ""
            return "明文 HTTP 仅允许本机或局域网地址（\(host) 不在 127/8、10/8、172.16/12、192.168/16、169.254/16 或 IPv6 私网范围内）"
        }
        return "同步地址协议不受支持：\(scheme)"
    }

    /// Decision for a redirect hop. `stripCredentials` is true when the origin changes, so an
    /// `Authorization` / session-token header is never forwarded to a different host.
    public enum RedirectDecision: Sendable, Equatable {
        case follow(stripCredentials: Bool)
        case deny(reason: String)
    }

    public static func redirectDecision(
        from original: URL?,
        to target: URL,
        policy: SyncConnectionPolicy
    ) -> RedirectDecision {
        guard allows(target, policy: policy) else {
            return .deny(reason: "重定向目标未通过连接策略：\(rejectionReason(for: target, policy: policy))")
        }
        return .follow(stripCredentials: originKey(original) != originKey(target))
    }

    /// Normalized scheme + host + port origin for cross-origin comparison.
    public static func originKey(_ url: URL?) -> String? {
        guard let url, let scheme = url.scheme?.lowercased(), let host = url.host()?.lowercased() else {
            return nil
        }
        let port = url.port ?? (scheme == "https" ? 443 : scheme == "http" ? 80 : nil)
        return port.map { "\(scheme)://\(host):\($0)" } ?? "\(scheme)://\(host)"
    }

    private static func isPrivateIPv4(_ b: [UInt8]) -> Bool {
        guard b.count == 4 else { return false }
        let a = b[0], c = b[1]
        if a == 127 { return true }                 // loopback 127.0.0.0/8
        if a == 10 { return true }                 // RFC1918 10.0.0.0/8
        if a == 172, (16...31).contains(c) { return true } // 172.16.0.0/12
        if a == 192, c == 168 { return true }      // 192.168.0.0/16
        if a == 169, c == 254 { return true }      // link-local 169.254.0.0/16
        return false
    }

    private static func isPrivateIPv6(_ b: [UInt8]) -> Bool {
        guard b.count == 16 else { return false }
        if b == [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1] { return true } // ::1
        if (b[0] & 0xFE) == 0xFC { return true }   // unique local fc00::/7
        if b[0] == 0xFE, (b[1] & 0xC0) == 0x80 { return true } // link-local fe80::/10
        return false
    }
}

// MARK: - Redirect request header sanitization

/// Removes credential-bearing headers from a redirect request before it is handed to `URLSession`.
///
/// Cross-origin redirects must never forward the original origin's credentials to a different
/// authority. Each sensitive field is removed individually through Foundation's supported
/// `URLRequest.setValue(_:forHTTPHeaderField:)` with a `nil` value; this deletes the field
/// case-insensitively (so any `authorization` / `Authorization` casing is covered) without
/// rebuilding or replacing the rest of the header dictionary. Same-origin redirects
/// (`stripCredentials == false`) are returned exactly as received, so every header is preserved.
public enum SyncRedirectHeaderSanitizer {
    /// Credential and session headers used by the WebDAV (`Authorization`) and S3
    /// (`Authorization` plus temporary-session `X-Amz-Security-Token`) transports.
    public static let sensitiveHeaderFields: [String] = [
        "Authorization",
        "X-Amz-Security-Token",
    ]

    /// Return a copy of `request` with every sensitive header removed when `stripCredentials`
    /// is `true`. When `stripCredentials` is `false` (same origin) the request is returned
    /// unchanged. Pure and synchronous so the cleanup is unit-testable without networking.
    public static func sanitized(_ request: URLRequest, stripCredentials: Bool) -> URLRequest {
        guard stripCredentials else { return request }
        var sanitized = request
        for field in sensitiveHeaderFields {
            sanitized.setValue(nil, forHTTPHeaderField: field)
        }
        return sanitized
    }
}

// MARK: - Download size guard (declared length + streaming cumulative bytes)

/// Stateless checks plus a thread-safe cumulative byte counter used by the streaming client.
public enum SyncDownloadGuard {
    /// Case-insensitive `Content-Length` value, if present and parseable.
    public static func declaredLength(_ headers: [String: String]) -> Int64? {
        guard let raw = headers.first(where: {
            $0.key.caseInsensitiveCompare("Content-Length") == .orderedSame
        })?.value else { return nil }
        return Int64(raw.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    /// Reject an explicit `Content-Length` that already exceeds the cap — before buffering the body.
    public static func ensureDeclaredLengthAllowed(_ headers: [String: String], maxBytes: Int64) throws {
        if let length = declaredLength(headers), length > maxBytes {
            throw SyncTransportError.invalidResponse(
                "响应声明长度 \(length) 字节，超过 \(maxBytes) 字节下载上限，已终止"
            )
        }
    }

    /// Final whole-body check for clients that buffer before returning (test seam / fallback).
    public static func ensureBodyWithinCap(_ body: Data, maxBytes: Int64) throws {
        if Int64(body.count) > maxBytes {
            throw SyncTransportError.invalidResponse(
                "响应体 \(body.count) 字节，超过 \(maxBytes) 字节下载上限，已终止"
            )
        }
    }
}

/// Cumulative byte counter. `add(_:)` returns `true` once the running total strictly exceeds the
/// cap, so the caller can cancel the task immediately rather than after buffering the whole body.
public final class SyncByteCounter: Sendable {
    private let maxBytes: Int64
    private let total = Mutex<Int64>(0)

    public init(maxBytes: Int64) { self.maxBytes = maxBytes }

    public var count: Int64 { total.withLock { $0 } }

    @discardableResult
    public func add(_ count: Int) -> Bool {
        total.withLock { current in
            current += Int64(count)
            return current > maxBytes
        }
    }
}
