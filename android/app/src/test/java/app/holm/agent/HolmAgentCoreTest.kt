package app.holm.agent

import app.holm.core.LlmConfig
import app.holm.primitives.FormFieldProvenance
import app.holm.primitives.HolmFormHelpers
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiAgentMessage
import uniffi.holm_ffi.FfiAgentSession
import uniffi.holm_ffi.FfiAgentTodo
import uniffi.holm_ffi.FfiAgentToolContext
import uniffi.holm_ffi.FfiAgentToolOutput
import uniffi.holm_ffi.FfiAgentToolProfile
import uniffi.holm_ffi.FfiAgentToolSideEffect
import uniffi.holm_ffi.FfiHolmValue

@OptIn(ExperimentalCoroutinesApi::class)
class HolmAgentCoreTest {

    private val configuredLlm = LlmConfig(
        providerId = "openai",
        baseUrl = "https://api.example.com/v1",
        modelId = "gpt-test",
        protocolFamily = "OpenAiCompatible",
        apiKey = "sk-test-key",
        requiresApiKey = true,
    )

    private class FakeEngine : AgentEngineBridge {
        val sessions = mutableListOf<FfiAgentSession>()
        val messages = mutableListOf<FfiAgentMessage>()
        val dispatched = mutableListOf<Pair<String, String>>()
        val uiMetas = mutableListOf<String?>()
        var dispatchHandler: (FfiAgentToolContext, String, String) -> FfiAgentToolOutput = { _, name, _ ->
            FfiAgentToolOutput(
                ok = true,
                toolName = name,
                sideEffect = FfiAgentToolSideEffect.READ,
                payloadJson = "{\"ok\":true}",
                undoToken = null,
                previewId = null,
                errorCode = null,
            )
        }
        var undoCalledWith: String? = null

        override fun agentSystemPrompt(): String = "system prompt"
        override fun agentToolSchemasJson(profile: FfiAgentToolProfile): String = "[]"
        override fun agentCompactToolsMenu(profile: FfiAgentToolProfile): String = "list_islands()"
        override fun dispatchAgentTool(
            ctx: FfiAgentToolContext,
            toolName: String,
            argsJson: String,
        ): FfiAgentToolOutput {
            dispatched.add(toolName to argsJson)
            return dispatchHandler(ctx, toolName, argsJson)
        }

        override fun undoAgentAction(undoToken: String, nowMs: Long): Boolean {
            undoCalledWith = undoToken
            return true
        }

        override fun confirmAgentBatchMutation(previewId: String, nowMs: Long): String = "{\"applied\":true}"
        override fun confirmAgentExportHtml(
            previewId: String,
            targetPath: String,
            allowedRoots: List<String>,
            nowMs: Long,
            tzOffsetSecs: Int,
        ): String = "{\"exported\":true}"

        override fun confirmAgentSyncMarkdown(
            previewId: String,
            targetFolder: String,
            allowedRoots: List<String>,
            nowMs: Long,
        ): String = "{\"synced\":true}"

        override fun createAgentSession(islandId: String?, title: String, nowMs: Long): FfiAgentSession {
            val s = FfiAgentSession(
                sessionId = "sess_${sessions.size + 1}",
                islandId = islandId,
                title = title,
                compactSummary = null,
                isActive = true,
                createdAt = nowMs,
                updatedAt = nowMs,
            )
            sessions.add(s)
            return s
        }

        override fun getActiveAgentSession(islandId: String?): FfiAgentSession? =
            sessions.lastOrNull { it.islandId == islandId && it.isActive }

        override fun listAgentSessions(islandId: String?, limit: UInt): List<FfiAgentSession> =
            sessions.filter { it.islandId == islandId }.take(limit.toInt())

        override fun deleteAgentSession(sessionId: String): Boolean =
            sessions.removeAll { it.sessionId == sessionId }

