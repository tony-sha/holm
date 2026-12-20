import CryptoKit
import Foundation

public struct S3SyncConfig: Codable, Sendable, Equatable, Hashable {
    /// e.g. `https://<account>.r2.cloudflarestorage.com` or `https://s3.us-east-1.amazonaws.com`.
    public var endpoint: String
    /// `auto` for Cloudflare R2.
    public var region: String
    public var bucket: String
    /// Key prefix ("folder"), e.g. `holm`. Normalised to `holm/`.
    public var prefix: String
    /// Path-style addressing (`endpoint/bucket/key`) works for R2/MinIO; set `false` for virtual-hosted style.
    public var usesPathStyle: Bool
    /// Explicit opt-in for cleartext HTTP on loopback / private / link-local LAN hosts (self-hosted MinIO/NAS).
    /// Defaults to `false` (HTTPS required). Absent in older saved configs decodes to `false`.
    public var allowLANPlaintextHTTP: Bool

    public init(
        endpoint: String,
        region: String = "auto",
        bucket: String,
        prefix: String = "holm",
        usesPathStyle: Bool = true,
        allowLANPlaintextHTTP: Bool = false
    ) {
        self.endpoint = endpoint
        self.region = region
        self.bucket = bucket
        self.prefix = prefix
        self.usesPathStyle = usesPathStyle
        self.allowLANPlaintextHTTP = allowLANPlaintextHTTP
    }

    var normalizedPrefix: String {
        let trimmed = prefix.split(separator: "/").map(String.init).filter { !$0.isEmpty }.joined(separator: "/")
        return trimmed.isEmpty ? "" : trimmed + "/"
    }

    public var connectionPolicy: SyncConnectionPolicy {
        SyncConnectionPolicy(allowLANPlaintextHTTP: allowLANPlaintextHTTP)
    }

    private enum CodingKeys: String, CodingKey {
        case endpoint, region, bucket, prefix, usesPathStyle, allowLANPlaintextHTTP
    }

    /// Explicit decoding so configs saved by older builds still load; the new opt-in defaults to secure `false`.
    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        endpoint = try container.decode(String.self, forKey: .endpoint)
        region = try container.decodeIfPresent(String.self, forKey: .region) ?? "auto"
        bucket = try container.decode(String.self, forKey: .bucket)
        prefix = try container.decodeIfPresent(String.self, forKey: .prefix) ?? "holm"
        usesPathStyle = try container.decodeIfPresent(Bool.self, forKey: .usesPathStyle) ?? true
        allowLANPlaintextHTTP =
            try container.decodeIfPresent(Bool.self, forKey: .allowLANPlaintextHTTP) ?? false
    }

    public func validate() throws {
        guard let url = URL(string: endpoint) else {
            throw SyncTransportError.badConfiguration("S3 Endpoint 必须是 http(s) URL")
        }
        try SyncNetworkPolicy.requireAllowed(url, policy: connectionPolicy)
        guard !bucket.isEmpty, bucket.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "-" || $0 == "." || $0 == "_" }) else {
            throw SyncTransportError.badConfiguration("Bucket 名称无效")
        }
        guard !region.isEmpty else { throw SyncTransportError.badConfiguration("Region 不能为空") }
        guard !normalizedPrefix.contains("..") else { throw SyncTransportError.badConfiguration("Prefix 不能包含 ..") }
    }
}

// MARK: - SigV4

/// Native CryptoKit AWS Signature V4 (service `s3`, unsigned-payload not used: payload hash always signed).
struct SigV4Signer: Sendable {
    let accessKeyId: String
    let secretAccessKey: String
    let sessionToken: String?
    let region: String
    let service: String

    init(accessKeyId: String, secretAccessKey: String, sessionToken: String? = nil, region: String, service: String = "s3") {
        self.accessKeyId = accessKeyId
        self.secretAccessKey = secretAccessKey
        self.sessionToken = sessionToken
        self.region = region
        self.service = service
    }

    private static let unreserved: Set<UInt8> = Set(
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~".utf8
    )

