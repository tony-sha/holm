import Foundation
import Synchronization
import Testing
@testable import HolmKit

// MARK: - Test doubles

private final class HardeningSecretStore: SecretStore, Sendable {
    private let storage = Mutex<[String: String]>([:])
    init(_ initial: [String: String] = [:]) { storage.withLock { $0 = initial } }
    func saveSecret(_ value: String, for account: String) throws { storage.withLock { $0[account] = value } }
    func loadSecret(for account: String) throws -> String? { storage.withLock { $0[account] } }
    func deleteSecret(for account: String) throws { storage.withLock { _ = $0.removeValue(forKey: account) } }
}

/// Buffering fake that only implements the base seam; the protocol default enforces policy + cap.
private final class HardeningFakeClient: SyncHTTPClient, Sendable {
    private let handler: @Sendable (URLRequest) -> SyncHTTPResponse
    private let recorded = Mutex<[URLRequest]>([])

    init(handler: @escaping @Sendable (URLRequest) -> SyncHTTPResponse) { self.handler = handler }

    func send(_ request: URLRequest) async throws -> SyncHTTPResponse {
        recorded.withLock { $0.append(request) }
        return handler(request)
    }

    var exchanges: [URLRequest] { recorded.withLock { $0 } }
}

/// `URLProtocol` stub that can serve redirects and slowly streamed chunks (no real network).
private final class HardeningMockURLProtocol: URLProtocol, @unchecked Sendable {
    struct RequestInfo: Sendable {
        let method: String
        let url: String
        let authorization: String?
        let securityToken: String?
    }

    static let handlerLock = Mutex<(@Sendable (URLRequest, HardeningMockURLProtocol) -> Void)?>(nil)
    static let infoLock = Mutex<[RequestInfo]>([])

    static func reset() {
        handlerLock.withLock { $0 = nil }
        infoLock.withLock { $0 = [] }
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let handler = Self.handlerLock.withLock { $0 }
        guard let handler else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        Self.infoLock.withLock {
            $0.append(RequestInfo(
                method: request.httpMethod ?? "GET",
                url: request.url?.absoluteString ?? "",
                authorization: request.value(forHTTPHeaderField: "Authorization"),
                securityToken: request.value(forHTTPHeaderField: "X-Amz-Security-Token")
            ))
        }
        handler(request, self)
    }

    override func stopLoading() {
        // URLSession cancels the stub when the performer aborts an over-cap stream.
    }

    func finish(status: Int = 200, headers: [String: String] = [:], body: Data = Data()) {
        let response = HTTPURLResponse(
            url: request.url!, statusCode: status, httpVersion: nil, headerFields: headers
        )!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: body)
        client?.urlProtocolDidFinishLoading(self)
    }

    func redirect(to location: String, status: Int = 302) {
        let target = URL(string: location)!
        let response = HTTPURLResponse(
            url: request.url!, statusCode: status, httpVersion: nil,
            headerFields: ["Location": location]
        )!
        // Mirror a real redirect: the redirected request starts from the original request's
        // headers. A headerless redirect fixture cannot expose a failed cleanup (D1 blind spot).
        var redirected = URLRequest(url: target)
        for (key, value) in request.allHTTPHeaderFields ?? [:] {
            redirected.setValue(value, forHTTPHeaderField: key)
        }
        client?.urlProtocol(
            self,
            wasRedirectedTo: redirected,
            redirectResponse: response,
        )
    }
}

// MARK: - Helpers

private func makeMockHTTPClient() -> URLSessionSyncHTTPClient {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [HardeningMockURLProtocol.self]
    return URLSessionSyncHTTPClient(session: URLSession(configuration: config))
}

private func expectInvalidResponseCap(_ body: @escaping () async throws -> Void) async {
    do {
        try await body()
        Issue.record("Expected an oversized-response error")
    } catch let error as SyncTransportError {
        if case .invalidResponse = error {
            // expected
        } else {
            Issue.record("Expected invalidResponse cap error, got \(error)")
        }
    } catch {
        Issue.record("Expected SyncTransportError, got \(error)")
    }
}

