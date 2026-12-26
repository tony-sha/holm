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

private final class DiscoveryMockURLProtocol: URLProtocol {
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

    @Test("Probe session configuration disables proxies and caps loopback timeout at 2.5s")
    func testProbeSessionConfiguration() {
        let config = LocalDiscoveryService.makeProbeSessionConfiguration()
        #expect(config.connectionProxyDictionary != nil)
        #expect(config.connectionProxyDictionary?.isEmpty == true)
        #expect(config.waitsForConnectivity == false)
        #expect(config.timeoutIntervalForRequest == 2.5)
        #expect(config.timeoutIntervalForResource == 2.5)
        #expect(LocalDiscoveryService.defaultFastBudget == .milliseconds(450))
        #expect(LocalDiscoveryService.defaultTotalBudget == .milliseconds(2500))
    }

    @Test("Loopback URL guard blocks non-loopback hosts")
    func testLoopbackGuardBlocksExternalHosts() {
        #expect(LocalDiscoveryService.isLoopbackURL(URL(string: "http://127.0.0.1:8080/v1/models")!))
        #expect(LocalDiscoveryService.isLoopbackURL(URL(string: "http://localhost:11434/api/tags")!))
        #expect(LocalDiscoveryService.isLoopbackURL(URL(string: "http://[::1]:1234/v1/models")!))
        #expect(!LocalDiscoveryService.isLoopbackURL(URL(string: "https://example.com/v1/models")!))
        #expect(!LocalDiscoveryService.isLoopbackURL(URL(string: "http://192.168.1.10:8080/v1/models")!))
        #expect(!LocalDiscoveryService.isLoopbackURL(URL(string: "ftp://127.0.0.1:8080/v1/models")!))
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

    @Test("Resolves Local Gateway URL by priority (override > HOLM_LOCAL_GATEWAY_BASE_URL > default), sends Bearer local, and ranks first")
    func testLocalGatewayDiscoveryPriorityAuthFilteringAndOrdering() async throws {
        let home = try makeIsolatedHome()
        defer { try? FileManager.default.removeItem(at: home) }

        // 1. Explicit override takes precedence and normalizes http:// + /v1
        let overrideService = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(environment: [:]),
            session: makeSession(),
            homeDirectoryURL: home,
            localGatewayBaseURL: URL(string: "http://127.0.0.1:4321")
        )
        #expect(overrideService.resolveLocalGatewayBaseURL() == "http://127.0.0.1:4321/v1")

        // 2. HOLM_LOCAL_GATEWAY_BASE_URL normalizes bare host:port
        let envOverrideService = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(
                environment: ["HOLM_LOCAL_GATEWAY_BASE_URL": "127.0.0.1:5555"]
            ),
            session: makeSession(),
            homeDirectoryURL: home
        )
        #expect(envOverrideService.resolveLocalGatewayBaseURL() == "http://127.0.0.1:5555/v1")