    /// RFC 3986 percent-encoding over the unreserved set `A-Za-z0-9-._~`.
    /// Deliberately NOT `CharacterSet.urlQueryAllowed` (which leaves `+ / =` unescaped).
    static func uriEncode(_ string: String, encodeSlash: Bool = true) -> String {
        var out = ""
        for byte in string.utf8 {
            if unreserved.contains(byte) {
                out.unicodeScalars.append(Unicode.Scalar(byte))
            } else if byte == UInt8(ascii: "/"), !encodeSlash {
                out.append("/")
            } else {
                out.append(String(format: "%%%02X", byte))
            }
        }
        return out
    }

    static func canonicalQueryString(_ items: [(String, String)]) -> String {
        let encoded: [(String, String)] = items.map { (uriEncode($0.0), uriEncode($0.1)) }
        let sorted: [(String, String)] = encoded.sorted { lhs, rhs in
            lhs.0 == rhs.0 ? lhs.1 < rhs.1 : lhs.0 < rhs.0
        }
        let pairs: [String] = sorted.map { pair in "\(pair.0)=\(pair.1)" }
        return pairs.joined(separator: "&")
    }

    static func sha256Hex(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    static func amzDate(_ date: Date) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = TimeZone(secondsFromGMT: 0)
        f.dateFormat = "yyyyMMdd'T'HHmmss'Z'"
        return f.string(from: date)
    }

    private func hmac(_ key: Data, _ message: String) -> Data {
        Data(HMAC<SHA256>.authenticationCode(for: Data(message.utf8), using: SymmetricKey(data: key)))
    }

    struct Signed {
        let canonicalRequest: String
        let stringToSign: String
        let signature: String
        /// Headers to add to the outgoing request.
        let headers: [String: String]
    }

    /// - Parameters:
    ///   - url: the exact request URL (its query must already be in canonical encoding).
    ///   - extraHeaders: additional headers to sign (e.g. `range`, `if-none-match`).
    func sign(
        method: String,
        url: URL,
        extraHeaders: [String: String] = [:],
        payloadHash: String,
        date: Date
    ) -> Signed {
        let stamp = Self.amzDate(date)
        let day = String(stamp.prefix(8))

        var host = url.host() ?? ""
        if let port = url.port, !((url.scheme == "https" && port == 443) || (url.scheme == "http" && port == 80)) {
            host += ":\(port)"
        }

        var signedHeaders: [String: String] = [
            "host": host,
            "x-amz-content-sha256": payloadHash,
            "x-amz-date": stamp,
        ]
        if let sessionToken { signedHeaders["x-amz-security-token"] = sessionToken }
        for (k, v) in extraHeaders { signedHeaders[k.lowercased()] = v.trimmingCharacters(in: .whitespaces) }

        let sortedNames = signedHeaders.keys.sorted()
        let canonicalHeaders = sortedNames.map { "\($0):\(signedHeaders[$0]!)\n" }.joined()
        let signedHeaderList = sortedNames.joined(separator: ";")

        let components = URLComponents(url: url, resolvingAgainstBaseURL: false)
        let rawPath = (components?.percentEncodedPath).flatMap { $0.removingPercentEncoding } ?? "/"
        let canonicalURI = rawPath.isEmpty ? "/" : Self.uriEncode(rawPath, encodeSlash: false)
        let queryPairs: [(String, String)] = (components?.queryItems ?? []).map { ($0.name, $0.value ?? "") }
        // `queryItems` returns decoded names/values, so re-encoding here is exactly one pass.
        let canonicalQuery = Self.canonicalQueryString(queryPairs)

        let canonicalRequest = [
            method, canonicalURI, canonicalQuery, canonicalHeaders, signedHeaderList, payloadHash,
        ].joined(separator: "\n")

        let scope = "\(day)/\(region)/\(service)/aws4_request"
        let stringToSign = [
            "AWS4-HMAC-SHA256", stamp, scope, Self.sha256Hex(Data(canonicalRequest.utf8)),
        ].joined(separator: "\n")

        let kDate = hmac(Data("AWS4\(secretAccessKey)".utf8), day)
        let kRegion = hmac(kDate, region)
        let kService = hmac(kRegion, service)
        let kSigning = hmac(kService, "aws4_request")
        let signature = hmac(kSigning, stringToSign).map { String(format: "%02x", $0) }.joined()

        var out: [String: String] = [
            "x-amz-date": stamp,
            "x-amz-content-sha256": payloadHash,
            "Authorization":
                "AWS4-HMAC-SHA256 Credential=\(accessKeyId)/\(scope), SignedHeaders=\(signedHeaderList), Signature=\(signature)",
        ]
        if let sessionToken { out["x-amz-security-token"] = sessionToken }
        return Signed(canonicalRequest: canonicalRequest, stringToSign: stringToSign, signature: signature, headers: out)
    }
}

