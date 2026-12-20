import Foundation
import Synchronization

// MARK: - Blob naming (path-traversal safe)

public enum SyncBlobName {
    public static let fileExtension = "holmblob"
    private static let allowed: Set<Character> = Set(
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_.-"
    )

    /// Strict whitelist: `[A-Za-z0-9_.-]`, `.holmblob` suffix, no `/`, `\`, `..` or leading `.`.
    public static func isValid(_ name: String) -> Bool {
        guard !name.isEmpty, name.utf8.count <= 255 else { return false }
        guard name.hasSuffix("." + fileExtension), name.count > fileExtension.count + 1 else { return false }
        guard !name.hasPrefix("."), !name.contains("..") else { return false }
        return name.allSatisfy { allowed.contains($0) }
    }

    /// Validates a `device_id` (`[A-Za-z0-9_.-]`, 1...128, no `..`, no leading `.`).
    public static func isValidDeviceId(_ id: String) -> Bool {
        guard (1...128).contains(id.utf8.count), !id.hasPrefix("."), !id.contains("..") else { return false }
        return id.allSatisfy { allowed.contains($0) }
    }

    /// `true` when `name` was uploaded by `deviceId` (`<hlc>-<device_id>.holmblob`).
    public static func isOwnBlob(_ name: String, deviceId: String) -> Bool {
        name.hasSuffix("-\(deviceId).\(fileExtension)")
    }
}

// MARK: - Transport contract

public struct RemoteBlobDescriptor: Sendable, Equatable, Hashable {
    public let name: String
    public let sizeBytes: Int64
    public let etag: String?

    public init(name: String, sizeBytes: Int64, etag: String? = nil) {
        self.name = name
        self.sizeBytes = sizeBytes
        self.etag = etag
    }
}

public struct SyncListing: Sendable, Equatable {
    /// Blobs that can be downloaded right now.
    public var blobs: [RemoteBlobDescriptor]
    /// iCloud placeholders whose download was kicked off but have not materialised yet.
    public var awaitingDownloadCount: Int

    public init(blobs: [RemoteBlobDescriptor], awaitingDownloadCount: Int = 0) {
        self.blobs = blobs
        self.awaitingDownloadCount = awaitingDownloadCount
    }
}

public enum SyncUploadOutcome: Sendable, Equatable {
    case created
    /// An immutable blob with the same name already exists; nothing was written (idempotent).
    case alreadyExisted
}

public enum SyncTransportError: Error, LocalizedError, Sendable, Equatable {
    case invalidBlobName(String)
    case bookmarkInvalid(String)
    case bookmarkAccessDenied(code: Int, detail: String)
    case folderUnavailable(String)
    case coordinationCancelled
    case unauthorized(String)
    case notFound(String)
    case http(status: Int, detail: String)
    case invalidResponse(String)
    case credentialsMissing(String)
    case badConfiguration(String)
    case network(String)

    public var errorDescription: String? {
        switch self {
        case let .invalidBlobName(name): "非法同步文件名：\(name)"
        case let .bookmarkInvalid(detail): "同步文件夹授权已失效，请重新选择：\(detail)"
        case let .bookmarkAccessDenied(code, detail): "同步文件夹访问被拒绝（Cocoa \(code)）：\(detail)；请重新授权目录"
        case let .folderUnavailable(detail): "同步文件夹不可用：\(detail)"
        case .coordinationCancelled: "文件协调被取消"
        case let .unauthorized(detail): "同步服务认证失败：\(detail)"
        case let .notFound(detail): "同步资源不存在：\(detail)"
        case let .http(status, detail): "同步服务返回 HTTP \(status)：\(detail)"
        case let .invalidResponse(detail): "同步服务响应无法解析：\(detail)"
        case let .credentialsMissing(account): "缺少同步凭证：\(account)"
        case let .badConfiguration(detail): "同步配置无效：\(detail)"
        case let .network(detail): "网络错误：\(detail)"
        }
    }

    /// Whether retrying later (with backoff) can plausibly succeed without user action.
    public var isTransient: Bool {
        switch self {
        case .invalidBlobName, .bookmarkInvalid, .bookmarkAccessDenied, .unauthorized, .credentialsMissing, .badConfiguration:
            false
        case let .http(status, _):
            status == 408 || status == 429 || status >= 500
        case .folderUnavailable, .coordinationCancelled, .notFound, .invalidResponse, .network:
            true
        }
    }
}