// MARK: - Tests

@Suite("Transport hardening: size cap + connection policy", .serialized)
struct SyncTransportHardeningTests {
    // MARK: Shared cap

    @Test("Folder and HTTP transports share the same 64 MiB blob ceiling")
    func testSharedBlobCapIsConsistent() {
        #expect(SyncBlobLimits.maxBlobBytes == 64 * 1024 * 1024)
        #expect(FolderSyncTransport.maxBlobBytes == Int(SyncBlobLimits.maxBlobBytes))
    }

    // MARK: Length declaration

    @Test("Declared Content-Length over the cap is rejected; at/under cap is accepted")
    func testDeclaredLengthGuard() throws {
        let cap: Int64 = 16
        try SyncDownloadGuard.ensureDeclaredLengthAllowed(["Content-Length": "16"], maxBytes: cap)
        try SyncDownloadGuard.ensureDeclaredLengthAllowed(["content-length": "0"], maxBytes: cap)
        try SyncDownloadGuard.ensureDeclaredLengthAllowed([:], maxBytes: cap)

        do {
            try SyncDownloadGuard.ensureDeclaredLengthAllowed(["Content-Length": "17"], maxBytes: cap)
            Issue.record("Expected declared-length rejection")
        } catch let error as SyncTransportError {
            if case .invalidResponse = error {} else { Issue.record("Unexpected \(error)") }
        }
    }

    @Test("Streaming byte counter enforces cumulative total strictly over cap")
    func testStreamingCumulativeCounter() {
        let counter = SyncByteCounter(maxBytes: 16)
        #expect(counter.add(8) == false)
        #expect(counter.add(8) == false) // exactly at cap is allowed
        #expect(counter.count == 16)
        #expect(counter.add(1) == true)  // first byte beyond cap triggers abort
        #expect(counter.count == 17)
    }

    @Test("Real client aborts on an oversized declared length before streaming the body")
    func testRealClientRejectsOversizedDeclaredLength() async throws {
        HardeningMockURLProtocol.reset()
        HardeningMockURLProtocol.handlerLock.withLock { handler in
            handler = { _, proto in
                proto.finish(status: 200, headers: ["Content-Length": "100"], body: Data(repeating: 0x61, count: 100))
            }
        }
        defer { HardeningMockURLProtocol.reset() }

        let client = makeMockHTTPClient()
        let request = URLRequest(url: URL(string: "https://dav.example.com/blob.holmblob")!)
        await expectInvalidResponseCap {
            _ = try await client.send(request, policy: .httpsOnly, maxResponseBytes: 16)
        }
    }

    @Test("Performer gate aborts exactly when streamed cumulative bytes cross the cap")
    func testPerformerStreamingGateBoundary() {
        // Drive the real delegate chunk gate directly: URLSession coalesces small chunks in tests,
        // so the boundary is asserted deterministically here rather than via producer timing.
        let performer = SyncPolicyHTTPPerformer(policy: .httpsOnly, maxResponseBytes: 16)
        #expect(performer.record(Data(repeating: 0x62, count: 8)) == false)
        #expect(performer.record(Data(repeating: 0x62, count: 8)) == false) // exactly at cap
        #expect(performer.record(Data([0x01])) == true)                  // first byte past cap
    }

    @Test("Real client rejects an oversized body when Content-Length is absent")
    func testRealClientRejectsOversizedBodyWithoutLengthDeclaration() async throws {
        HardeningMockURLProtocol.reset()
        HardeningMockURLProtocol.handlerLock.withLock { handler in
            handler = { _, proto in
                // No Content-Length: enforcement must come from the cumulative byte counter.
                proto.finish(status: 200, headers: [:], body: Data(repeating: 0x62, count: 72))
            }
        }
        defer { HardeningMockURLProtocol.reset() }

        let client = makeMockHTTPClient()
        let request = URLRequest(url: URL(string: "https://dav.example.com/blob.holmblob")!)
        await expectInvalidResponseCap {
            _ = try await client.send(request, policy: .httpsOnly, maxResponseBytes: 16)
        }
    }

