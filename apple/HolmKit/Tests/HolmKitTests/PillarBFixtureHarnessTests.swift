import Foundation
import Synchronization
import Testing
@testable import HolmKit

private final class PillarBSecretStore: SecretStore, Sendable {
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

@Suite("Pillar B Reasoning Metadata Parity & Local HTTP Fixture Harness", .serialized)
struct PillarBFixtureHarnessTests {
    private let openAIJSON = """
    {"data":[
      {"id":"gateway-object","supported_reasoning_levels":[{"effort":"low"},{"effort":"high"}],"reasoning":{"default":"high"},"supported_parameters":["reasoning"]},
      {"id":"bool-model","supports_reasoning":true},
      {"id":"caps-bool","capabilities":{"thinking":{"supported":true}}},
      {"id":"bare-o3-mini"}
    ]}
    """

    private let anthropicJSON = """
    {"data":[
      {"id":"claude-top","thinking":true,"min_budget_tokens":2048,"max_budget_tokens":16384},
      {"id":"claude-caps","capabilities":{"thinking":{"levels":[{"effort":"low"},{"effort":"high"}],"default":"high","supported":true}}},
      {"id":"claude-bare"}
    ]}
    """

    private let geminiJSON = """
    {"models":[
      {"name":"models/gem-object","supportedThinkingLevels":[{"level":"low"},{"level":"high"}],"defaultThinkingLevel":"high","supportedGenerationMethods":["generateContent"]},
      {"name":"models/gem-budget","thinking":{"supported":true,"defaultLevel":"HIGH","minBudget":1024,"maxBudget":8192},"supportedGenerationMethods":["generateContent"]},
      {"name":"models/gem-bare","supportedGenerationMethods":["generateContent"]}
    ]}
    """

    @Test("Live FFI and fallback parsers agree on object level arrays, defaults, boolean flags, and budgets")
    func testReasoningMetadataParityForObjectLevelsDefaultsAndBoolFlags() throws {
        let clients: [any ModelHubCoreClient] = [
            LiveModelHubCoreClient(),
            FallbackModelHubCoreClient(),
        ]

        for client in clients {
            let openAI = try client.parseModelsResponse(protocolFamily: .openAICompatible, rawBody: openAIJSON).get()
            let openAIById = Dictionary(uniqueKeysWithValues: openAI.map { ($0.rawId, $0.reasoningCapability) })
            let gateway = try #require(openAIById["gateway-object"] ?? nil)
            #expect(gateway.support == .explicitLevels)
            #expect(gateway.availableLevels == ["low", "high"])
            #expect(gateway.defaultLevel == "high")
            #expect(gateway.parameterStyle == .openAiNestedReasoning)

            let boolModel = try #require(openAIById["bool-model"] ?? nil)
            #expect(boolModel.support == .booleanToggle)
            #expect(boolModel.parameterStyle == .openAiReasoningEffort)

            let capsBool = try #require(openAIById["caps-bool"] ?? nil)
            #expect(capsBool.support == .booleanToggle)
            #expect(capsBool.parameterStyle == .openAiReasoningEffort)

            #expect(openAIById["bare-o3-mini"] == .some(nil), "bare model must not infer reasoning from model name")

            let anthropic = try client.parseModelsResponse(protocolFamily: .anthropicMessages, rawBody: anthropicJSON).get()
            let anthropicById = Dictionary(uniqueKeysWithValues: anthropic.map { ($0.rawId, $0.reasoningCapability) })
            let claudeTop = try #require(anthropicById["claude-top"] ?? nil)
            #expect(claudeTop.support == .booleanToggle)
            #expect(claudeTop.parameterStyle == .anthropicThinking)
            #expect(claudeTop.budgetMin == 2048)
            #expect(claudeTop.budgetMax == 16384)

            let claudeCaps = try #require(anthropicById["claude-caps"] ?? nil)
            #expect(claudeCaps.support == .explicitLevels)
            #expect(claudeCaps.availableLevels == ["low", "high"])
            #expect(claudeCaps.defaultLevel == "high")
            #expect(claudeCaps.parameterStyle == .anthropicOutputConfigEffort)

            #expect(anthropicById["claude-bare"] == .some(nil), "bare model must not infer reasoning from model name")

            let gemini = try client.parseModelsResponse(protocolFamily: .geminiRest, rawBody: geminiJSON).get()
            let geminiById = Dictionary(uniqueKeysWithValues: gemini.map { ($0.rawId, $0.reasoningCapability) })
            let gemObject = try #require(geminiById["gem-object"] ?? nil)
            #expect(gemObject.support == .explicitLevels)
            #expect(gemObject.availableLevels == ["low", "high"])
            #expect(gemObject.defaultLevel == "high")
            #expect(gemObject.parameterStyle == .geminiThinkingLevel)

            let gemBudget = try #require(geminiById["gem-budget"] ?? nil)
            #expect(gemBudget.support == .booleanToggle)
            #expect(gemBudget.defaultLevel == "HIGH")
            #expect(gemBudget.parameterStyle == .geminiThinkingBudget)
            #expect(gemBudget.budgetMin == 1024)
            #expect(gemBudget.budgetMax == 8192)

            #expect(geminiById["gem-bare"] == .some(nil), "bare model must not infer reasoning from model name")

            let ollamaExplicit = try #require(client.parseOllamaShowCapability(
                rawBody: #"{"capabilities":["completion","thinking"],"supported_thinking_levels":[{"effort":"low"},{"level":"high"}],"default_thinking_level":"high"}"#
            ))
            #expect(ollamaExplicit.support == .explicitLevels)
            #expect(ollamaExplicit.availableLevels == ["low", "high"])
            #expect(ollamaExplicit.defaultLevel == "high")
            #expect(ollamaExplicit.parameterStyle == .ollamaThink)

