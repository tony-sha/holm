package app.holm.agent

import app.holm.network.LlmHttpClient
import app.holm.network.ModelReasoningCapability
import app.holm.network.ReasoningCapabilitySupport
import app.holm.network.ReasoningParameterStyle
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import uniffi.holm_ffi.FfiProtocolFamily
import java.util.concurrent.TimeUnit

/**
 * Pillar B: provider-metadata reasoning parity for Android's Kotlin fallback parsers and
 * wire serialization. Host JVM tests do not ship the Android JNI library, so this exercises
 * the same fallback parsers used when UniFFI is unavailable; Rust/FFI parity is covered by
 * the Rust model-hub tests and Apple live harness (`PillarBFixtureHarnessTests.swift`).
 */
class PillarBReasoningParityTest {
    private val jsonMediaType = "application/json; charset=utf-8".toMediaType()

    @Test
    fun fallbackParsersHandleObjectLevelArraysDefaultsAndBooleanFlags() {
        val openAiBody = """
            {"data":[
              {"id":"bare-o3-mini","object":"model","owned_by":"x"},
              {"id":"nested-object",
               "supported_reasoning_levels":[{"effort":"low"},{"effort":"high"}],
               "reasoning":{"default":"high"},
               "supported_parameters":["tools","reasoning"]},
              {"id":"bool-flag","supports_reasoning":true},
              {"id":"bool-caps","capabilities":{"effort":{"supported":true}}}
            ]}
        """.trimIndent()
        val openAi = LlmHttpClient.extractReasoningCapabilitiesById(FfiProtocolFamily.OPEN_AI_COMPATIBLE, openAiBody)
        assertFalse(openAi.containsKey("bare-o3-mini"))
        val nested = openAi["nested-object"]
        assertNotNull(nested)
        assertEquals(ReasoningCapabilitySupport.EXPLICIT_LEVELS, nested!!.support)
        assertEquals(listOf("low", "high"), nested.availableLevels)
        assertEquals("high", nested.defaultLevel)
        assertEquals(ReasoningParameterStyle.OPEN_AI_NESTED_REASONING, nested.parameterStyle)
        val boolFlag = openAi["bool-flag"]
        assertNotNull(boolFlag)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, boolFlag!!.support)
        assertEquals(ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT, boolFlag.parameterStyle)
        val boolCaps = openAi["bool-caps"]
        assertNotNull(boolCaps)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, boolCaps!!.support)
        assertEquals(ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT, boolCaps.parameterStyle)

        val anthropicBody = """
            {"data":[
              {"id":"bare-claude","type":"model"},
              {"id":"claude-top-thinking","thinking":true,"min_budget_tokens":2048,"max_budget_tokens":16384},
              {"id":"claude-levels","capabilities":{"thinking":{"supported":true,"levels":[{"level":"low"},{"level":"high"}],"default":"high"}}}
            ]}
        """.trimIndent()
        val anthropic = LlmHttpClient.extractReasoningCapabilitiesById(FfiProtocolFamily.ANTHROPIC_MESSAGES, anthropicBody)
        assertFalse(anthropic.containsKey("bare-claude"))
        val topThinking = anthropic["claude-top-thinking"]
        assertNotNull(topThinking)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, topThinking!!.support)
        assertEquals(ReasoningParameterStyle.ANTHROPIC_THINKING, topThinking.parameterStyle)
        assertEquals(2048, topThinking.budgetMin)
        assertEquals(16384, topThinking.budgetMax)
        val levels = anthropic["claude-levels"]
        assertNotNull(levels)
        assertEquals(ReasoningCapabilitySupport.EXPLICIT_LEVELS, levels!!.support)
        assertEquals(listOf("low", "high"), levels.availableLevels)
        assertEquals("high", levels.defaultLevel)
        assertEquals(ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT, levels.parameterStyle)

        val geminiBody = """
            {"models":[
              {"name":"models/gemini-level",
               "supportedThinkingLevels":[{"effort":"low"},{"effort":"high"}],
               "defaultThinkingLevel":"high"},
              {"name":"models/gemini-budget","thinking":{"defaultLevel":"HIGH","budget":{"min":1024,"max":8192}}},
              {"name":"models/gemini-bare"}
            ]}
        """.trimIndent()
        val gemini = LlmHttpClient.extractReasoningCapabilitiesById(FfiProtocolFamily.GEMINI_GENERATE_CONTENT, geminiBody)
        assertFalse(gemini.containsKey("models/gemini-bare"))
        val geminiLevel = gemini["gemini-level"]
        assertNotNull(geminiLevel)
        assertEquals(ReasoningCapabilitySupport.EXPLICIT_LEVELS, geminiLevel!!.support)
        assertEquals(listOf("low", "high"), geminiLevel.availableLevels)
        assertEquals("high", geminiLevel.defaultLevel)
        assertEquals(ReasoningParameterStyle.GEMINI_THINKING_LEVEL, geminiLevel.parameterStyle)
        val geminiBudget = gemini["gemini-budget"]
        assertNotNull(geminiBudget)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, geminiBudget!!.support)
        assertEquals(ReasoningParameterStyle.GEMINI_THINKING_BUDGET, geminiBudget.parameterStyle)
        assertEquals(1024, geminiBudget.budgetMin)
        assertEquals(8192, geminiBudget.budgetMax)

        val ollamaObject = LlmHttpClient.parseOllamaShowCapability(
            """{"capabilities":["completion","thinking"],
                "supported_thinking_levels":[{"effort":"low"},{"effort":"high"}],
                "default_thinking_level":"high"}""",
        )
        assertNotNull(ollamaObject)
        assertEquals(ReasoningCapabilitySupport.EXPLICIT_LEVELS, ollamaObject!!.support)
        assertEquals(listOf("low", "high"), ollamaObject.availableLevels)
        assertEquals("high", ollamaObject.defaultLevel)
        assertEquals(ReasoningParameterStyle.OLLAMA_THINK, ollamaObject.parameterStyle)
        val ollamaToggle = LlmHttpClient.parseOllamaShowCapability("""{"capabilities":["completion","thinking"]}""")
        assertNotNull(ollamaToggle)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, ollamaToggle!!.support)
        assertNull(LlmHttpClient.parseOllamaShowCapability("""{"capabilities":["completion"]}"""))
    }

    @Test
    fun wireSerializationAndFallbackDecisionKeepQuestionLossless() {
        val base = """{"model":"m","messages":[{"role":"user","content":"keep my question"}],"max_tokens":1024,"temperature":0.7}"""
        // Default/follow-vendor selection must not add any reasoning field.
        assertEquals(
            base,
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.OPEN_AI_COMPATIBLE,
                base,
                null,
                ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT,
            ),
        )
        val openAi = JSONObject(
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.OPEN_AI_COMPATIBLE, base, "high", ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT,
            ),
        )
        assertEquals("high", openAi.getString("reasoning_effort"))
        val nested = JSONObject(
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.OPEN_AI_COMPATIBLE, base, "high", ReasoningParameterStyle.OPEN_AI_NESTED_REASONING,
            ),
        )
        assertEquals("high", nested.getJSONObject("reasoning").getString("effort"))
        val ollama = JSONObject(
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.OPEN_AI_COMPATIBLE,
                base,
                ModelReasoningCapability.SENTINEL_ON,
                ReasoningParameterStyle.OLLAMA_THINK,
            ),
        )
        assertTrue(ollama.getBoolean("think"))
        assertFalse(ollama.has("reasoning_effort"))

        val anthropicEffort = JSONObject(
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.ANTHROPIC_MESSAGES, base, "high", ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT,
            ),
        )
        assertEquals("high", anthropicEffort.getJSONObject("output_config").getString("effort"))
        val anthropicThinking = JSONObject(
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.ANTHROPIC_MESSAGES, base, "4096", ReasoningParameterStyle.ANTHROPIC_THINKING,
            ),
        )
        assertEquals("enabled", anthropicThinking.getJSONObject("thinking").getString("type"))
        assertEquals(4096, anthropicThinking.getJSONObject("thinking").getInt("budget_tokens"))
        assertFalse(anthropicThinking.has("temperature"))
        assertEquals(6144, anthropicThinking.getInt("max_tokens"))
        assertEquals("keep my question", anthropicThinking.getJSONArray("messages").getJSONObject(0).getString("content"))

        val geminiLevel = JSONObject(
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.GEMINI_GENERATE_CONTENT, base, "high", ReasoningParameterStyle.GEMINI_THINKING_LEVEL,
            ),
        )
        val levelConfig = geminiLevel.getJSONObject("generationConfig").getJSONObject("thinkingConfig")
        assertEquals("high", levelConfig.getString("thinkingLevel"))
        assertFalse(levelConfig.has("thinkingBudget"))
        val geminiBudget = JSONObject(
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.GEMINI_GENERATE_CONTENT,
                base,
                ModelReasoningCapability.SENTINEL_ON,
                ReasoningParameterStyle.GEMINI_THINKING_BUDGET,
                budgetMin = 1024,
                budgetMax = 4096,
            ),
        )
        assertEquals(
            2560,
            geminiBudget.getJSONObject("generationConfig").getJSONObject("thinkingConfig").getInt("thinkingBudget"),
        )

        // Wire-value resolution for budget-based boolean toggles mirrors Apple.
        assertEquals(
            "2048",
            AgentSseTransport.resolvedReasoningWireValue(
                ModelReasoningCapability.SENTINEL_ON,
                ReasoningParameterStyle.ANTHROPIC_THINKING,
                budgetMin = 2048,
                budgetMax = 16384,
            ),
        )
        assertEquals(
            "2560",
            AgentSseTransport.resolvedReasoningWireValue(
                ModelReasoningCapability.SENTINEL_ON,
                ReasoningParameterStyle.GEMINI_THINKING_BUDGET,
                budgetMin = 1024,
                budgetMax = 4096,
            ),
        )

        // HTTP 400 unsupported reasoning parameter triggers a single stripped retry; the
        // retry body is byte-for-byte the original user question without reasoning fields.
        val rejectedBody = """{"error":{"type":"invalid_request_error","message":"unsupported_parameter: reasoning_effort"}}"""
        assertTrue(LlmHttpClient.shouldStripReasoningOnError(400, rejectedBody))
        assertTrue(LlmHttpClient.shouldStripReasoningOnError(422, """{"error":"Unknown field thinkingConfig"}"""))
        assertFalse(LlmHttpClient.shouldStripReasoningOnError(400, """{"error":{"message":"context length exceeded"}}"""))
        assertFalse(LlmHttpClient.shouldStripReasoningOnError(500, rejectedBody))
        val retryBody = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.OPEN_AI_COMPATIBLE,
            base,
            null,
            ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT,
        )
        assertEquals(base, retryBody)
        assertEquals("keep my question", JSONObject(retryBody).getJSONArray("messages").getJSONObject(0).getString("content"))
    }

    @Test
    fun fixtureServerDrivesAndroidMappingSerializationAndFallback() {
        val baseUrl = System.getenv("HOLM_PILLAR_B_FIXTURE_BASE_URL")?.trim()?.trimEnd('/')
        assumeTrue("HOLM_PILLAR_B_FIXTURE_BASE_URL not set; skipping live fixture test", !baseUrl.isNullOrEmpty())
        val root = baseUrl ?: return
        val client = OkHttpClient.Builder()
            .connectTimeout(5, TimeUnit.SECONDS)
            .readTimeout(10, TimeUnit.SECONDS)
            .writeTimeout(10, TimeUnit.SECONDS)
            .build()

        fun get(path: String): Pair<Int, String> {
            val req = Request.Builder().url(root + path).get().build()
            client.newCall(req).execute().use { resp -> return resp.code to (resp.body?.string().orEmpty()) }
        }

        fun post(path: String, body: String): Pair<Int, String> {
            val req = Request.Builder()
                .url(root + path)
                .post(body.toRequestBody(jsonMediaType))
                .build()
            client.newCall(req).execute().use { resp -> return resp.code to (resp.body?.string().orEmpty()) }
        }

        assertEquals(200, post("/__reset", "{}").first)

        // Discovery: real HTTP fixture responses -> Android metadata mapping.
        val (openAiCode, openAiBody) = get("/openai/v1/models")
        assertEquals(200, openAiCode)
        val openAiCaps = LlmHttpClient.extractReasoningCapabilitiesById(FfiProtocolFamily.OPEN_AI_COMPATIBLE, openAiBody)
        val explicit = openAiCaps["vendor-explicit"]
        assertNotNull(explicit)
        assertEquals(listOf("low", "medium", "high"), explicit!!.availableLevels)
        assertEquals("medium", explicit.defaultLevel)
        val nested = openAiCaps["vendor-nested"]
        assertNotNull(nested)
        assertEquals(listOf("low", "high"), nested!!.availableLevels)
        assertEquals("high", nested.defaultLevel)
        assertEquals(ReasoningParameterStyle.OPEN_AI_NESTED_REASONING, nested.parameterStyle)
        val toggle = openAiCaps["vendor-toggle"]
        assertNotNull(toggle)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, toggle!!.support)
        assertNull(openAiCaps["vendor-bare"])

        val (anthropicCode, anthropicBody) = get("/anthropic/v1/models")
        assertEquals(200, anthropicCode)
        val anthropicCaps = LlmHttpClient.extractReasoningCapabilitiesById(FfiProtocolFamily.ANTHROPIC_MESSAGES, anthropicBody)
        val claudeExplicit = anthropicCaps["claude-explicit"]
        assertNotNull(claudeExplicit)
        assertEquals(listOf("low", "medium", "high"), claudeExplicit!!.availableLevels)
        assertEquals("high", claudeExplicit.defaultLevel)
        val claudeThinking = anthropicCaps["claude-thinking"]
        assertNotNull(claudeThinking)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, claudeThinking!!.support)
        assertEquals(ReasoningParameterStyle.ANTHROPIC_THINKING, claudeThinking.parameterStyle)
        assertEquals(1024, claudeThinking.budgetMin)
        assertEquals(8192, claudeThinking.budgetMax)
        assertNull(anthropicCaps["claude-bare"])

        val (geminiCode, geminiBody) = get("/gemini/v1beta/models")
        assertEquals(200, geminiCode)
        val geminiCaps = LlmHttpClient.extractReasoningCapabilitiesById(FfiProtocolFamily.GEMINI_GENERATE_CONTENT, geminiBody)
        val geminiLevel = geminiCaps["gemini-level"]
        assertNotNull(geminiLevel)
        assertEquals(listOf("low", "high"), geminiLevel!!.availableLevels)
        assertEquals("high", geminiLevel.defaultLevel)
        val geminiBudget = geminiCaps["gemini-budget"]
        assertNotNull(geminiBudget)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, geminiBudget!!.support)
        assertEquals(1024, geminiBudget.budgetMin)
        assertEquals(8192, geminiBudget.budgetMax)
        assertNull(geminiCaps["gemini-bare"])

        for ((model, expectedSupport) in listOf(
            "ollama-explicit" to ReasoningCapabilitySupport.EXPLICIT_LEVELS,
            "ollama-object" to ReasoningCapabilitySupport.EXPLICIT_LEVELS,
            "ollama-think" to ReasoningCapabilitySupport.BOOLEAN_TOGGLE,
            "ollama-fallback" to ReasoningCapabilitySupport.BOOLEAN_TOGGLE,
        )) {
            val (showCode, showBody) = post("/ollama/api/show", """{"model":"$model"}""")
            assertEquals(200, showCode)
            val cap = LlmHttpClient.parseOllamaShowCapability(showBody)
            assertNotNull(cap)
            assertEquals(expectedSupport, cap!!.support)
            assertEquals(ReasoningParameterStyle.OLLAMA_THINK, cap.parameterStyle)
            if (expectedSupport == ReasoningCapabilitySupport.EXPLICIT_LEVELS) {
                assertEquals(listOf("low", "high"), cap.availableLevels)
                assertEquals("high", cap.defaultLevel)
            }
        }

        // Serialization pass-through over real HTTP to the fixture server.
        val openAiBase = """{"model":"%s","messages":[{"role":"user","content":"%s"}]}"""
        fun postOpenAi(model: String, body: String, question: String) {
            val (code, resp) = post("/openai/v1/chat/completions", body)
            assertEquals(200, code)
            assertTrue(resp.contains("fixture-reply: $question"))
        }
        fun postAnthropic(model: String, body: String, question: String) {
            val (code, resp) = post("/anthropic/v1/messages", body)
            assertEquals(200, code)
            assertTrue(resp.contains("fixture-reply: $question"))
        }
        fun postGemini(model: String, body: String, question: String) {
            val (code, resp) = post("/gemini/v1beta/models/$model:generateContent", body)
            assertEquals(200, code)
            assertTrue(resp.contains("fixture-reply: $question"))
        }
        fun postOllama(model: String, body: String, question: String) {
            val (code, resp) = post("/ollama/v1/chat/completions", body)
            assertEquals(200, code)
            assertTrue(resp.contains("fixture-reply: $question"))
        }

        val qOpenAi = "question-openai"
        val openAiExplicit = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.OPEN_AI_COMPATIBLE,
            openAiBase.format("vendor-explicit", qOpenAi),
            "high",
            ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT,
        )
        assertEquals("high", JSONObject(openAiExplicit).getString("reasoning_effort"))
        postOpenAi("vendor-explicit", openAiExplicit, qOpenAi)
        postOpenAi(
            "vendor-explicit",
            openAiBase.format("vendor-explicit", qOpenAi),
            qOpenAi,
        )
        val openAiNested = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.OPEN_AI_COMPATIBLE,
            openAiBase.format("vendor-nested", qOpenAi),
            "high",
            ReasoningParameterStyle.OPEN_AI_NESTED_REASONING,
        )
        assertEquals("high", JSONObject(openAiNested).getJSONObject("reasoning").getString("effort"))
        postOpenAi("vendor-nested", openAiNested, qOpenAi)
        val openAiToggle = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.OPEN_AI_COMPATIBLE,
            openAiBase.format("vendor-toggle", qOpenAi),
            ModelReasoningCapability.SENTINEL_ON,
            ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT,
        )
        assertEquals("medium", JSONObject(openAiToggle).getString("reasoning_effort"))
        postOpenAi("vendor-toggle", openAiToggle, qOpenAi)

        val qAnthropic = "question-anthropic"
        val anthropicBase = """{"model":"%s","max_tokens":1024,"messages":[{"role":"user","content":"%s"}]}"""
        val anthropicEffort = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.ANTHROPIC_MESSAGES,
            anthropicBase.format("claude-explicit", qAnthropic),
            "high",
            ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT,
        )
        assertEquals("high", JSONObject(anthropicEffort).getJSONObject("output_config").getString("effort"))
        postAnthropic("claude-explicit", anthropicEffort, qAnthropic)
        val anthropicThinking = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.ANTHROPIC_MESSAGES,
            anthropicBase.format("claude-thinking", qAnthropic),
            "4096",
            ReasoningParameterStyle.ANTHROPIC_THINKING,
        )
        assertEquals(4096, JSONObject(anthropicThinking).getJSONObject("thinking").getInt("budget_tokens"))
        assertTrue(JSONObject(anthropicThinking).getInt("max_tokens") > 4096)
        postAnthropic("claude-thinking", anthropicThinking, qAnthropic)

        val qGemini = "question-gemini"
        val geminiBase = """{"contents":[{"role":"user","parts":[{"text":"%s"}]}]}"""
        val geminiLevelBody = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.GEMINI_GENERATE_CONTENT,
            geminiBase.format(qGemini),
            "high",
            ReasoningParameterStyle.GEMINI_THINKING_LEVEL,
        )
        val levelCfg = JSONObject(geminiLevelBody).getJSONObject("generationConfig").getJSONObject("thinkingConfig")
        assertEquals("high", levelCfg.getString("thinkingLevel"))
        assertFalse(levelCfg.has("thinkingBudget"))
        postGemini("gemini-level", geminiLevelBody, qGemini)
        val geminiBudgetBody = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.GEMINI_GENERATE_CONTENT,
            geminiBase.format(qGemini),
            ModelReasoningCapability.SENTINEL_ON,
            ReasoningParameterStyle.GEMINI_THINKING_BUDGET,
            budgetMin = 1024,
            budgetMax = 8192,
        )
        assertEquals(
            4608,
            JSONObject(geminiBudgetBody).getJSONObject("generationConfig").getJSONObject("thinkingConfig").getInt("thinkingBudget"),
        )
        postGemini("gemini-budget", geminiBudgetBody, qGemini)

        val qOllama = "question-ollama"
        val ollamaBase = """{"model":"%s","messages":[{"role":"user","content":"%s"}]}"""
        val ollamaExplicit = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.OPEN_AI_COMPATIBLE,
            ollamaBase.format("ollama-explicit", qOllama),
            "high",
            ReasoningParameterStyle.OLLAMA_THINK,
        )
        assertEquals("high", JSONObject(ollamaExplicit).getString("reasoning_effort"))
        postOllama("ollama-explicit", ollamaExplicit, qOllama)
        val ollamaToggle = AgentSseTransport.applyingReasoningParametersIfPossible(
            FfiProtocolFamily.OPEN_AI_COMPATIBLE,
            ollamaBase.format("ollama-think", qOllama),
            ModelReasoningCapability.SENTINEL_ON,
            ReasoningParameterStyle.OLLAMA_THINK,
        )
        assertTrue(JSONObject(ollamaToggle).getBoolean("think"))
        postOllama("ollama-think", ollamaToggle, qOllama)

        // HTTP 400 unsupported-parameter fallback: one retry, stripped reasoning, question preserved.
        data class FallbackCase(
            val path: String,
            val model: String,
            val baseBody: String,
            val withReasoning: (String) -> String,
        )
        val fallbackCases = listOf(
            FallbackCase(
                "/openai/v1/chat/completions",
                "vendor-fallback",
                openAiBase.format("vendor-fallback", "keep-question-openai"),
            ) { body ->
                AgentSseTransport.applyingReasoningParametersIfPossible(
                    FfiProtocolFamily.OPEN_AI_COMPATIBLE,
                    body,
                    "high",
                    ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT,
                )
            },
            FallbackCase(
                "/anthropic/v1/messages",
                "claude-fallback",
                anthropicBase.format("claude-fallback", "keep-question-anthropic"),
            ) { body ->
                AgentSseTransport.applyingReasoningParametersIfPossible(
                    FfiProtocolFamily.ANTHROPIC_MESSAGES,
                    body,
                    "high",
                    ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT,
                )
            },
            FallbackCase(
                "/gemini/v1beta/models/gemini-fallback:generateContent",
                "gemini-fallback",
                geminiBase.format("keep-question-gemini"),
            ) { body ->
                AgentSseTransport.applyingReasoningParametersIfPossible(
                    FfiProtocolFamily.GEMINI_GENERATE_CONTENT,
                    body,
                    "high",
                    ReasoningParameterStyle.GEMINI_THINKING_LEVEL,
                )
            },
            FallbackCase(
                "/ollama/v1/chat/completions",
                "ollama-fallback",
                ollamaBase.format("ollama-fallback", "keep-question-ollama"),
            ) { body ->
                AgentSseTransport.applyingReasoningParametersIfPossible(
                    FfiProtocolFamily.OPEN_AI_COMPATIBLE,
                    body,
                    ModelReasoningCapability.SENTINEL_ON,
                    ReasoningParameterStyle.OLLAMA_THINK,
                )
            },
        )
        for ((path, model, baseBody, withReasoning) in fallbackCases) {
            val firstBody = withReasoning(baseBody)
            assertFalse(firstBody == baseBody)
            val (firstCode, firstResp) = post(path, firstBody)
            assertEquals(400, firstCode)
            assertTrue(LlmHttpClient.shouldStripReasoningOnError(firstCode, firstResp))
            // Retry drops only reasoning; original messages/question are preserved byte-for-byte.
            val retryBody = baseBody
            assertFalse(retryBody.contains("reasoning"))
            assertFalse(retryBody.contains("thinking"))
            assertFalse(retryBody.contains("output_config"))
            assertFalse(retryBody.contains("\"think\""))
            val (retryCode, retryResp) = post(path, retryBody)
            assertEquals(200, retryCode)
            val expectedQuestion = JSONObject(retryBody).let { obj ->
                when {
                    obj.has("contents") -> obj.getJSONArray("contents").getJSONObject(0)
                        .getJSONArray("parts").getJSONObject(0).getString("text")
                    else -> obj.getJSONArray("messages").getJSONObject(0).getString("content")
                }
            }
            assertTrue(retryResp.contains("fixture-reply: $expectedQuestion"))
            val (_, stateBody) = get("/__state")
            val attempts = JSONObject(stateBody).getJSONObject("attempts")
            assertEquals(2, attempts.getInt("$path|$model"))
            assertTrue(JSONObject(stateBody).getJSONArray("rejected_models").toString().contains(model))
        }
    }
}