    @Test("Real client accepts a body exactly at the cap when Content-Length is absent")
    func testRealClientAcceptsBodyAtCapWithoutLengthDeclaration() async throws {
        HardeningMockURLProtocol.reset()
        HardeningMockURLProtocol.handlerLock.withLock { handler in
            handler = { _, proto in
                proto.finish(status: 200, headers: [:], body: Data(repeating: 0x63, count: 16))
            }
        }
        defer { HardeningMockURLProtocol.reset() }

        let client = makeMockHTTPClient()
        let response = try await client.send(
            URLRequest(url: URL(string: "https://dav.example.com/blob")!),
            policy: .httpsOnly,
            maxResponseBytes: 16
        )
        #expect(response.status == 200)
        #expect(response.body.count == 16)
    }

    @Test("Real client returns a small response when length is absent and within cap")
    func testRealClientAcceptsSmallStreamWithoutLength() async throws {
        HardeningMockURLProtocol.reset()
        HardeningMockURLProtocol.handlerLock.withLock { handler in
            handler = { _, proto in
                proto.finish(status: 200, body: Data("ok".utf8))
            }
        }
        defer { HardeningMockURLProtocol.reset() }

        let client = makeMockHTTPClient()
        let response = try await client.send(
            URLRequest(url: URL(string: "https://dav.example.com/blob")!),
            policy: .httpsOnly,
            maxResponseBytes: 64
        )
        #expect(response.status == 200)
        #expect(response.body == Data("ok".utf8))
    }

    // MARK: Connection policy — LAN classification

    @Test("LAN range classifier allows loopback/private/link-local and mDNS names")
    func testLANClassifierAllowsPrivateRanges() {
        let allowed = [
            "127.0.0.1", "127.1.2.3", "localhost",
            "10.0.0.1", "10.255.255.255",
            "172.16.0.1", "172.31.255.255",
            "192.168.0.1", "192.168.1.10",
            "169.254.1.1",
            "::1", "fc00::1", "fd12:3456::1", "fe80::1",
            "nas.local", "NAS.Local",
        ]
        for host in allowed {
            #expect(SyncNetworkPolicy.isLANHost(host) == true, Comment("expected LAN: \(host)"))
        }
    }

    @Test("LAN range classifier denies public and out-of-range addresses")
    func testLANClassifierDeniesPublicRanges() {
        let denied = [
            "8.8.8.8", "1.1.1.1",
            "172.15.0.1", "172.32.0.1",
            "192.169.0.1", "169.255.0.1",
            "100.64.0.1", "100.127.255.255", // CGNAT is not a private LAN range here
            "example.com", "nas.example.com", "notanip",
        ]
        for host in denied {
            #expect(SyncNetworkPolicy.isLANHost(host) == false, Comment("expected non-LAN: \(host)"))
        }
    }