public protocol SyncTransport: Sendable {
    /// Human-readable backend kind (for logs/UI), never contains secrets.
    var kindDescription: String { get }
    /// Verify connectivity and create the remote container (folder / `MKCOL` chain) if needed.
    func prepare() async throws
    func listBlobs() async throws -> SyncListing
    func download(name: String) async throws -> Data
    /// Immutable, idempotent upload.
    func upload(name: String, data: Data) async throws -> SyncUploadOutcome
}

// MARK: - HTTP seam (WebDAV + S3), injectable for tests

public struct SyncHTTPResponse: Sendable {
    public let status: Int
    public let headers: [String: String]
    public let body: Data

    public init(status: Int, headers: [String: String] = [:], body: Data = Data()) {
        self.status = status
        self.headers = headers
        self.body = body
    }

    public func header(_ name: String) -> String? {
        headers.first { $0.key.caseInsensitiveCompare(name) == .orderedSame }?.value
    }
}

public protocol SyncHTTPClient: Sendable {
    func send(_ request: URLRequest) async throws -> SyncHTTPResponse
    /// Policy- and size-aware exchange used by credential-bearing transports.
    ///
    /// The default implementation validates the initial URL against `policy` and enforces the
    /// response cap on the buffered body; the production `URLSessionSyncHTTPClient` overrides this
    /// to re-check every redirect hop and count bytes as they stream (cancelling early on overflow).
    func send(
        _ request: URLRequest,
        policy: SyncConnectionPolicy,
        maxResponseBytes: Int64?
    ) async throws -> SyncHTTPResponse
}

public extension SyncHTTPClient {
    func send(
        _ request: URLRequest,
        policy: SyncConnectionPolicy,
        maxResponseBytes: Int64?
    ) async throws -> SyncHTTPResponse {
        try SyncNetworkPolicy.requireAllowed(request.url, policy: policy)
        let response = try await send(request)
        if let maxResponseBytes {
            try SyncDownloadGuard.ensureDeclaredLengthAllowed(response.headers, maxBytes: maxResponseBytes)
            try SyncDownloadGuard.ensureBodyWithinCap(response.body, maxBytes: maxResponseBytes)
        }
        return response
    }
}

public struct URLSessionSyncHTTPClient: SyncHTTPClient {
    private let session: URLSession

    public init(session: URLSession? = nil) {
        if let session {
            self.session = session
        } else {
            let config = URLSessionConfiguration.ephemeral
            config.waitsForConnectivity = false
            config.timeoutIntervalForRequest = 30
            config.httpCookieStorage = nil
            self.session = URLSession(configuration: config)
        }
    }

    public func send(_ request: URLRequest) async throws -> SyncHTTPResponse {
        do {
            let (data, response) = try await session.data(for: request)
            guard let http = response as? HTTPURLResponse else {
                throw SyncTransportError.invalidResponse("非 HTTP 响应")
            }
            var headers: [String: String] = [:]
            for (key, value) in http.allHeaderFields {
                if let k = key as? String, let v = value as? String { headers[k] = v }
            }
            return SyncHTTPResponse(status: http.statusCode, headers: headers, body: data)
        } catch let error as SyncTransportError {
            throw error
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            throw SyncTransportError.network(error.localizedDescription)
        }
    }

    public func send(
        _ request: URLRequest,
        policy: SyncConnectionPolicy,
        maxResponseBytes: Int64?
    ) async throws -> SyncHTTPResponse {
        try SyncNetworkPolicy.requireAllowed(request.url, policy: policy)
        let performer = SyncPolicyHTTPPerformer(policy: policy, maxResponseBytes: maxResponseBytes)
        return try await withCheckedThrowingContinuation { continuation in
            performer.start(
                request: request,
                configuration: session.configuration,
                continuation: continuation
            )
        }
    }
}