        // 3. Fallback to 127.0.0.1:3425/v1 when neither override nor env exists
        let emptyHome = try makeIsolatedHome()
        defer { try? FileManager.default.removeItem(at: emptyHome) }
        let fallbackService = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(environment: [:]),
            session: makeSession(),
            homeDirectoryURL: emptyHome
        )
        #expect(fallbackService.resolveLocalGatewayBaseURL() == "http://127.0.0.1:3425/v1")

        // 4. Live discovery probe verifies Bearer local, display_name, non-chat filtering, and first ranking
        let capturedGatewayAuth = Mutex<String?>(nil)
        DiscoveryMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let urlStr = req.url?.absoluteString ?? ""
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if urlStr == "http://127.0.0.1:4321/v1/models" {
                    capturedGatewayAuth.withLock { $0 = req.value(forHTTPHeaderField: "Authorization") }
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
                if urlStr.contains("8080/v1/models") {
                    return (resp, Data(#"{"data":[{"id":"mlx-community/Qwen2.5-Coder-7B-Instruct-4bit"}]}"#.utf8))
                }
                throw URLError(.cannotConnectToHost)
            }
        }
        defer { DiscoveryMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let snapshot = await overrideService.discoverAll()
        #expect(capturedGatewayAuth.withLock { $0 } == "Bearer local")
        #expect(snapshot.localServices.map(\.providerId) == ["local_gateway", "ollama", "lm_studio", "mlx"])
        let gateway = snapshot.localServices[0]
        #expect(gateway.displayName == "Local Gateway" || gateway.displayName == "本机网关")
        #expect(gateway.baseURL == "http://127.0.0.1:4321/v1")
        #expect(gateway.models.map(\.rawId) == ["auto/gpt-6.2-sol", "codex/gpt-6.3-astra"])
        #expect(gateway.models.map(\.displayHint) == ["GPT-6.2 Sol", "GPT-6.3-Astra"])
        let mlx = snapshot.localServices[3]
        #expect(mlx.displayName == "MLX（本机）")
        #expect(mlx.baseURL == "http://127.0.0.1:8080/v1")
        #expect(mlx.models.map(\.rawId) == ["mlx-community/Qwen2.5-Coder-7B-Instruct-4bit"])
    }

    @Test("Progressive discovery surfaces fast local hit under 500ms while waiting for slower MLX up to 800ms")
    func testProgressiveDiscoveryFastPartialAndFinalResult() async throws {
        let home = try makeIsolatedHome()
        defer { try? FileManager.default.removeItem(at: home) }

        DiscoveryMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let urlStr = req.url?.absoluteString ?? ""
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if urlStr.contains("11434/api/tags") {
                    return (resp, Data(#"{"models":[{"name":"llama3.2:latest"}]}"#.utf8))
                }
                if urlStr.contains("8080/v1/models") {
                    try await Task.sleep(for: .milliseconds(550))
                    return (resp, Data(#"{"data":[{"id":"mlx-community/gemma-3-4b"}]}"#.utf8))
                }
                throw URLError(.cannotConnectToHost)
            }
        }
        defer { DiscoveryMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let service = LocalDiscoveryService(
            environmentProvider: StubEnvironmentProvider(environment: [:]),
            session: makeSession(),
            homeDirectoryURL: home,
            fastBudget: .milliseconds(450),
            totalBudget: .milliseconds(800)
        )

        let clock = ContinuousClock()
        let start = clock.now
        let firstPartialElapsed = Mutex<Duration?>(nil)
        let partialProviders = Mutex<[String]>([])

        let final = await service.discoverProgressively { partial in
            firstPartialElapsed.withLock {
                if $0 == nil {
                    $0 = start.duration(to: clock.now)
                }
            }
            partialProviders.withLock {
                $0 = partial.localServices.map(\.providerId)
            }
        }

        let elapsed = try #require(firstPartialElapsed.withLock { $0 })
        #expect(elapsed < .milliseconds(500))
        #expect(partialProviders.withLock { $0 }.contains("ollama"))
        #expect(final.localServices.map(\.providerId) == ["ollama", "mlx"])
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

    @Test("Zero-key icebreaker prefers running local engine and enables it in one click")
    @MainActor
    func testZeroKeyIcebreakerCandidateAndOneClickEnable() async throws {
        final class MemorySecrets: SecretStore, Sendable {
            private let box = Mutex<[String: String]>([:])
            func saveSecret(_ value: String, for account: String) throws {
                box.withLock { $0[account] = value }
            }
            func loadSecret(for account: String) throws -> String? {
                box.withLock { $0[account] }
            }
            func deleteSecret(for account: String) throws {
                box.withLock { _ = $0.removeValue(forKey: account) }
            }
        }
        struct StaticDiscovery: LocalDiscoveryProviding {
            let snapshot: LocalDiscoverySnapshot
            func discoverAll() async -> LocalDiscoverySnapshot { snapshot }
            func discoverProgressively(
                onPartial: @Sendable (LocalDiscoverySnapshot) async -> Void
            ) async -> LocalDiscoverySnapshot {
                await onPartial(snapshot)
                return snapshot
            }
        }
        struct AdHocSigning: SigningStatusProvider {
            func currentSigningMode() -> CodeSigningMode { .adHocOrUnsigned }
        }

        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-icebreaker-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let suiteName = "app.holm.tests.icebreaker.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let mlxService = LocalServiceDiscovery(
            providerId: "mlx",
            displayName: "MLX（本机）",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:8080/v1",
            models: [DiscoveredModelRaw(rawId: "mlx-community/Qwen2.5-Coder-7B-Instruct-4bit")],
            latencyMs: 18
        )
        let secrets = MemorySecrets()
        let store = ModelHubStore(
            secretStore: secrets,
            discoveryService: StaticDiscovery(
                snapshot: LocalDiscoverySnapshot(
                    envKeys: [],
                    localServices: [mlxService],
                    discoveredAtMs: 1_700_000_000_000
                )
            ),
            profilesDirectoryURL: dir,
            userDefaults: defaults,
            signingStatusProvider: AdHocSigning()
        )

        #expect(!store.hasAnyConfiguredCloudAPIKey)
        await store.refreshLocalDiscovery()

        let candidate = try #require(store.preferredLocalIcebreakerCandidate)
        #expect(candidate.engineShortName == "MLX")
        #expect(candidate.modelId == "mlx-community/Qwen2.5-Coder-7B-Instruct-4bit")

        let profile = try store.enableLocalIcebreaker(candidate)
        #expect(profile.providerId == "mlx")
        #expect(profile.isLocalProvider)
        #expect(!profile.requiresAPIKey)
        #expect(store.activeProfileId == profile.id)
        #expect(store.activeReadiness.isReady)
        #expect(store.preferredLocalIcebreakerCandidate == nil)

        // Configuring a cloud API key suppresses the zero-key icebreaker.
        try store.deleteProfile(id: profile.id)
        #expect(store.preferredLocalIcebreakerCandidate != nil)
        let openai = try #require(store.preset(for: "openai"))
        var cloudDraft = ModelProfileDraft(preset: openai, name: "OpenAI")
        cloudDraft.modelId = "gpt-4.1-mini"
        _ = try store.upsertProfile(cloudDraft, apiKeyInput: "sk-cloud-test-key")
        #expect(store.hasAnyConfiguredCloudAPIKey)
        #expect(store.preferredLocalIcebreakerCandidate == nil)
    }

    @Test("Cold-start Local Gateway responding around ~1000ms succeeds within the 2.5s total budget while fast hit still emits under 500ms")
    func testColdStartLocalGatewayAroundOneSecondSucceedsUnder2500msBudget() async throws {
        let home = try makeIsolatedHome()
        defer { try? FileManager.default.removeItem(at: home) }

        DiscoveryMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let urlStr = req.url?.absoluteString ?? ""
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if urlStr == "http://127.0.0.1:3425/v1/models" {
                    // Simulate cold-start /v1/models catalog taking ~1.0s (> old 800ms budget, < new 2500ms budget)
                    try await Task.sleep(for: .milliseconds(1000))
                    let body = """
                    {
                      "data": [
                        {"id": "auto/deepseek-v4.1-flash-1214", "display_name": "DeepSeek V4.1 Flash 1214", "owned_by": "deepseek"}
                      ]
                    }
                    """
                    return (resp, Data(body.utf8))
                }
                if urlStr.contains("11434/api/tags") {
                    return (resp, Data(#"{"models":[{"name":"llama3.2:latest"}]}"#.utf8))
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

        let clock = ContinuousClock()
        let start = clock.now
        let firstPartialElapsed = Mutex<Duration?>(nil)
        let partialProviders = Mutex<[String]>([])

        let finalSnapshot = await service.discoverProgressively { partial in
            firstPartialElapsed.withLock {
                if $0 == nil {
                    $0 = start.duration(to: clock.now)
                }
            }
            partialProviders.withLock {
                $0 = partial.localServices.map(\.providerId)
            }
        }

        let fastElapsed = try #require(firstPartialElapsed.withLock { $0 })
        #expect(fastElapsed < .milliseconds(500))
        #expect(partialProviders.withLock { $0 } == ["ollama"])
        #expect(finalSnapshot.localServices.map(\.providerId) == ["local_gateway", "ollama"])
        #expect(finalSnapshot.localServices.first?.models.map(\.rawId) == ["auto/deepseek-v4.1-flash-1214"])
    }
}