        override fun appendAgentMessage(
            sessionId: String,
            role: String,
            contentText: String,
            toolCallsJson: String?,
            toolCallId: String?,
            toolName: String?,
            uiMetaJson: String?,
            nowMs: Long,
        ): FfiAgentMessage {
            uiMetas.add(uiMetaJson)
            val m = FfiAgentMessage(
                messageId = "msg_${messages.size + 1}",
                sessionId = sessionId,
                seq = (messages.size + 1).toLong(),
                role = role,
                contentText = contentText,
                toolCallsJson = toolCallsJson,
                toolCallId = toolCallId,
                toolName = toolName,
                uiMetaJson = uiMetaJson,
                isCompacted = false,
                createdAt = nowMs,
            )
            messages.add(m)
            return m
        }

        override fun listAgentMessages(sessionId: String): List<FfiAgentMessage> =
            messages.filter { it.sessionId == sessionId }

        override fun listAgentTodos(statusFilter: String?, islandId: String?, limit: UInt): List<FfiAgentTodo> =
            emptyList()

        override fun createAgentTodo(
            title: String,
            note: String?,
            islandId: String?,
            dueAtMs: Long?,
            nowMs: Long,
        ): FfiAgentTodo = FfiAgentTodo(
            todoId = "todo_1",
            title = title,
            note = note,
            islandId = islandId,
            dueAtMs = dueAtMs,
            status = "open",
            createdAt = nowMs,
            updatedAt = nowMs,
            completedAt = null,
        )

        override fun updateAgentTodoStatus(todoId: String, status: String, nowMs: Long): Boolean = true
        override fun islandDisplayName(islandId: String): String =
            if (islandId == "coffee") "咖啡因雷达" else islandId
    }

    private class FakeTransport(
        private val handler: suspend (
            turnIndex: Int,
            messages: List<AgentConversationMessage>,
            useJsonProtocol: Boolean,
            stripImages: Boolean,
        ) -> AgentLlmTurnResult,
    ) : AgentTransport {
        var calls = 0
        val receivedJsonFlags = mutableListOf<Boolean>()
        val receivedStripFlags = mutableListOf<Boolean>()
        val receivedMessages = mutableListOf<List<AgentConversationMessage>>()

        override suspend fun sendTurn(
            config: LlmConfig,
            systemPrompt: String,
            messages: List<AgentConversationMessage>,
            toolsJson: String?,
            useJsonProtocol: Boolean,
            stripImages: Boolean,
            onTextDelta: (String) -> Unit,
        ): AgentLlmTurnResult {
            val idx = calls++
            receivedJsonFlags.add(useJsonProtocol)
            receivedStripFlags.add(stripImages)
            receivedMessages.add(messages.toList())
            val res = handler(idx, messages, useJsonProtocol, stripImages)
            if (res is AgentLlmTurnResult.Success && res.text.isNotEmpty() && !useJsonProtocol) {
                onTextDelta(res.text)
            }
            return res
        }
    }

