import Foundation
import Synchronization

public struct WebDAVSyncConfig: Codable, Sendable, Equatable, Hashable {
    /// e.g. `https://dav.example.com/remote.php/dav/files/me/`
    public var baseURL: String
    /// Directory below `baseURL`, e.g. `holm/sync`. Created level by level with `MKCOL`.
    public var remotePath: String
    /// Explicit opt-in for cleartext HTTP on loopback / private / link-local LAN hosts (NAS).
    /// Defaults to `false` (HTTPS required). Persisted; absent in configs written by older builds
    /// decodes to `false` so saved configs keep their shape and fail closed until the user opts in.
    public var allowLANPlaintextHTTP: Bool

    public init(
        baseURL: String,
        remotePath: String = "holm/sync",
        allowLANPlaintextHTTP: Bool = false
    ) {
        self.baseURL = baseURL
        self.remotePath = remotePath
        self.allowLANPlaintextHTTP = allowLANPlaintextHTTP
    }

    var pathComponents: [String] {
        remotePath.split(separator: "/").map(String.init).filter { !$0.isEmpty }
    }

    public var connectionPolicy: SyncConnectionPolicy {
        SyncConnectionPolicy(allowLANPlaintextHTTP: allowLANPlaintextHTTP)
    }

    private enum CodingKeys: String, CodingKey {
        case baseURL, remotePath, allowLANPlaintextHTTP
    }

    /// Explicit decoding so configs saved by older builds (which lack `allowLANPlaintextHTTP`)
    /// still load: the missing key defaults to the secure value `false`.
    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        baseURL = try container.decode(String.self, forKey: .baseURL)
        remotePath = try container.decodeIfPresent(String.self, forKey: .remotePath) ?? "holm/sync"
        allowLANPlaintextHTTP =
            try container.decodeIfPresent(Bool.self, forKey: .allowLANPlaintextHTTP) ?? false
    }

    public func validate() throws {
        guard let url = URL(string: baseURL) else {
            throw SyncTransportError.badConfiguration("WebDAV 地址必须是 http(s) URL")
        }
        try SyncNetworkPolicy.requireAllowed(url, policy: connectionPolicy)
        guard !pathComponents.contains(where: { $0 == ".." || $0 == "." }) else {
            throw SyncTransportError.badConfiguration("远端目录不能包含 . 或 ..")
        }
    }
}

public final class WebDAVSyncTransport: SyncTransport, Sendable {
    public let kindDescription = "WebDAV"

    private let config: WebDAVSyncConfig
    private let secretStore: any SecretStore
    private let http: any SyncHTTPClient
    private let directoryReady = Mutex(false)

    public init(
        config: WebDAVSyncConfig,
        secretStore: any SecretStore,
        http: any SyncHTTPClient = URLSessionSyncHTTPClient()
    ) {
        self.config = config
        self.secretStore = secretStore
        self.http = http
    }

    // MARK: URLs

    func collectionURL(depth: Int? = nil) throws -> URL {
        try config.validate()
        guard var url = URL(string: config.baseURL) else {
            throw SyncTransportError.badConfiguration("WebDAV 地址无效")
        }
        let components = config.pathComponents
        let count = depth ?? components.count
        for component in components.prefix(count) {
            url = url.appending(path: component, directoryHint: .isDirectory)
        }
        if !url.absoluteString.hasSuffix("/"), let slashed = URL(string: url.absoluteString + "/") { url = slashed }
        return url
    }

    private func blobURL(_ name: String) throws -> URL {
        guard SyncBlobName.isValid(name) else { throw SyncTransportError.invalidBlobName(name) }
        return try collectionURL().appending(path: name, directoryHint: .notDirectory)
    }

    // MARK: Request construction (credentials injected only here)

