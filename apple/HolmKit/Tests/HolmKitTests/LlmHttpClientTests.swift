import Foundation
import Synchronization
import Testing
@testable import HolmKit

private final class HttpMockURLProtocol: URLProtocol, @unchecked Sendable {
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

private final class InMemorySecretStore: SecretStore, Sendable {
    private let storage: Mutex<[String: String]>

    init(initial: [String: String] = [:]) {
        self.storage = Mutex(initial)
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

@Suite("LlmHttpClient Multi-Protocol & Error Mapping Tests", .serialized)
struct LlmHttpClientTests {
    private func makeSession() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [HttpMockURLProtocol.self]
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

    @Test("Speaks OpenAI, Anthropic, and Gemini protocols with proper headers, bodies, and URL safety")
    func testThreeProtocolsEndToEnd() async throws {
        let recordedRequests = Mutex<[URLRequest]>([])
        HttpMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                recordedRequests.withLock { $0.append(req) }
                let urlStr = req.url?.absoluteString ?? ""
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if urlStr.contains("/messages") {
                    let body = #"{"content":[{"type":"text","text":"anthropic-ok"}],"stop_reason":"end_turn"}"#
                    return (resp, Data(body.utf8))
                }
                if urlStr.contains(":generateContent") {
                    let body = #"{"candidates":[{"finishReason":"STOP","content":{"parts":[{"thought":true,"text":"thinking..."},{"text":"gemini-ok"}]}}]}"#
                    return (resp, Data(body.utf8))
                }
                let body = #"{"choices":[{"message":{"content":"openai-ok"}}]}"#
                return (resp, Data(body.utf8))
            }
        }
        defer { HttpMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = InMemorySecretStore(initial: [
            "acct.openai": "sk-proj-openai",
            "acct.anthropic": "sk-ant-anthropic",
            "acct.gemini": "AIzaGeminiKey",
        ])

        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-openai",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1/chat/completions",
                modelId: "gpt-4.1-mini",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.openai"
            )
        )
        let client = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            session: makeSession()
        )

        // 1. OpenAI
        let openAIOut = try await client.complete(system: "sys", user: "usr")
        #expect(openAIOut == "openai-ok")

        // 2. Anthropic
        box.update(
            .init(
                profileId: "p-ant",
                protocolFamily: .anthropicMessages,
                baseURL: "https://api.anthropic.com/v1",
                modelId: "claude-sonnet-4-20250514",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.anthropic"
            )
        )
        let antOut = try await client.complete(system: "sys", user: "usr")
        #expect(antOut == "anthropic-ok")

        // 3. Gemini (skips thought: true part and uses x-goog-api-key header instead of ?key=)
        box.update(
            .init(
                profileId: "p-gem",
                protocolFamily: .geminiRest,
                baseURL: "https://generativelanguage.googleapis.com/v1beta",
                modelId: "models/gemini-2.5-flash",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.gemini"
            )
        )
        let gemOut = try await client.complete(system: "sys", user: "usr")
        #expect(gemOut == "gemini-ok")

        let reqs = recordedRequests.withLock { $0 }
        #expect(reqs.count == 3)

        // OpenAI assertions (base URL suffix normalized)
        #expect(reqs[0].url?.absoluteString == "https://api.openai.com/v1/chat/completions")
        #expect(reqs[0].value(forHTTPHeaderField: "Authorization") == "Bearer sk-proj-openai")

        // Anthropic assertions (default 8192 max_tokens + anthropic-version + x-api-key)
        #expect(reqs[1].url?.absoluteString == "https://api.anthropic.com/v1/messages")
        #expect(reqs[1].value(forHTTPHeaderField: "x-api-key") == "sk-ant-anthropic")
        #expect(reqs[1].value(forHTTPHeaderField: "anthropic-version") == "2023-06-01")
        let antBody = try readBodyJSON(reqs[1])
        #expect((antBody["max_tokens"] as? Int) == 8192)
        #expect((antBody["system"] as? String) == "sys")

