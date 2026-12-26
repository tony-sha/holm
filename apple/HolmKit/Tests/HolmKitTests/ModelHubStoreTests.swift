import Foundation
import Synchronization
import Testing
@testable import HolmKit

private final class StoreMockURLProtocol: URLProtocol {
    static let handlerLock = Mutex<(@Sendable (URLRequest) throws -> (HTTPURLResponse, Data))?>(nil)

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let handler = Self.handlerLock.withLock { $0 }
        guard let handler else {
            client?.urlProtocol(self, didFailWithError: URLError(.cannotConnectToHost))
            return
        }
        do {
            let (response, data) = try handler(request)
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}

private final class TrackingSecretStore: SecretStore, Sendable {
    struct State: Sendable {
        var secrets: [String: String]
        var deletedAccounts: [String] = []
    }

    private let state: Mutex<State>

    init(initial: [String: String] = [:]) {
        self.state = Mutex(State(secrets: initial))
    }

    var deletedAccounts: [String] {
        state.withLock { $0.deletedAccounts }
    }

    func saveSecret(_ value: String, for account: String) throws {
        state.withLock { $0.secrets[account] = value }
    }

    func loadSecret(for account: String) throws -> String? {
        state.withLock { $0.secrets[account] }
    }

    func deleteSecret(for account: String) throws {
        state.withLock {
            $0.deletedAccounts.append(account)
            _ = $0.secrets.removeValue(forKey: account)
        }
    }
}

private struct StubSigningProvider: SigningStatusProvider {
    let mode: CodeSigningMode
    func currentSigningMode() -> CodeSigningMode { mode }
}

private final class StubDiscoveryProvider: LocalDiscoveryProviding, @unchecked Sendable {
    private let state = Mutex<(snapshot: LocalDiscoverySnapshot, envSecrets: [String: String])>(
        (.empty, [:])
    )

    init(snapshot: LocalDiscoverySnapshot = .empty, envSecrets: [String: String] = [:]) {
        self.state.withLock {
            $0.snapshot = snapshot
            $0.envSecrets = envSecrets
        }
    }

    func setSnapshot(_ snapshot: LocalDiscoverySnapshot, envSecrets: [String: String] = [:]) {
        state.withLock {
            $0.snapshot = snapshot
            $0.envSecrets = envSecrets
        }
    }

    func discoverAll() async -> LocalDiscoverySnapshot {
        state.withLock { $0.snapshot }
    }

    func readEnvSecret(for envVarName: String) -> String? {
        state.withLock { $0.envSecrets[envVarName] }
    }
}

@Suite("ModelHubStore State, Migration, Caching & Anti-Misclick Tests", .serialized)
struct ModelHubStoreTests {
    private func makeIsolatedDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-model-hub-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    private func makeIsolatedDefaults() -> (suiteName: String, defaults: UserDefaults) {
        let suiteName = "app.holm.tests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defaults.removePersistentDomain(forName: suiteName)
        return (suiteName, defaults)
    }

    private func makeMockSession() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [StoreMockURLProtocol.self]
        return URLSession(configuration: config)
    }