// MARK: - Transport

public final class S3CompatibleSyncTransport: SyncTransport, Sendable {
    public let kindDescription = "S3 / Cloudflare R2"

    private let config: S3SyncConfig
    private let secretStore: any SecretStore
    private let http: any SyncHTTPClient
    private let now: @Sendable () -> Date

    public init(
        config: S3SyncConfig,
        secretStore: any SecretStore,
        http: any SyncHTTPClient = URLSessionSyncHTTPClient(),
        now: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.config = config
        self.secretStore = secretStore
        self.http = http
        self.now = now
    }

    // MARK: Request building

    private func makeURL(key: String?, query: [(String, String)]) throws -> URL {
        try config.validate()
        guard var components = URLComponents(string: config.endpoint) else {
            throw SyncTransportError.badConfiguration("S3 Endpoint 无效")
        }
        var path = components.percentEncodedPath
        while path.hasSuffix("/") { path.removeLast() }
        if config.usesPathStyle {
            path += "/" + SigV4Signer.uriEncode(config.bucket)
        } else {
            guard let host = components.host else { throw SyncTransportError.badConfiguration("S3 Endpoint 无主机名") }
            components.host = "\(config.bucket).\(host)"
        }
        path += "/"
        if let key { path += SigV4Signer.uriEncode(key, encodeSlash: false) }
        components.percentEncodedPath = path
        components.percentEncodedQuery = query.isEmpty ? nil : SigV4Signer.canonicalQueryString(query)
        guard let url = components.url else { throw SyncTransportError.badConfiguration("无法构造 S3 URL") }
        return url
    }

    private func signedRequest(
        method: String,
        url: URL,
        body: Data? = nil,
        extraHeaders: [String: String] = [:]
    ) throws -> URLRequest {
        // Credentials are read from the SecretStore only at request-build time.
        guard let accessKey = try secretStore.loadSecret(for: SyncSecretAccounts.s3AccessKeyId), !accessKey.isEmpty else {
            throw SyncTransportError.credentialsMissing(SyncSecretAccounts.s3AccessKeyId)
        }
        guard let secret = try secretStore.loadSecret(for: SyncSecretAccounts.s3SecretAccessKey), !secret.isEmpty else {
            throw SyncTransportError.credentialsMissing(SyncSecretAccounts.s3SecretAccessKey)
        }
        let token = try secretStore.loadSecret(for: SyncSecretAccounts.s3SessionToken).flatMap { $0.isEmpty ? nil : $0 }
        let signer = SigV4Signer(
            accessKeyId: accessKey,
            secretAccessKey: secret,
            sessionToken: token,
            region: config.region
        )
        let payloadHash = SigV4Signer.sha256Hex(body ?? Data())
        let signed = signer.sign(
            method: method,
            url: url,
            extraHeaders: extraHeaders,
            payloadHash: payloadHash,
            date: now()
        )
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.httpBody = body
        request.cachePolicy = .reloadIgnoringLocalCacheData
        for (k, v) in extraHeaders { request.setValue(v, forHTTPHeaderField: k) }
        for (k, v) in signed.headers { request.setValue(v, forHTTPHeaderField: k) }
        return request
    }

    private func key(for name: String) throws -> String {
        guard SyncBlobName.isValid(name) else { throw SyncTransportError.invalidBlobName(name) }
        return config.normalizedPrefix + name
    }

    // MARK: SyncTransport

    public func prepare() async throws {
        let url = try makeURL(key: nil, query: [("list-type", "2"), ("max-keys", "1"), ("prefix", config.normalizedPrefix)])
        let response = try await http.send(
            try signedRequest(method: "GET", url: url),
            policy: config.connectionPolicy,
            maxResponseBytes: nil
        )
        guard (200..<300).contains(response.status) else {
            throw mapHTTPFailure(response, context: "ListObjectsV2 (bucket \(config.bucket))")
        }
    }