    private func makeRequest(url: URL, method: String, body: Data? = nil, headers: [String: String] = [:]) throws -> URLRequest {
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.httpBody = body
        request.cachePolicy = .reloadIgnoringLocalCacheData
        for (k, v) in headers { request.setValue(v, forHTTPHeaderField: k) }
        let username = try secretStore.loadSecret(for: SyncSecretAccounts.webDAVUsername) ?? ""
        guard let password = try secretStore.loadSecret(for: SyncSecretAccounts.webDAVPassword) else {
            throw SyncTransportError.credentialsMissing(SyncSecretAccounts.webDAVPassword)
        }
        if username.isEmpty {
            request.setValue("Bearer \(password)", forHTTPHeaderField: "Authorization")
        } else {
            let token = Data("\(username):\(password)".utf8).base64EncodedString()
            request.setValue("Basic \(token)", forHTTPHeaderField: "Authorization")
        }
        return request
    }

    // MARK: SyncTransport

    public func prepare() async throws {
        try await ensureDirectory()
    }

    /// Level-by-level `MKCOL` (`/holm/` then `/holm/sync/`), tolerating 405/301 "already exists".
    func ensureDirectory() async throws {
        if directoryReady.withLock({ $0 }) { return }
        let total = config.pathComponents.count
        if total > 0 {
            for depth in 1...total {
                let request = try makeRequest(url: try collectionURL(depth: depth), method: "MKCOL")
                let response = try await http.send(
                    request,
                    policy: config.connectionPolicy,
                    maxResponseBytes: nil
                )
                switch response.status {
                case 200, 201, 204, 301, 302, 307, 308, 405:
                    continue
                case 401, 403:
                    throw mapHTTPFailure(response, context: "MKCOL")
                default:
                    throw SyncTransportError.http(status: response.status, detail: "MKCOL /\(config.pathComponents.prefix(depth).joined(separator: "/"))/")
                }
            }
        }
        directoryReady.withLock { $0 = true }
    }

    public func listBlobs() async throws -> SyncListing {
        let dirURL = try collectionURL()
        let body = Data(
            """
            <?xml version="1.0" encoding="utf-8"?>\
            <d:propfind xmlns:d="DAV:"><d:prop><d:displayname/><d:getcontentlength/><d:getetag/><d:resourcetype/></d:prop></d:propfind>
            """.utf8
        )
        let request = try makeRequest(
            url: dirURL,
            method: "PROPFIND",
            body: body,
            headers: ["Depth": "1", "Content-Type": "application/xml; charset=utf-8"]
        )
        let response = try await http.send(
            request,
            policy: config.connectionPolicy,
            maxResponseBytes: nil
        )
        switch response.status {
        case 207, 200:
            let blobs = try WebDAVMultistatusParser.parse(response.body, directoryPath: dirURL.path)
            return SyncListing(blobs: blobs.sorted { $0.name < $1.name })
        case 404:
            return SyncListing(blobs: [])
        default:
            throw mapHTTPFailure(response, context: "PROPFIND")
        }
    }

    public func download(name: String) async throws -> Data {
        let request = try makeRequest(url: try blobURL(name), method: "GET")
        let response = try await http.send(
            request,
            policy: config.connectionPolicy,
            maxResponseBytes: SyncBlobLimits.maxBlobBytes
        )
        guard (200..<300).contains(response.status) else {
            throw mapHTTPFailure(response, context: "GET \(name)")
        }
        return response.body
    }

    public func upload(name: String, data: Data) async throws -> SyncUploadOutcome {
        try await ensureDirectory()
        let url = try blobURL(name)
        for attempt in 0..<2 {
            let request = try makeRequest(
                url: url,
                method: "PUT",
                body: data,
                headers: ["Content-Type": "application/octet-stream", "If-None-Match": "*"]
            )
            let response = try await http.send(
                request,
                policy: config.connectionPolicy,
                maxResponseBytes: nil
            )
            switch response.status {
            case 200, 201, 204:
                return .created
            case 412:
                return .alreadyExisted
            case 404 where attempt == 0, 409 where attempt == 0:
                // The directory vanished (manual cleanup / server reset): rebuild once.
                directoryReady.withLock { $0 = false }
                try await ensureDirectory()
            default:
                throw mapHTTPFailure(response, context: "PUT \(name)")
            }
        }
        throw SyncTransportError.http(status: 409, detail: "PUT \(name)")
    }
}