/// Per-request `URLSessionDataDelegate` that enforces the connection policy on every redirect hop
/// and cancels a download as soon as the streaming byte total exceeds the cap. The performer is
/// retained by the suspended `send(...)` coroutine for the duration of the exchange.
final class SyncPolicyHTTPPerformer: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    private struct Snapshot {
        var status = 0
        var headers: [String: String] = [:]
        var body = Data()
        var denial: SyncTransportError?
    }

    private let policy: SyncConnectionPolicy
    private let maxBytes: Int64?
    private let counter: SyncByteCounter?
    private let state = Mutex(Snapshot())
    private let continuation = Mutex<CheckedContinuation<SyncHTTPResponse, Error>?>(nil)
    private let sessionBox = Mutex<URLSession?>(nil)

    init(policy: SyncConnectionPolicy, maxResponseBytes: Int64?) {
        self.policy = policy
        self.maxBytes = maxResponseBytes
        self.counter = maxResponseBytes.map(SyncByteCounter.init(maxBytes:))
    }

    func start(
        request: URLRequest,
        configuration: URLSessionConfiguration,
        continuation: CheckedContinuation<SyncHTTPResponse, Error>
    ) {
        self.continuation.withLock { $0 = continuation }
        let session = URLSession(configuration: configuration, delegate: self, delegateQueue: nil)
        sessionBox.withLock { $0 = session }
        session.dataTask(with: request).resume()
    }

    // MARK: Redirect policy + credential protection

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest,
        completionHandler: @escaping (URLRequest?) -> Void
    ) {
        let decision = SyncNetworkPolicy.redirectDecision(
            from: task.originalRequest?.url,
            to: request.url ?? URL(string: "about:blank")!,
            policy: policy
        )
        switch decision {
        case let .deny(reason):
            state.withLock { $0.denial = .badConfiguration(reason) }
            // Stop the exchange outright and veto the hop. `cancel()` guarantees the task completes
            // promptly even if the underlying protocol/network keeps producing data; the stored
            // denial wins in `didCompleteWithError`.
            task.cancel()
            completionHandler(nil)
        case let .follow(stripCredentials):
            // Cross-origin hops: drop credential headers one by one via Foundation's
            // `setValue(nil:forHTTPHeaderField:)`; same-origin hops pass through untouched.
            let next = SyncRedirectHeaderSanitizer.sanitized(
                request,
                stripCredentials: stripCredentials
            )
            completionHandler(next)
        }
    }

    // MARK: Response + streaming cap

    func urlSession(
        _ session: URLSession,
        dataTask: URLSessionDataTask,
        didReceive response: URLResponse,
        completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
    ) {
        guard let http = response as? HTTPURLResponse else {
            state.withLock { $0.denial = .invalidResponse("非 HTTP 响应") }
            completionHandler(.cancel)
            return
        }
        var headers: [String: String] = [:]
        for (key, value) in http.allHeaderFields {
            if let k = key as? String, let v = value as? String { headers[k] = v }
        }
        if let maxBytes {
            do {
                try SyncDownloadGuard.ensureDeclaredLengthAllowed(headers, maxBytes: maxBytes)
            } catch {
                state.withLock {
                    $0.denial = (error as? SyncTransportError) ?? .invalidResponse(error.localizedDescription)
                }
                completionHandler(.cancel)
                return
            }
        }
        state.withLock { $0.status = http.statusCode; $0.headers = headers }
        completionHandler(.allow)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        if record(data) {
            dataTask.cancel()
        }
    }

    /// Append a streamed chunk and return `true` once the cumulative total exceeds the cap.
    ///
    /// Split out from the delegate callback so the cumulative enforcement is unit-testable
    /// deterministically: `URLSession` coalesces small chunks in tests, so timing-based producer
    /// assertions cannot observe per-chunk cancellation.
    @discardableResult
    func record(_ data: Data) -> Bool {
        state.withLock { $0.body.append(data) }
        guard let counter else { return false }
        let overflow = counter.add(data.count)
        if overflow {
            let cap = maxBytes ?? SyncBlobLimits.maxBlobBytes
            state.withLock {
                $0.denial = .invalidResponse(
                    "响应累计字节超过 \(cap) 字节下载上限，已立即终止"
                )
            }
        }
        return overflow
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didCompleteWithError error: Error?
    ) {
        let snapshot = state.withLock { $0 }
        let resumeContinuation = continuation.withLock {
            let current = $0
            $0 = nil
            return current
        }
        let session = sessionBox.withLock {
            let current = $0
            $0 = nil
            return current
        }
        session?.finishTasksAndInvalidate()

        if let denial = snapshot.denial {
            resumeContinuation?.resume(throwing: denial)
            return
        }
        if let error {
            if error is CancellationError {
                resumeContinuation?.resume(throwing: CancellationError())
            } else {
                resumeContinuation?.resume(throwing: SyncTransportError.network(error.localizedDescription))
            }
            return
        }
        resumeContinuation?.resume(
            returning: SyncHTTPResponse(status: snapshot.status, headers: snapshot.headers, body: snapshot.body)
        )
    }
}

/// Map common non-success statuses to transport errors.
func mapHTTPFailure(_ response: SyncHTTPResponse, context: String) -> SyncTransportError {
    switch response.status {
    case 401, 403:
        .unauthorized("\(context) (HTTP \(response.status))")
    case 404:
        .notFound(context)
    default:
        .http(status: response.status, detail: context)
    }
}