    public func listBlobs() async throws -> SyncListing {
        var blobs: [RemoteBlobDescriptor] = []
        var token: String?
        let prefix = config.normalizedPrefix
        for _ in 0..<1000 {
            var query: [(String, String)] = [("list-type", "2"), ("prefix", prefix)]
            if let token { query.append(("continuation-token", token)) }
            let url = try makeURL(key: nil, query: query)
            let response = try await http.send(
                try signedRequest(method: "GET", url: url),
                policy: config.connectionPolicy,
                maxResponseBytes: nil
            )
            guard (200..<300).contains(response.status) else {
                throw mapHTTPFailure(response, context: "ListObjectsV2")
            }
            let page = try S3ListResultParser.parse(response.body)
            for item in page.items where item.key.hasPrefix(prefix) {
                let name = String(item.key.dropFirst(prefix.count))
                guard SyncBlobName.isValid(name) else { continue }
                blobs.append(RemoteBlobDescriptor(name: name, sizeBytes: item.size, etag: item.etag))
            }
            guard page.isTruncated, let next = page.nextContinuationToken, !next.isEmpty else { break }
            token = next
        }
        return SyncListing(blobs: blobs.sorted { $0.name < $1.name })
    }

    public func download(name: String) async throws -> Data {
        let url = try makeURL(key: try key(for: name), query: [])
        let response = try await http.send(
            try signedRequest(method: "GET", url: url),
            policy: config.connectionPolicy,
            maxResponseBytes: SyncBlobLimits.maxBlobBytes
        )
        guard (200..<300).contains(response.status) else {
            throw mapHTTPFailure(response, context: "GET \(name)")
        }
        return response.body
    }

    public func upload(name: String, data: Data) async throws -> SyncUploadOutcome {
        let url = try makeURL(key: try key(for: name), query: [])
        let request = try signedRequest(
            method: "PUT",
            url: url,
            body: data,
            extraHeaders: ["if-none-match": "*"]
        )
        let response = try await http.send(
            request,
            policy: config.connectionPolicy,
            maxResponseBytes: nil
        )
        switch response.status {
        case 200, 201, 204: return .created
        case 412: return .alreadyExisted
        default: throw mapHTTPFailure(response, context: "PUT \(name)")
        }
    }
}

// MARK: - ListObjectsV2 XML

final class S3ListResultParser: NSObject, XMLParserDelegate {
    struct Item: Equatable {
        var key = ""
        var size: Int64 = 0
        var etag: String?
    }

    struct Page {
        var items: [Item]
        var isTruncated: Bool
        var nextContinuationToken: String?
    }

    private var items: [Item] = []
    private var current: Item?
    private var isTruncated = false
    private var next: String?
    private var text = ""

    static func parse(_ data: Data) throws -> Page {
        let delegate = S3ListResultParser()
        let parser = XMLParser(data: data)
        parser.shouldProcessNamespaces = true
        parser.delegate = delegate
        guard parser.parse() else { throw SyncTransportError.invalidResponse("ListObjectsV2 XML 解析失败") }
        return Page(items: delegate.items, isTruncated: delegate.isTruncated, nextContinuationToken: delegate.next)
    }

    func parser(
        _ parser: XMLParser, didStartElement elementName: String, namespaceURI: String?,
        qualifiedName qName: String?, attributes attributeDict: [String: String] = [:]
    ) {
        text = ""
        if elementName == "Contents" { current = Item() }
    }

    func parser(_ parser: XMLParser, foundCharacters string: String) { text += string }

    func parser(
        _ parser: XMLParser, didEndElement elementName: String, namespaceURI: String?, qualifiedName qName: String?
    ) {
        let value = text.trimmingCharacters(in: .whitespacesAndNewlines)
        switch elementName {
        case "Key": current?.key = value
        case "Size": current?.size = Int64(value) ?? 0
        case "ETag": current?.etag = value.trimmingCharacters(in: CharacterSet(charactersIn: "\""))
        case "Contents":
            if let item = current { items.append(item) }
            current = nil
        case "IsTruncated": isTruncated = value.lowercased() == "true"
        case "NextContinuationToken": next = value
        default: break
        }
        text = ""
    }
}