    @Test
    fun infiniteLoopExceedsLegacySixTurnCap() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine()
        val transport = FakeTransport { idx, _, _, _ ->
            if (idx < 8) {
                AgentLlmTurnResult.Success(
                    text = "",
                    toolCalls = listOf(AgentToolCall(id = "c$idx", name = "query_records", argsJson = "{\"step\":$idx}")),
                )
            } else {
                AgentLlmTurnResult.Success(text = "All 8 steps finished cleanly.", toolCalls = emptyList())
            }
        }
        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )
        session.attachIsland("coffee")
        advanceUntilIdle()

        session.sendMessage("Do 8 steps")
        advanceUntilIdle()

        assertEquals(8, engine.dispatched.size)
        assertEquals(9, session.state.value.turnCount)
        assertFalse(session.state.value.isRunning)
        assertFalse(session.state.value.pausedForMaxTurns)
        assertEquals("All 8 steps finished cleanly.", session.state.value.qaCard?.answerText)
    }

    @Test
    fun stallDetectorPausesAfterThreeIdenticalErrors() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine().apply {
            dispatchHandler = { _, name, _ ->
                FfiAgentToolOutput(
                    ok = false,
                    toolName = name,
                    sideEffect = FfiAgentToolSideEffect.READ,
                    payloadJson = "{\"error\":\"boom\"}",
                    undoToken = null,
                    previewId = null,
                    errorCode = "SAME_ERROR",
                )
            }
        }
        val transport = FakeTransport { idx, _, _, _ ->
            AgentLlmTurnResult.Success(
                text = "",
                toolCalls = listOf(AgentToolCall(id = "err_$idx", name = "query_records", argsJson = "{}")),
            )
        }
        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )
        session.attachIsland("coffee")
        advanceUntilIdle()

        session.sendMessage("trigger stall")
        advanceUntilIdle()

        assertEquals(3, engine.dispatched.size)
        assertFalse(session.state.value.isRunning)
        assertNotNull(session.state.value.notice)
        val msg = session.state.value.notice!!.message
        assertFalse(msg.contains("停滞熔断"))
        assertFalse(msg.contains("Stall", ignoreCase = true))
        assertTrue(msg.contains("换种说法"))
    }

    @Test
    fun steeringMessageInjectedBeforeNextTurn() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val gate = CompletableDeferred<Unit>()
        val engine = FakeEngine()
        lateinit var session: HolmAgentSession
        val transport = FakeTransport { idx, messages, _, _ ->
            if (idx == 0) {
                // Pause mid-run so user can queue steering text before turn 2 starts.
                session.sendMessage("换成和纸手账")
                gate.complete(Unit)
                AgentLlmTurnResult.Success(
                    text = "",
                    toolCalls = listOf(AgentToolCall(id = "t1", name = "get_island_schema", argsJson = "{}")),
                )
            } else {
                val hasSteer = messages.any { it.role == AgentMessageRole.USER && it.contentText.contains("换成和纸手账") }
                assertTrue("Expected steering message injected before turn 2", hasSteer)
                AgentLlmTurnResult.Success(text = "Switched to washi journal.", toolCalls = emptyList())
            }
        }
        session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )
        session.attachIsland("coffee")
        advanceUntilIdle()

        session.sendMessage("换个主题")
        advanceUntilIdle()

        assertTrue(gate.isCompleted)
        assertEquals(0, session.state.value.steeringQueuedCount)
        assertEquals("Switched to washi journal.", session.state.value.qaCard?.answerText)
    }

    @Test
    fun stopCancelsSlowStreamAndPreservesUndoToast() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine().apply {
            dispatchHandler = { _, name, _ ->
                FfiAgentToolOutput(
                    ok = true,
                    toolName = name,
                    sideEffect = FfiAgentToolSideEffect.WRITE_UNDOABLE,
                    payloadJson = "{\"island_id\":\"coffee\",\"routed_from_other_island\":true}",
                    undoToken = "undo_123",
                    previewId = null,
                    errorCode = null,
                )
            }
        }
        val transport = FakeTransport { idx, _, _, _ ->
            if (idx == 0) {
                AgentLlmTurnResult.Success(
                    text = "",
                    toolCalls = listOf(AgentToolCall(id = "w1", name = "add_record", argsJson = "{}")),
                )
            } else {
                delay(60_000L)
                AgentLlmTurnResult.Success(text = "Should never arrive", toolCalls = emptyList())
            }
        }
        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )
        session.attachIsland("studio")
        advanceUntilIdle()

        session.sendMessage("喝了杯冰美式")
        testScheduler.advanceTimeBy(100L)
        assertTrue(session.state.value.isRunning)
        assertEquals("undo_123", session.state.value.toast?.undoToken)
        assertTrue(session.state.value.toast?.routedFromOtherIsland == true)

        session.stop()
        advanceUntilIdle()

        assertFalse(session.state.value.isRunning)
        // Undo toast from already-completed write must survive Stop.
        assertEquals("undo_123", session.state.value.toast?.undoToken)
        assertTrue(session.state.value.toast!!.message.contains("咖啡因雷达"))
    }

    @Test
    fun maxTurnsPausesAtCapAndContinueExtendsBudget() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine()
        val transport = FakeTransport { idx, _, _, _ ->
            if (idx < 32) {
                AgentLlmTurnResult.Success(
                    text = "",
                    toolCalls = listOf(AgentToolCall(id = "q$idx", name = "list_islands", argsJson = "{}")),
                )
            } else {
                AgentLlmTurnResult.Success(text = "Done after continue", toolCalls = emptyList())
            }
        }
        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )
        session.attachIsland("coffee")
        advanceUntilIdle()

        session.sendMessage("keep checking")
        advanceUntilIdle()

        assertTrue(session.state.value.pausedForMaxTurns)
        assertEquals(30, session.state.value.turnCount)

        session.continueAfterMaxTurns()
        advanceUntilIdle()

        assertFalse(session.state.value.pausedForMaxTurns)
        assertEquals("Done after continue", session.state.value.qaCard?.answerText)
    }

    @Test
    fun compactionFoldsOldToolPayloadsAtSixtyPercentAndPreservesPairing() {
        val bigPayload = "{\"rows\":\"" + "x".repeat(4_000) + "\"}"
        val messages = buildList {
            add(AgentConversationMessage(role = AgentMessageRole.USER, contentText = "start"))
            for (i in 0 until 8) {
                add(
                    AgentConversationMessage(
                        role = AgentMessageRole.ASSISTANT,
                        contentText = "",
                        toolCalls = listOf(AgentToolCall(id = "call_$i", name = "query_records", argsJson = "{}")),
                    ),
                )
                add(
                    AgentConversationMessage(
                        role = AgentMessageRole.TOOL,
                        contentText = bigPayload,
                        toolCallId = "call_$i",
                        toolName = "query_records",
                    ),
                )
            }
        }
        val (compacted, changed) = AgentLoopMechanics.compactIfNeeded(
            systemPrompt = "sys",
            messages = messages,
            contextWindowTokens = 8_000,
            keepRecent = 4,
        )
        assertTrue(changed)
        assertEquals(messages.size, compacted.size)
        // Older tool payload compacted; recent tail untouched.
        assertTrue(compacted[2].isCompacted)
        assertTrue(compacted[2].contentText.contains("\"compacted\":true"))
        assertEquals("call_0", compacted[2].toolCallId)
        assertFalse(compacted.last().isCompacted)
        assertEquals(bigPayload, compacted.last().contentText)
    }

    @Test
    fun jsonProtocolFallbackHandles400And200EnvelopeAndCapsParallelCalls() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine()
        val transport = FakeTransport { idx, _, useJson, _ ->
            when (idx) {
                0 -> AgentLlmTurnResult.Failure(
                    errorMessage = "tools unsupported",
                    httpStatus = 400,
                    shouldFallbackJsonProtocol = true,
                )
                1 -> {
                    assertTrue(useJson)
                    AgentLlmTurnResult.Success(
                        text = "{\"action\":\"tool_calls\",\"calls\":[" +
                            (1..7).joinToString(",") { "{\"id\":\"j$it\",\"tool\":\"list_islands\",\"args\":{}}" } +
                            "]}",
                        toolCalls = emptyList(),
                        usedJsonProtocol = true,
                    )
                }
                else -> AgentLlmTurnResult.Success(
                    text = "{\"action\":\"final\",\"reply\":\"完成整理。\"}",
                    toolCalls = emptyList(),
                    usedJsonProtocol = true,
                )
            }
        }
        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )
        session.attachIsland("coffee")
        advanceUntilIdle()

        session.sendMessage("check islands")
        advanceUntilIdle()

        assertTrue(session.state.value.jsonProtocolActive)
        // Parallel call cap = 5 per Design v3 P1-7.
        assertEquals(5, engine.dispatched.size)
        assertEquals("完成整理。", session.state.value.qaCard?.answerText)
    }

    @Test
    fun plainTextModelImageRejectionStripsDataUrlAndKeepsLocalAttachmentRef() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val hexRef = "a".repeat(64)
        val engine = FakeEngine()
        val transport = FakeTransport { idx, _, _, stripImages ->
            if (idx == 0) {
                assertFalse(stripImages)
                AgentLlmTurnResult.Failure(
                    errorMessage = "image_url not supported",
                    httpStatus = 422,
                    shouldStripImages = true,
                )
            } else {
                assertTrue(stripImages)
                AgentLlmTurnResult.Success(text = "已按文字继续处理。", toolCalls = emptyList())
            }
        }
        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )
        session.attachIsland("coffee")
        advanceUntilIdle()

        session.attachPendingImage(
            AgentPendingImage(
                attachmentId = hexRef,
                mainJpegBytes = byteArrayOf(1, 2, 3),
                thumbJpegBytes = byteArrayOf(4, 5),
                width = 640,
                height = 480,
                dataUrl = "data:image/jpeg;base64,AQID",
            ),
        )
        session.sendMessage("帮我看看这张图")
        advanceUntilIdle()

        assertEquals(hexRef, session.state.value.pendingImage?.attachmentId)
        assertTrue(session.state.value.notice!!.message.contains("保留本地图片"))
        // ui_meta_json must NEVER contain base64 or raw image bytes.
        assertTrue(engine.uiMetas.none { it?.contains("base64") == true })
        assertTrue(engine.uiMetas.any { it?.contains(hexRef) == true })
    }

    @Test
    fun smartFormFillProtectsManualFieldsAndMarksEstimatedOnly() {
        val currentDraft = mapOf<String, FfiHolmValue>(
            "drink" to FfiHolmValue.Text("东方树叶乌龙茶"),
            "volume_ml" to FfiHolmValue.Int(500L),
        )
        val rawResultJson = """
            {
              "fields": {
                "drink": "冰美式",
                "volume_ml": 355,
                "caffeine_mg": 85,
                "category": "tea"
              },
              "sources": {
                "drink": "extracted",
                "volume_ml": "extracted",
                "caffeine_mg": "estimated",
                "category": "extracted"
              },
              "estimation_notes": {
                "caffeine_mg": "500ml 无糖乌龙茶常见咖啡因约 75–95mg"
              },
              "quick_adjustments": [
                {"field": "caffeine_mg", "label": "淡茶 55mg", "value": 55},
                {"field": "caffeine_mg", "label": "浓茶 110mg", "value": 110}
              ]
            }
        """.trimIndent()
        val parsed = HolmFormHelpers.parseSmartFormFillResult(rawResultJson)
        val (mergedDraft, mergedSources, newlyFilled, undoSnap) = HolmFormHelpers.applySmartFormFill(
            currentDraft = currentDraft,
            currentSources = emptyMap(),
            currentNotes = emptyMap(),
            currentAdjustments = emptyList(),
            outcome = parsed,
        )

        // Manual values must be silently protected (never overwritten).
        assertEquals(FfiHolmValue.Text("东方树叶乌龙茶"), mergedDraft["drink"])
        assertEquals(FfiHolmValue.Int(500L), mergedDraft["volume_ml"])
        assertEquals(FormFieldProvenance.MANUAL, mergedSources["drink"])
        assertEquals(FormFieldProvenance.MANUAL, mergedSources["volume_ml"])

        // Extracted vs Estimated tracked accurately.
        assertEquals(FfiHolmValue.Text("tea"), mergedDraft["category"])
        assertEquals(FormFieldProvenance.EXTRACTED, mergedSources["category"])
        assertEquals(FfiHolmValue.Int(85L), mergedDraft["caffeine_mg"])
        assertEquals(FormFieldProvenance.ESTIMATED, mergedSources["caffeine_mg"])
        assertEquals(setOf("caffeine_mg", "category"), newlyFilled)
        assertEquals(2, parsed.quickAdjustments.size)

        // Undo snapshot restores pre-fill draft cleanly.
        assertNull(undoSnap.previousDraft["caffeine_mg"])
        assertEquals(FfiHolmValue.Text("东方树叶乌龙茶"), undoSnap.previousDraft["drink"])
    }

    @Test
    fun onDeviceVoiceAvailabilityAndImageScalingLimits() {
        assertEquals(
            VoiceInputAvailability.READY,
            OnDeviceVoiceAvailability.resolve(hasRecordAudioPermission = true, isRecognitionServiceAvailable = true),
        )
        assertEquals(
            VoiceInputAvailability.PERMISSION_NEEDED,
            OnDeviceVoiceAvailability.resolve(hasRecordAudioPermission = false, isRecognitionServiceAvailable = true),
        )
        assertEquals(
            VoiceInputAvailability.UNAVAILABLE,
            OnDeviceVoiceAvailability.resolve(hasRecordAudioPermission = true, isRecognitionServiceAvailable = false),
        )
        assertEquals(1280 to 960, AgentImageResizer.computeScaledSize(4000, 3000))
        assertEquals(960 to 1280, AgentImageResizer.computeScaledSize(3000, 4000))
        assertEquals(800 to 600, AgentImageResizer.computeScaledSize(800, 600))
    }

    @Test
    fun humanCopyContainsZeroBannedEngineeringJargon() {
        val banned = listOf(
            "内置无限 Loop",
            "Agent Loop",
            "Holm Shaper",
            "持久化会话",
            "Compaction",
            "Token",
            "停滞熔断",
            "Stall Detection",
            "max_turns",
            "dry_run_preview",
            "Schema-on-Write",
            "手填已锁定",
            "get_island_schema",
            "add_record",
            "patch_island",
        )
        val samples = buildList {
            add(AgentHumanCopy.stallPausedMessage(true))
            add(AgentHumanCopy.stallPausedMessage(false))
            add(AgentHumanCopy.maxTurnsPausedMessage(true))
            add(AgentHumanCopy.imageFallbackNotice(true))
            add(AgentHumanCopy.compactedNotice(true))
            add(AgentHumanCopy.connectModelTitle(true))
            add(AgentHumanCopy.connectModelBody(true))
            listOf(
                "list_islands", "get_island_schema", "query_records", "aggregate_records",
                "get_recent_activity", "add_record", "update_record", "delete_record",
                "propose_batch_mutation", "set_theme", "patch_island", "dry_run_preview",
            ).forEach {
                add(AgentHumanCopy.toolStatusLabel(it, true))
                add(AgentHumanCopy.toolStatusLabel(it, false))
            }
        }
        for (text in samples) {
            for (term in banned) {
                assertFalse("Banned term '$term' leaked in user copy: '$text'", text.contains(term, ignoreCase = true))
            }
        }
    }

    @Test
    fun sseAccumulatorJoinsMultiChunkIndexedAndAnthropicBlockIndexArgs() {
        val acc = AndroidToolCallDeltaAccumulator()
        // OpenAI parallel chunk 0 + Anthropic text-block-offset chunk 1 (`idx_1:toolu_01`)
        acc.ingest(listOf(AgentToolCall(id = "call_first", name = "query_records", argsJson = "{\"isl")))
        acc.ingest(listOf(AgentToolCall(id = "idx_0", name = "", argsJson = "and_id\":\"a\"}")))
        acc.ingest(listOf(AgentToolCall(id = "idx_1:toolu_01", name = "set_theme", argsJson = "")))
        acc.ingest(listOf(AgentToolCall(id = "idx_1", name = "", argsJson = "{\"style\":\"retro_")))
        acc.ingest(listOf(AgentToolCall(id = "idx_1", name = "", argsJson = "arcade\"}")))

        val calls = acc.finalizedCalls()
        assertEquals(2, calls.size)
        assertEquals("call_first", calls[0].id)
        assertEquals("query_records", calls[0].name)
        assertEquals("{\"island_id\":\"a\"}", calls[0].argsJson)
        assertEquals("toolu_01", calls[1].id)
        assertEquals("set_theme", calls[1].name)
        assertEquals("{\"style\":\"retro_arcade\"}", calls[1].argsJson)
    }
}
