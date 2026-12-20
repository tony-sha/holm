import Foundation
import Synchronization
import Testing
@testable import HolmKit

private final class IntegrationMockURLProtocol: URLProtocol, @unchecked Sendable {
    static let handlerLock = Mutex<(@Sendable (URLRequest) throws -> (HTTPURLResponse, Data))?>(nil)

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let handler = Self.handlerLock.withLock { $0 }
        guard let handler else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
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

private struct IntegrationStubSigningProvider: SigningStatusProvider {
    let mode: CodeSigningMode
    func currentSigningMode() -> CodeSigningMode { mode }
}

private struct IntegrationStubDiscoveryService: LocalDiscoveryProviding {
    func discoverAll() async -> LocalDiscoverySnapshot { .empty }
}

@Suite("ModelHub + Shaper Live Rust UniFFI Integration Tests", .serialized)
struct ModelHubIntegrationTests {
    private static let fixedNowMs: Int64 = 1_800_000_000_000
    private static let tzOffsetSecs: Int32 = 8 * 3600

    private static let validPatchJson = """
    {"kind":"patch","summary":"高亮当前体内残留卡片","ops":[{"op":"schema.add_field","entity":"entry","field":"is_iced","spec":{"field_type":"bool","required":true,"default":false}},{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"tone":"warning"}}]}
    """

    private static let invalidPatchJson = """
    {"kind":"patch","summary":"invalid","ops":[{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"children":[]}}]}
    """

    private func makeIsolatedDir() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-hub-int-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    private func makeIsolatedDefaults() -> (suiteName: String, defaults: UserDefaults) {
        let suiteName = "app.holm.integration.tests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defaults.removePersistentDomain(forName: suiteName)
        return (suiteName, defaults)
    }

    private func makeMockSession() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [IntegrationMockURLProtocol.self]
        return URLSession(configuration: config)
    }

    private func readBodyJSON(_ request: URLRequest) throws -> [String: Any] {
        let bodyData: Data
        if let direct = request.httpBody {
            bodyData = direct
        } else if let stream = request.httpBodyStream {
            stream.open()
            defer { stream.close() }
            var collected = Data()
            var buffer = [UInt8](repeating: 0, count: 4096)
            while stream.hasBytesAvailable {
                let count = stream.read(&buffer, maxLength: buffer.count)
                if count > 0 {
                    collected.append(buffer, count: count)
                } else {
                    break
                }
            }
            bodyData = collected
        } else {
            throw URLError(.cannotDecodeRawData)
        }
        let obj = try JSONSerialization.jsonObject(with: bodyData) as? [String: Any]
        return try #require(obj)
    }

    @MainActor
    private func makeStack(
        dir: URL,
        defaults: UserDefaults
    ) async throws -> (store: ModelHubStore, engine: HolmEngineService, secrets: FileSecretStore) {
        let secrets = FileSecretStore(baseDirectory: dir)
        let box = ActiveProfileSnapshotBox()
        let liveCore = LiveModelHubCoreClient()
        let httpClient = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            core: liveCore,
            session: makeMockSession()
        )
        let store = ModelHubStore(
            secretStore: secrets,
            core: liveCore,
            discoveryService: IntegrationStubDiscoveryService(),
            httpClient: httpClient,
            profilesDirectoryURL: dir,
            userDefaults: defaults,
            signingStatusProvider: IntegrationStubSigningProvider(mode: .adHocOrUnsigned),
            activeSnapshotBox: box
        )