    @Test("Policy defaults to HTTPS-only; opt-in admits HTTP only for LAN hosts")
    func testConnectionPolicyAllowsAndDenies() {
        let secure = SyncConnectionPolicy.httpsOnly
        let lanOptIn = SyncConnectionPolicy(allowLANPlaintextHTTP: true)

        #expect(SyncNetworkPolicy.allows(URL(string: "https://dav.example.com/x"), policy: secure))
        #expect(SyncNetworkPolicy.allows(URL(string: "https://192.168.1.10/x"), policy: secure))
        #expect(!SyncNetworkPolicy.allows(URL(string: "http://192.168.1.10/x"), policy: secure))
        #expect(!SyncNetworkPolicy.allows(URL(string: "http://10.0.0.5/x"), policy: secure))
        #expect(!SyncNetworkPolicy.allows(URL(string: "http://8.8.8.8/x"), policy: secure))
        #expect(!SyncNetworkPolicy.allows(URL(string: "ftp://192.168.1.1/x"), policy: lanOptIn))
        #expect(!SyncNetworkPolicy.allows(nil, policy: lanOptIn))

        #expect(SyncNetworkPolicy.allows(URL(string: "http://192.168.1.10:5005/dav"), policy: lanOptIn))
        #expect(SyncNetworkPolicy.allows(URL(string: "http://10.0.0.5:9000"), policy: lanOptIn))
        #expect(SyncNetworkPolicy.allows(URL(string: "http://nas.local/dav"), policy: lanOptIn))
        #expect(!SyncNetworkPolicy.allows(URL(string: "http://8.8.8.8/x"), policy: lanOptIn))
        #expect(!SyncNetworkPolicy.allows(URL(string: "http://172.32.0.1/x"), policy: lanOptIn))
    }

