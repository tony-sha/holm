import CryptoKit
import Foundation
import Synchronization
import Testing
@testable import HolmKit

// MARK: - Test doubles

private final class RecordingHTTPClient: SyncHTTPClient, Sendable {
    struct Exchange: Sendable {
        let method: String
        let url: URL
        let headers: [String: String]
        let body: Data
    }

    private let handler: @Sendable (URLRequest) throws -> SyncHTTPResponse
    private let recorded = Mutex<[Exchange]>([])

    init(handler: @escaping @Sendable (URLRequest) throws -> SyncHTTPResponse) {
        self.handler = handler
    }

    var exchanges: [Exchange] { recorded.withLock { $0 } }

    func send(_ request: URLRequest) async throws -> SyncHTTPResponse {
        let exchange = Exchange(
            method: request.httpMethod ?? "GET",
            url: request.url!,
            headers: request.allHTTPHeaderFields ?? [:],
            body: request.httpBody ?? Data()
        )
        recorded.withLock { $0.append(exchange) }
        return try handler(request)
    }
}

private final class InMemorySecretStore: SecretStore, Sendable {
    private let storage: Mutex<[String: String]>

    init(_ initial: [String: String] = [:]) {
        storage = Mutex(initial)
    }

    func saveSecret(_ value: String, for account: String) throws {
        storage.withLock { $0[account] = value }
    }

    func loadSecret(for account: String) throws -> String? {
        storage.withLock { $0[account] }
    }

    func deleteSecret(for account: String) throws {
        storage.withLock { _ = $0.removeValue(forKey: account) }
    }
}

// MARK: - T-SW-TRANS-01: Folder, WebDAV, and S3/R2 Transports