// MARK: - PROPFIND multistatus parsing

final class WebDAVMultistatusParser: NSObject, XMLParserDelegate {
    private struct Entry {
        var href = ""
        var displayName = ""
        var length: Int64 = 0
        var etag: String?
        var isCollection = false
    }

    private var entries: [Entry] = []
    private var current: Entry?
    private var text = ""
    private var inResourceType = false

    static func parse(_ data: Data, directoryPath: String) throws -> [RemoteBlobDescriptor] {
        let delegate = WebDAVMultistatusParser()
        let parser = XMLParser(data: data)
        parser.shouldProcessNamespaces = true
        parser.delegate = delegate
        guard parser.parse() else {
            throw SyncTransportError.invalidResponse("PROPFIND XML 解析失败")
        }
        let dir = normalizedPath(directoryPath)
        var result: [RemoteBlobDescriptor] = []
        var seen = Set<String>()
        for entry in delegate.entries where !entry.isCollection {
            let rawPath = URLComponents(string: entry.href)?.percentEncodedPath ?? entry.href
            var trimmedRawPath = rawPath
            while trimmedRawPath.count > 1, trimmedRawPath.hasSuffix("/") { trimmedRawPath.removeLast() }
            let decodedHrefPath = normalizedPath(trimmedRawPath.removingPercentEncoding ?? trimmedRawPath)
            if decodedHrefPath == dir { continue }

            let name: String
            if !entry.displayName.isEmpty {
                guard SyncBlobName.isValid(entry.displayName) else { continue }
                name = entry.displayName
            } else {
                let rawLast = trimmedRawPath.split(separator: "/").last.map(String.init) ?? ""
                guard let decodedLast = rawLast.removingPercentEncoding, SyncBlobName.isValid(decodedLast) else {
                    continue
                }
                name = decodedLast
            }
            guard seen.insert(name).inserted else { continue }
            result.append(RemoteBlobDescriptor(name: name, sizeBytes: entry.length, etag: entry.etag))
        }
        return result
    }

    private static func normalizedPath(_ path: String) -> String {
        var p = path.removingPercentEncoding ?? path
        while p.count > 1, p.hasSuffix("/") { p.removeLast() }
        return p
    }

    private static func local(_ name: String) -> String {
        (name.split(separator: ":").last.map(String.init) ?? name).lowercased()
    }

    func parser(
        _ parser: XMLParser,
        didStartElement elementName: String,
        namespaceURI: String?,
        qualifiedName qName: String?,
        attributes attributeDict: [String: String] = [:]
    ) {
        text = ""
        switch Self.local(elementName) {
        case "response": current = Entry()
        case "resourcetype": inResourceType = true
        case "collection" where inResourceType: current?.isCollection = true
        default: break
        }
    }

    func parser(_ parser: XMLParser, foundCharacters string: String) {
        text += string
    }

    func parser(
        _ parser: XMLParser,
        didEndElement elementName: String,
        namespaceURI: String?,
        qualifiedName qName: String?
    ) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        switch Self.local(elementName) {
        case "href": if current != nil, current?.href.isEmpty == true { current?.href = trimmed }
        case "displayname": current?.displayName = trimmed
        case "getcontentlength": current?.length = Int64(trimmed) ?? 0
        case "getetag": current?.etag = trimmed.isEmpty ? nil : trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "\""))
        case "resourcetype": inResourceType = false
        case "response":
            if let entry = current { entries.append(entry) }
            current = nil
        default: break
        }
        text = ""
    }
}