    @Test("WebDAV and S3 validation enforce HTTPS by default and LAN range when opted in")
    func testConfigValidationPolicy() throws {
        // WebDAV
        #expect(throws: SyncTransportError.self) {
            try WebDAVSyncConfig(baseURL: "http://192.168.1.10/dav").validate()
        }
        #expect(throws: SyncTransportError.self) {
            try WebDAVSyncConfig(baseURL: "http://8.8.8.8/dav", allowLANPlaintextHTTP: true).validate()
        }
        try WebDAVSyncConfig(baseURL: "https://dav.example.com/dav").validate()
        try WebDAVSyncConfig(baseURL: "http://192.168.1.10/dav", allowLANPlaintextHTTP: true).validate()

        // S3
        #expect(throws: SyncTransportError.self) {
            try S3SyncConfig(endpoint: "http://10.0.0.5:9000", bucket: "b").validate()
        }
        #expect(throws: SyncTransportError.self) {
            try S3SyncConfig(endpoint: "http://8.8.8.8:9000", bucket: "b", allowLANPlaintextHTTP: true).validate()
        }
        try S3SyncConfig(endpoint: "https://s3.example.com", bucket: "b").validate()
        try S3SyncConfig(endpoint: "http://10.0.0.5:9000", bucket: "b", allowLANPlaintextHTTP: true).validate()
    }

    // MARK: Saved-config decoding compatibility

    @Test("Old saved configs without the LAN flag decode to secure default and keep working shape")
    func testLegacyConfigDecodingDefaultsToSecure() throws {
        // Exact on-disk envelope produced by the baseline build (`SyncBackendConfig` enum wrapper).
        let legacyWebDAV = #"{"webDAV":{"_0":{"baseURL":"http://192.168.1.10/dav","remotePath":"holm/sync"}}}"#
        let decodedDAV = try JSONDecoder().decode(SyncBackendConfig.self, from: Data(legacyWebDAV.utf8))
        guard case let .webDAV(cfg) = decodedDAV else { Issue.record("expected webDAV"); return }
        #expect(cfg.allowLANPlaintextHTTP == false)
        #expect(cfg.remotePath == "holm/sync")
        #expect(throws: SyncTransportError.self) { try cfg.validate() } // fail closed until explicit opt-in

        let legacyS3 = #"{"s3":{"_0":{"endpoint":"http://10.0.0.5:9000","region":"auto","bucket":"b","prefix":"holm","usesPathStyle":true}}}"#
        let decodedS3 = try JSONDecoder().decode(SyncBackendConfig.self, from: Data(legacyS3.utf8))
        guard case let .s3(s3) = decodedS3 else { Issue.record("expected s3"); return }
        #expect(s3.allowLANPlaintextHTTP == false)
        #expect(s3.usesPathStyle == true)
        #expect(throws: SyncTransportError.self) { try s3.validate() }
    }

    @Test("LAN opt-in round-trips through JSON encoding")
    func testLANOptInRoundTrips() throws {
        let cfg = WebDAVSyncConfig(baseURL: "http://nas.local/dav", allowLANPlaintextHTTP: true)
        let data = try JSONEncoder().encode(cfg)
        let back = try JSONDecoder().decode(WebDAVSyncConfig.self, from: data)
        #expect(back.allowLANPlaintextHTTP == true)
        try back.validate()
    }

    // MARK: Transport-level policy enforcement

    @Test("WebDAV download rejects plaintext by default without issuing a request")
    func testWebDAVDownloadDeniesPlaintextByDefault() async throws {
        let fake = HardeningFakeClient { _ in SyncHTTPResponse(status: 200, body: Data("x".utf8)) }
        let transport = WebDAVSyncTransport(
            config: WebDAVSyncConfig(baseURL: "http://192.168.1.10/dav"),
            secretStore: HardeningSecretStore([
                SyncSecretAccounts.webDAVPassword: "pw",
            ]),
            http: fake
        )
        await expectBadConfiguration {
            _ = try await transport.download(name: "0001-a.holmblob")
        }
        #expect(fake.exchanges.isEmpty)
    }

    @Test("WebDAV download allows LAN plaintext only when explicitly opted in")
    func testWebDAVDownloadAllowsOptedInLAN() async throws {
        let fake = HardeningFakeClient { _ in SyncHTTPResponse(status: 200, body: Data("remote".utf8)) }
        let transport = WebDAVSyncTransport(
            config: WebDAVSyncConfig(baseURL: "http://192.168.1.10/dav", allowLANPlaintextHTTP: true),
            secretStore: HardeningSecretStore([SyncSecretAccounts.webDAVPassword: "pw"]),
            http: fake
        )
        let body = try await transport.download(name: "0001-a.holmblob")
        #expect(body == Data("remote".utf8))
        #expect(fake.exchanges.count == 1)
    }

    @Test("S3 download rejects public plaintext even with the LAN opt-in")
    func testS3DownloadRejectsPublicPlaintextEvenWithOptIn() async throws {
        let fake = HardeningFakeClient { _ in SyncHTTPResponse(status: 200, body: Data()) }
        let transport = S3CompatibleSyncTransport(
            config: S3SyncConfig(endpoint: "http://8.8.8.8:9000", bucket: "b", allowLANPlaintextHTTP: true),
            secretStore: HardeningSecretStore([
                SyncSecretAccounts.s3AccessKeyId: "k",
                SyncSecretAccounts.s3SecretAccessKey: "s",
            ]),
            http: fake
        )
        await expectBadConfiguration {
            _ = try await transport.download(name: "0001-a.holmblob")
        }
        #expect(fake.exchanges.isEmpty)
    }

    // MARK: Redirect protection (pure decision + real client)

    @Test("Redirect decision re-checks policy and flags cross-origin credential stripping")
    func testRedirectDecision() {
        let secure = SyncConnectionPolicy.httpsOnly
        let lan = SyncConnectionPolicy(allowLANPlaintextHTTP: true)
        let httpsA = URL(string: "https://a.example.com/path")!
        let httpsA2 = URL(string: "https://a.example.com/other")!
        let httpsB = URL(string: "https://b.example.com/path")!
        let httpLAN = URL(string: "http://192.168.1.9/x")!
        let httpPublic = URL(string: "http://evil.example.com/x")!

        if case let .follow(strip) = SyncNetworkPolicy.redirectDecision(from: httpsA, to: httpsA2, policy: secure) {
            #expect(strip == false)
        } else { Issue.record("expected follow same-origin") }

        if case let .follow(strip) = SyncNetworkPolicy.redirectDecision(from: httpsA, to: httpsB, policy: secure) {
            #expect(strip == true)
        } else { Issue.record("expected follow cross-origin with strip") }

        if case .deny = SyncNetworkPolicy.redirectDecision(from: httpsA, to: httpLAN, policy: secure) {}
        else { Issue.record("expected default policy to deny HTTP redirect") }

        if case .deny = SyncNetworkPolicy.redirectDecision(from: httpsA, to: httpPublic, policy: lan) {}
        else { Issue.record("expected LAN opt-in to deny public HTTP redirect") }

        if case let .follow(strip) = SyncNetworkPolicy.redirectDecision(from: httpsA, to: httpLAN, policy: lan) {
            #expect(strip == true) // downgrade/cross-origin: credentials must be stripped
        } else { Issue.record("expected opted-in LAN redirect to be allowed") }
    }

    @Test("Pure cleanup removes synthetic placeholder sensitive headers from the cross-origin request object")
    func testRedirectSanitizerStripsSensitiveHeadersFromRequestObject() {
        // Synthetic placeholders only: no real credentials, no network, no repro harness.
        // Install via setValue(_:forHTTPHeaderField:) exactly as the WebDAV/S3 transports do;
        // a filter-and-reassign of allHTTPHeaderFields silently merges on current Foundation and
        // therefore fails to delete these keys (D1).
        var request = URLRequest(url: URL(string: "https://dav.example.com/blob.holmblob")!)
        request.setValue("Basic placeholder-authorization", forHTTPHeaderField: "Authorization")
        request.setValue("placeholder-amz-session-token", forHTTPHeaderField: "X-Amz-Security-Token")
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue("placeholder-request-id", forHTTPHeaderField: "X-Request-Id")

        let cleaned = SyncRedirectHeaderSanitizer.sanitized(request, stripCredentials: true)

        // Case-insensitive lookup must report both credential fields as gone.
        #expect(cleaned.value(forHTTPHeaderField: "Authorization") == nil)
        #expect(cleaned.value(forHTTPHeaderField: "authorization") == nil)
        #expect(cleaned.value(forHTTPHeaderField: "X-Amz-Security-Token") == nil)
        #expect(cleaned.value(forHTTPHeaderField: "x-amz-security-token") == nil)

        // The raw dictionary must retain no sensitive key under any casing — the strongest guard
        // against the merge-setter regression.
        let rawLowercasedKeys = Set((cleaned.allHTTPHeaderFields ?? [:]).keys.map { $0.lowercased() })
        #expect(!rawLowercasedKeys.contains("authorization"))
        #expect(!rawLowercasedKeys.contains("x-amz-security-token"))

        // Unrelated headers survive the explicit per-field removal.
        #expect(rawLowercasedKeys.contains("content-type"))
        #expect(rawLowercasedKeys.contains("x-request-id"))
        #expect(cleaned.value(forHTTPHeaderField: "Content-Type") == "application/octet-stream")
        #expect(cleaned.value(forHTTPHeaderField: "X-Request-Id") == "placeholder-request-id")
    }

    @Test("Pure cleanup clears sensitive headers stored under non-canonical casing")
    func testRedirectSanitizerStripsLowercaseCasedSensitiveHeaders() {
        var request = URLRequest(url: URL(string: "https://dav.example.com/x")!)
        request.allHTTPHeaderFields = [
            "authorization": "Bearer placeholder-bearer",
            "x-amz-security-token": "placeholder-token",
            "X-Keep-Me": "placeholder-kept",
        ]

        let cleaned = SyncRedirectHeaderSanitizer.sanitized(request, stripCredentials: true)
        let rawLowercasedKeys = Set((cleaned.allHTTPHeaderFields ?? [:]).keys.map { $0.lowercased() })

        #expect(!rawLowercasedKeys.contains("authorization"))
        #expect(!rawLowercasedKeys.contains("x-amz-security-token"))
        #expect(rawLowercasedKeys == ["x-keep-me"])
        #expect(cleaned.value(forHTTPHeaderField: "X-Keep-Me") == "placeholder-kept")
    }

    @Test("Same-origin redirect preserves every placeholder header on the request object")
    func testRedirectSanitizerPreservesHeadersForSameOrigin() {
        var request = URLRequest(url: URL(string: "https://dav.example.com/blob")!)
        request.setValue("Basic placeholder-authorization", forHTTPHeaderField: "Authorization")
        request.setValue("placeholder-amz-session-token", forHTTPHeaderField: "X-Amz-Security-Token")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")

        let sameOrigin = SyncRedirectHeaderSanitizer.sanitized(request, stripCredentials: false)

        // No cleanup path runs: the exact request object is returned with all headers intact.
        #expect(sameOrigin == request)
        #expect(sameOrigin.value(forHTTPHeaderField: "Authorization") == "Basic placeholder-authorization")
        #expect(sameOrigin.value(forHTTPHeaderField: "X-Amz-Security-Token") == "placeholder-amz-session-token")
        #expect(sameOrigin.value(forHTTPHeaderField: "Content-Type") == "application/json")
    }

    @Test("Real client refuses a redirect that downgrades to plaintext under the secure policy")
    func testRealClientDeniesDowngradeRedirect() async throws {
        HardeningMockURLProtocol.reset()
        HardeningMockURLProtocol.handlerLock.withLock { handler in
            handler = { request, proto in
                if request.url?.absoluteString.contains("/start") == true {
                    proto.redirect(to: "http://192.168.1.9/landing")
                } else {
                    proto.finish(status: 200)
                }
            }
        }
        defer { HardeningMockURLProtocol.reset() }

        let client = makeMockHTTPClient()
        let request = URLRequest(url: URL(string: "https://dav.example.com/start")!)
        await expectBadConfiguration {
            _ = try await client.send(request, policy: .httpsOnly, maxResponseBytes: nil)
        }
        let infos = HardeningMockURLProtocol.infoLock.withLock { $0 }
        #expect(infos.count == 1) // redirect target was never contacted
    }

    @Test("Real client strips Authorization on a cross-origin redirect")
    func testRealClientStripsCredentialsOnCrossOriginRedirect() async throws {
        HardeningMockURLProtocol.reset()
        HardeningMockURLProtocol.handlerLock.withLock { handler in
            handler = { request, proto in
                if request.url?.host == "dav.example.com" {
                    proto.redirect(to: "https://cdn.example.com/blob")
                } else {
                    proto.finish(status: 200, body: Data("cdn".utf8))
                }
            }
        }
        defer { HardeningMockURLProtocol.reset() }

        let client = makeMockHTTPClient()
        var request = URLRequest(url: URL(string: "https://dav.example.com/blob")!)
        // Synthetic placeholders only (no real credentials); the mock redirect carries these
        // headers into the second hop so a failed cleanup is observable (D1 blind spot).
        request.setValue("Basic placeholder-authorization", forHTTPHeaderField: "Authorization")
        request.setValue("placeholder-amz-session-token", forHTTPHeaderField: "X-Amz-Security-Token")
        let response = try await client.send(request, policy: .httpsOnly, maxResponseBytes: nil)
        #expect(response.status == 200)

        let infos = HardeningMockURLProtocol.infoLock.withLock { $0 }
        #expect(infos.count == 2)
        #expect(infos.first?.authorization == "Basic placeholder-authorization")
        #expect(infos.first?.securityToken == "placeholder-amz-session-token")
        #expect(infos.last?.url.contains("cdn.example.com") == true)
        #expect(infos.last?.authorization == nil)
        #expect(infos.last?.securityToken == nil)
    }
}

private func expectBadConfiguration(_ body: @escaping () async throws -> Void) async {
    do {
        try await body()
        Issue.record("Expected badConfiguration rejection")
    } catch let error as SyncTransportError {
        if case .badConfiguration = error {
            // expected
        } else {
            Issue.record("Expected badConfiguration, got \(error)")
        }
    } catch {
        Issue.record("Expected SyncTransportError, got \(error)")
    }
}
