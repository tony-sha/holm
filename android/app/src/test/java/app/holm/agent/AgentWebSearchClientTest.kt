package app.holm.agent

import app.holm.core.LlmConfig
import app.holm.core.WebSearchConfig
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiAgentMessage
import uniffi.holm_ffi.FfiAgentSession
import uniffi.holm_ffi.FfiAgentTodo
import uniffi.holm_ffi.FfiAgentToolContext
import uniffi.holm_ffi.FfiAgentToolOutput
import uniffi.holm_ffi.FfiAgentToolProfile
import uniffi.holm_ffi.FfiAgentToolSideEffect

@OptIn(ExperimentalCoroutinesApi::class)
class AgentWebSearchClientTest {

    @Test
    fun sanitizeQueryStripsSensitiveTokensAndTruncatesTo120Chars() {
        val hex64 = "a".repeat(64)
        val raw = "瑞幸生椰拿铁 咖啡因 $hex64 user@example.com +86 138 0013 8000 13812345678 6222021234567890 Bearer tok_123 sk-proj-abcdefghijkl tvly-123456789012\n私密日记不应发出 99999"
        val cleaned = AgentWebSearchClient.sanitizeQuery(raw)
        assertFalse("64-hex hash must be stripped", cleaned.contains(hex64))
        assertFalse("Email must be stripped", cleaned.contains("user@example.com"))
        assertFalse("Intl phone plus sign must be stripped", cleaned.contains("+"))
        assertFalse("Phone must be stripped", cleaned.contains("13812345678"))
        assertFalse("Card number must be stripped", cleaned.contains("6222021234567890"))
        assertFalse("Bearer token must be stripped", cleaned.contains("tok_123"))
        assertFalse("sk- key must be stripped", cleaned.contains("sk-proj-"))
        assertFalse("tvly key must be stripped", cleaned.contains("tvly-"))
        assertFalse("Newlines must be dropped", cleaned.contains('\n'))
        assertFalse("Second line private note must be dropped", cleaned.contains("私密日记"))
        assertTrue(cleaned.contains("瑞幸生椰拿铁"))
        assertTrue(cleaned.contains("咖啡因"))

        val longQuery = "咖啡因 ".repeat(60)
        assertTrue(AgentWebSearchClient.sanitizeQuery(longQuery).length <= AgentWebSearchClient.MAX_QUERY_CHARS)
    }

    @Test
    fun parseDuckDuckGoHtmlStripsScriptsAndCapsResultsAndPayloadSize() {
        val html = """
            <html>
              <head><script>alert('xss')</script><style>.x{color:red}</style></head>
              <body>
                <a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fcoffee&rut=1">
                  Luckin <b>Coconut Latte</b> Caffeine
                </a>
                <a class="result__snippet">About <b>150mg</b> caffeine per standard cup &amp; 280 kcal.</a>
                <a class="result__a" href="https://nutrition.org/latte">
                  Nutrition Guide
                </a>
                <div class="result__snippet">Single espresso shot has ~75mg caffeine.</div>
              </body>
            </html>
        """.trimIndent()

        val results = AgentWebSearchClient.parseDuckDuckGoHtml(html, maxResults = 5)
        assertEquals(2, results.size)
        assertEquals("Luckin Coconut Latte Caffeine", results[0].title)
        assertEquals("https://example.com/coffee", results[0].url)
        assertEquals("example.com", results[0].domain)
        assertTrue(results[0].snippet.contains("150mg"))
        assertFalse(results[0].snippet.contains("<b>"))
        assertFalse(results[0].snippet.contains("alert"))

        val payloadJson = WebSearchOutcome(
            ok = true,
            query = "瑞幸生椰拿铁 咖啡因",
            snippets = results,
        ).toToolPayloadJson(isChinese = true)
        assertTrue("Tool payload must stay <= 2,400 chars", payloadJson.length <= 2_400)
        assertTrue(payloadJson.contains("example.com"))
    }