            let ollamaToggle = try #require(client.parseOllamaShowCapability(
                rawBody: #"{"capabilities":["completion","thinking"]}"#
            ))
            #expect(ollamaToggle.support == .booleanToggle)
            #expect(ollamaToggle.parameterStyle == .ollamaThink)

            #expect(client.shouldStripReasoningOnError(httpStatus: 400, rawBody: #"{"error":{"message":"unsupported_parameter: reasoning_effort"}}"#))
            #expect(client.shouldStripReasoningOnError(httpStatus: 400, rawBody: #"{"error":{"message":"Unknown field thinkingConfig"}}"#))
            #expect(!client.shouldStripReasoningOnError(httpStatus: 400, rawBody: #"{"error":{"message":"context length exceeded"}}"#))
            #expect(!client.shouldStripReasoningOnError(httpStatus: 500, rawBody: "reasoning_effort"))
        }
    }

    @Test("Env-gated live HTTP harness drives real LlmHttpClient and LiveAgentSseTransport against local fixture server")
    func testFixtureServerLiveHTTPDiscoverySerializationAndFallback() async throws {
        guard let rawBase = ProcessInfo.processInfo.environment["HOLM_PILLAR_B_FIXTURE_BASE_URL"],
              !rawBase.isEmpty else {
            return
        }
        let base = rawBase.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let baseURL = try #require(URL(string: base))

        let config = URLSessionConfiguration.ephemeral
        config.connectionProxyDictionary = [:]
        config.waitsForConnectivity = false
        config.timeoutIntervalForRequest = 10
        let session = URLSession(configuration: config)

        try await resetFixture(baseURL: baseURL, session: session)

        let secrets = PillarBSecretStore()
        let box = ActiveProfileSnapshotBox()
        let core = LiveModelHubCoreClient()
        let client = LlmHttpClient(
            snapshotProvider: { box.current() },
            secretStore: secrets,
            core: core,
            session: session
        )

        // 1. Discovery through real LlmHttpClient.fetchModels + Rust FFI mapping.
        let openAIModels = try await client.fetchModels(
            protocolFamily: .openAICompatible,
            baseURL: "\(base)/openai/v1",
            requiresAPIKey: false,
            secretAccount: nil,
            apiKeyOverride: nil
        )
        let openAIMap = Dictionary(uniqueKeysWithValues: openAIModels.map { ($0.rawId, $0.reasoningCapability) })
        let openAIExplicit = try #require(openAIMap["vendor-explicit"] ?? nil)
        #expect(openAIExplicit.support == .explicitLevels)
        #expect(openAIExplicit.availableLevels == ["low", "medium", "high"])
        #expect(openAIExplicit.defaultLevel == "medium")
        #expect(openAIExplicit.parameterStyle == .openAiReasoningEffort)
        let openAINested = try #require(openAIMap["vendor-nested"] ?? nil)
        #expect(openAINested.availableLevels == ["low", "high"])
        #expect(openAINested.defaultLevel == "high")
        #expect(openAINested.parameterStyle == .openAiNestedReasoning)
        let openAIToggle = try #require(openAIMap["vendor-toggle"] ?? nil)
        #expect(openAIToggle.support == .booleanToggle)
        #expect(openAIMap["vendor-bare"] == .some(nil))

        let anthropicModels = try await client.fetchModels(
            protocolFamily: .anthropicMessages,
            baseURL: "\(base)/anthropic/v1",
            requiresAPIKey: false,
            secretAccount: nil,
            apiKeyOverride: nil
        )
        let anthropicMap = Dictionary(uniqueKeysWithValues: anthropicModels.map { ($0.rawId, $0.reasoningCapability) })
        let claudeExplicit = try #require(anthropicMap["claude-explicit"] ?? nil)
        #expect(claudeExplicit.support == .explicitLevels)
        #expect(claudeExplicit.availableLevels == ["low", "medium", "high"])
        #expect(claudeExplicit.defaultLevel == "high")
        #expect(claudeExplicit.parameterStyle == .anthropicOutputConfigEffort)
        let claudeThinking = try #require(anthropicMap["claude-thinking"] ?? nil)
        #expect(claudeThinking.support == .booleanToggle)
        #expect(claudeThinking.parameterStyle == .anthropicThinking)
        #expect(claudeThinking.budgetMin == 1024)
        #expect(claudeThinking.budgetMax == 8192)
        #expect(anthropicMap["claude-bare"] == .some(nil))

        let geminiModels = try await client.fetchModels(
            protocolFamily: .geminiRest,
            baseURL: "\(base)/gemini/v1beta",
            requiresAPIKey: false,
            secretAccount: nil,
            apiKeyOverride: nil
        )
        let geminiMap = Dictionary(uniqueKeysWithValues: geminiModels.map { ($0.rawId, $0.reasoningCapability) })
        let geminiLevel = try #require(geminiMap["gemini-level"] ?? nil)
        #expect(geminiLevel.support == .explicitLevels)
        #expect(geminiLevel.availableLevels == ["low", "high"])
        #expect(geminiLevel.defaultLevel == "high")
        #expect(geminiLevel.parameterStyle == .geminiThinkingLevel)
        let geminiBudget = try #require(geminiMap["gemini-budget"] ?? nil)
        #expect(geminiBudget.support == .booleanToggle)
        #expect(geminiBudget.parameterStyle == .geminiThinkingBudget)
        #expect(geminiBudget.budgetMin == 1024)
        #expect(geminiBudget.budgetMax == 8192)
        #expect(geminiMap["gemini-bare"] == .some(nil))

        // 2. Ollama /api/tags + loopback /api/show through real client/core mapping.
        let tagsURL = try #require(URL(string: "\(base)/ollama/api/tags"))
        let (tagsData, tagsResponse) = try await session.data(from: tagsURL)
        #expect((tagsResponse as? HTTPURLResponse)?.statusCode == 200)
        let tagsBody = String(decoding: tagsData, as: UTF8.self)
        let ollamaModels = try core.parseOllamaTagsResponse(rawBody: tagsBody).get()
        let ollamaIds = Set(ollamaModels.map(\.rawId))
        #expect(ollamaIds.contains("ollama-explicit"))
        #expect(ollamaIds.contains("ollama-object"))

        let ollamaExplicitCap = try #require(await client.fetchOllamaShowCapability(
            baseURL: "\(base)/ollama/v1",
            modelId: "ollama-explicit",
            overrideSession: session
        ))
        #expect(ollamaExplicitCap.support == .explicitLevels)
        #expect(ollamaExplicitCap.availableLevels == ["low", "high"])
        #expect(ollamaExplicitCap.defaultLevel == "high")
        #expect(ollamaExplicitCap.parameterStyle == .ollamaThink)

        let ollamaObjectCap = try #require(await client.fetchOllamaShowCapability(
            baseURL: "\(base)/ollama/v1",
            modelId: "ollama-object",
            overrideSession: session
        ))
        #expect(ollamaObjectCap.support == .explicitLevels)
        #expect(ollamaObjectCap.availableLevels == ["low", "high"])

        let ollamaThinkCap = try #require(await client.fetchOllamaShowCapability(
            baseURL: "\(base)/ollama/v1",
            modelId: "ollama-think",
            overrideSession: session
        ))
        #expect(ollamaThinkCap.support == .booleanToggle)
        #expect(ollamaThinkCap.parameterStyle == .ollamaThink)

        // 3. Real LiveAgentSseTransport sends serialization matrix to local HTTP fixture server.
        let logPath = ProcessInfo.processInfo.environment["HOLM_PILLAR_B_FIXTURE_LOG"]
        var scenarioQuestions: [String: String] = [:]

        func sendScenario(
            name: String,
            protocolFamily: ProtocolFamily,
            basePath: String,
            modelId: String,
            effort: String?,
            style: ReasoningParameterStyle,
            budgetMin: UInt32? = nil,
            budgetMax: UInt32? = nil
        ) async throws -> String {
            let question = "PILLAR_B_APPLE_\(name.uppercased()) explain reasoning levels"
            scenarioQuestions[name] = question
            box.update(.init(
                profileId: "pillar-b-\(name)",
                protocolFamily: protocolFamily,
                baseURL: "\(base)\(basePath)",
                modelId: modelId,
                requiresAPIKey: false,
                temperature: 0.2,
                secretAccount: "",
                reasoningEffort: effort,
                reasoningStyle: style,
                reasoningBudgetMin: budgetMin,
                reasoningBudgetMax: budgetMax
            ))
            let transport = LiveAgentSseTransport(
                snapshotProvider: { box.current() },
                secretStore: secrets,
                session: session
            )
            let response = try await transport.send(
                request: AgentChatRequestParams(
                    systemPrompt: "sys",
                    messages: [AgentChatMessage(role: .user, contentText: question)],
                    stream: false,
                    temperature: 0.2,
                    maxTokens: 1024
                ),
                onTextDelta: { _ in }
            )
            #expect(response.text == "fixture-reply: \(question)")
            return question
        }

        _ = try await sendScenario(
            name: "openai_explicit", protocolFamily: .openAICompatible, basePath: "/openai/v1",
            modelId: "vendor-explicit", effort: "high", style: .openAiReasoningEffort
        )
        _ = try await sendScenario(
            name: "openai_default_follows_vendor", protocolFamily: .openAICompatible, basePath: "/openai/v1",
            modelId: "vendor-explicit", effort: nil, style: .none
        )
        _ = try await sendScenario(
            name: "openai_nested_reasoning", protocolFamily: .openAICompatible, basePath: "/openai/v1",
            modelId: "vendor-nested", effort: "high", style: .openAiNestedReasoning
        )
        _ = try await sendScenario(
            name: "openai_boolean_toggle_on", protocolFamily: .openAICompatible, basePath: "/openai/v1",
            modelId: "vendor-toggle", effort: ModelReasoningCapability.booleanOnToken, style: .openAiReasoningEffort
        )
        _ = try await sendScenario(
            name: "anthropic_output_config_effort", protocolFamily: .anthropicMessages, basePath: "/anthropic/v1",
            modelId: "claude-explicit", effort: "high", style: .anthropicOutputConfigEffort
        )
        _ = try await sendScenario(
            name: "anthropic_thinking_budget", protocolFamily: .anthropicMessages, basePath: "/anthropic/v1",
            modelId: "claude-thinking", effort: "4096", style: .anthropicThinking,
            budgetMin: 1024, budgetMax: 8192
        )
        _ = try await sendScenario(
            name: "gemini_thinking_level", protocolFamily: .geminiRest, basePath: "/gemini/v1beta",
            modelId: "gemini-level", effort: "high", style: .geminiThinkingLevel
        )
        _ = try await sendScenario(
            name: "gemini_thinking_budget", protocolFamily: .geminiRest, basePath: "/gemini/v1beta",
            modelId: "gemini-budget", effort: "2048", style: .geminiThinkingBudget,
            budgetMin: 1024, budgetMax: 8192
        )
        _ = try await sendScenario(
            name: "ollama_explicit_reasoning_effort", protocolFamily: .openAICompatible, basePath: "/ollama/v1",
            modelId: "ollama-explicit", effort: "high", style: .ollamaThink
        )
        _ = try await sendScenario(
            name: "ollama_think_toggle", protocolFamily: .openAICompatible, basePath: "/ollama/v1",
            modelId: "ollama-think", effort: ModelReasoningCapability.booleanOnToken, style: .ollamaThink
        )

        // 4. HTTP 400 fallback: LiveAgentSseTransport retries once without reasoning, preserving question.
        func sendFallbackScenario(
            name: String,
            protocolFamily: ProtocolFamily,
            basePath: String,
            modelId: String,
            effort: String,
            style: ReasoningParameterStyle
        ) async throws {
            let question = "PILLAR_B_APPLE_FALLBACK_\(name.uppercased()) preserve this question"
            scenarioQuestions["fallback_\(name)"] = question
            box.update(.init(
                profileId: "pillar-b-fallback-\(name)",
                protocolFamily: protocolFamily,
                baseURL: "\(base)\(basePath)",
                modelId: modelId,
                requiresAPIKey: false,
                temperature: 0.2,
                secretAccount: "",
                reasoningEffort: effort,
                reasoningStyle: style
            ))
            let resets = Mutex<[String]>([])
            let notices = Mutex<[String]>([])
            let transport = LiveAgentSseTransport(
                snapshotProvider: { box.current() },
                secretStore: secrets,
                session: session,
                onReasoningFallbackReset: { profileId, modelId in
                    resets.withLock { $0.append("\(profileId)|\(modelId)") }
                },
                onReasoningFallbackNotice: { notice in
                    notices.withLock { $0.append(notice) }
                }
            )
            let response = try await transport.send(
                request: AgentChatRequestParams(
                    systemPrompt: "sys",
                    messages: [AgentChatMessage(role: .user, contentText: question)],
                    stream: false,
                    temperature: 0.2,
                    maxTokens: 1024
                ),
                onTextDelta: { _ in }
            )
            #expect(response.text == "fixture-reply: \(question)")
            #expect(resets.withLock { $0 } == ["pillar-b-fallback-\(name)|\(modelId)"])
            #expect(notices.withLock { $0 }.count == 1)
        }

        try await sendFallbackScenario(
            name: "openai", protocolFamily: .openAICompatible, basePath: "/openai/v1",
            modelId: "vendor-fallback", effort: "high", style: .openAiReasoningEffort
        )
        try await sendFallbackScenario(
            name: "anthropic", protocolFamily: .anthropicMessages, basePath: "/anthropic/v1",
            modelId: "claude-fallback", effort: "high", style: .anthropicOutputConfigEffort
        )
        try await sendFallbackScenario(
            name: "gemini", protocolFamily: .geminiRest, basePath: "/gemini/v1beta",
            modelId: "gemini-fallback", effort: "high", style: .geminiThinkingLevel
        )
        try await sendFallbackScenario(
            name: "ollama", protocolFamily: .openAICompatible, basePath: "/ollama/v1",
            modelId: "ollama-fallback", effort: ModelReasoningCapability.booleanOnToken, style: .ollamaThink
        )

        // 5. Fixture server state proves each fallback model saw exactly two attempts.
        let stateURL = try #require(URL(string: "\(base)/__state"))
        let (stateData, stateResponse) = try await session.data(from: stateURL)
        #expect((stateResponse as? HTTPURLResponse)?.statusCode == 200)
        let stateJSON = try #require(try JSONSerialization.jsonObject(with: stateData) as? [String: Any])
        let attempts = try #require(stateJSON["attempts"] as? [String: Int])
        let rejected = Set((stateJSON["rejected_models"] as? [String]) ?? [])
        for model in ["vendor-fallback", "claude-fallback", "gemini-fallback", "ollama-fallback"] {
            let matching = attempts.filter { $0.key.hasSuffix("|\(model)") }
            #expect(matching.values.reduce(0, +) == 2, "expected 2 attempts for \(model), got \(matching)")
            #expect(rejected.contains(model), "expected \(model) to be rejected once")
        }

        // 6. Optional log-backed body assertions (when HOLM_PILLAR_B_FIXTURE_LOG is provided).
        if let logPath, !logPath.isEmpty {
            let logData = try Data(contentsOf: URL(fileURLWithPath: logPath))
            let lines = String(decoding: logData, as: UTF8.self).split(separator: "\n")
            let entries: [[String: Any]] = lines.compactMap {
                try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any]
            }
            func logEntries(for name: String) -> [[String: Any]] {
                guard let q = scenarioQuestions[name] else { return [] }
                return entries.filter { ($0["question"] as? String) == q }
            }
            func firstBody(for name: String) -> [String: Any] {
                guard let last = logEntries(for: name).last,
                      let body = last["body"] as? [String: Any] else { return [:] }
                return body
            }

            let openaiExplicit = firstBody(for: "openai_explicit")
            #expect((openaiExplicit["reasoning_effort"] as? String) == "high")
            let openaiDefault = firstBody(for: "openai_default_follows_vendor")
            #expect(openaiDefault["reasoning_effort"] == nil)
            #expect(openaiDefault["reasoning"] == nil)
            #expect(openaiDefault["think"] == nil)
            let openaiNested = firstBody(for: "openai_nested_reasoning")
            #expect(((openaiNested["reasoning"] as? [String: Any])?["effort"] as? String) == "high")
            let openaiToggle = firstBody(for: "openai_boolean_toggle_on")
            #expect((openaiToggle["reasoning_effort"] as? String) == "medium")

            let anthropicExplicit = firstBody(for: "anthropic_output_config_effort")
            #expect(((anthropicExplicit["output_config"] as? [String: Any])?["effort"] as? String) == "high")
            let anthropicThinking = firstBody(for: "anthropic_thinking_budget")
            let thinking = anthropicThinking["thinking"] as? [String: Any]
            #expect((thinking?["type"] as? String) == "enabled")
            #expect((thinking?["budget_tokens"] as? Int) == 4096)
            #expect(((anthropicThinking["max_tokens"] as? Int) ?? 0) > 4096)

            let geminiLevel = firstBody(for: "gemini_thinking_level")
            let geminiLevelConfig = ((geminiLevel["generationConfig"] as? [String: Any])?["thinkingConfig"] as? [String: Any])
            #expect((geminiLevelConfig?["thinkingLevel"] as? String) == "high")
            #expect(geminiLevelConfig?["thinkingBudget"] == nil)
            let geminiBudget = firstBody(for: "gemini_thinking_budget")
            let geminiBudgetConfig = ((geminiBudget["generationConfig"] as? [String: Any])?["thinkingConfig"] as? [String: Any])
            #expect((geminiBudgetConfig?["thinkingBudget"] as? Int) == 2048)
            #expect(geminiBudgetConfig?["thinkingLevel"] == nil)

            let ollamaExplicit = firstBody(for: "ollama_explicit_reasoning_effort")
            #expect((ollamaExplicit["reasoning_effort"] as? String) == "high")
            let ollamaToggle = firstBody(for: "ollama_think_toggle")
            #expect((ollamaToggle["think"] as? Bool) == true)

            for (key, model) in [
                ("fallback_openai", "vendor-fallback"),
                ("fallback_anthropic", "claude-fallback"),
                ("fallback_gemini", "gemini-fallback"),
                ("fallback_ollama", "ollama-fallback"),
            ] {
                let attemptEntries = logEntries(for: key).sorted {
                    (($0["attempt"] as? Int) ?? 0) < (($1["attempt"] as? Int) ?? 0)
                }
                let first = attemptEntries.first
                let last = attemptEntries.last
                let expectedQuestion = scenarioQuestions[key] ?? ""
                #expect(attemptEntries.count == 2, "expected 2 log entries for \(model)")
                #expect((first?["has_reasoning"] as? Bool) == true)
                #expect((first?["status"] as? Int) == 400)
                #expect((last?["has_reasoning"] as? Bool) == false)
                #expect((last?["status"] as? Int) == 200)
                #expect((last?["question"] as? String) == expectedQuestion)
            }
        }
    }

    private func resetFixture(baseURL: URL, session: URLSession) async throws {
        var request = URLRequest(url: baseURL.appendingPathComponent("__reset"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = Data("{}".utf8)
        let (_, response) = try await session.data(for: request)
        #expect((response as? HTTPURLResponse)?.statusCode == 200)
    }
}