@Suite("Sync Transport Layer Tests (T-SW-TRANS-01)")
struct SyncTransportsTests {
    private func makeTempDir() throws -> URL {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-sync-trans-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    // MARK: FolderSyncTransport

    @Test("FolderSyncTransport rejects path traversal, hidden files, and invalid names")
    func testFolderRejectsIllegalBlobNames() async throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let transport = FolderSyncTransport(location: StaticFolderLocation(url: dir))
        try await transport.prepare()

        let illegalNames = [
            "../evil.holmblob",
            "..\\evil.holmblob",
            "sub/file.holmblob",
            ".hidden.holmblob",
            "not_a_blob.txt",
            "bad name.holmblob",
            "",
        ]
        for bad in illegalNames {
            await #expect(throws: SyncTransportError.invalidBlobName(bad)) {
                _ = try await transport.upload(name: bad, data: Data([1, 2, 3]))
            }
            await #expect(throws: SyncTransportError.invalidBlobName(bad)) {
                _ = try await transport.download(name: bad)
            }
        }
    }

    @Test("FolderSyncTransport uploads atomically, is idempotent, wakes .icloud placeholders, and ignores symlinks")
    func testFolderUploadIdempotencyAndICloudPlaceholder() async throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        // Place an iCloud placeholder, an already-materialised blob, a temp file, and a symlink.
        let placeholder = dir.appendingPathComponent(".0002-ios_1.holmblob.icloud")
        try Data("placeholder".utf8).write(to: placeholder)
        try Data([9, 9]).write(to: dir.appendingPathComponent(".tmp.partial"))
        let outsideTarget = dir.deletingLastPathComponent().appendingPathComponent("outside-\(UUID().uuidString).holmblob")
        try Data("outside".utf8).write(to: outsideTarget)
        defer { try? FileManager.default.removeItem(at: outsideTarget) }
        try FileManager.default.createSymbolicLink(
            at: dir.appendingPathComponent("0003-symlink.holmblob"),
            withDestinationURL: outsideTarget
        )

        let woken = Mutex<[String]>([])
        let transport = FolderSyncTransport(
            location: StaticFolderLocation(url: dir),
            placeholderDownloader: { url in
                woken.withLock { $0.append(url.lastPathComponent) }
            }
        )

        let payload = Data("HLM1-encrypted-bytes".utf8)
        let firstOutcome = try await transport.upload(name: "0001-mac_1.holmblob", data: payload)
        #expect(firstOutcome == .created)

        // Idempotent re-upload of immutable blob with matching size skips rewrite.
        let secondOutcome = try await transport.upload(name: "0001-mac_1.holmblob", data: payload)
        #expect(secondOutcome == .alreadyExisted)

        let listing = try await transport.listBlobs()
        #expect(listing.blobs.map(\.name) == ["0001-mac_1.holmblob"])
        #expect(listing.awaitingDownloadCount == 1)
        #expect(woken.withLock { $0 } == ["0002-ios_1.holmblob"])

        let downloaded = try await transport.download(name: "0001-mac_1.holmblob")
        #expect(downloaded == payload)

        // Downloading a placeholder-only item triggers wakeup and throws transient folderUnavailable.
        do {
            _ = try await transport.download(name: "0002-ios_1.holmblob")
            Issue.record("Expected folderUnavailable while placeholder downloads")
        } catch let error as SyncTransportError {
            #expect(error.isTransient)
            if case .folderUnavailable = error {} else {
                Issue.record("Unexpected error: \(error)")
            }
        }
    }

    @Test("FolderSyncTransport NSFileCoordinator runs off Swift cooperative pool under concurrent load")
    func testFolderConcurrentCoordinationDoesNotDeadlock() async throws {
        let dir = try makeTempDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let transport = FolderSyncTransport(location: StaticFolderLocation(url: dir))
        try await transport.prepare()

        try await withThrowingTaskGroup(of: Void.self) { group in
            for idx in 0..<16 {
                group.addTask {
                    let name = String(format: "%04d-dev_a.holmblob", idx)
                    let bytes = Data("payload-\(idx)".utf8)
                    _ = try await transport.upload(name: name, data: bytes)
                    let readBack = try await transport.download(name: name)
                    #expect(readBack == bytes)
                }
            }
            try await group.waitForAll()
        }

        let listing = try await transport.listBlobs()
        #expect(listing.blobs.count == 16)
    }

    // MARK: WebDAVSyncTransport

    @Test("WebDAVSyncTransport falls back to href when displayname missing, runs level-by-level MKCOL, and handles 412 idempotency")
    func testWebDAVPropfindFallbackMkcolAndIdempotency() async throws {
        let secrets = InMemorySecretStore([
            SyncSecretAccounts.webDAVUsername: "alice",
            SyncSecretAccounts.webDAVPassword: "app-password-secret",
        ])

        let http = RecordingHTTPClient { request in
            let method = request.httpMethod ?? "GET"
            let path = request.url?.path ?? ""
            switch method {
            case "MKCOL":
                // First level already exists (405); second level newly created (201).
                return SyncHTTPResponse(status: path.hasSuffix("/holm/") ? 405 : 201)
            case "PROPFIND":
                // Entry 1: collection itself (must be filtered).
                // Entry 2: Nginx/Alist-style entry with NO <D:displayname>, percent-encoded href.
                // Entry 3: standard entry with <D:displayname>.
                // Entry 4: illegal traversal name (must be filtered).
                let xml = """
                <?xml version="1.0" encoding="utf-8"?>
                <D:multistatus xmlns:D="DAV:">
                  <D:response>
                    <D:href>/dav/holm/sync/</D:href>
                    <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat>
                  </D:response>
                  <D:response>
                    <D:href>/dav/holm/sync/0001-ios_phone%2E1.holmblob</D:href>
                    <D:propstat><D:prop><D:getcontentlength>42</D:getcontentlength><D:getetag>"etag-1"</D:getetag></D:prop></D:propstat>
                  </D:response>
                  <D:response>
                    <D:href>/dav/holm/sync/ignored-href-name</D:href>
                    <D:propstat><D:prop><D:displayname>0002-mac_1.holmblob</D:displayname><D:getcontentlength>99</D:getcontentlength></D:prop></D:propstat>
                  </D:response>
                  <D:response>
                    <D:href>/dav/holm/sync/..%2Fevil.holmblob</D:href>
                    <D:propstat><D:prop><D:displayname>../evil.holmblob</D:displayname></D:prop></D:propstat>
                  </D:response>
                  <D:response>
                    <D:href>/dav/holm/sync/..%2Fevil2.holmblob</D:href>
                    <D:propstat><D:prop><D:getcontentlength>5</D:getcontentlength></D:prop></D:propstat>
                  </D:response>
                </D:multistatus>
                """
                return SyncHTTPResponse(status: 207, body: Data(xml.utf8))
            case "PUT":
                if path.hasSuffix("0003-existing.holmblob") {
                    return SyncHTTPResponse(status: 412)
                }
                return SyncHTTPResponse(status: 201)
            case "GET":
                return SyncHTTPResponse(status: 200, body: Data("remote-bytes".utf8))
            default:
                return SyncHTTPResponse(status: 400)
            }
        }

        let transport = WebDAVSyncTransport(
            config: WebDAVSyncConfig(baseURL: "https://dav.example.com/dav", remotePath: "holm/sync"),
            secretStore: secrets,
            http: http
        )
        try await transport.prepare()

        let mkcolURLs = http.exchanges.filter { $0.method == "MKCOL" }.map(\.url.absoluteString)
        #expect(mkcolURLs == ["https://dav.example.com/dav/holm/", "https://dav.example.com/dav/holm/sync/"])
        #expect(http.exchanges.first?.headers["Authorization"]?.hasPrefix("Basic ") == true)

        let listing = try await transport.listBlobs()
        #expect(listing.blobs.map(\.name) == ["0001-ios_phone.1.holmblob", "0002-mac_1.holmblob"])
        #expect(listing.blobs.first?.etag == "etag-1")
        #expect(listing.blobs.first?.sizeBytes == 42)

        #expect(try await transport.upload(name: "0003-new.holmblob", data: Data([1, 2])) == .created)
        #expect(try await transport.upload(name: "0003-existing.holmblob", data: Data([1, 2])) == .alreadyExisted)
        #expect(try await transport.download(name: "0001-ios_phone.1.holmblob") == Data("remote-bytes".utf8))
    }

    // MARK: S3CompatibleSyncTransport (SigV4 + continuation-token RFC 3986)

    @Test("SigV4Signer percent-encodes + / = in continuation-token and matches deterministic HMAC-SHA256 vector")
    func testSigV4ContinuationTokenRFC3986Vector() throws {
        // P2-3 regression: continuation-token with +, /, = MUST be encoded as %2B, %2F, %3D in canonical query.
        let signer = SigV4Signer(
            accessKeyId: "AKIAIOSFODNN7EXAMPLE",
            secretAccessKey: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            region: "auto"
        )
        let query = SigV4Signer.canonicalQueryString([
            ("list-type", "2"),
            ("prefix", "holm/"),
            ("continuation-token", "1abc+def/ghi=="),
        ])
        #expect(query == "continuation-token=1abc%2Bdef%2Fghi%3D%3D&list-type=2&prefix=holm%2F")

        var components = URLComponents(string: "https://acct.r2.cloudflarestorage.com/my-bucket/")!
        components.percentEncodedQuery = query
        let fixedDate = Date(timeIntervalSince1970: 1_700_000_000) // 2023-11-14T22:13:20Z
        let emptyHash = SigV4Signer.sha256Hex(Data())
        let signed = signer.sign(method: "GET", url: components.url!, payloadHash: emptyHash, date: fixedDate)

        let expectedCanonicalRequest = [
            "GET",
            "/my-bucket/",
            "continuation-token=1abc%2Bdef%2Fghi%3D%3D&list-type=2&prefix=holm%2F",
            "host:acct.r2.cloudflarestorage.com\nx-amz-content-sha256:\(emptyHash)\nx-amz-date:20231114T221320Z\n",
            "host;x-amz-content-sha256;x-amz-date",
            emptyHash,
        ].joined(separator: "\n")
        #expect(signed.canonicalRequest == expectedCanonicalRequest)

        let expectedStringToSign = [
            "AWS4-HMAC-SHA256",
            "20231114T221320Z",
            "20231114/auto/s3/aws4_request",
            SigV4Signer.sha256Hex(Data(expectedCanonicalRequest.utf8)),
        ].joined(separator: "\n")
        #expect(signed.stringToSign == expectedStringToSign)

        // Independent HMAC-SHA256 reference computation:
        func hmac(_ key: Data, _ msg: String) -> Data {
            Data(HMAC<SHA256>.authenticationCode(for: Data(msg.utf8), using: SymmetricKey(data: key)))
        }
        let kDate = hmac(Data("AWS4wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".utf8), "20231114")
        let kRegion = hmac(kDate, "auto")
        let kService = hmac(kRegion, "s3")
        let kSigning = hmac(kService, "aws4_request")
        let expectedSig = hmac(kSigning, expectedStringToSign).map { String(format: "%02x", $0) }.joined()
        #expect(signed.signature == expectedSig)
    }

    @Test("S3CompatibleSyncTransport paginates ListObjectsV2 with +/= token and handles 412 idempotent PUT")
    func testS3PaginationAndUploadIdempotency() async throws {
        let secrets = InMemorySecretStore([
            SyncSecretAccounts.s3AccessKeyId: "AKID_TEST",
            SyncSecretAccounts.s3SecretAccessKey: "SECRET_TEST",
        ])

        let http = RecordingHTTPClient { request in
            let method = request.httpMethod ?? "GET"
            let urlStr = request.url?.absoluteString ?? ""
            if method == "PUT" {
                return SyncHTTPResponse(status: urlStr.hasSuffix("0002-dup.holmblob") ? 412 : 200)
            }
            if urlStr.contains("continuation-token=tok%2B1%2F2%3D") {
                let page2 = """
                <ListBucketResult>
                  <IsTruncated>false</IsTruncated>
                  <Contents><Key>holm/0002-b.holmblob</Key><Size>20</Size><ETag>"e2"</ETag></Contents>
                </ListBucketResult>
                """
                return SyncHTTPResponse(status: 200, body: Data(page2.utf8))
            }
            let page1 = """
            <ListBucketResult>
              <IsTruncated>true</IsTruncated>
              <NextContinuationToken>tok+1/2=</NextContinuationToken>
              <Contents><Key>holm/0001-a.holmblob</Key><Size>10</Size><ETag>"e1"</ETag></Contents>
              <Contents><Key>holm/../bad.holmblob</Key><Size>99</Size></Contents>
            </ListBucketResult>
            """
            return SyncHTTPResponse(status: 200, body: Data(page1.utf8))
        }

        let transport = S3CompatibleSyncTransport(
            config: S3SyncConfig(endpoint: "https://acct.r2.cloudflarestorage.com", region: "auto", bucket: "holm-bucket", prefix: "holm"),
            secretStore: secrets,
            http: http
        )
        let listing = try await transport.listBlobs()
        #expect(listing.blobs.map(\.name) == ["0001-a.holmblob", "0002-b.holmblob"])
        #expect(http.exchanges.count == 2)
        #expect(http.exchanges[1].url.absoluteString.contains("continuation-token=tok%2B1%2F2%3D"))

        #expect(try await transport.upload(name: "0001-new.holmblob", data: Data([1])) == .created)
        #expect(try await transport.upload(name: "0002-dup.holmblob", data: Data([1])) == .alreadyExisted)
    }
}