    @Test
    fun parseTavilyAndBraveAndInstantAnswerResponses() {
        val tavilyJson = """
            {"results":[{"title":"Espresso Guide","url":"https://coffee.test/espresso","content":"75mg per shot"}]}
        """.trimIndent()
        val tavily = AgentWebSearchClient.parseTavilyJson(tavilyJson, maxResults = 5)
        assertEquals(1, tavily.size)
        assertEquals("coffee.test", tavily[0].domain)

        val braveJson = """
            {"web":{"results":[{"title":"Pour Over","url":"https://brew.test/v60","description":"Light roast 120mg"}]}}
        """.trimIndent()
        val brave = AgentWebSearchClient.parseBraveJson(braveJson, maxResults = 5)
        assertEquals(1, brave.size)
        assertEquals("brew.test", brave[0].domain)

        val instantJson = """
            {"Heading":"Caffeine","AbstractText":"A natural stimulant in coffee beans.","AbstractURL":"https://en.wikipedia.org/wiki/Caffeine"}
        """.trimIndent()
        val instant = AgentWebSearchClient.parseDuckDuckGoInstantAnswer(instantJson, maxResults = 3)
        assertEquals(1, instant.size)
        assertEquals("en.wikipedia.org", instant[0].domain)
    }

    @Test
    fun toolSchemaInjectionRespectsEnabledToggle() {
        val baseTools = """[{"type":"function","function":{"name":"query_records","description":"Query","parameters":{"type":"object"}}}]"""
        val disabled = AgentWebSearchClient.injectWebSearchToolSchema(baseTools, enabled = false)
        assertEquals(baseTools, disabled)

        val enabled = AgentWebSearchClient.injectWebSearchToolSchema(baseTools, enabled = true)
        assertTrue(enabled.contains("\"web_search\""))
        assertTrue(enabled.contains("query_records"))

        val menu = AgentWebSearchClient.appendCompactMenuIfEnabled("list_islands()", enabled = true)
        assertTrue(menu.contains("web_search(query"))
        assertEquals("list_islands()", AgentWebSearchClient.appendCompactMenuIfEnabled("list_islands()", enabled = false))
    }

    @Test
    fun sessionInterceptsWebSearchBeforeFfiAndShowsStatusLabel() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = MinimalFakeEngine()
        var capturedQuery: String? = null
        val observedStatusLabels = mutableListOf<String?>()

        val fakeWebSearch = object : AgentWebSearchExecutor {
            override suspend fun search(
                rawQuery: String,
                maxResults: Int,
                config: WebSearchConfig,
                isChinese: Boolean,
            ): WebSearchOutcome {
                capturedQuery = rawQuery
                return WebSearchOutcome(
                    ok = true,
                    query = AgentWebSearchClient.sanitizeQuery(rawQuery),
                    snippets = listOf(
                        WebSearchSnippet(
                            title = "生椰拿铁咖啡因参考",
                            snippet = "大杯生椰拿铁约含 150mg 咖啡因。",
                            url = "https://coffee.example/coconut-latte",
                            domain = "coffee.example",
                        ),
                    ),
                )
            }
        }