        // Gemini assertions (no ?key= query parameter)
        #expect(reqs[2].url?.absoluteString == "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent")
        #expect(reqs[2].url?.query == nil)
        #expect(reqs[2].value(forHTTPHeaderField: "x-goog-api-key") == "AIzaGeminiKey")
    }

    @Test("Injects custom and sensitive headers while rejecting CRLF and auth-override headers")
    func testCustomAndSensitiveHeadersValidation() async throws {
        let capturedHeader = Mutex<String?>(nil)
        HttpMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                capturedHeader.withLock { $0 = req.value(forHTTPHeaderField: "X-Proxy-Token") }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"choices":[{"message":{"content":"OK"}}]}"#.utf8))
            }
        }
        defer { HttpMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = InMemorySecretStore(initial: [
            "acct.api": "sk-main",
            "acct.proxy": "secret-proxy-token",
        ])
        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-custom",
                protocolFamily: .openAICompatible,
                baseURL: "https://gateway.internal/v1",
                modelId: "custom-model",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.api",
                customHeaders: ["X-Client-App": "Holm"],
                sensitiveHeaderAccounts: ["X-Proxy-Token": "acct.proxy"]
            )
        )
        let client = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            session: makeSession()
        )

        let probe = await client.probeConnection(
            protocolFamily: .openAICompatible,
            baseURL: "https://gateway.internal/v1",
            modelId: "custom-model",
            requiresAPIKey: true,
            secretAccount: "acct.api",
            apiKeyOverride: nil,
            customHeaders: ["X-Client-App": "Holm"],
            sensitiveHeaderAccounts: ["X-Proxy-Token": "acct.proxy"]
        )
        #expect(probe.isSuccess)
        #expect((probe.latencyMs ?? 0) > 0)
        #expect(capturedHeader.withLock { $0 } == "secret-proxy-token")

        // Reject CRLF injection
        let crlfProbe = await client.probeConnection(
            protocolFamily: .openAICompatible,
            baseURL: "https://gateway.internal/v1",
            modelId: "custom-model",
            requiresAPIKey: true,
            secretAccount: "acct.api",
            apiKeyOverride: nil,
            customHeaders: ["X-Bad": "val\r\nInjected: yes"],
            sensitiveHeaderAccounts: [:]
        )
        #expect(!crlfProbe.isSuccess)
        #expect(crlfProbe.error?.category == .badRequestOrUnsupportedModel)

        // Reject overriding reserved auth headers
        let overrideProbe = await client.probeConnection(
            protocolFamily: .openAICompatible,
            baseURL: "https://gateway.internal/v1",
            modelId: "custom-model",
            requiresAPIKey: true,
            secretAccount: "acct.api",
            apiKeyOverride: nil,
            customHeaders: ["Authorization": "Bearer evil"],
            sensitiveHeaderAccounts: [:]
        )
        #expect(!overrideProbe.isSuccess)
        #expect(overrideProbe.error?.category == .badRequestOrUnsupportedModel)
    }

    @Test("Maps HTTP 401/429/500 and URLError timeout/cannotConnect/ATS into LlmHubError")
    func testHttpAndTransportErrorMapping() async {
        let secrets = InMemorySecretStore(initial: ["acct.test": "sk-test"])
        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-err",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "gpt-4.1-mini",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.test"
            )
        )
        let client = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            session: makeSession()
        )

        struct CaseSpec {
            let status: Int?
            let body: String
            let urlError: URLError.Code?
            let expectedCategory: LlmErrorCategory
        }

        let cases: [CaseSpec] = [
            CaseSpec(status: 401, body: #"{"error":{"message":"Incorrect API key"}}"#, urlError: nil, expectedCategory: .invalidApiKey),
            CaseSpec(status: 429, body: #"{"error":{"code":"insufficient_quota"}}"#, urlError: nil, expectedCategory: .insufficientQuota),
            CaseSpec(status: 429, body: #"{"error":{"code":"rate_limit_exceeded"}}"#, urlError: nil, expectedCategory: .rateLimited),
            CaseSpec(status: 500, body: #"{"error":"internal"}"#, urlError: nil, expectedCategory: .serverOverloaded),
            CaseSpec(status: nil, body: "", urlError: .timedOut, expectedCategory: .timeout),
            CaseSpec(status: nil, body: "", urlError: .cannotConnectToHost, expectedCategory: .networkUnreachable),
            CaseSpec(status: nil, body: "", urlError: .appTransportSecurityRequiresSecureConnection, expectedCategory: .tlsError),
        ]

        for item in cases {
            HttpMockURLProtocol.handlerLock.withLock { handler in
                handler = { req in
                    if let code = item.urlError {
                        throw URLError(code)
                    }
                    let resp = HTTPURLResponse(url: req.url!, statusCode: item.status ?? 500, httpVersion: nil, headerFields: nil)!
                    return (resp, Data(item.body.utf8))
                }
            }

            do {
                _ = try await client.complete(system: "s", user: "u")
                Issue.record("Expected LlmHubError for case \(item.expectedCategory)")
            } catch let error as LlmHubError {
                #expect(error.mapped.category == item.expectedCategory)
                let description = error.errorDescription ?? ""
                #expect(!description.isEmpty)
                #expect(!description.contains("{"))
            } catch {
                Issue.record("Unexpected non-LlmHubError: \(error)")
            }
        }
        HttpMockURLProtocol.handlerLock.withLock { $0 = nil }
    }

    @Test("Unselected model rejects complete and probe before any network request")
    func testUnselectedModelMakesNoRequest() async {
        let networkCalls = Mutex(0)
        HttpMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                networkCalls.withLock { $0 += 1 }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"choices":[{"message":{"content":"OK"}}]}"#.utf8))
            }
        }
        defer { HttpMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = InMemorySecretStore(initial: ["acct.openai": "sk-test"])
        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-empty-model",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "   ",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.openai"
            )
        )
        let client = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            session: makeSession()
        )

        do {
            _ = try await client.complete(system: "s", user: "u")
            Issue.record("Expected missing-model error")
        } catch let error as LlmHubError {
            #expect(error.mapped.category == .badRequestOrUnsupportedModel)
            #expect(error.mapped.title == "尚未选择模型")
            #expect(error.mapped.actionableHint.contains("选择"))
        } catch {
            Issue.record("Unexpected error: \(error)")
        }

        let probe = await client.probeConnection(
            protocolFamily: .openAICompatible,
            baseURL: "https://api.openai.com/v1",
            modelId: "",
            requiresAPIKey: true,
            secretAccount: "acct.openai",
            apiKeyOverride: nil
        )
        #expect(!probe.isSuccess)
        #expect(probe.error?.category == .badRequestOrUnsupportedModel)
        #expect(probe.error?.title == "尚未选择模型")
        #expect(networkCalls.withLock { $0 } == 0)
    }

    @Test("Unavailable selected model fails without falling back to another model")
    func testUnavailableSelectedModelDoesNotFallback() async throws {
        let recordedRequests = Mutex<[URLRequest]>([])
        HttpMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                recordedRequests.withLock { $0.append(req) }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 404, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"error":{"code":"model_not_found"}}"#.utf8))
            }
        }
        defer { HttpMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = InMemorySecretStore(initial: ["acct.openai": "sk-test"])
        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-selected",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "gpt-4.1",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.openai"
            )
        )
        let client = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            session: makeSession()
        )

        do {
            _ = try await client.complete(system: "s", user: "u")
            Issue.record("Expected model-not-found error")
        } catch let error as LlmHubError {
            #expect(error.mapped.category == .modelOrEndpointNotFound)
            #expect(error.mapped.actionableHint.contains("重新选择"))
            #expect(error.mapped.actionableHint.contains("不会自动切换"))
        } catch {
            Issue.record("Unexpected error: \(error)")
        }

        let requests = recordedRequests.withLock { $0 }
        #expect(requests.count == 1)
        let body = try readBodyJSON(try #require(requests.first))
        #expect((body["model"] as? String) == "gpt-4.1")
        #expect(box.current()?.modelId == "gpt-4.1")
    }

    @Test("Empty apiKeyOverride strictly forbids fallback to SecretStore")
    func testEmptyApiKeyOverrideForbidsFallback() async {
        let calledNetwork = Mutex(false)
        HttpMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                calledNetwork.withLock { $0 = true }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"choices":[{"message":{"content":"OK"}}]}"#.utf8))
            }
        }
        defer { HttpMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = InMemorySecretStore(initial: ["acct.saved": "sk-saved-key"])
        let client = LlmHttpClient(
            snapshotProvider: { nil },
            secretStore: secrets,
            session: makeSession()
        )

        let probe = await client.probeConnection(
            protocolFamily: .openAICompatible,
            baseURL: "https://api.openai.com/v1",
            modelId: "gpt-4.1-mini",
            requiresAPIKey: true,
            secretAccount: "acct.saved",
            apiKeyOverride: ""
        )

        #expect(!probe.isSuccess)
        #expect(probe.error?.category == .missingCredentials)
        #expect(calledNetwork.withLock { $0 } == false)

        await #expect(throws: LlmHubError.self) {
            _ = try await client.fetchModels(
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                requiresAPIKey: true,
                secretAccount: "acct.saved",
                apiKeyOverride: "   "
            )
        }
        #expect(calledNetwork.withLock { $0 } == false)
    }

    @Test("makeSessionClient locks active profile snapshot across mid-flight profile switches")
    func testSessionSnapshotLocking() async throws {
        let seenHosts = Mutex<[String]>([])
        HttpMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                seenHosts.withLock { $0.append(req.url?.host ?? "") }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if req.url?.host == "api.anthropic.com" {
                    return (resp, Data(#"{"content":[{"type":"text","text":"round-ant"}]}"#.utf8))
                }
                return (resp, Data(#"{"choices":[{"message":{"content":"round-openai"}}]}"#.utf8))
            }
        }
        defer { HttpMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = InMemorySecretStore(initial: [
            "acct.ant": "sk-ant-1",
            "acct.oai": "sk-oai-1",
        ])
        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-ant",
                protocolFamily: .anthropicMessages,
                baseURL: "https://api.anthropic.com/v1",
                modelId: "claude-sonnet-4-20250514",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.ant"
            )
        )
        let client = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            session: makeSession()
        )

        let sessionClient = client.makeSessionClient()
        let first = try await sessionClient.complete(system: "s", user: "u1")
        #expect(first == "round-ant")

        // User switches active profile to OpenAI between Shaper rounds
        box.update(
            .init(
                profileId: "p-oai",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "gpt-4.1-mini",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "acct.oai"
            )
        )

        // Locked session client must still route round 2 to Anthropic
        let second = try await sessionClient.complete(system: "s", user: "u2")
        #expect(second == "round-ant")

        // Fresh call on live client uses the new OpenAI profile
        let liveOut = try await client.complete(system: "s", user: "u3")
        #expect(liveOut == "round-openai")

        #expect(seenHosts.withLock { $0 } == ["api.anthropic.com", "api.anthropic.com", "api.openai.com"])
    }

    @Test("Reasoning model probe omits temperature and uses max_completion_tokens 256; Gemini intercepts SAFETY")
    func testReasoningProbeAndGeminiSafety() async throws {
        let recordedRequests = Mutex<[String: URLRequest]>([:])
        HttpMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let host = req.url?.host ?? ""
                recordedRequests.withLock { $0[host] = req }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if host == "generativelanguage.googleapis.com" {
                    let body = #"{"candidates":[{"finishReason":"SAFETY","content":{"parts":[{"text":"partial"}]}}]}"#
                    return (resp, Data(body.utf8))
                }
                let body = #"{"choices":[{"message":{"content":"OK"}}]}"#
                return (resp, Data(body.utf8))
            }
        }
        defer { HttpMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = InMemorySecretStore(initial: [
            "acct.oai": "sk-oai",
            "acct.gem": "AIzaGem",
        ])
        let client = LlmHttpClient(
            snapshotProvider: { nil },
            secretStore: secrets,
            session: makeSession()
        )

        let reasoningProbe = await client.probeConnection(
            protocolFamily: .openAICompatible,
            baseURL: "https://api.openai.com/v1",
            modelId: "o4-mini",
            requiresAPIKey: true,
            secretAccount: "acct.oai",
            apiKeyOverride: nil
        )
        #expect(reasoningProbe.isSuccess)
        let oaiReq = try #require(recordedRequests.withLock { $0["api.openai.com"] })
        let oaiJSON = try readBodyJSON(oaiReq)
        #expect(oaiJSON["temperature"] == nil)
        #expect((oaiJSON["max_completion_tokens"] as? Int) == 256)

        let safetyProbe = await client.probeConnection(
            protocolFamily: .geminiRest,
            baseURL: "https://generativelanguage.googleapis.com/v1beta",
            modelId: "gemini-2.5-pro",
            requiresAPIKey: true,
            secretAccount: "acct.gem",
            apiKeyOverride: nil
        )
        #expect(!safetyProbe.isSuccess)
        #expect(safetyProbe.error?.category == .invalidResponse)
    }

    @Test("fetchModels uses protocol-specific pagination queries and filters Gemini generateContent models")
    func testFetchModelsAllProtocols() async throws {
        let recordedURLs = Mutex<[String]>([])
        HttpMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let urlStr = req.url?.absoluteString ?? ""
                recordedURLs.withLock { $0.append(urlStr) }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if urlStr.contains("api.anthropic.com") {
                    let body = #"{"data":[{"id":"claude-sonnet-4-20250514","display_name":"Claude Sonnet 4"}]}"#
                    return (resp, Data(body.utf8))
                }
                if urlStr.contains("generativelanguage.googleapis.com") {
                    let body = """
                    {
                      "models": [
                        {
                          "name": "models/gemini-2.5-flash",
                          "displayName": "Gemini 2.5 Flash",
                          "supportedGenerationMethods": ["generateContent"]
                        },
                        {
                          "name": "models/embedding-001",
                          "displayName": "Embedding 001",
                          "supportedGenerationMethods": ["embedContent"]
                        }
                      ]
                    }
                    """
                    return (resp, Data(body.utf8))
                }
                let body = #"{"data":[{"id":"gpt-4.1-mini","owned_by":"openai"}]}"#
                return (resp, Data(body.utf8))
            }
        }
        defer { HttpMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = InMemorySecretStore(initial: [
            "acct.oai": "sk-oai",
            "acct.ant": "sk-ant",
            "acct.gem": "AIzaGem",
        ])
        let client = LlmHttpClient(
            snapshotProvider: { nil },
            secretStore: secrets,
            session: makeSession()
        )

        let oaiModels = try await client.fetchModels(
            protocolFamily: .openAICompatible,
            baseURL: "https://api.openai.com/v1",
            requiresAPIKey: true,
            secretAccount: "acct.oai",
            apiKeyOverride: nil
        )
        #expect(oaiModels.map(\.rawId) == ["gpt-4.1-mini"])

        let antModels = try await client.fetchModels(
            protocolFamily: .anthropicMessages,
            baseURL: "https://api.anthropic.com/v1",
            requiresAPIKey: true,
            secretAccount: "acct.ant",
            apiKeyOverride: nil
        )
        #expect(antModels.map(\.rawId) == ["claude-sonnet-4-20250514"])
        #expect(antModels.first?.displayHint == "Claude Sonnet 4")

        let gemModels = try await client.fetchModels(
            protocolFamily: .geminiRest,
            baseURL: "https://generativelanguage.googleapis.com/v1beta",
            requiresAPIKey: true,
            secretAccount: "acct.gem",
            apiKeyOverride: nil
        )
        #expect(gemModels.map(\.rawId) == ["gemini-2.5-flash"])

        let urls = recordedURLs.withLock { $0 }
        #expect(urls == [
            "https://api.openai.com/v1/models",
            "https://api.anthropic.com/v1/models?limit=1000",
            "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000",
        ])
    }

    @Test("Loopback hosts select proxy-disabled URLSession unless a custom session is injected")
    func testLoopbackProxyBypassSessionSelection() {
        #expect(LlmHttpClient.isLoopbackURL(URL(string: "http://127.0.0.1:3425/v1/models")))
        #expect(LlmHttpClient.isLoopbackURL(URL(string: "http://localhost:11434/v1/chat/completions")))
        #expect(LlmHttpClient.isLoopbackURL(URL(string: "http://[::1]:3425/v1/models")))
        #expect(!LlmHttpClient.isLoopbackURL(URL(string: "https://api.openai.com/v1/models")))

        let defaultClient = LlmHttpClient(
            snapshotProvider: { nil },
            secretStore: InMemorySecretStore()
        )
        let loopbackSession = defaultClient.session(for: URL(string: "http://127.0.0.1:3425/v1/models"))
        let localhostSession = defaultClient.session(for: URL(string: "http://localhost:3425/v1/models"))
        let ipv6Session = defaultClient.session(for: URL(string: "http://[::1]:3425/v1/models"))
        let remoteSession = defaultClient.session(for: URL(string: "https://api.openai.com/v1/models"))

        #expect(loopbackSession !== URLSession.shared)
        #expect(localhostSession !== URLSession.shared)
        #expect(ipv6Session !== URLSession.shared)
        #expect(remoteSession === URLSession.shared)
        #expect(loopbackSession.configuration.connectionProxyDictionary != nil)
        #expect(loopbackSession.configuration.connectionProxyDictionary?.isEmpty == true)
        #expect(loopbackSession.configuration.waitsForConnectivity == false)

        let injectedSession = makeSession()
        let testClient = LlmHttpClient(
            snapshotProvider: { nil },
            secretStore: InMemorySecretStore(),
            session: injectedSession
        )
        #expect(testClient.session(for: URL(string: "http://127.0.0.1:3425/v1/models")) === injectedSession)
    }

    @Test("Injects Bearer magpie only for Magpie without leaking to Ollama, LM Studio, or OpenAI")
    func testMagpiePlaceholderBearerIsolation() async throws {
        let recordedAuths = Mutex<[String: String?]>([:])
        HttpMockURLProtocol.handlerLock.withLock { handler in
            handler = { req in
                let key = "\(req.httpMethod ?? "GET") \(req.url?.absoluteString ?? "")"
                let auth = req.value(forHTTPHeaderField: "Authorization")
                recordedAuths.withLock { $0[key] = auth }
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                if req.url?.path.hasSuffix("/models") == true {
                    return (resp, Data(#"{"data":[{"id":"auto/gpt-6.2-sol"}]}"#.utf8))
                }
                return (resp, Data(#"{"choices":[{"message":{"content":"OK"}}]}"#.utf8))
            }
        }
        defer { HttpMockURLProtocol.handlerLock.withLock { $0 = nil } }

        let secrets = InMemorySecretStore()
        let box = ActiveProfileSnapshotBox(
            initial: .init(
                profileId: "p-magpie",
                protocolFamily: .openAICompatible,
                baseURL: "http://127.0.0.1:4321/v1",
                modelId: "auto/gpt-6.2-sol",
                requiresAPIKey: false,
                temperature: 0.2,
                secretAccount: "",
                defaultBearerToken: "magpie"
            )
        )
        let client = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            session: makeSession()
        )

        // 1. Magpie complete() injects Bearer magpie via Snapshot.defaultBearerToken even on custom port
        let magpieReply = try await client.complete(system: "s", user: "u")
        #expect(magpieReply == "OK")

        // 2. Magpie probeConnection & fetchModels inject Bearer magpie via providerId or port 3425
        let magpieProbe = await client.probeConnection(
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            modelId: "auto/gpt-6.2-sol",
            requiresAPIKey: false,
            secretAccount: nil,
            apiKeyOverride: nil
        )
        #expect(magpieProbe.isSuccess)

        let magpieModels = try await client.fetchModels(
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:4321/v1",
            requiresAPIKey: false,
            secretAccount: nil,
            apiKeyOverride: nil,
            providerId: "magpie"
        )
        #expect(magpieModels.map(\.rawId) == ["auto/gpt-6.2-sol"])

        // 3. Ollama (11434) and LM Studio (1234) MUST NOT receive Bearer magpie
        box.update(
            .init(
                profileId: "p-ollama",
                protocolFamily: .openAICompatible,
                baseURL: "http://127.0.0.1:11434/v1",
                modelId: "llama3.2",
                requiresAPIKey: false,
                temperature: 0.2,
                secretAccount: ""
            )
        )
        _ = try await client.complete(system: "s", user: "u")

        let lmProbe = await client.probeConnection(
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:1234/v1",
            modelId: "qwen2.5-7b",
            requiresAPIKey: false,
            secretAccount: nil,
            apiKeyOverride: nil,
            providerId: "lm_studio"
        )
        #expect(lmProbe.isSuccess)

        // 4. OpenAI without key MUST fail missingCredentials, never receive "magpie"
        box.update(
            .init(
                profileId: "p-openai",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "gpt-4.1-mini",
                requiresAPIKey: true,
                temperature: 0.2,
                secretAccount: "missing.account"
            )
        )
        await #expect(throws: LlmHubError.self) {
            _ = try await client.complete(system: "s", user: "u")
        }

        let auths = recordedAuths.withLock { $0 }
        #expect(auths["POST http://127.0.0.1:4321/v1/chat/completions"] == "Bearer magpie")
        #expect(auths["POST http://127.0.0.1:3425/v1/chat/completions"] == "Bearer magpie")
        #expect(auths["GET http://127.0.0.1:4321/v1/models"] == "Bearer magpie")
        #expect(auths["POST http://127.0.0.1:11434/v1/chat/completions"] == Optional<String>.none)
        #expect(auths["POST http://127.0.0.1:1234/v1/chat/completions"] == Optional<String>.none)
        #expect(auths["POST https://api.openai.com/v1/chat/completions"] == nil)
    }
}