        let liveEngine = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await liveEngine.installBundledSeedsIfEmpty()
        let engineService = HolmEngineService(client: liveEngine)
        return (store, engineService, secrets)
    }

    @Test("OpenAI Compatible (o4-mini reasoning) completes live Rust beginShape -> stepShape -> ReadyForPreview")
    @MainActor
    func testOpenAIReasoningEndToEndWithLiveRustFFI() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let recordedRequests = Mutex<[URLRequest]>([])
        IntegrationMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                recordedRequests.withLock { $0.append(req) }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                let payload: [String: Any] = [
                    "choices": [
                        ["message": ["content": Self.validPatchJson]]
                    ]
                ]
                let data = try JSONSerialization.data(withJSONObject: payload)
                return (resp, data)
            }
        }
        defer { IntegrationMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let (store, engineService, _) = try await makeStack(dir: dir, defaults: defaults)
        let openaiPreset = try #require(store.preset(for: "openai"))
        var draft = ModelProfileDraft(preset: openaiPreset, name: "OpenAI 推理")
        draft.modelId = "o4-mini"
        let profile = try store.upsertProfile(draft, apiKeyInput: "sk-proj-test-o4-mini-secret")

        // Probe o4-mini first: verifies LiveModelHubCoreClient omits `temperature` and uses `max_completion_tokens: 256`
        let probe = await store.testConnection(profileId: profile.id)
        #expect(probe.isSuccess)
        #expect((probe.latencyMs ?? 0) > 0)

        let coordinator = ShaperCoordinator(engine: engineService, llmClient: store.httpClient)
        let task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "将当前体内残留卡片调整为警告色"
        )
        await task.value

        guard case let .preview(_, summary, changes, previewArena) = coordinator.phase else {
            Issue.record("Expected preview phase for OpenAI o4-mini, got \(coordinator.phase)")
            return
        }
        #expect(summary == "高亮当前体内残留卡片")
        #expect(!changes.isEmpty)
        let previewCard = previewArena.nodes.first { $0.irNodeId == "card_active_mg" }
        #expect(previewCard?.diffStatus == .modified)

        let rev = try await coordinator.applyPreview()
        #expect(rev.schemaRev == 2)

        let reqs = recordedRequests.withLock { $0 }
        #expect(reqs.count == 2)

        // Request 0: Probe for o4-mini
        #expect(reqs[0].url?.absoluteString == "https://api.openai.com/v1/chat/completions")
        #expect(reqs[0].value(forHTTPHeaderField: "Authorization") == "Bearer sk-proj-test-o4-mini-secret")
        let probeBody = try readBodyJSON(reqs[0])
        #expect((probeBody["model"] as? String) == "o4-mini")
        #expect(probeBody["temperature"] == nil)
        #expect((probeBody["max_completion_tokens"] as? Int) == 256)
        #expect(probeBody["max_tokens"] == nil)

        // Request 1: Chat request for o4-mini
        #expect(reqs[1].url?.absoluteString == "https://api.openai.com/v1/chat/completions")
        let chatBody = try readBodyJSON(reqs[1])
        #expect((chatBody["model"] as? String) == "o4-mini")
        #expect(chatBody["temperature"] == nil)
        #expect(chatBody["max_tokens"] == nil)
    }

    @Test("Anthropic Messages completes live Rust beginShape -> stepShape -> ReadyForPreview with max_tokens 8192")
    @MainActor
    func testAnthropicMessagesEndToEndWithLiveRustFFI() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let recordedRequests = Mutex<[URLRequest]>([])
        IntegrationMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                recordedRequests.withLock { $0.append(req) }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                let payload: [String: Any] = [
                    "content": [
                        ["type": "text", "text": Self.validPatchJson]
                    ],
                    "stop_reason": "end_turn",
                ]
                let data = try JSONSerialization.data(withJSONObject: payload)
                return (resp, data)
            }
        }
        defer { IntegrationMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let (store, engineService, _) = try await makeStack(dir: dir, defaults: defaults)
        let anthropicPreset = try #require(store.preset(for: "anthropic"))
        var anthropicDraft = ModelProfileDraft(preset: anthropicPreset, name: "Claude 塑形")
        anthropicDraft.modelId = "claude-sonnet-4-20250514"
        _ = try store.upsertProfile(
            anthropicDraft,
            apiKeyInput: "sk-ant-api03-test-secret-888"
        )

        let coordinator = ShaperCoordinator(engine: engineService, llmClient: store.httpClient)
        let task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "将当前体内残留卡片调整为警告色"
        )
        await task.value

        guard case let .preview(_, summary, _, previewArena) = coordinator.phase else {
            Issue.record("Expected preview phase for Anthropic, got \(coordinator.phase)")
            return
        }
        #expect(summary == "高亮当前体内残留卡片")
        #expect(previewArena.nodes.contains { $0.irNodeId == "card_active_mg" && $0.diffStatus == .modified })

        let reqs = recordedRequests.withLock { $0 }
        #expect(reqs.count == 1)
        #expect(reqs[0].url?.absoluteString == "https://api.anthropic.com/v1/messages")
        #expect(reqs[0].value(forHTTPHeaderField: "x-api-key") == "sk-ant-api03-test-secret-888")
        #expect(reqs[0].value(forHTTPHeaderField: "anthropic-version") == "2023-06-01")
        #expect(reqs[0].value(forHTTPHeaderField: "Authorization") == nil)

        let antBody = try readBodyJSON(reqs[0])
        #expect((antBody["max_tokens"] as? Int) == 8192)
        let systemText = antBody["system"] as? String
        #expect(!(systemText ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

        let rev = try await coordinator.applyPreview()
        #expect(rev.schemaRev == 2)
    }

    @Test("Gemini REST skips thought parts, enforces x-goog-api-key without ?key=, and intercepts SAFETY")
    @MainActor
    func testGeminiRestEndToEndAndSafetyInterception() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let recordedRequests = Mutex<[URLRequest]>([])
        let returnSafety = Mutex(true)
        IntegrationMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                recordedRequests.withLock { $0.append(req) }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if returnSafety.withLock({ $0 }) {
                    let safetyPayload: [String: Any] = [
                        "candidates": [
                            [
                                "finishReason": "SAFETY",
                                "content": [
                                    "parts": [
                                        ["text": "partial blocked output"]
                                    ]
                                ]
                            ]
                        ]
                    ]
                    let data = try JSONSerialization.data(withJSONObject: safetyPayload)
                    return (resp, data)
                }

                let okPayload: [String: Any] = [
                    "candidates": [
                        [
                            "finishReason": "STOP",
                            "content": [
                                "parts": [
                                    ["thought": true, "text": "internal thought chain that must be skipped"],
                                    ["text": Self.validPatchJson],
                                ]
                            ]
                        ]
                    ]
                ]
                let data = try JSONSerialization.data(withJSONObject: okPayload)
                return (resp, data)
            }
        }
        defer { IntegrationMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let (store, engineService, _) = try await makeStack(dir: dir, defaults: defaults)
        let geminiPreset = try #require(store.preset(for: "gemini"))
        var geminiDraft = ModelProfileDraft(preset: geminiPreset, name: "Gemini 2.5")
        geminiDraft.modelId = "gemini-2.5-flash"
        let profile = try store.upsertProfile(
            geminiDraft,
            apiKeyInput: "AIzaSyGeminiIntegrationSecretKey"
        )

        // 1. Probe with finishReason: SAFETY must be intercepted by Rust hub_parse_chat_response
        let safetyProbe = await store.testConnection(profileId: profile.id)
        #expect(!safetyProbe.isSuccess)
        #expect(safetyProbe.error?.category == .invalidResponse)

        // 2. Switch mock to thought + valid patch response and complete Shaper loop
        returnSafety.withLock { $0 = false }
        let coordinator = ShaperCoordinator(engine: engineService, llmClient: store.httpClient)
        let task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "将当前体内残留卡片调整为警告色"
        )
        await task.value

        guard case let .preview(_, summary, _, _) = coordinator.phase else {
            Issue.record("Expected preview phase for Gemini, got \(coordinator.phase)")
            return
        }
        #expect(summary == "高亮当前体内残留卡片")
        let rev = try await coordinator.applyPreview()
        #expect(rev.schemaRev == 2)

        let reqs = recordedRequests.withLock { $0 }
        #expect(reqs.count == 2)
        for req in reqs {
            let urlStr = req.url?.absoluteString ?? ""
            #expect(urlStr == "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent")
            #expect(req.url?.query == nil)
            #expect(!urlStr.contains("key="))
            #expect(req.value(forHTTPHeaderField: "x-goog-api-key") == "AIzaSyGeminiIntegrationSecretKey")
        }
    }

    @Test("Mid-flight profile switch preserves round-1 session snapshot, preview switch keeps ghost, and export redacts secrets")
    @MainActor
    func testSessionSnapshotLockingPreviewSwitchAndExportSecretRedaction() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let (store, engineService, _) = try await makeStack(dir: dir, defaults: defaults)
        let anthropicPreset = try #require(store.preset(for: "anthropic"))
        let openaiPreset = try #require(store.preset(for: "openai"))

        let anthropicKey = "sk-ant-api03-roundtrip-secret-111"
        let openaiKey = "sk-proj-switched-secret-222"
        let sensitiveProxyToken = "super-secret-proxy-token-777"

        var antDraft = ModelProfileDraft(preset: anthropicPreset, name: "起始 Claude")
        antDraft.modelId = "claude-sonnet-4-20250514"
        antDraft.customHeaders = ["X-Client-App": "Holm"]
        let antProfile = try store.upsertProfile(
            antDraft,
            apiKeyInput: anthropicKey,
            sensitiveHeaderValues: ["X-Proxy-Secret": sensitiveProxyToken]
        )
        var openaiDraft = ModelProfileDraft(preset: openaiPreset, name: "切换目标 OpenAI")
        openaiDraft.modelId = "gpt-4.1"
        let openaiProfile = try store.upsertProfile(
            openaiDraft,
            apiKeyInput: openaiKey
        )
        store.switchActiveProfile(id: antProfile.id)
        #expect(store.activeProfileId == antProfile.id)

        let round1Arrived = Mutex(false)
        let round1Gate = DispatchSemaphore(value: 0)
        let seenRequests = Mutex<[(host: String, apiKeyHeader: String?, proxyHeader: String?)]>([])

        IntegrationMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let callIndex = seenRequests.withLock { list -> Int in
                    list.append((
                        host: req.url?.host ?? "",
                        apiKeyHeader: req.value(forHTTPHeaderField: "x-api-key"),
                        proxyHeader: req.value(forHTTPHeaderField: "X-Proxy-Secret")
                    ))
                    return list.count
                }
                if callIndex == 1 {
                    round1Arrived.withLock { $0 = true }
                    // Wait while the MainActor test switches the active profile mid-flight
                    _ = round1Gate.wait(timeout: .now() + 5)
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                    let payload: [String: Any] = [
                        "content": [["type": "text", "text": Self.invalidPatchJson]],
                        "stop_reason": "end_turn",
                    ]
                    return (resp, try JSONSerialization.data(withJSONObject: payload))
                } else {
                    let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                    let payload: [String: Any] = [
                        "content": [["type": "text", "text": Self.validPatchJson]],
                        "stop_reason": "end_turn",
                    ]
                    return (resp, try JSONSerialization.data(withJSONObject: payload))
                }
            }
        }
        defer { IntegrationMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let coordinator = ShaperCoordinator(engine: engineService, llmClient: store.httpClient)
        let shapeTask = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "测试会话锁定与自愈"
        )

        // Wait until round-1 Anthropic HTTP request is actively in-flight
        for _ in 0..<200 {
            if round1Arrived.withLock({ $0 }) {
                break
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(round1Arrived.withLock { $0 } == true)
        #expect(coordinator.isRunning)

        // Switch active profile on ModelHubStore to OpenAI while round-1 is in-flight
        store.switchActiveProfile(id: openaiProfile.id)
        #expect(store.activeProfileId == openaiProfile.id)
        round1Gate.signal()

        await shapeTask.value

        // Round 2 self-heal MUST still have targeted Anthropic using the locked session snapshot
        let recorded = seenRequests.withLock { $0 }
        #expect(recorded.count == 2)
        #expect(
            recorded.allSatisfy {
                $0.host == "api.anthropic.com"
                    && $0.apiKeyHeader == anthropicKey
                    && $0.proxyHeader == sensitiveProxyToken
            },
            "recorded=\(recorded), phase=\(coordinator.phase)"
        )

        // Reached .preview phase cleanly
        #expect(coordinator.isPreviewReady, "phase=\(coordinator.phase)")
        let previewBeforeSwitch = try #require(coordinator.previewArena)

        // Switching active model while in .preview MUST preserve the existing Ghost preview arena
        store.switchActiveModel(modelId: "o4-mini")
        #expect(store.activeProfile?.modelId == "o4-mini")
        #expect(coordinator.isPreviewReady)
        #expect(coordinator.previewArena == previewBeforeSwitch)

        let committedRev = try await coordinator.applyPreview()
        #expect(committedRev.schemaRev == 2)

        // Real exportIslandJson must NEVER contain any API key or sensitive custom header value
        let exportedJson = try await engineService.exportIslandJson(islandId: "caffeine_tracker")
        #expect(!exportedJson.isEmpty)
        #expect(!exportedJson.contains(anthropicKey))
        #expect(!exportedJson.contains(openaiKey))
        #expect(!exportedJson.contains(sensitiveProxyToken))
        #expect(!exportedJson.contains("sk-ant-"))
        #expect(!exportedJson.contains("sk-proj-"))
    }

    @Test("Unselected model blocks real Shaper inference without network while 0-key demo remains available")
    @MainActor
    func testUnselectedModelBlocksRealShaperButNotDemo() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let requestCount = Mutex(0)
        IntegrationMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                requestCount.withLock { $0 += 1 }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                let payload: [String: Any] = [
                    "choices": [
                        ["message": ["content": Self.validPatchJson]]
                    ]
                ]
                return (resp, try JSONSerialization.data(withJSONObject: payload))
            }
        }
        defer { IntegrationMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let (store, engineService, _) = try await makeStack(dir: dir, defaults: defaults)
        #expect(store.activeProfile == nil)
        let coordinator = ShaperCoordinator(engine: engineService, llmClient: store.httpClient)

        let realTask = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "未选模型时不得请求真实推理"
        )
        await realTask.value

        guard case let .failed(message, _) = coordinator.phase else {
            Issue.record("Expected failed phase without a selected model, got \(coordinator.phase)")
            return
        }
        #expect(message.contains("尚未选择模型"))
        #expect(requestCount.withLock { $0 } == 0)

        let preset = try #require(store.preset(for: "openai"))
        _ = try store.upsertProfile(ModelProfileDraft(preset: preset), apiKeyInput: "test-added-provider")
        #expect(store.activeProfile?.modelId == "")
        #expect(store.activeSnapshotBox.current() == nil)
        let addedProviderTask = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "添加渠道未选模型时不得请求真实推理"
        )
        await addedProviderTask.value
        guard case let .failed(addedProviderMessage, _) = coordinator.phase else {
            Issue.record("Expected failed phase after adding an unselected provider")
            return
        }
        #expect(addedProviderMessage.contains("尚未选择模型"))
        #expect(requestCount.withLock { $0 } == 0)

        let demoTask = coordinator.startDemoShaping(
            islandId: "caffeine_tracker",
            simulatedDelay: .zero
        )
        await demoTask.value
        #expect(coordinator.isPreviewReady)
        #expect(requestCount.withLock { $0 } == 0)
    }

    @Test("Unavailable selected model fails and prompts reselection without calling a fallback model")
    @MainActor
    func testUnavailableSelectedModelDoesNotFallbackInShaper() async throws {
        let dir = try makeIsolatedDir()
        defer { try? FileManager.default.removeItem(at: dir) }
        let (suite, defaults) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let chatRequests = Mutex<[URLRequest]>([])
        IntegrationMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let resp = HTTPURLResponse(url: req.url!, statusCode: req.httpMethod == "GET" ? 200 : 404, httpVersion: nil, headerFields: nil)!
                if req.httpMethod == "GET" {
                    return (resp, Data(#"{"data":[{"id":"o4-mini","owned_by":"openai"}]}"#.utf8))
                }
                chatRequests.withLock { $0.append(req) }
                return (resp, Data(#"{"error":{"code":"model_not_found"}}"#.utf8))
            }
        }
        defer { IntegrationMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let (store, engineService, _) = try await makeStack(dir: dir, defaults: defaults)
        let openai = try #require(store.preset(for: "openai"))
        var draft = ModelProfileDraft(preset: openai, name: "已选 GPT-4.1")
        draft.modelId = "gpt-4.1"
        let profile = try store.upsertProfile(draft, apiKeyInput: "sk-selected-model")

        await store.refreshModels(for: profile.id, force: true)
        let refreshed = try #require(store.activeProfile)
        #expect(refreshed.modelId == "gpt-4.1")
        let options = store.mergedModels(for: refreshed)
        #expect(options.contains { $0.rawId == "o4-mini" })
        #expect(options.contains { $0.rawId == "gpt-4.1" && $0.sourceGroup == .customManual })

        let coordinator = ShaperCoordinator(engine: engineService, llmClient: store.httpClient)
        let task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "验证失效模型不自动回退"
        )
        await task.value

        guard case let .failed(message, _) = coordinator.phase else {
            Issue.record("Expected model-not-found failure, got \(coordinator.phase)")
            return
        }
        #expect(message.contains("重新选择"))
        #expect(message.contains("不会自动切换"))
        #expect(store.activeProfile?.modelId == "gpt-4.1")

        let requests = chatRequests.withLock { $0 }
        #expect(requests.count == 1)
        let body = try readBodyJSON(try #require(requests.first))
        #expect((body["model"] as? String) == "gpt-4.1")
    }
}