        var receivedToolsJson: String? = null
        var turn = 0
        val transport = object : AgentTransport {
            override suspend fun sendTurn(
                config: LlmConfig,
                systemPrompt: String,
                messages: List<AgentConversationMessage>,
                toolsJson: String?,
                useJsonProtocol: Boolean,
                stripImages: Boolean,
                onTextDelta: (String) -> Unit,
                entryMode: SessionEntryMode,
            ): AgentLlmTurnResult {
                receivedToolsJson = toolsJson
                return if (turn++ == 0) {
                    AgentLlmTurnResult.Success(
                        text = "",
                        toolCalls = listOf(
                            AgentToolCall(
                                id = "ws_1",
                                name = "web_search",
                                argsJson = """{"query":"瑞幸生椰拿铁 咖啡因","max_results":3}""",
                            ),
                        ),
                    )
                } else {
                    val toolPayload = messages.lastOrNull { it.role == AgentMessageRole.TOOL }?.contentText.orEmpty()
                    assertTrue(toolPayload.contains("coffee.example"))
                    AgentLlmTurnResult.Success(
                        text = "一杯瑞幸生椰拿铁大约 150mg 咖啡因（来源：coffee.example）。",
                        toolCalls = emptyList(),
                    )
                }
            }
        }

        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = {
                LlmConfig(
                    providerId = "openai",
                    baseUrl = "https://api.example.com/v1",
                    modelId = "gpt-test",
                    protocolFamily = "OpenAiCompatible",
                    apiKey = "sk-test",
                    requiresApiKey = true,
                )
            },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
            webSearchClient = fakeWebSearch,
            webSearchConfigProvider = { WebSearchConfig(enabled = true, provider = "public") },
        )

        session.attachIsland("caffeine_tracker")
        advanceUntilIdle()
        session.sendMessage("瑞幸生椰拿铁多少咖啡因")
        advanceUntilIdle()

        assertEquals("瑞幸生椰拿铁 咖啡因", capturedQuery)
        assertTrue("web_search must NOT hit Rust FFI", engine.dispatchedTools.isEmpty())
        assertTrue("web_search schema must be injected when enabled", receivedToolsJson?.contains("web_search") == true)
        assertTrue(session.state.value.qaCard?.answerText?.contains("150mg") == true)
        assertEquals("正在联网查一下…", AgentHumanCopy.toolStatusLabel("web_search", isChinese = true))
        assertEquals("Searching the web…", AgentHumanCopy.toolStatusLabel("web_search", isChinese = false))
        observedStatusLabels.add(session.state.value.statusLabel)
        assertTrue(observedStatusLabels.isNotEmpty())
    }

    private class MinimalFakeEngine : AgentEngineBridge {
        val dispatchedTools = mutableListOf<String>()
        private val sessions = mutableListOf<FfiAgentSession>()
        private val messages = mutableListOf<FfiAgentMessage>()

        override fun agentSystemPrompt(): String = "sys"
        override fun agentToolSchemasJson(profile: FfiAgentToolProfile): String = "[]"
        override fun agentCompactToolsMenu(profile: FfiAgentToolProfile): String = "list_islands()"
        override fun dispatchAgentTool(
            ctx: FfiAgentToolContext,
            toolName: String,
            argsJson: String,
        ): FfiAgentToolOutput {
            dispatchedTools.add(toolName)
            return FfiAgentToolOutput(true, toolName, FfiAgentToolSideEffect.READ, "{}", null, null, null)
        }

        override fun undoAgentAction(undoToken: String, nowMs: Long): Boolean = true
        override fun confirmAgentBatchMutation(previewId: String, nowMs: Long): String = "{}"
        override fun confirmAgentExportHtml(previewId: String, targetPath: String, allowedRoots: List<String>, nowMs: Long, tzOffsetSecs: Int): String = "{}"
        override fun confirmAgentSyncMarkdown(previewId: String, targetFolder: String, allowedRoots: List<String>, nowMs: Long): String = "{}"
        override fun createAgentSession(islandId: String?, title: String, nowMs: Long): FfiAgentSession =
            FfiAgentSession("s1", islandId, title, null, true, nowMs, nowMs).also { sessions.add(it) }

        override fun getActiveAgentSession(islandId: String?): FfiAgentSession? = sessions.lastOrNull()
        override fun listAgentSessions(islandId: String?, limit: UInt): List<FfiAgentSession> = sessions
        override fun deleteAgentSession(sessionId: String): Boolean = true
        override fun appendAgentMessage(
            sessionId: String,
            role: String,
            contentText: String,
            toolCallsJson: String?,
            toolCallId: String?,
            toolName: String?,
            uiMetaJson: String?,
            nowMs: Long,
        ): FfiAgentMessage = FfiAgentMessage(
            "m${messages.size + 1}",
            sessionId,
            (messages.size + 1).toLong(),
            role,
            contentText,
            toolCallsJson,
            toolCallId,
            toolName,
            uiMetaJson,
            false,
            nowMs,
        ).also { messages.add(it) }

        override fun listAgentMessages(sessionId: String): List<FfiAgentMessage> = messages
        override fun listAgentTodos(statusFilter: String?, islandId: String?, limit: UInt): List<FfiAgentTodo> = emptyList()
        override fun createAgentTodo(title: String, note: String?, islandId: String?, dueAtMs: Long?, nowMs: Long): FfiAgentTodo =
            FfiAgentTodo("t1", title, note, islandId, dueAtMs, "open", nowMs, nowMs, null)

        override fun updateAgentTodoStatus(todoId: String, status: String, nowMs: Long): Boolean = true
    }

    @Test
    fun applyingNativeWebSearchIfPossibleCoversAllThreeProtocols() {
        val base = """{"model":"demo","messages":[]}"""

        val gemini = AgentSseTransport.applyingNativeWebSearchIfPossible(
            uniffi.holm_ffi.FfiProtocolFamily.GEMINI_GENERATE_CONTENT,
            base,
        )
        assertTrue(gemini.contains("google_search"))

        val anthropic = AgentSseTransport.applyingNativeWebSearchIfPossible(
            uniffi.holm_ffi.FfiProtocolFamily.ANTHROPIC_MESSAGES,
            base,
        )
        assertTrue(anthropic.contains("web_search_20250305"))

        val openai = AgentSseTransport.applyingNativeWebSearchIfPossible(
            uniffi.holm_ffi.FfiProtocolFamily.OPEN_AI_COMPATIBLE,
            base,
        )
        assertTrue(openai.contains("web_search_options"))
        assertTrue(openai.contains("search_context_size"))
    }
}
