import Foundation
import Synchronization
import Testing
@testable import HolmKit

private struct StubEnvironmentProvider: EnvironmentProviding {
    let environment: [String: String]
}

/// URLProtocol clients are not `Sendable`; Foundation delivers callbacks from arbitrary threads.
private struct UncheckedClientBox: @unchecked Sendable {
    let client: URLProtocolClient?

    init(_ client: URLProtocolClient?) {
        self.client = client
    }
}

/// The `URLProtocol` instance is not `Sendable`; box it so the detached `Task` does not capture `self`.
private struct UncheckedProtocolBox: @unchecked Sendable {
    let protocolInstance: URLProtocol

    init(_ protocolInstance: URLProtocol) {
        self.protocolInstance = protocolInstance
    }
}

private final class DiscoveryMockURLProtocol: URLProtocol, @unchecked Sendable {
    static let handlerLock = Mutex<(@Sendable (URLRequest) async throws -> (HTTPURLResponse, Data))?>(nil)

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    private let taskState = Mutex<Task<Void, Never>?>(nil)

    override func startLoading() {
        let handler = Self.handlerLock.withLock { $0 }
        guard let handler else {
            client?.urlProtocol(self, didFailWithError: URLError(.cannotConnectToHost))
            return
        }
        let req = request
        let protocolClient = UncheckedClientBox(client)
        let protocolBox = UncheckedProtocolBox(self)
        let task = Task {
            do {
                let (response, data) = try await handler(req)
                if Task.isCancelled { return }
                protocolClient.client?.urlProtocol(protocolBox.protocolInstance, didReceive: response, cacheStoragePolicy: .notAllowed)
                protocolClient.client?.urlProtocol(protocolBox.protocolInstance, didLoad: data)
                protocolClient.client?.urlProtocolDidFinishLoading(protocolBox.protocolInstance)
            } catch is CancellationError {
                protocolClient.client?.urlProtocol(protocolBox.protocolInstance, didFailWithError: URLError(.cancelled))
            } catch {
                protocolClient.client?.urlProtocol(protocolBox.protocolInstance, didFailWithError: error)
            }
        }
        taskState.withLock { $0 = task }
    }

    override func stopLoading() {
        let task = taskState.withLock {
            let current = $0
            $0 = nil
            return current
        }
        task?.cancel()
    }
}

@Suite("LocalDiscoveryService Tests", .serialized)
struct LocalDiscoveryServiceTests {
    private func makeSession() -> URLSession {
        let config = LocalDiscoveryService.makeProbeSessionConfiguration(
            protocolClasses: [DiscoveryMockURLProtocol.self]
        )
        return URLSession(configuration: config)
    }

    private func makeIsolatedHome() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-discovery-home-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    @Test("Probe session configuration disables proxies and caps loopback timeout at 2.0s")
    func testProbeSessionConfiguration() {
        let config = LocalDiscoveryService.makeProbeSessionConfiguration()
        #expect(config.connectionProxyDictionary != nil)
        #expect(config.connectionProxyDictionary?.isEmpty == true)
        #expect(config.waitsForConnectivity == false)
        #expect(config.timeoutIntervalForRequest == 2.0)
        #expect(config.timeoutIntervalForResource == 2.0)
    }

