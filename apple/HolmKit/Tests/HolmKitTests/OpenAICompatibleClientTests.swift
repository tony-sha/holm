import Foundation
import Testing
@testable import HolmKit

private final class MockURLProtocol: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var handler: (@Sendable (URLRequest) throws -> (HTTPURLResponse, Data))?

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let handler = Self.handler else {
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

@Suite("OpenAICompatibleClient Tests", .serialized)
struct OpenAICompatibleClientTests {
    private func makeSession() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [MockURLProtocol.self]
        return URLSession(configuration: config)
    }

    @Test("Builds OpenAI /chat/completions request with Bearer header and messages")
    func testRequestSerialization() throws {
        let client = OpenAICompatibleClient(
            config: OpenAIConfig(
                baseURL: URL(string: "https://api.deepseek.com/v1")!,
                model: "deepseek-chat",
                temperature: 0.1,
                requiresAPIKey: true
            ),
            apiKey: "sk-test-123456"
        )

        let req = try client.buildURLRequest(system: "sys-prompt", user: "user-prompt")
        #expect(req.url?.absoluteString == "https://api.deepseek.com/v1/chat/completions")
        #expect(req.httpMethod == "POST")
        #expect(req.value(forHTTPHeaderField: "Authorization") == "Bearer sk-test-123456")
        #expect(req.value(forHTTPHeaderField: "Content-Type") == "application/json")

        let body = try #require(req.httpBody)
        let decoded = try JSONDecoder().decode(ChatCompletionsRequest.self, from: body)
        #expect(decoded.model == "deepseek-chat")
        #expect(decoded.messages.count == 2)
        #expect(decoded.messages[0] == .init(role: "system", content: "sys-prompt"))
        #expect(decoded.messages[1] == .init(role: "user", content: "user-prompt"))
    }

    @Test("Throws missingAPIKey when key is required but absent")
    func testMissingAPIKeyThrows() {
        let client = OpenAICompatibleClient(
            config: OpenAIConfig(model: "gpt-4.1-mini", requiresAPIKey: true),
            apiKey: "   "
        )
        #expect(throws: OpenAIClientError.missingAPIKey) {
            _ = try client.buildURLRequest(system: "s", user: "u")
        }
    }

    @Test("Presets and default config never select a model implicitly")
    func testMissingModelThrowsBeforeRequest() {
        #expect(OpenAIProviderPreset.allCases.allSatisfy { $0.defaultModel.isEmpty })
        let client = OpenAICompatibleClient(
            config: OpenAIConfig(requiresAPIKey: false),
            apiKey: nil
        )
        #expect(throws: OpenAIClientError.missingModel) {
            _ = try client.buildURLRequest(system: "s", user: "u")
        }
    }

    @Test("Allows empty API key for local Ollama preset")
    func testOllamaAllowsEmptyKey() throws {
        let client = OpenAICompatibleClient(
            config: OpenAIConfig(
                baseURL: OpenAIProviderPreset.ollama.defaultBaseURL,
                model: "qwen2.5:14b",
                requiresAPIKey: false
            ),
            apiKey: nil
        )
        let req = try client.buildURLRequest(system: "s", user: "u")
        #expect(req.url?.absoluteString == "http://localhost:11434/v1/chat/completions")
        #expect(req.value(forHTTPHeaderField: "Authorization") == nil)
    }

    @Test("Parses valid chat completion response via URLSession")
    func testCompleteSuccess() async throws {
        let json = """
        {
          "id": "chatcmpl-123",
          "choices": [
            {
              "index": 0,
              "message": {
                "role": "assistant",
                "content": "{\\"ops\\":[]}"
              }
            }
          ]
        }
        """.data(using: .utf8)!

        MockURLProtocol.handler = { req in
            let resp = HTTPURLResponse(
                url: req.url!,
                statusCode: 200,
                httpVersion: nil,
                headerFields: nil
            )!
            return (resp, json)
        }
        defer { MockURLProtocol.handler = nil }

        let client = OpenAICompatibleClient(
            config: OpenAIConfig(model: "gpt-4.1-mini"),
            apiKey: "sk-abc",
            session: makeSession()
        )
        let result = try await client.complete(system: "sys", user: "usr")
        #expect(result == "{\"ops\":[]}")
    }

    @Test("Maps non-2xx HTTP status to OpenAIClientError.httpError")
    func testHttpErrorMapping() async {
        MockURLProtocol.handler = { req in
            let resp = HTTPURLResponse(
                url: req.url!,
                statusCode: 429,
                httpVersion: nil,
                headerFields: nil
            )!
            return (resp, Data("rate limit exceeded".utf8))
        }
        defer { MockURLProtocol.handler = nil }

        let client = OpenAICompatibleClient(
            config: OpenAIConfig(model: "gpt-4.1-mini"),
            apiKey: "sk-abc",
            session: makeSession()
        )

        do {
            _ = try await client.complete(system: "sys", user: "usr")
            Issue.record("Expected httpError to be thrown")
        } catch let error as OpenAIClientError {
            #expect(error == .httpError(statusCode: 429, body: "rate limit exceeded"))
        } catch {
            Issue.record("Unexpected error: \(error)")
        }
    }
}