    @MainActor
    private func makeStore(
        dir: URL,
        defaults: UserDefaults,
        secrets: TrackingSecretStore = TrackingSecretStore(),
        discovery: StubDiscoveryProvider = StubDiscoveryProvider(),
        signingMode: CodeSigningMode = .adHocOrUnsigned,
        nowMs: @escaping @Sendable () -> Int64 = { 1_700_000_000_000 }
    ) -> ModelHubStore {
        let box = ActiveProfileSnapshotBox()
        let http = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            session: makeMockSession()
        )
        return ModelHubStore(
            secretStore: secrets,
            discoveryService: discovery,
            httpClient: http,
            profilesDirectoryURL: dir,
            userDefaults: defaults,
            signingStatusProvider: StubSigningProvider(mode: signingMode),
            activeSnapshotBox: box,
            nowMsProvider: nowMs
        )
    }

    private func makeDraft(
        preset: ProviderPresetInfo,
        modelId: String,
        name: String? = nil
    ) -> ModelProfileDraft {
        var draft = ModelProfileDraft(preset: preset, name: name)
        draft.modelId = modelId
        return draft
    }

    @Test("Strict readiness never marks unconfigured preset green and resets latency on any config change")
    @MainActor
    func testStrictReadinessAndLatencyResetOnChange() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        StoreMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"choices":[{"message":{"content":"OK"}}]}"#.utf8))
            }
        }
        defer { StoreMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = TrackingSecretStore()
        let store = makeStore(dir: dir, defaults: defaults, secrets: secrets)
        #expect(store.activeReadiness == .unconfigured)

        // Preset selected without API key -> strictly unconfigured (never green)
        let openaiPreset = try #require(store.preset(for: "openai"))
        let unconfiguredProfile = try store.upsertProfile(
            makeDraft(preset: openaiPreset, modelId: "gpt-4.1-mini", name: "未填密钥"),
            apiKeyInput: nil
        )
        #expect(store.readinessByProfileId[unconfiguredProfile.id] == .unconfigured)
        #expect(store.activeReadiness == .unconfigured)

        // Fill key and test connection -> becomes ready(latencyMs)
        let configuredProfile = try store.upsertProfile(
            ModelProfileDraft(profile: unconfiguredProfile),
            apiKeyInput: "sk-valid-key"
        )
        #expect(store.readinessByProfileId[configuredProfile.id] == .ready(latencyMs: nil))

        let probe = await store.testConnection(profileId: configuredProfile.id)
        #expect(probe.isSuccess)
        let verifiedProfile = try #require(store.activeProfile)
        #expect((verifiedProfile.lastVerifiedLatencyMs ?? 0) > 0)
        #expect(verifiedProfile.lastVerifiedAtMs != nil)
        if case let .ready(ms) = store.activeReadiness {
            #expect((ms ?? 0) > 0)
        } else {
            Issue.record("Expected ready readiness with latency")
        }

        // 1. switchActiveModel immediately resets latency & verifiedAtMs
        store.switchActiveModel(modelId: "gpt-4.1")
        #expect(store.activeProfile?.modelId == "gpt-4.1")
        #expect(store.activeProfile?.lastVerifiedLatencyMs == nil)
        #expect(store.activeProfile?.lastVerifiedAtMs == nil)

        // Re-verify, then change baseURL -> resets latency
        _ = await store.testConnection(profileId: configuredProfile.id)
        #expect(store.activeProfile?.lastVerifiedLatencyMs != nil)
        var urlDraft = ModelProfileDraft(profile: try #require(store.activeProfile))
        urlDraft.baseURL = "https://custom-proxy.example/v1"
        _ = try store.upsertProfile(urlDraft, apiKeyInput: nil)
        #expect(store.activeProfile?.lastVerifiedLatencyMs == nil)
        #expect(store.activeProfile?.lastVerifiedAtMs == nil)

        // Re-verify, then change API Key -> resets latency
        _ = await store.testConnection(profileId: configuredProfile.id)
        #expect(store.activeProfile?.lastVerifiedLatencyMs != nil)
        _ = try store.upsertProfile(
            ModelProfileDraft(profile: try #require(store.activeProfile)),
            apiKeyInput: "sk-another-key"
        )
        #expect(store.activeProfile?.lastVerifiedLatencyMs == nil)
        #expect(store.activeProfile?.lastVerifiedAtMs == nil)
    }

    @Test("Deleting active profile leaves no selection and deletes SecretStore only when unreferenced")
    @MainActor
    func testDeleteProfileDoesNotFallbackAndRefCountedSecretCleanup() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let secrets = TrackingSecretStore()
        let store = makeStore(dir: dir, defaults: defaults, secrets: secrets)
        let openai = try #require(store.preset(for: "openai"))

        // Two profiles sharing the same secretAccount
        let sharedAccount = "holm.shared.account"
        var d1 = makeDraft(preset: openai, modelId: "gpt-4.1-mini", name: "配置 A")
        d1.secretAccount = sharedAccount
        let p1 = try store.upsertProfile(d1, apiKeyInput: "sk-shared-secret")

        var d2 = makeDraft(preset: openai, modelId: "gpt-4.1", name: "配置 B")
        d2.secretAccount = sharedAccount
        let p2 = try store.upsertProfile(d2, apiKeyInput: nil)

        #expect(store.activeProfileId == p2.id)
        #expect(store.activeSnapshotBox.current()?.profileId == p2.id)

        // Deleting the active profile must not enable another saved model.
        try store.deleteProfile(id: p2.id)
        #expect(store.activeProfileId == nil)
        #expect(store.activeSnapshotBox.current() == nil)
        #expect(store.profiles.map(\.id) == [p1.id])
        #expect(!secrets.deletedAccounts.contains(sharedAccount))
        #expect(try secrets.loadSecret(for: sharedAccount) == "sk-shared-secret")

        let reloaded = makeStore(dir: dir, defaults: defaults, secrets: secrets)
        #expect(reloaded.activeProfileId == nil)
        #expect(reloaded.activeSnapshotBox.current() == nil)
        #expect(reloaded.profiles.first?.modelId == "gpt-4.1-mini")

        // Delete last remaining p1 -> activeProfileId becomes nil, snapshot clears, secret is deleted
        try store.deleteProfile(id: p1.id)
        #expect(store.activeProfileId == nil)
        #expect(store.profiles.isEmpty)
        #expect(store.activeSnapshotBox.current() == nil)
        #expect(secrets.deletedAccounts.contains(sharedAccount))
        #expect(try secrets.loadSecret(for: sharedAccount) == nil)
    }

    @Test("Synchronously migrates legacy camelCase UserDefaults presets to lowercase providerIds")
    @MainActor
    func testLegacyCamelCaseUserDefaultsMigration() throws {
        let cases: [(legacy: String, expectedProviderId: String, expectedProtocol: ProtocolFamily)] = [
            ("openAI", "openai", .openAICompatible),
            ("deepSeek", "deepseek", .openAICompatible),
            ("openRouter", "openrouter", .openAICompatible),
            ("ollama", "ollama", .openAICompatible),
        ]

        for item in cases {
            let dir = try makeIsolatedDir()
            defer { try? FileManager.default.removeItem(at: dir) }
            let (suite, defaults) = makeIsolatedDefaults()
            defer { defaults.removePersistentDomain(forName: suite) }

            defaults.set(item.legacy, forKey: ModelHubStore.legacyPresetDefaultsKey)
            defaults.set("https://legacy.example/v1/", forKey: ModelHubStore.legacyBaseURLDefaultsKey)
            defaults.set("legacy-model", forKey: ModelHubStore.legacyModelDefaultsKey)

            let secrets = TrackingSecretStore(initial: [
                OpenAICompatibleClient.defaultSecretAccount: "sk-legacy-123",
            ])
            let store = makeStore(
                dir: dir,
                defaults: defaults,
                secrets: secrets,
                signingMode: .adHocOrUnsigned
            )

            // Synchronous availability immediately after init
            let migrated = try #require(store.activeProfile)
            #expect(migrated.providerId == item.expectedProviderId)
            #expect(migrated.protocolFamily == item.expectedProtocol)
            #expect(migrated.baseURL == "https://legacy.example/v1")
            #expect(migrated.modelId == "legacy-model")
            #expect(migrated.sourceKind == .migratedLegacy)
            #expect(migrated.secretAccount == OpenAICompatibleClient.defaultSecretAccount)
            #expect(store.activeSnapshotBox.current()?.profileId == migrated.id)
            #expect(FileManager.default.fileExists(atPath: store.profilesFileURL.path))
        }
    }

    @Test("Deduplicates localhost and 127.0.0.1 on the same port and keeps empty Ollama unconfigured")
    @MainActor
    func testLocalhostDeduplicationAndEmptyOllamaUnconfigured() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        defaults.set("ollama", forKey: ModelHubStore.legacyPresetDefaultsKey)
        defaults.set("http://localhost:11434/v1", forKey: ModelHubStore.legacyBaseURLDefaultsKey)
        defaults.set("qwen2.5:14b", forKey: ModelHubStore.legacyModelDefaultsKey)

        let store = makeStore(dir: dir, defaults: defaults)
        #expect(store.profiles.count == 1)
        #expect(store.areEquivalentLocalEndpoints("http://localhost:11434/v1", "http://127.0.0.1:11434/v1"))
        #expect(!store.areEquivalentLocalEndpoints("http://localhost:11434/v1", "http://127.0.0.1:1234/v1"))

        let discovered = LocalServiceDiscovery(
            providerId: "ollama",
            displayName: "Ollama（本机）",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:11434/v1",
            models: [DiscoveredModelRaw(rawId: "llama3.2:latest")],
            latencyMs: 12
        )
        #expect(store.existingLocalProfile(for: discovered) != nil)
        let mergedProfile = try store.importLocalServiceAsProfile(discovered, preferredModelId: nil)
        #expect(store.profiles.count == 1)
        #expect(mergedProfile.modelId == "qwen2.5:14b")

        // Separate empty-models directory test for empty Ollama -> modelId == "" and .unconfigured
        let emptyDir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: emptyDir) }
        let (emptySuite, emptyDefaults) = makeIsolatedDefaults()
        defer { emptyDefaults.removePersistentDomain(forName: emptySuite) }

        let emptyStore = makeStore(dir: emptyDir, defaults: emptyDefaults)
        let emptyOllama = LocalServiceDiscovery(
            providerId: "ollama",
            displayName: "Ollama（本机）",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:11434/v1",
            models: [],
            latencyMs: 8
        )
        let importedEmpty = try emptyStore.importLocalServiceAsProfile(emptyOllama, preferredModelId: nil)
        #expect(importedEmpty.modelId == "")
        #expect(emptyStore.readinessByProfileId[importedEmpty.id] == .unconfigured)
        #expect(emptyStore.activeReadiness == .unconfigured)
    }

    @Test("Env import persists secret to SecretStore so Finder launches keep working")
    @MainActor
    func testEnvDiscoveryPersistsToSecretStore() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let envItem = EnvKeyDiscovery(
            envVarName: "ANTHROPIC_API_KEY",
            providerId: "anthropic",
            displayName: "Anthropic (Claude)",
            protocolFamily: .anthropicMessages,
            defaultBaseURL: "https://api.anthropic.com/v1",
            defaultModelId: "claude-sonnet-4-20250514",
            maskedPreview: "sk-...9a2f"
        )
        let discovery = StubDiscoveryProvider(
            snapshot: LocalDiscoverySnapshot(
                envKeys: [envItem],
                localServices: [],
                discoveredAtMs: 1_700_000_000_000
            ),
            envSecrets: ["ANTHROPIC_API_KEY": "sk-ant-api03-envsecret9a2f"]
        )

        let secrets = TrackingSecretStore()
        let store = makeStore(dir: dir, defaults: defaults, secrets: secrets, discovery: discovery)
        let profile = try store.importEnvDiscoveryAsProfile(envItem)
        #expect(try secrets.loadSecret(for: profile.secretAccount) == "sk-ant-api03-envsecret9a2f")
        #expect(profile.modelId == "")
        #expect(store.readinessByProfileId[profile.id] == .unconfigured)

        // Simulate relaunch from Finder where environment variable is no longer present
        let reloadedStore = makeStore(dir: dir, defaults: defaults, secrets: secrets, discovery: StubDiscoveryProvider())
        #expect(reloadedStore.activeProfile?.id == profile.id)
        #expect(reloadedStore.activeProfile?.modelId == "")
        #expect(reloadedStore.activeReadiness == .unconfigured)

        // Explicit selection persists and restores after restart.
        reloadedStore.switchActiveModel(modelId: "claude-sonnet-4-20250514")
        #expect(reloadedStore.activeReadiness == .ready(latencyMs: nil))
        let selectedStore = makeStore(dir: dir, defaults: defaults, secrets: secrets, discovery: StubDiscoveryProvider())
        #expect(selectedStore.activeProfile?.modelId == "claude-sonnet-4-20250514")
        #expect(selectedStore.activeReadiness == .ready(latencyMs: nil))
    }

    @Test("Segregates sensitive headers into SecretStore and keeps model_profiles.json free of secrets")
    @MainActor
    func testSensitiveHeaderSegregationFromDiskJSON() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let secrets = TrackingSecretStore()
        let store = makeStore(dir: dir, defaults: defaults, secrets: secrets)

        let draft = ModelProfileDraft(
            name: "内网网关",
            providerId: "custom_gateway",
            protocolFamily: .openAICompatible,
            baseURL: "https://gateway.internal/v1",
            modelId: "internal-qwen",
            requiresAPIKey: true,
            customHeaders: [
                "X-Client-App": "Holm",
                "X-Gateway-Secret": "super-secret-header-value",
            ]
        )

        let saved = try store.upsertProfile(
            draft,
            apiKeyInput: "sk-main-secret-key",
            sensitiveHeaderValues: ["X-Proxy-Token": "proxy-secret-token-xyz"]
        )

        #expect(saved.customHeaders == ["X-Client-App": "Holm"])
        #expect(saved.sensitiveHeaderAccounts["X-Proxy-Token"] != nil)
        #expect(saved.sensitiveHeaderAccounts["X-Gateway-Secret"] != nil)

        let jsonOnDisk = try String(contentsOf: store.profilesFileURL, encoding: .utf8)
        #expect(!jsonOnDisk.contains("sk-main-secret-key"))
        #expect(!jsonOnDisk.contains("proxy-secret-token-xyz"))
        #expect(!jsonOnDisk.contains("super-secret-header-value"))
        #expect(jsonOnDisk.contains("X-Client-App"))
    }

    @Test("Programmatic backfill does not sniff; existing non-empty profile suggests chip instead of overwriting")
    @MainActor
    func testKeySniffingIsolationAndAntiOverwriteProtection() {
        let core = FallbackModelHubCoreClient()
        let presets = core.listPresets()
        let controller = KeySniffController()

        // 1. Programmatic backfill of an Anthropic key while on OpenAI must be ignored
        controller.beginProgrammaticBackfill(key: "sk-ant-api03-loaded")
        let backfillAction = controller.evaluateUserKeyEdit(
            "sk-ant-api03-loaded",
            currentProviderId: "openai",
            hasExistingNonEmptyProfile: true,
            presets: presets,
            core: core
        )
        #expect(backfillAction == .ignored)
        #expect(controller.pendingProviderSwitch == nil)

        controller.endProgrammaticBackfill()

        // 2. New/empty profile: pasting Anthropic key auto-switches preset
        let autoAction = controller.evaluateUserKeyEdit(
            "sk-ant-api03-newkey",
            currentProviderId: "openai",
            hasExistingNonEmptyProfile: false,
            presets: presets,
            core: core
        )
        #expect(autoAction == .autoSwitchPreset(providerId: "anthropic"))
        #expect(controller.pendingProviderSwitch == nil)

        // 3. Existing non-empty profile: pasting Gemini key pops confirmation chip, never auto-overwrites
        let protectAction = controller.evaluateUserKeyEdit(
            "AIzaSyD-gemini-key",
            currentProviderId: "openai",
            hasExistingNonEmptyProfile: true,
            presets: presets,
            core: core
        )
        #expect(protectAction == .suggestSwitchChip(providerId: "gemini"))
        #expect(controller.pendingProviderSwitch?.providerId == "gemini")

        // 4. Ambiguous sk-proj- prioritizes OpenAI and exposes 3 candidate chips
        let ambiguousAction = controller.evaluateUserKeyEdit(
            "sk-proj-1234567890",
            currentProviderId: "deepseek",
            hasExistingNonEmptyProfile: false,
            presets: presets,
            core: core
        )
        #expect(ambiguousAction == .showAmbiguousChips(candidateProviderIds: ["openai", "deepseek", "dashscope"]))
        #expect(controller.ambiguousCandidateIds == ["openai", "deepseek", "dashscope"])
    }

    @Test("5-minute model list cache avoids duplicate requests, force bypasses cache, and error falls back to curated")
    @MainActor
    func testModelListCacheTTLForceRefreshAndFallback() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let currentMs = Mutex<Int64>(1_700_000_000_000)
        let networkCount = Mutex(0)
        let shouldFail = Mutex(false)

        StoreMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                networkCount.withLock { $0 += 1 }
                if shouldFail.withLock({ $0 }) {
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 500, httpVersion: nil, headerFields: nil)!
                    return (resp, Data(#"{"error":"upstream failed"}"#.utf8))
                }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                let body = #"{"data":[{"id":"gpt-4.1-mini"},{"id":"gpt-4.1"},{"id":"o4-mini"}]}"#
                return (resp, Data(body.utf8))
            }
        }
        defer { StoreMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let store = makeStore(
            dir: dir,
            defaults: defaults,
            secrets: TrackingSecretStore(),
            nowMs: { currentMs.withLock { $0 } }
        )
        let openai = try #require(store.preset(for: "openai"))
        let profile = try store.upsertProfile(
            makeDraft(preset: openai, modelId: "gpt-4.1-mini"),
            apiKeyInput: "sk-cache-test"
        )

        // Initial fetch
        await store.refreshModels(for: profile.id, force: false)
        #expect(networkCount.withLock { $0 } == 1)

        // Within 5-minute TTL (4 minutes later) -> cache hit, no network request
        currentMs.withLock { $0 += 240_000 }
        await store.refreshModels(for: profile.id, force: false)
        #expect(networkCount.withLock { $0 } == 1)

        // Force refresh -> bypasses cache
        await store.refreshModels(for: profile.id, force: true)
        #expect(networkCount.withLock { $0 } == 2)

        // After 5-minute TTL expires (6 minutes later) -> refetches
        currentMs.withLock { $0 += 360_000 }
        await store.refreshModels(for: profile.id, force: false)
        #expect(networkCount.withLock { $0 } == 3)

        // Failure on fresh provider without cache -> records error and falls back to curated list
        shouldFail.withLock { $0 = true }
        let anthropic = try #require(store.preset(for: "anthropic"))
        let antProfile = try store.upsertProfile(
            makeDraft(preset: anthropic, modelId: "claude-sonnet-4-20250514"),
            apiKeyInput: "sk-ant-fail-test"
        )
        await store.refreshModels(for: antProfile.id, force: false)
        let err = store.modelFetchError(
            providerId: antProfile.providerId,
            baseURL: antProfile.baseURL,
            secretAccount: antProfile.secretAccount,
            apiKeyInput: nil
        )
        #expect(err?.category == .serverOverloaded)
        let fallbackOptions = store.mergedModels(for: antProfile, searchQuery: "")
        #expect(!fallbackOptions.isEmpty)
        #expect(fallbackOptions.allSatisfy { $0.sourceGroup == .curatedRecommended })
    }

    @Test("Switching active model during Shaper .preview preserves existing sandbox preview")
    @MainActor
    func testSwitchingModelDuringShaperPreviewPreservesPreview() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let store = makeStore(dir: dir, defaults: defaults)
        let openai = try #require(store.preset(for: "openai"))
        _ = try store.upsertProfile(
            makeDraft(preset: openai, modelId: "gpt-4.1-mini"),
            apiKeyInput: "sk-1"
        )

        let engine = HolmEngineService(client: PreviewMockEngineClient())

        // Directly drive coordinator with a mock session client or verify switchActiveModel leaves .preview intact
        let stubLlm = PreviewStubLlm(responses: ["{\"ops\":[]}"])
        let previewCoord = ShaperCoordinator(engine: engine, llmClient: stubLlm)
        let task = previewCoord.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "sec_metrics",
            instruction: "增加提醒"
        )
        await task.value
        #expect(previewCoord.isPreviewReady)
        let previewBefore = previewCoord.previewArena

        // Switch model on ModelHubStore while preview is displayed
        store.switchActiveModel(modelId: "o4-mini")
        #expect(store.activeProfile?.modelId == "o4-mini")
        #expect(previewCoord.isPreviewReady)
        #expect(previewCoord.previewArena == previewBefore)

        // Applying preview commits cleanly without touching LLM
        let rev = try await previewCoord.applyPreview()
        #expect(rev.schemaRev == 3)
    }

    @Test("Draft probes do not pollute saved profile state, draft readiness clears on key/header edits, and custom_gateway is protected")
    @MainActor
    func testDraftIsolationSettingsReadinessAndCustomGatewayProtection() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let shouldFail = Mutex(false)
        StoreMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                if shouldFail.withLock({ $0 }) {
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 401, httpVersion: nil, headerFields: nil)!
                    return (resp, Data(#"{"error":{"message":"invalid key"}}"#.utf8))
                }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"choices":[{"message":{"content":"OK"}}]}"#.utf8))
            }
        }
        defer { StoreMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = TrackingSecretStore()
        let store = makeStore(dir: dir, defaults: defaults, secrets: secrets)
        let openai = try #require(store.preset(for: "openai"))
        let saved = try store.upsertProfile(
            makeDraft(preset: openai, modelId: "gpt-4.1-mini", name: "已保存配置"),
            apiKeyInput: "sk-saved-valid"
        )

        // Verify saved profile so it holds a known verified latency
        let initialProbe = await store.testConnection(profileId: saved.id)
        #expect(initialProbe.isSuccess)
        let originalLatency = try #require(store.activeProfile?.lastVerifiedLatencyMs)
        #expect(originalLatency > 0)
        #expect(store.readinessByProfileId[saved.id] == .ready(latencyMs: originalLatency))

        // 1. Unsaved draft with modified modelId/key fails probe -> MUST NOT pollute saved profile readiness or latency
        shouldFail.withLock { $0 = true }
        var dirtyModelDraft = ModelProfileDraft(profile: saved)
        dirtyModelDraft.modelId = "gpt-4.1"
        let dirtyModelProbe = await store.testDraftConnection(dirtyModelDraft, apiKeyInput: "sk-saved-valid")
        #expect(!dirtyModelProbe.isSuccess)
        #expect(dirtyModelProbe.error?.category == .invalidApiKey)
        #expect(store.activeProfile?.lastVerifiedLatencyMs == originalLatency)
        #expect(store.readinessByProfileId[saved.id] == .ready(latencyMs: originalLatency))
        #expect(store.activeReadiness == .ready(latencyMs: originalLatency))

        let dirtyKeyProbe = await store.testDraftConnection(
            ModelProfileDraft(profile: saved),
            apiKeyInput: "sk-wrong-draft-key"
        )
        #expect(!dirtyKeyProbe.isSuccess)
        #expect(store.activeProfile?.lastVerifiedLatencyMs == originalLatency)
        #expect(store.readinessByProfileId[saved.id] == .ready(latencyMs: originalLatency))

        var dirtyHeaderDraft = ModelProfileDraft(profile: saved)
        dirtyHeaderDraft.customHeaders["X-Env"] = "staging"
        let dirtyHeaderProbe = await store.testDraftConnection(
            dirtyHeaderDraft,
            apiKeyInput: "sk-saved-valid",
            sensitiveHeaderValues: ["X-Proxy-Token": "draft-token"]
        )
        #expect(!dirtyHeaderProbe.isSuccess)
        #expect(store.readinessByProfileId[saved.id] == .ready(latencyMs: originalLatency))

        // 2. Unmodified draft matching saved profile DOES sync back to saved profile
        shouldFail.withLock { $0 = false }
        let matchingProbe = await store.testDraftConnection(
            ModelProfileDraft(profile: saved),
            apiKeyInput: "sk-saved-valid"
        )
        #expect(matchingProbe.isSuccess)
        #expect(store.readinessByProfileId[saved.id] == .ready(latencyMs: matchingProbe.latencyMs))

        // 3. ModelHubSettingsView.resolveDraftReadiness clears stale cached latency on key/header changes
        let savedProfile = try #require(store.activeProfile)
        let savedReadiness = store.readinessByProfileId[savedProfile.id]
        let unchanged = ModelHubSettingsView.resolveDraftReadiness(
            draft: ModelProfileDraft(profile: savedProfile),
            apiKeyInput: "sk-saved-valid",
            sensitiveHeaderInputs: [:],
            isProbingDraft: false,
            draftProbeResult: nil,
            savedProfile: savedProfile,
            savedSecret: "sk-saved-valid",
            savedReadiness: savedReadiness,
            fallbackEvaluate: { .ready(latencyMs: nil) }
        )
        #expect(unchanged == savedReadiness)

        let keyEdited = ModelHubSettingsView.resolveDraftReadiness(
            draft: ModelProfileDraft(profile: savedProfile),
            apiKeyInput: "sk-another-key",
            sensitiveHeaderInputs: [:],
            isProbingDraft: false,
            draftProbeResult: nil,
            savedProfile: savedProfile,
            savedSecret: "sk-saved-valid",
            savedReadiness: savedReadiness,
            fallbackEvaluate: { .ready(latencyMs: nil) }
        )
        #expect(keyEdited == .ready(latencyMs: nil))

        var headerEditedDraft = ModelProfileDraft(profile: savedProfile)
        headerEditedDraft.customHeaders["X-Extra"] = "1"
        let headerEdited = ModelHubSettingsView.resolveDraftReadiness(
            draft: headerEditedDraft,
            apiKeyInput: "sk-saved-valid",
            sensitiveHeaderInputs: [:],
            isProbingDraft: false,
            draftProbeResult: nil,
            savedProfile: savedProfile,
            savedSecret: "sk-saved-valid",
            savedReadiness: savedReadiness,
            fallbackEvaluate: { .ready(latencyMs: nil) }
        )
        #expect(headerEdited == .ready(latencyMs: nil))

        let sensitiveEdited = ModelHubSettingsView.resolveDraftReadiness(
            draft: ModelProfileDraft(profile: savedProfile),
            apiKeyInput: "sk-saved-valid",
            sensitiveHeaderInputs: ["X-Proxy-Token": "new-secret"],
            isProbingDraft: false,
            draftProbeResult: nil,
            savedProfile: savedProfile,
            savedSecret: "sk-saved-valid",
            savedReadiness: savedReadiness,
            fallbackEvaluate: { .ready(latencyMs: nil) }
        )
        #expect(sensitiveEdited == .ready(latencyMs: nil))

        // 4. Key-less custom_gateway profile is protected against auto-overwrite on key sniff
        let customGateway = ModelProfile(
            name: "内网免密网关",
            providerId: "custom_gateway",
            protocolFamily: .openAICompatible,
            baseURL: "http://10.0.0.8:8080/v1",
            modelId: "internal-llama",
            requiresAPIKey: false,
            secretAccount: ""
        )
        let isProtected = ModelHubSettingsView.isExistingNonEmptyProfile(
            customGateway,
            hasStoredSecret: false,
            defaultBaseURL: nil
        )
        #expect(isProtected)
        let controller = KeySniffController()
        let action = controller.evaluateUserKeyEdit(
            "sk-ant-api03-pasted-key",
            currentProviderId: customGateway.providerId,
            hasExistingNonEmptyProfile: isProtected,
            presets: store.presets,
            core: store.core
        )
        #expect(action == .suggestSwitchChip(providerId: "anthropic"))
    }

    @Test("First-launch discovery lists candidates without selecting a model and preserves explicit choices")
    @MainActor
    func testFirstLaunchAutoActivatesLocalGatewayAndSearchFiltersModels() async throws {
        // 1. Fresh install (profiles.isEmpty) with Local Gateway + Ollama online -> Local Gateway wins priority
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let gatewayModels: [DiscoveredModelRaw] = [
            DiscoveredModelRaw(rawId: "auto/gpt-6.2-sol", displayHint: "GPT-6.2 Sol", ownedBy: "codex"),
            DiscoveredModelRaw(rawId: "claude/claude-sonnet-4", displayHint: "Claude Sonnet 4", ownedBy: "anthropic"),
            DiscoveredModelRaw(rawId: "gemini/gemini-2.5-pro", displayHint: "Gemini 2.5 Pro", ownedBy: "google"),
            DiscoveredModelRaw(rawId: "codex/gpt-6.3-astra", displayHint: "GPT-6.3-Astra", ownedBy: "codex"),
        ]
        let gatewayService = LocalServiceDiscovery(
            providerId: "local_gateway",
            displayName: "Local Gateway",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            models: gatewayModels,
            latencyMs: 9
        )
        let ollamaService = LocalServiceDiscovery(
            providerId: "ollama",
            displayName: "Ollama（本机）",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:11434/v1",
            models: [DiscoveredModelRaw(rawId: "llama3.2:latest")],
            latencyMs: 12
        )

        let discovery = StubDiscoveryProvider(
            snapshot: LocalDiscoverySnapshot(
                envKeys: [],
                localServices: [gatewayService, ollamaService],
                discoveredAtMs: 1_700_000_000_000
            )
        )

        let store = makeStore(dir: dir, defaults: defaults, discovery: discovery)
        #expect(store.profiles.isEmpty)

        await store.bootstrapAndDiscover()

        #expect(store.profiles.isEmpty)
        #expect(store.activeProfileId == nil)
        #expect(store.activeSnapshotBox.current() == nil)
        #expect(!FileManager.default.fileExists(atPath: store.profilesFileURL.path))
        #expect(store.discoverySnapshot.localServices.count == 2)

        // Adding a discovered channel still requires a separate model choice.
        let active = try store.importLocalServiceAsProfile(gatewayService)
        #expect(active.providerId == "local_gateway")
        #expect(active.baseURL == "http://127.0.0.1:3425/v1")
        #expect(active.modelId == "")
        #expect(!active.requiresAPIKey)
        #expect(active.isLocalProvider)
        #expect(store.activeReadiness == .unconfigured)
        #expect(store.activeSnapshotBox.current() == nil)
        #expect(store.displayModelName(for: active) == "未指定模型")

        // Model cache was warmed synchronously from discovery without redundant fetches
        let cacheKey = store.cacheKey(
            providerId: active.providerId,
            baseURL: active.baseURL,
            secretAccount: active.secretAccount,
            apiKeyInput: nil
        )
        #expect(store.modelsByCacheKey[cacheKey]?.models.count == 4)

        // Search filtering finds claude / gemini / codex models
        #expect(store.mergedModels(for: active, searchQuery: "claude").map(\.rawId) == ["claude/claude-sonnet-4"])
        #expect(store.mergedModels(for: active, searchQuery: "gemini").map(\.rawId) == ["gemini/gemini-2.5-pro"])
        #expect(store.mergedModels(for: active, searchQuery: "codex astra").map(\.rawId) == ["codex/gpt-6.3-astra"])

        // Only an explicit user selection makes the profile ready and persists the model.
        store.switchActiveModel(modelId: "auto/gpt-6.2-sol")
        #expect(store.activeProfile?.modelId == "auto/gpt-6.2-sol")
        #expect(store.activeReadiness == .ready(latencyMs: nil))
        #expect(store.activeSnapshotBox.current()?.defaultBearerToken == "local")
        #expect(store.displayModelName(for: try #require(store.activeProfile)) == "GPT-6.2 Sol")

        // 2. Existing profile present -> bootstrapAndDiscover does NOT overwrite active profile
        let dir2 = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir2) }
        let (suite2, defaults2) = makeIsolatedDefaults()
        defer { defaults2.removePersistentDomain(forName: suite2) }

        let existingStore = makeStore(dir: dir2, defaults: defaults2, discovery: discovery)
        let openai = try #require(existingStore.preset(for: "openai"))
        let savedOpenAI = try existingStore.upsertProfile(
            makeDraft(preset: openai, modelId: "gpt-4.1"),
            apiKeyInput: "sk-existing"
        )

        await existingStore.bootstrapAndDiscover()
        #expect(existingStore.activeProfileId == savedOpenAI.id)
        #expect(existingStore.activeProfile?.modelId == "gpt-4.1")
        #expect(existingStore.profiles.count == 1)
        #expect(existingStore.discoverySnapshot.localServices.first?.providerId == "local_gateway")
    }

    @Test("Fresh install and single or multiple local candidates remain unselected until explicit choice")
    @MainActor
    func testFreshInstallAndDiscoveryCandidatesRequireExplicitSelection() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let store = makeStore(dir: dir, defaults: defaults)
        #expect(store.profiles.isEmpty)
        #expect(store.activeProfile == nil)
        #expect(store.activeProfileId == nil)
        #expect(store.activeSnapshotBox.current() == nil)
        #expect(store.activeReadiness == .unconfigured)

        let singleService = LocalServiceDiscovery(
            providerId: "ollama",
            displayName: "Ollama（本机）",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:11434/v1",
            models: [DiscoveredModelRaw(rawId: "llama3.2:latest")],
            latencyMs: 5
        )
        let singleProfile = try store.importLocalServiceAsProfile(singleService, preferredModelId: nil)
        #expect(singleProfile.modelId == "")
        #expect(store.activeReadiness == .unconfigured)
        #expect(store.mergedModels(for: singleProfile).map(\.rawId) == ["llama3.2:latest"])

        let multiDir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: multiDir) }
        let (multiSuite, multiDefaults) = makeIsolatedDefaults()
        defer { multiDefaults.removePersistentDomain(forName: multiSuite) }

        let multiService = LocalServiceDiscovery(
            providerId: "local_gateway",
            displayName: "Local Gateway",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            models: [
                DiscoveredModelRaw(rawId: "auto/model-a"),
                DiscoveredModelRaw(rawId: "auto/model-b"),
            ],
            latencyMs: 7
        )
        let multiStore = makeStore(dir: multiDir, defaults: multiDefaults)
        let multiProfile = try multiStore.importLocalServiceAsProfile(multiService, preferredModelId: nil)
        #expect(multiProfile.modelId == "")
        #expect(
            Set(multiStore.mergedModels(for: multiProfile).map(\.rawId))
                == Set(["auto/model-a", "auto/model-b"])
        )

        let explicitProfile = try multiStore.importLocalServiceAsProfile(
            multiService,
            preferredModelId: "auto/model-b"
        )
        #expect(explicitProfile.modelId == "auto/model-b")
        #expect(multiStore.activeReadiness == .ready(latencyMs: nil))
    }

    @Test("Legacy migration leaves absent models empty and preserves saved models with unknown provenance")
    @MainActor
    func testLegacyModelMigrationCompatibility() throws {
        let openAIBaseURL = "https://api.openai.com/v1"

        let missingDir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: missingDir) }
        let (missingSuite, missingDefaults) = makeIsolatedDefaults()
        defer { missingDefaults.removePersistentDomain(forName: missingSuite) }
        missingDefaults.set("openAI", forKey: ModelHubStore.legacyPresetDefaultsKey)
        missingDefaults.set(openAIBaseURL, forKey: ModelHubStore.legacyBaseURLDefaultsKey)

        let missingModelStore = makeStore(dir: missingDir, defaults: missingDefaults)
        #expect(missingModelStore.activeProfile?.modelId == "")
        #expect(missingModelStore.activeReadiness == .unconfigured)

        let secretOnlyDir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: secretOnlyDir) }
        let (secretSuite, secretDefaults) = makeIsolatedDefaults()
        defer { secretDefaults.removePersistentDomain(forName: secretSuite) }
        let secretOnlyStore = makeStore(
            dir: secretOnlyDir,
            defaults: secretDefaults,
            secrets: TrackingSecretStore(initial: [
                OpenAICompatibleClient.defaultSecretAccount: "sk-legacy-only",
            ]),
            signingMode: .stableTeamSigned(teamId: "TEAMLEGACY")
        )
        #expect(secretOnlyStore.activeProfile?.modelId == "")
        #expect(secretOnlyStore.activeReadiness == .unconfigured)

        let savedDir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: savedDir) }
        let (savedSuite, savedDefaults) = makeIsolatedDefaults()
        defer { savedDefaults.removePersistentDomain(forName: savedSuite) }
        savedDefaults.set("openAI", forKey: ModelHubStore.legacyPresetDefaultsKey)
        savedDefaults.set(openAIBaseURL, forKey: ModelHubStore.legacyBaseURLDefaultsKey)
        savedDefaults.set("gpt-4.1", forKey: ModelHubStore.legacyModelDefaultsKey)

        let savedStore = makeStore(
            dir: savedDir,
            defaults: savedDefaults,
            secrets: TrackingSecretStore(initial: [
                OpenAICompatibleClient.defaultSecretAccount: "sk-legacy-saved",
            ]),
            signingMode: .stableTeamSigned(teamId: "TEAMLEGACY")
        )
        #expect(savedStore.activeProfile?.modelId == "gpt-4.1")
        #expect(savedStore.activeReadiness == .ready(latencyMs: nil))

        let v1Dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: v1Dir) }
        let (v1Suite, v1Defaults) = makeIsolatedDefaults()
        defer { v1Defaults.removePersistentDomain(forName: v1Suite) }
        let existing = ModelProfile(
            id: "legacy-profile",
            name: "旧版已保存配置",
            providerId: "openai",
            protocolFamily: .openAICompatible,
            baseURL: openAIBaseURL,
            modelId: "gpt-4.1",
            requiresAPIKey: false,
            secretAccount: "",
            sourceKind: .manual
        )
        let document = ModelProfilesDocument(
            schemaVersion: 1,
            activeProfileId: existing.id,
            profiles: [existing]
        )
        let encoded = try JSONEncoder().encode(document)
        try encoded.write(to: v1Dir.appendingPathComponent("model_profiles.json"), options: .atomic)

        let v1Store = makeStore(dir: v1Dir, defaults: v1Defaults)
        #expect(v1Store.activeProfile?.modelId == "gpt-4.1")
        #expect(v1Store.activeReadiness == .ready(latencyMs: nil))
    }

    @Test("Explicit model selection persists across restart while discovery refresh never selects or replaces it")
    @MainActor
    func testExplicitSelectionRestoreAndRefreshDoesNotFallback() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        StoreMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"data":[{"id":"o4-mini","owned_by":"openai"}]}"#.utf8))
            }
        }
        defer { StoreMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = TrackingSecretStore()
        let store = makeStore(dir: dir, defaults: defaults, secrets: secrets)
        let openai = try #require(store.preset(for: "openai"))
        let saved = try store.upsertProfile(
            makeDraft(preset: openai, modelId: ""),
            apiKeyInput: "sk-refresh-test"
        )

        await store.refreshModels(for: saved.id, force: true)
        #expect(store.activeProfile?.modelId == "")
        #expect(store.mergedModels(for: try #require(store.activeProfile)).map(\.rawId) == ["o4-mini"])

        store.switchActiveModel(modelId: "gpt-4.1")
        await store.refreshModels(for: saved.id, force: true)
        let refreshed = try #require(store.activeProfile)
        #expect(refreshed.modelId == "gpt-4.1")
        let options = store.mergedModels(for: refreshed)
        #expect(options.contains { $0.rawId == "o4-mini" })
        #expect(options.contains { $0.rawId == "gpt-4.1" && $0.sourceGroup == .customManual })

        let reloaded = makeStore(dir: dir, defaults: defaults, secrets: secrets)
        #expect(reloaded.activeProfile?.modelId == "gpt-4.1")
        #expect(reloaded.activeReadiness == .ready(latencyMs: nil))
        #expect(reloaded.activeSnapshotBox.current()?.modelId == "gpt-4.1")
    }

    @Test("Settings drafts start with no model, clear on provider switch, and block save until explicit selection")
    @MainActor
    func testSettingsDraftPrefillAndSaveGate() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let store = makeStore(dir: dir, defaults: defaults)
        #expect(store.presets.allSatisfy { $0.defaultModelId.isEmpty })
        #expect(store.presets.allSatisfy { preset in preset.curatedModels.allSatisfy { !$0.isDefault } })
        let fallbackPresets = FallbackModelHubCoreClient().listPresets()
        #expect(fallbackPresets.allSatisfy { $0.defaultModelId.isEmpty })
        #expect(fallbackPresets.allSatisfy { preset in preset.curatedModels.allSatisfy { !$0.isDefault } })
        let openai = try #require(store.preset(for: "openai"))
        var draft = ModelProfileDraft(preset: openai, name: "日常主力")
        #expect(draft.modelId == "")
        #expect(!ModelHubSettingsView.hasSelectedModel(draft))

        draft.modelId = "gpt-4.1"
        #expect(ModelHubSettingsView.hasSelectedModel(draft))
        #expect(
            ModelHubSettingsView.modelIdAfterApplyingPreset(
                currentProviderId: "openai",
                currentModelId: draft.modelId,
                presetProviderId: "openai"
            ) == "gpt-4.1"
        )
        #expect(
            ModelHubSettingsView.modelIdAfterApplyingPreset(
                currentProviderId: "openai",
                currentModelId: draft.modelId,
                presetProviderId: "anthropic"
            ) == ""
        )
    }

    @Test("Startup and repeated discovery never enable a single candidate or a saved profile without a valid active ID")
    @MainActor
    func testDiscoveryAndInvalidActiveSelectionNeverFallback() async throws {
        for activeId in [nil, "deleted-profile"] as [String?] {
            let dir = try makeIsolatedDir()
            defer { try? FileManager.default.removeItem(at: dir) }
            let (suite, defaults) = makeIsolatedDefaults()
            defer { defaults.removePersistentDomain(forName: suite) }
            let saved = ModelProfile(
                id: "saved-profile",
                name: "已保存但未启用",
                providerId: "openai",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "gpt-4.1",
                requiresAPIKey: false,
                secretAccount: ""
            )
            let document = ModelProfilesDocument(schemaVersion: 1, activeProfileId: activeId, profiles: [saved])
            try JSONEncoder().encode(document).write(to: dir.appendingPathComponent("model_profiles.json"))
            let store = makeStore(dir: dir, defaults: defaults)
            await store.bootstrapAndDiscover()
            #expect(store.profiles == [saved])
            #expect(store.activeProfileId == nil)
            #expect(store.activeSnapshotBox.current() == nil)

            store.switchActiveProfile(id: saved.id)
            #expect(store.activeSnapshotBox.current()?.modelId == "gpt-4.1")
            let reloaded = makeStore(dir: dir, defaults: defaults)
            #expect(reloaded.activeProfileId == saved.id)
            #expect(reloaded.activeSnapshotBox.current()?.modelId == "gpt-4.1")
        }

        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }
        let discovery = StubDiscoveryProvider(snapshot: LocalDiscoverySnapshot(
            envKeys: [],
            localServices: [LocalServiceDiscovery(
                providerId: "ollama",
                displayName: "Ollama",
                protocolFamily: .openAICompatible,
                baseURL: "http://127.0.0.1:11434/v1",
                models: [DiscoveredModelRaw(rawId: "only-model")],
                latencyMs: 1
            )],
            discoveredAtMs: 1_700_000_000_000
        ))
        let store = makeStore(dir: dir, defaults: defaults, discovery: discovery)
        await store.bootstrapAndDiscover()
        await store.refreshLocalDiscovery()
        #expect(store.profiles.isEmpty)
        #expect(store.activeSnapshotBox.current() == nil)
        #expect(store.modelsByCacheKey.values.first?.models.map(\.rawId) == ["only-model"])
    }

    @Test("Discovered channel drafts never prefill models or change the saved active configuration")
    @MainActor
    func testDiscoveredChannelDraftsRequireSave() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }
        let store = makeStore(dir: dir, defaults: defaults)
        let preset = try #require(store.preset(for: "openai"))
        let saved = try store.upsertProfile(makeDraft(preset: preset, modelId: "gpt-4.1"), apiKeyInput: "test-key")
        let localDraft = ModelProfileDraft(localService: LocalServiceDiscovery(
            providerId: "ollama",
            displayName: "Ollama",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:11434/v1",
            models: [DiscoveredModelRaw(rawId: "only-model")],
            latencyMs: 1
        ))
        let envDraft = ModelProfileDraft(envDiscovery: EnvKeyDiscovery(
            envVarName: "OPENAI_API_KEY",
            providerId: "openai",
            displayName: "OpenAI",
            protocolFamily: .openAICompatible,
            defaultBaseURL: "https://api.openai.com/v1",
            defaultModelId: "gpt-4.1-mini",
            maskedPreview: "tes...key"
        ))
        for draft in [localDraft, envDraft] {
            #expect(draft.id == nil)
            #expect(draft.modelId.isEmpty)
            #expect(!ModelHubSettingsView.hasSelectedModel(draft))
        }
        #expect(store.profiles == [saved])
        #expect(store.activeProfileId == saved.id)
        #expect(store.activeSnapshotBox.current()?.modelId == "gpt-4.1")
    }

    @Test("Persisted nonempty model IDs with unknown selection provenance survive migration and restart")
    @MainActor
    func testUnknownSelectionProvenancePreservesExistingModels() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }
        let sources: [ProfileSourceKind] = [
            .manual, .migratedLegacy, .localDiscovered,
            .importedFromEnv(envVarName: "OPENAI_API_KEY"),
        ]
        let profiles = sources.enumerated().map { index, source in
            ModelProfile(
                id: "legacy-\(index)",
                name: "Existing configuration \(index)",
                providerId: "openai",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: index.isMultiple(of: 2) ? "gpt-4.1" : "gpt-4.1-mini",
                requiresAPIKey: false,
                secretAccount: "",
                sourceKind: source
            )
        }
        let document = ModelProfilesDocument(schemaVersion: 1, activeProfileId: profiles[0].id, profiles: profiles)
        try JSONEncoder().encode(document).write(to: dir.appendingPathComponent("model_profiles.json"))
        let store = makeStore(dir: dir, defaults: defaults)
        #expect(store.profiles == profiles)
        for profile in profiles {
            store.switchActiveProfile(id: profile.id)
            let reloaded = makeStore(dir: dir, defaults: defaults)
            #expect(reloaded.profiles == profiles)
            #expect(reloaded.activeSnapshotBox.current()?.modelId == profile.modelId)
        }
    }

    // MARK: - Pillar B: Vendor Dynamic Reasoning Levels & Per-Model Persistence

    @Test("Zero model-name hardcoding: bare /models JSON returns nil capability even for well-known reasoning IDs")
    func testZeroModelNameHeuristicsInReasoningMetadataParser() throws {
        let bareOpenAI = """
        {
          "data": [
            {"id": "o3-mini", "object": "model", "owned_by": "openai"},
            {"id": "deepseek-r1", "object": "model", "owned_by": "deepseek"},
            {"id": "o4-mini", "object": "model", "owned_by": "openai"},
            {"id": "gpt-5", "object": "model", "owned_by": "openai"}
          ]
        }
        """
        let bareAnthropic = """
        {
          "data": [
            {"id": "claude-3-7-sonnet-20250219", "display_name": "Claude 3.7 Sonnet"},
            {"id": "claude-opus-4-20250514", "display_name": "Claude Opus 4"}
          ]
        }
        """
        let bareGemini = """
        {
          "models": [
            {"name": "models/gemini-2.5-pro", "displayName": "Gemini 2.5 Pro", "supportedGenerationMethods": ["generateContent"]},
            {"name": "models/gemini-2.5-flash", "displayName": "Gemini 2.5 Flash", "supportedGenerationMethods": ["generateContent"]}
          ]
        }
        """

        for client in [LiveModelHubCoreClient() as any ModelHubCoreClient, FallbackModelHubCoreClient() as any ModelHubCoreClient] {
            let openAI = try client.parseModelsResponse(protocolFamily: .openAICompatible, rawBody: bareOpenAI).get()
            #expect(openAI.count == 4)
            for item in openAI {
                #expect(item.reasoningCapability == nil, "Must never guess reasoning for bare \(item.rawId)")
            }

            let anthropic = try client.parseModelsResponse(protocolFamily: .anthropicMessages, rawBody: bareAnthropic).get()
            #expect(anthropic.count == 2)
            for item in anthropic {
                #expect(item.reasoningCapability == nil, "Must never guess reasoning for bare \(item.rawId)")
            }

            let gemini = try client.parseModelsResponse(protocolFamily: .geminiRest, rawBody: bareGemini).get()
            #expect(gemini.count == 2)
            for item in gemini {
                #expect(item.reasoningCapability == nil, "Must never guess reasoning for bare \(item.rawId)")
            }
        }
    }

    @Test("Parses 3-state reasoning metadata dynamically across OpenAI, OpenRouter, Anthropic, Gemini, and Ollama")
    func testDynamicVendorReasoningMetadataParsing() throws {
        let openAIGatewayJSON = """
        {
          "data": [
            {
              "id": "custom/thinker-1",
              "supported_reasoning_efforts": ["minimal", "low", "medium", "high", "xhigh"],
              "default_reasoning_effort": "medium"
            },
            {
              "id": "openrouter/nested-1",
              "supported_parameters": ["reasoning"],
              "reasoning": {"levels": ["low", "high"]}
            },
            {
              "id": "openrouter/param-effort",
              "supported_parameters": ["temperature", "reasoning_effort"]
            },
            {
              "id": "openrouter/param-bool",
              "supported_parameters": ["include_reasoning"]
            },
            {
              "id": "plain-chat-model"
            }
          ]
        }
        """
        let anthropicJSON = """
        {
          "data": [
            {
              "id": "claude-effort",
              "capabilities": {"effort": {"levels": ["low", "medium", "high", "max"], "default": "medium"}}
            },
            {
              "id": "claude-think-bool",
              "capabilities": {"thinking": {"supported": true, "budget_min": 2048, "budget_max": 32768}}
            }
          ]
        }
        """
        let geminiJSON = """
        {
          "models": [
            {
              "name": "models/gemini-level-test",
              "supportedGenerationMethods": ["generateContent"],
              "supportedThinkingLevels": ["MINIMAL", "LOW", "MEDIUM", "HIGH"],
              "defaultThinkingLevel": "MEDIUM"
            },
            {
              "name": "models/gemini-budget-test",
              "supportedGenerationMethods": ["generateContent"],
              "thinking": true,
              "thinkingBudget": {"min": 1024, "max": 8192}
            }
          ]
        }
        """

        let live = LiveModelHubCoreClient()
        let oai = try live.parseModelsResponse(protocolFamily: .openAICompatible, rawBody: openAIGatewayJSON).get()
        let byId = Dictionary(uniqueKeysWithValues: oai.map { ($0.rawId, $0.reasoningCapability) })

        let thinker = try #require(byId["custom/thinker-1"] ?? nil)
        #expect(thinker.support == .explicitLevels)
        #expect(thinker.availableLevels == ["minimal", "low", "medium", "high", "xhigh"])
        #expect(thinker.defaultLevel == "medium")
        #expect(thinker.parameterStyle == .openAiReasoningEffort)

        let nested = try #require(byId["openrouter/nested-1"] ?? nil)
        #expect(nested.support == .explicitLevels)
        #expect(nested.availableLevels == ["low", "high"])
        #expect(nested.parameterStyle == .openAiNestedReasoning)

        let paramEffort = try #require(byId["openrouter/param-effort"] ?? nil)
        #expect(paramEffort.support == .booleanToggle)
        #expect(paramEffort.parameterStyle == .openAiReasoningEffort)

        let paramBool = try #require(byId["openrouter/param-bool"] ?? nil)
        #expect(paramBool.support == .booleanToggle)
        #expect(paramBool.parameterStyle == .openAiNestedReasoning)

        #expect((byId["plain-chat-model"] ?? nil) == nil)

        let ant = try live.parseModelsResponse(protocolFamily: .anthropicMessages, rawBody: anthropicJSON).get()
        let antById = Dictionary(uniqueKeysWithValues: ant.map { ($0.rawId, $0.reasoningCapability) })
        let antEffort = try #require(antById["claude-effort"] ?? nil)
        #expect(antEffort.support == .explicitLevels)
        #expect(antEffort.availableLevels == ["low", "medium", "high", "max"])
        #expect(antEffort.parameterStyle == .anthropicOutputConfigEffort)

        let antBool = try #require(antById["claude-think-bool"] ?? nil)
        #expect(antBool.support == .booleanToggle)
        #expect(antBool.parameterStyle == .anthropicThinking)
        #expect(antBool.budgetMin == 2048)
        #expect(antBool.budgetMax == 32768)

        let gem = try live.parseModelsResponse(protocolFamily: .geminiRest, rawBody: geminiJSON).get()
        let gemById = Dictionary(uniqueKeysWithValues: gem.map { ($0.rawId, $0.reasoningCapability) })
        let gemLvl = try #require(gemById["gemini-level-test"] ?? nil)
        #expect(gemLvl.support == .explicitLevels)
        #expect(gemLvl.availableLevels == ["MINIMAL", "LOW", "MEDIUM", "HIGH"])
        #expect(gemLvl.parameterStyle == .geminiThinkingLevel)

        let gemBdg = try #require(gemById["gemini-budget-test"] ?? nil)
        #expect(gemBdg.support == .booleanToggle)
        #expect(gemBdg.parameterStyle == .geminiThinkingBudget)
        #expect(gemBdg.budgetMin == 1024)
        #expect(gemBdg.budgetMax == 8192)

        // Ollama /api/show parsing
        let ollamaCap = live.parseOllamaShowCapability(rawBody: #"{"capabilities":["completion","thinking"]}"#)
        #expect(ollamaCap?.support == .booleanToggle)
        #expect(ollamaCap?.parameterStyle == .ollamaThink)
        #expect(live.parseOllamaShowCapability(rawBody: #"{"capabilities":["completion"]}"#) == nil)

        // ReasoningEffortPill visibility strictly matches State 1 & 2 vs State 3
        #expect(ReasoningEffortPill.isVisible(for: thinker))
        #expect(ReasoningEffortPill.isVisible(for: ollamaCap))
        #expect(!ReasoningEffortPill.isVisible(for: nil))
    }

    @Test("ModelHubStore persists per-model reasoning, auto-resets on incompatible model switch/refresh, and probes Ollama /api/show")
    @MainActor
    func testPerModelReasoningPersistenceSwitchResetAndOllamaShow() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let phase = Mutex<Int>(1)
        StoreMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let url = req.url?.absoluteString ?? ""
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if url.contains("/api/tags") {
                    return (resp, Data(#"{"models":[{"name":"qwen3:8b","details":{"parameter_size":"8B"}}]}"#.utf8))
                }
                if url.contains("/api/show") {
                    return (resp, Data(#"{"capabilities":["completion","thinking"]}"#.utf8))
                }
                if phase.withLock({ $0 }) == 1 {
                    let body = """
                    {
                      "data": [
                        {"id": "model-a", "supported_reasoning_efforts": ["low", "medium", "high"]},
                        {"id": "model-b"}
                      ]
                    }
                    """
                    return (resp, Data(body.utf8))
                } else {
                    // Phase 2: provider drops "high" from model-a
                    let body = """
                    {
                      "data": [
                        {"id": "model-a", "supported_reasoning_efforts": ["low", "medium"]},
                        {"id": "model-b"}
                      ]
                    }
                    """
                    return (resp, Data(body.utf8))
                }
            }
        }
        defer { StoreMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = TrackingSecretStore()
        let box = ActiveProfileSnapshotBox()
        let mockSession = makeMockSession()
        let http = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            session: mockSession
        )
        let store = ModelHubStore(
            secretStore: secrets,
            discoveryService: StubDiscoveryProvider(),
            httpClient: http,
            ollamaTagsSession: mockSession,
            profilesDirectoryURL: dir,
            userDefaults: defaults,
            signingStatusProvider: StubSigningProvider(mode: .adHocOrUnsigned),
            activeSnapshotBox: box
        )

        let openai = try #require(store.preset(for: "openai"))
        let profile = try store.upsertProfile(
            makeDraft(preset: openai, modelId: "model-a", name: "Reasoning Gateway"),
            apiKeyInput: "sk-test-reasoning"
        )
        // Default must always be nil (follow provider)
        #expect(store.activeReasoningEffort() == nil)

        await store.refreshModels(for: profile.id, force: true)
        #expect(store.activeReasoningCapability()?.availableLevels == ["low", "medium", "high"])
        #expect(store.activeReasoningEffort() == nil)

        // Select "high" for model-a
        store.setActiveReasoningEffort("high")
        #expect(store.activeReasoningEffort() == "high")
        #expect(store.activeSnapshotBox.current()?.reasoningStyle == .openAiReasoningEffort)

        // Switch to State 3 model-b -> active reasoning immediately becomes nil
        store.switchActiveModel(modelId: "model-b")
        #expect(store.activeReasoningCapability() == nil)
        #expect(store.activeReasoningEffort() == nil)
        #expect(store.activeSnapshotBox.current()?.reasoningEffort == nil)

        // Switch back to model-a -> persisted "high" restored
        store.switchActiveModel(modelId: "model-a")
        #expect(store.activeReasoningEffort() == "high")

        // Refresh where provider removes "high" -> stale validation auto-resets to nil
        phase.withLock { $0 = 2 }
        await store.refreshModels(for: profile.id, force: true)
        #expect(store.activeReasoningEffort() == nil)
        #expect(store.activeProfile?.reasoningEffortByModel["model-a"] == nil)

        // Ollama /api/tags + /api/show enrichment
        let ollamaPreset = try #require(store.preset(for: "ollama"))
        let ollamaProfile = try store.upsertProfile(
            makeDraft(preset: ollamaPreset, modelId: "qwen3:8b", name: "Local Ollama"),
            apiKeyInput: nil
        )
        await store.refreshModels(for: ollamaProfile.id, force: true)
        let ollamaCap = store.reasoningCapability(for: ollamaProfile)
        #expect(ollamaCap?.support == .booleanToggle)
        #expect(ollamaCap?.parameterStyle == .ollamaThink)

        store.setActiveReasoningEffort(ModelReasoningCapability.booleanOnToken)
        #expect(store.activeSnapshotBox.current()?.reasoningEffort == "__on__")
        #expect(store.activeSnapshotBox.current()?.reasoningStyle == .ollamaThink)

        // Reset helper clears persisted effort
        store.resetActiveReasoningEffortToDefault()
        #expect(store.activeSnapshotBox.current()?.reasoningEffort == nil)
    }

    @Test("Legacy model_profiles.json without reasoningEffortByModel decodes cleanly")
    func testLegacyModelProfilesJsonBackwardCompatibility() throws {
        let legacyJSON = """
        {
          "schemaVersion": 1,
          "activeProfileId": "p-legacy",
          "profiles": [
            {
              "id": "p-legacy",
              "name": "Legacy OpenAI",
              "providerId": "openai",
              "protocolFamily": "openAICompatible",
              "baseURL": "https://api.openai.com/v1",
              "modelId": "gpt-4.1",
              "requiresAPIKey": true,
              "secretAccount": "holm.profile.p-legacy",
              "sourceKind": {"manual": {}},
              "temperature": 0.2,
              "customHeaders": {},
              "sensitiveHeaderAccounts": {}
            }
          ]
        }
        """
        let decoded = try JSONDecoder().decode(ModelProfilesDocument.self, from: Data(legacyJSON.utf8))
        #expect(decoded.profiles.count == 1)
        #expect(decoded.profiles[0].reasoningEffortByModel.isEmpty)
        #expect(decoded.profiles[0].manualReasoningEffortOverride == nil)
    }

    @Test("Offline Local Gateway recovers to .ready across testConnection, testDraftConnection, refreshModels, refreshDraftModels, and reconnectActiveProfile, and drops back to .offline when unreachable")
    @MainActor
    func testOfflineLocalGatewayReconnectsAcrossAllProbeAndRefreshPaths() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let gatewayOnline = Mutex(true)
        StoreMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                guard gatewayOnline.withLock({ $0 }) else {
                    throw URLError(.cannotConnectToHost)
                }
                let urlStr = req.url?.absoluteString ?? ""
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if urlStr.hasSuffix("/v1/models") {
                    let body = """
                    {
                      "data": [
                        {"id": "auto/deepseek-v4.1-flash-1214", "display_name": "DeepSeek V4.1 Flash 1214", "owned_by": "deepseek"}
                      ]
                    }
                    """
                    return (resp, Data(body.utf8))
                }
                return (resp, Data(#"{"choices":[{"message":{"content":"OK"}}]}"#.utf8))
            }
        }
        defer { StoreMockURLProtocol.handlerLock.withLock { $0 = nil } }

        // Simulate startup discovery having already run once while Local Gateway was not yet up (discoveredAtMs > 0, localServices: []).
        let discovery = StubDiscoveryProvider(
            snapshot: LocalDiscoverySnapshot(
                envKeys: [],
                localServices: [],
                discoveredAtMs: 1_700_000_000_000
            )
        )
        let savedGateway = ModelProfile(
            id: "local-gateway-1",
            name: "Local Gateway",
            providerId: "local_gateway",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            modelId: "auto/deepseek-v4.1-flash-1214",
            requiresAPIKey: false,
            secretAccount: "",
            sourceKind: .localDiscovered
        )
        let initialDoc = ModelProfilesDocument(
            schemaVersion: 1,
            activeProfileId: savedGateway.id,
            profiles: [savedGateway]
        )
        try JSONEncoder().encode(initialDoc).write(to: dir.appendingPathComponent("model_profiles.json"), options: .atomic)

        let store = makeStore(dir: dir, defaults: defaults, discovery: discovery)
        await store.bootstrapAndDiscover()

        // Initially .offline because startup discovery snapshot had no localServices.
        #expect(store.activeReadiness == .offline)
        #expect(store.readinessByProfileId[savedGateway.id] == .offline)
        #expect(ModelQuickSwitcher.shouldShowReconnectAction(activeProfile: store.activeProfile, readiness: store.activeReadiness))
        #expect(
            ModelHubSettingsView.shouldAutoRefreshDiscoveryOnAppear(
                discoveredAtMs: store.discoverySnapshot.discoveredAtMs,
                activeReadiness: store.activeReadiness,
                isDiscovering: false
            )
        )

        // 1. testConnection succeeds -> upserts discoverySnapshot.localServices and turns .ready
        let probe1 = await store.testConnection(profileId: savedGateway.id)
        #expect(probe1.isSuccess)
        #expect(store.discoverySnapshot.localServices.contains { $0.providerId == "local_gateway" })
        #expect(store.activeReadiness == .ready(latencyMs: probe1.latencyMs))
        #expect(store.readinessByProfileId[savedGateway.id] == .ready(latencyMs: probe1.latencyMs))
        #expect(!ModelQuickSwitcher.shouldShowReconnectAction(activeProfile: store.activeProfile, readiness: store.activeReadiness))

        // Gateway stops -> failed probe evicts stale loopback service and returns to .offline (never stays falsely .ready)
        gatewayOnline.withLock { $0 = false }
        let offlineProbe = await store.testConnection(profileId: savedGateway.id)
        #expect(!offlineProbe.isSuccess)
        #expect(store.discoverySnapshot.localServices.isEmpty)
        #expect(store.activeReadiness == .offline)

        // 2. testDraftConnection + upsertProfile ("保存并启用") keeps profile .ready even after draftProbeResult resets to nil
        gatewayOnline.withLock { $0 = true }
        let draftProbe = await store.testDraftConnection(
            ModelProfileDraft(profile: try #require(store.activeProfile)),
            apiKeyInput: nil
        )
        #expect(draftProbe.isSuccess)
        #expect(store.activeReadiness == .ready(latencyMs: draftProbe.latencyMs))
        let resaved = try store.upsertProfile(
            ModelProfileDraft(profile: try #require(store.activeProfile)),
            apiKeyInput: nil
        )
        #expect(store.activeReadiness.isReady)
        let postSaveSettingsReadiness = ModelHubSettingsView.resolveDraftReadiness(
            draft: ModelProfileDraft(profile: resaved),
            apiKeyInput: "",
            sensitiveHeaderInputs: [:],
            isProbingDraft: false,
            draftProbeResult: nil,
            savedProfile: resaved,
            savedSecret: nil,
            savedReadiness: store.readinessByProfileId[resaved.id],
            fallbackEvaluate: {
                ModelHubSettingsView.evaluateDraftReadiness(
                    draft: ModelProfileDraft(profile: resaved),
                    apiKeyInput: "",
                    store: store
                )
            }
        )
        #expect(postSaveSettingsReadiness.isReady)

        // 3. refreshModels recovers from .offline (bypassing TTL cache while offline)
        gatewayOnline.withLock { $0 = false }
        _ = await store.testConnection(profileId: savedGateway.id)
        #expect(store.activeReadiness == .offline)

        gatewayOnline.withLock { $0 = true }
        await store.refreshModels(for: savedGateway.id, force: false)
        #expect(store.activeReadiness.isReady)
        #expect(store.mergedModels(for: resaved).map(\.rawId) == ["auto/deepseek-v4.1-flash-1214"])

        // 4. refreshDraftModels recovers from .offline
        gatewayOnline.withLock { $0 = false }
        _ = await store.testConnection(profileId: savedGateway.id)
        #expect(store.activeReadiness == .offline)

        gatewayOnline.withLock { $0 = true }
        await store.refreshDraftModels(
            providerId: resaved.providerId,
            protocolFamily: resaved.protocolFamily,
            baseURL: resaved.baseURL,
            requiresAPIKey: resaved.requiresAPIKey,
            secretAccount: resaved.secretAccount,
            apiKeyInput: nil,
            force: true
        )
        #expect(store.activeReadiness.isReady)

        // 5. reconnectActiveProfile() recovers from .offline even when discoveryService returns empty,
        // and never fabricates .ready when truly unreachable.
        gatewayOnline.withLock { $0 = false }
        await store.reconnectActiveProfile()
        #expect(store.activeReadiness == .offline)

        gatewayOnline.withLock { $0 = true }
        await store.reconnectActiveProfile()
        #expect(store.activeReadiness.isReady)
        #expect((store.activeProfile?.lastVerifiedLatencyMs ?? 0) >= 1)
    }

    @Test("Silently migrates persisted keyless loopback :3425 profiles with legacy providerId to local_gateway")
    @MainActor
    func testSilentMigrationForLegacyLoopback3425Profile() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let legacyProfile = ModelProfile(
            id: "legacy-3425-1",
            name: "Legacy Gateway",
            providerId: "legacy_gateway",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            modelId: "auto/deepseek-v4.1-flash-1214",
            requiresAPIKey: false,
            secretAccount: "",
            sourceKind: .localDiscovered
        )
        let customProfile = ModelProfile(
            id: "custom-3425-1",
            name: "Custom Local",
            providerId: "custom",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            modelId: "my-model",
            requiresAPIKey: false,
            secretAccount: "",
            sourceKind: .manual
        )
        let doc = ModelProfilesDocument(
            schemaVersion: 1,
            activeProfileId: legacyProfile.id,
            profiles: [legacyProfile, customProfile]
        )
        try JSONEncoder().encode(doc).write(to: dir.appendingPathComponent("model_profiles.json"), options: .atomic)

        let store = makeStore(dir: dir, defaults: defaults)
        let migrated = try #require(store.profiles.first(where: { $0.id == legacyProfile.id }))
        #expect(migrated.providerId == "local_gateway")
        #expect(migrated.isLocalProvider)
        #expect(migrated.name == "Local Gateway" || migrated.name == "本机网关")
        #expect(store.activeSnapshotBox.current()?.defaultBearerToken == "local")

        let untouchedCustom = try #require(store.profiles.first(where: { $0.id == customProfile.id }))
        #expect(untouchedCustom.providerId == "custom")
        #expect(untouchedCustom.name == "Custom Local")
    }

    @Test("iOS and non-loopback LAN local-engine profiles are not locked into .offline by macOS loopback discovery")
    @MainActor
    func testIOSAndLanLocalProfilesAreNotLockedOffline() throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let store = makeStore(dir: dir, defaults: defaults)

        // Non-loopback LAN Local Gateway/Ollama endpoint on macOS -> not gated by loopback discoverySnapshot
        let lanDraft = ModelProfileDraft(
            name: "局域网网关",
            providerId: "local_gateway",
            protocolFamily: .openAICompatible,
            baseURL: "http://192.168.1.42:3425/v1",
            modelId: "auto/deepseek-v4.1-flash-1214",
            requiresAPIKey: false,
            sourceKind: .manual
        )
        let lanSaved = try store.upsertProfile(lanDraft, apiKeyInput: nil)
        #expect(store.evaluateReadiness(for: lanSaved, isMacOS: true) == .ready(latencyMs: nil))
        #expect(
            ModelHubSettingsView.evaluateDraftReadiness(
                draft: ModelProfileDraft(profile: lanSaved),
                apiKeyInput: "",
                store: store,
                isMacOS: true
            ) == .ready(latencyMs: nil)
        )

        // Loopback endpoint with empty discoverySnapshot -> .offline on macOS, .ready on iOS
        let loopbackProfile = ModelProfile(
            id: "loopback-local-gateway",
            name: "Local Gateway",
            providerId: "local_gateway",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            modelId: "auto/deepseek-v4.1-flash-1214",
            requiresAPIKey: false,
            secretAccount: "",
            sourceKind: .localDiscovered
        )
        #expect(store.evaluateReadiness(for: loopbackProfile, isMacOS: true) == .offline)
        #expect(store.evaluateReadiness(for: loopbackProfile, isMacOS: false) == .ready(latencyMs: nil))
        #expect(
            ModelHubSettingsView.evaluateDraftReadiness(
                draft: ModelProfileDraft(profile: loopbackProfile),
                apiKeyInput: "",
                store: store,
                isMacOS: false
            ) == .ready(latencyMs: nil)
        )

        // Invariant: requiresAPIKey == true without a key remains strictly .unconfigured everywhere
        var keyRequiredProfile = loopbackProfile
        keyRequiredProfile.requiresAPIKey = true
        #expect(store.evaluateReadiness(for: keyRequiredProfile, isMacOS: true) == .unconfigured)
        #expect(store.evaluateReadiness(for: keyRequiredProfile, isMacOS: false) == .unconfigured)
    }
}

private actor PreviewStubLlm: LlmCompleting {
    private var responses: [String]
    init(responses: [String]) { self.responses = responses }
    func complete(system: String, user: String) async throws -> String {
        responses.isEmpty ? "{}" : responses.removeFirst()
    }
}