    @Test("Completes under budget when Ollama hangs/offline and LM Studio is online")
    func testParallelProbeUnder500msBudget() async throws {
        let home = try makeIsolatedHome()
        defer { try? FileManager.default.removeItem(at: home) }

        DiscoveryMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let urlStr = req.url?.absoluteString ?? ""
                if urlStr.contains("11434/api/tags") {
                    // Simulate hanging local port exceeding the budget
                    try await Task.sleep(for: .seconds(2))
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                    return (resp, Data("{\"models\":[]}".utf8))
                }
                if urlStr.contains("1234/v1/models") {
                    let lmJSON = """
                    {
                      "data": [
                        { "id": "lmstudio-community/qwen2.5-7b-instruct", "owned_by": "lm-studio" }
                      ]
                    }
                    """.data(using: .utf8)!
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                    return (resp, lmJSON)
                }
                throw URLError(.cannotConnectToHost)
            }
        }
        defer { DiscoveryMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let service = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(environment: [:]),
            session: makeSession(),
            homeDirectoryURL: home,
            totalBudget: .milliseconds(250)
        )

        let clock = ContinuousClock()
        let start = clock.now
        let snapshot = await service.discoverAll()
        let elapsed = start.duration(to: clock.now)

        #expect(elapsed < .milliseconds(500))
        #expect(snapshot.localServices.count == 1)
        #expect(snapshot.localServices[0].providerId == "lm_studio")
        #expect(snapshot.localServices[0].baseURL == "http://127.0.0.1:1234/v1")
        #expect(snapshot.localServices[0].models.map(\.rawId) == ["lmstudio-community/qwen2.5-7b-instruct"])
    }

    @Test("Treats Ollama online with empty models array as valid discovery with empty models")
    func testOllamaEmptyModelsDiscovery() async throws {
        let home = try makeIsolatedHome()
        defer { try? FileManager.default.removeItem(at: home) }

        DiscoveryMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let urlStr = req.url?.absoluteString ?? ""
                if urlStr.contains("11434/api/tags") {
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                    return (resp, Data("{\"models\":[]}".utf8))
                }
                throw URLError(.cannotConnectToHost)
            }
        }
        defer { DiscoveryMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let service = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(environment: [:]),
            session: makeSession(),
            homeDirectoryURL: home
        )

        let snapshot = await service.discoverAll()
        #expect(snapshot.localServices.count == 1)
        let ollama = snapshot.localServices[0]
        #expect(ollama.providerId == "ollama")
        #expect(ollama.baseURL == "http://127.0.0.1:11434/v1")
        #expect(ollama.models.isEmpty)
    }

    @Test("Resolves Magpie URL by priority (MAGPIE_BASE_URL > gateway.json > default), sends Bearer magpie, and ranks first")
    func testMagpieDiscoveryPriorityAuthFilteringAndOrdering() async throws {
        let home = try makeIsolatedHome()
        defer { try? FileManager.default.removeItem(at: home) }

        let magpieConfigDir = home
            .appendingPathComponent(".config", isDirectory: true)
            .appendingPathComponent("magpie", isDirectory: true)
        try FileManager.default.createDirectory(at: magpieConfigDir, withIntermediateDirectories: true)
        let gatewayJSON = #"{"addr":"127.0.0.1:4321","pid":12345}"#
        try gatewayJSON.write(
            to: magpieConfigDir.appendingPathComponent("gateway.json"),
            atomically: true,
            encoding: .utf8
        )

        // 1. Default without env reads gateway.json and normalizes http:// + /v1
        let defaultOrFileService = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(environment: [:]),
            session: makeSession(),
            homeDirectoryURL: home
        )
        #expect(defaultOrFileService.resolveMagpieBaseURL() == "http://127.0.0.1:4321/v1")

        // 2. MAGPIE_BASE_URL takes precedence over gateway.json
        let envOverrideService = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(
                environment: ["MAGPIE_BASE_URL": "127.0.0.1:5555"]
            ),
            session: makeSession(),
            homeDirectoryURL: home
        )
        #expect(envOverrideService.resolveMagpieBaseURL() == "http://127.0.0.1:5555/v1")

        // 3. Fallback to 127.0.0.1:3425/v1 when neither env nor gateway.json exists
        let emptyHome = try makeIsolatedHome()
        defer { try? FileManager.default.removeItem(at: emptyHome) }
        let fallbackService = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(environment: [:]),
            session: makeSession(),
            homeDirectoryURL: emptyHome
        )
        #expect(fallbackService.resolveMagpieBaseURL() == "http://127.0.0.1:3425/v1")

        // 4. Live discovery probe verifies Bearer magpie, display_name, non-chat filtering, and first ranking
        let capturedMagpieAuth = Mutex<String?>(nil)
        DiscoveryMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let urlStr = req.url?.absoluteString ?? ""
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if urlStr == "http://127.0.0.1:4321/v1/models" {
                    capturedMagpieAuth.withLock { $0 = req.value(forHTTPHeaderField: "Authorization") }
                    let body = """
                    {
                      "data": [
                        {"id": "auto/gpt-6.2-sol", "display_name": "GPT-6.2 Sol", "owned_by": "codex"},
                        {"id": "codex/gpt-6.3-astra", "display_name": "GPT-6.3-Astra", "owned_by": "codex"},
                        {"id": "text-embedding-3-large", "owned_by": "openai"},
                        {"id": "whisper-1", "owned_by": "openai"},
                        {"id": "sora-2", "owned_by": "openai"}
                      ]
                    }
                    """
                    return (resp, Data(body.utf8))
                }
                if urlStr.contains("11434/api/tags") {
                    return (resp, Data(#"{"models":[{"name":"llama3.2:latest"}]}"#.utf8))
                }
                if urlStr.contains("1234/v1/models") {
                    return (resp, Data(#"{"data":[{"id":"qwen2.5-7b"}]}"#.utf8))
                }
                throw URLError(.cannotConnectToHost)
            }
        }
        defer { DiscoveryMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let snapshot = await defaultOrFileService.discoverAll()
        #expect(capturedMagpieAuth.withLock { $0 } == "Bearer magpie")
        #expect(snapshot.localServices.map(\.providerId) == ["magpie", "ollama", "lm_studio"])
        let magpie = snapshot.localServices[0]
        #expect(magpie.displayName == "Magpie 本机网关")
        #expect(magpie.baseURL == "http://127.0.0.1:4321/v1")
        #expect(magpie.models.map(\.rawId) == ["auto/gpt-6.2-sol", "codex/gpt-6.3-astra"])
        #expect(magpie.models.map(\.displayHint) == ["GPT-6.2 Sol", "GPT-6.3-Astra"])
    }

    @Test("Scans whitelisted env keys with masked previews and never exposes plaintext in snapshot")
    func testEnvironmentScanMasking() async throws {
        let home = try makeIsolatedHome()
        defer { try? FileManager.default.removeItem(at: home) }

        DiscoveryMockURLProtocol.handlerLock.withLock { handler in
            handler = { _ in throw URLError(.cannotConnectToHost) }
        }
        defer { DiscoveryMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let rawAnthropic = "sk-ant-api03-verysecretvalue9a2f"
        let rawUnknown = "should-not-appear"
        let service = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(
                environment: [
                    "ANTHROPIC_API_KEY": rawAnthropic,
                    "UNRELATED_TOKEN": rawUnknown,
                ]
            ),
            session: makeSession(),
            homeDirectoryURL: home
        )

        let snapshot = await service.discoverAll()
        #expect(snapshot.envKeys.count == 1)
        let item = snapshot.envKeys[0]
        #expect(item.envVarName == "ANTHROPIC_API_KEY")
        #expect(item.providerId == "anthropic")
        #expect(item.protocolFamily == .anthropicMessages)
        #expect(item.maskedPreview == "sk-...9a2f")
        #expect(!item.maskedPreview.contains("verysecretvalue"))
        #expect(service.readEnvSecret(for: "ANTHROPIC_API_KEY") == rawAnthropic)
        #expect(service.readEnvSecret(for: "UNRELATED_TOKEN") == nil)
    }
}
