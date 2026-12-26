package app.holm.agent

import app.holm.core.LlmConfig
import app.holm.network.LlmHttpClient
import app.holm.network.ModelReasoningCapability
import app.holm.network.ReasoningCapabilitySupport
import app.holm.network.ReasoningParameterStyle
import app.holm.primitives.FormFieldProvenance
import app.holm.primitives.HolmFormHelpers
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import uniffi.holm_ffi.FfiAgentMessage
import uniffi.holm_ffi.FfiAgentSession
import uniffi.holm_ffi.FfiAgentTodo
import uniffi.holm_ffi.FfiAgentToolContext
import uniffi.holm_ffi.FfiAgentToolOutput
import uniffi.holm_ffi.FfiAgentToolProfile
import uniffi.holm_ffi.FfiAgentToolSideEffect
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiProtocolFamily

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
        // Item115 P2: controllable pending-image save for runLoop writeback tests.
        var savePendingImageHandler: ((AgentPendingImage, Long) -> String?)? = null
        var undoCalledWith: String? = null
        val entryRequests = mutableListOf<SessionEntryRequest>()
        val toolSchemaModeRequests = mutableListOf<SessionEntryMode>()
        var entryContextBuilder: ((SessionEntryRequest) -> SessionEntryContext?)? = null
        var memoryCandidates: List<AgentMemorySuggestion> = emptyList()
        var savedMemorySlugs: Set<String> = emptySet()
        val savedMemories = mutableListOf<AgentMemorySuggestion>()
        var saveMemoryResult: Boolean = true
        // Item 80 admin delegation recording.
        val toggledMemories = mutableListOf<Pair<String, Boolean>>()
        val deletedMemories = mutableListOf<String>()
        var memoryAdminResult: Boolean = true

        override fun agentSystemPrompt(): String = "system prompt"
        override fun agentToolSchemasJson(profile: FfiAgentToolProfile): String = "[]"
        override fun agentCompactToolsMenu(profile: FfiAgentToolProfile): String = "list_islands()"

        override fun buildSessionEntryContext(req: SessionEntryRequest): SessionEntryContext? {
            entryRequests.add(req)
            return entryContextBuilder?.invoke(req)
        }

        override fun agentToolSchemasJsonForMode(profile: FfiAgentToolProfile, mode: SessionEntryMode): String {
            toolSchemaModeRequests.add(mode)
            return agentToolSchemasJson(profile)
        }

        override fun extractMemoryCandidatesFromPrompt(prompt: String): List<AgentMemorySuggestion> =
            memoryCandidates

        override fun listActiveShaperMemorySlugs(): Set<String> = savedMemorySlugs

        override fun saveOptInMemory(suggestion: AgentMemorySuggestion, nowMs: Long): Boolean {
            if (!saveMemoryResult) return false
            savedMemories.add(suggestion)
            return true
        }

        override fun setShaperMemoryEnabled(memoryId: String, enabled: Boolean): Boolean {
            if (!memoryAdminResult) return false
            toggledMemories.add(memoryId to enabled)
            return true
        }

        override fun deleteShaperMemory(memoryId: String): Boolean {
            if (!memoryAdminResult) return false
            deletedMemories.add(memoryId)
            return true
        }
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

        override fun savePendingImage(bytes: AgentPendingImage, nowMs: Long): String? =
            savePendingImageHandler?.invoke(bytes, nowMs) ?: bytes.attachmentId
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
        val receivedSystemPrompts = mutableListOf<String>()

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
            val idx = calls++
            receivedSystemPrompts.add(systemPrompt)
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
            add(AgentHumanCopy.reasoningFallbackNotice(true))
            add(AgentHumanCopy.reasoningFallbackNotice(false))
            add(AgentHumanCopy.memoriesInjectedLabel(2, true))
            add(AgentHumanCopy.memoriesInjectedLabel(2, false))
            add(AgentHumanCopy.preservedRecordsLabel(3, true))
            add(AgentHumanCopy.preservedRecordsLabel(3, false))
            add(AgentHumanCopy.expiredUndoNotice(true))
            add(AgentHumanCopy.expiredUndoNotice(false))
            add(AgentHumanCopy.checkingSafetyLabel(true))
            add(AgentHumanCopy.checkingSafetyLabel(false))
            add(AgentHumanCopy.confirmingAmountLabel(true))
            add(AgentHumanCopy.confirmingAmountLabel(false))
            add(AgentHumanCopy.readingContextLabel(true))
            add(AgentHumanCopy.readingContextLabel(false))
            add(AgentHumanCopy.buildingPreviewLabel(true))
            add(AgentHumanCopy.buildingPreviewLabel(false))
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

    @Test
    fun ledgerAmountGuardBlocksMissingNonPositiveAndInvalidAmounts() {
        val missing = HolmAgentSession.validateLedgerAmountGuard(
            toolName = "add_record",
            argsJson = """{"island_id":"daily_ledger","entity":"transaction","fields":{"note":"午餐"}}""",
            activeIslandId = "daily_ledger",
            userTurnText = "午饭 28.5",
            userTurnHasImage = false,
        )
        assertNotNull(missing)
        assertEquals("INVALID_AMOUNT", missing!!.errorCode)
        assertFalse(missing.ok)
        assertEquals("INVALID_AMOUNT", JSONObject(missing.payloadJson).optString("code"))

        for (badAmount in listOf("\"abc\"", "0", "-12", "null", "true")) {
            val out = HolmAgentSession.validateLedgerAmountGuard(
                toolName = "add_record",
                argsJson = """{"island_id":"daily_ledger","entity":"transaction","fields":{"amount":$badAmount}}""",
                activeIslandId = "daily_ledger",
                userTurnText = "午饭 28.5",
                userTurnHasImage = false,
            )
            assertNotNull("Expected INVALID_AMOUNT for amount=$badAmount", out)
            assertEquals("INVALID_AMOUNT", out!!.errorCode)
        }

        val updateBad = HolmAgentSession.validateLedgerAmountGuard(
            toolName = "update_record",
            argsJson = """{"island_id":"daily_ledger","entity":"transaction","record_id":"r1","fields":{"amount":"abc"}}""",
            activeIslandId = "daily_ledger",
            userTurnText = "午饭 28.5",
            userTurnHasImage = false,
        )
        assertNotNull(updateBad)
        assertEquals("INVALID_AMOUNT", updateBad!!.errorCode)
    }

    @Test
    fun ledgerAmountGuardAllowsChineseAndArabicLiteralsImagesAndNonAmountEdits() {
        val args = """{"island_id":"daily_ledger","entity":"transaction","fields":{"amount":28.5}}"""

        val fabricated = HolmAgentSession.validateLedgerAmountGuard(
            toolName = "add_record",
            argsJson = args,
            activeIslandId = "daily_ledger",
            userTurnText = "两杯咖啡",
            userTurnHasImage = false,
        )
        assertNotNull(fabricated)
        assertEquals("AMOUNT_NOT_PROVIDED_IN_USER_INPUT", fabricated!!.errorCode)
        assertFalse(fabricated.ok)

        assertNull(
            HolmAgentSession.validateLedgerAmountGuard(
                "add_record", args, "daily_ledger", "午餐 28.5", false,
            ),
        )
        assertNull(
            HolmAgentSession.validateLedgerAmountGuard(
                "add_record", args, "daily_ledger", "午餐花了三十五块", false,
            ),
        )
        // Attached image bypasses Rule 2 (receipt OCR).
        assertNull(
            HolmAgentSession.validateLedgerAmountGuard(
                "add_record", args, "daily_ledger", "帮我把这张小票记一下", true,
            ),
        )
        // update_record that does not touch amount passes with zero false positives.
        assertNull(
            HolmAgentSession.validateLedgerAmountGuard(
                "update_record",
                """{"island_id":"daily_ledger","entity":"transaction","record_id":"r1","fields":{"note":"和朋友一起"}}""",
                "daily_ledger",
                "改一下备注",
                false,
            ),
        )
        // entity=transaction is guarded even when activeIslandId is different.
        val otherIsland = HolmAgentSession.validateLedgerAmountGuard(
            "add_record",
            """{"island_id":"coffee","entity":"transaction","fields":{"amount":12}}""",
            "coffee",
            "两杯咖啡",
            false,
        )
        assertNotNull(otherIsland)
        assertEquals("AMOUNT_NOT_PROVIDED_IN_USER_INPUT", otherIsland!!.errorCode)
        // Non-ledger islands pass untouched.
        assertNull(
            HolmAgentSession.validateLedgerAmountGuard(
                "add_record",
                """{"island_id":"coffee","entity":"cup","fields":{"note":"拿铁"}}""",
                "coffee",
                "记一杯拿铁",
                false,
            ),
        )
        // Non add/update tools and malformed args pass through.
        assertNull(HolmAgentSession.validateLedgerAmountGuard("delete_record", "{}", "daily_ledger", "删掉", false))
        assertNull(HolmAgentSession.validateLedgerAmountGuard("add_record", "not-json", "daily_ledger", "两杯咖啡", false))
    }

    @Test
    fun entryModeNarrowingMatrixMatchesDesign() {
        val talk = AgentHumanCopy.modeAllowedTools(SessionEntryMode.TALK_BAR)
        assertEquals(26, talk.size)

        val create = AgentHumanCopy.modeAllowedTools(SessionEntryMode.CREATE_ISLAND)
        assertFalse(create.contains("query_records"))
        assertFalse(create.contains("add_record"))
        assertFalse(create.contains("set_theme"))
        assertTrue(create.contains("create_island"))

        val shapeIsland = AgentHumanCopy.modeAllowedTools(SessionEntryMode.SHAPE_ISLAND)
        assertFalse(shapeIsland.contains("add_record"))
        assertFalse(shapeIsland.contains("create_island"))
        assertTrue(shapeIsland.contains("patch_island"))

        val shapeNode = AgentHumanCopy.modeAllowedTools(SessionEntryMode.SHAPE_NODE)
        assertFalse(shapeNode.contains("list_islands"))
        assertTrue(shapeNode.contains("patch_island"))

        val record = AgentHumanCopy.modeAllowedTools(SessionEntryMode.RECORD_FOCUS)
        assertTrue(record.containsAll(listOf("add_record", "update_record", "delete_record")))
        listOf("patch_island", "create_island", "set_theme", "list_islands").forEach {
            assertFalse("RECORD_FOCUS must exclude $it", record.contains(it))
        }

        assertTrue(AgentHumanCopy.modeAllowsClientWebSearch(SessionEntryMode.TALK_BAR))
        assertTrue(AgentHumanCopy.modeAllowsClientWebSearch(SessionEntryMode.CREATE_ISLAND))
        assertTrue(AgentHumanCopy.modeAllowsClientWebSearch(SessionEntryMode.RECORD_FOCUS))
        assertFalse(AgentHumanCopy.modeAllowsClientWebSearch(SessionEntryMode.SHAPE_ISLAND))
        assertFalse(AgentHumanCopy.modeAllowsClientWebSearch(SessionEntryMode.SHAPE_NODE))
    }

    @Test
    fun sessionEntryContextInjectedOnlyIntoSystemPromptAndScopedByMode() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val injected = listOf(InjectedMemoryRef("pref_coffee", "preference", "常喝美式"))
        val engine = FakeEngine().apply {
            entryContextBuilder = { req ->
                SessionEntryContext(
                    mode = req.mode,
                    contextEnvelope = "[ENTRY_ENVELOPE] mode=${req.mode.wireName} node=${req.focusedNodeId}",
                    allowedToolNames = AgentHumanCopy.modeAllowedTools(req.mode).toList(),
                    injectedMemories = injected,
                    activeIslandName = "咖啡因雷达",
                    estimatedTokens = 120,
                )
            }
        }
        val transport = FakeTransport { _, _, _, _ ->
            AgentLlmTurnResult.Success(text = "好的，已改好。", toolCalls = emptyList())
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

        session.setCanvasFocus(
            AgentCanvasFocus(nodeId = "node_7", recordId = "rec_7", label = "午餐记录", entity = "transaction"),
        )
        val rawPrompt = "帮我把这条改成晚餐"
        session.sendMessage(rawPrompt, entryModeOverride = SessionEntryMode.RECORD_FOCUS)
        advanceUntilIdle()

        assertEquals(1, engine.entryRequests.size)
        val req = engine.entryRequests.single()
        assertEquals(SessionEntryMode.RECORD_FOCUS, req.mode)
        assertEquals("coffee", req.activeIslandId)
        assertEquals("node_7", req.focusedNodeId)
        assertEquals("rec_7", req.focusedRecordId)
        assertEquals("transaction", req.focusedEntity)
        assertEquals("午餐记录", req.focusedDisplayLabel)
        assertTrue(req.includeMemories)
        assertEquals("zh-Hans", req.locale)
        assertTrue(engine.toolSchemaModeRequests.contains(SessionEntryMode.RECORD_FOCUS))

        assertEquals(1, transport.receivedSystemPrompts.size)
        val sys = transport.receivedSystemPrompts.single()
        assertTrue(sys.contains("system prompt"))
        assertTrue(sys.contains("[ENTRY_ENVELOPE]"))
        assertTrue(sys.contains("mode=record_focus"))
        assertTrue(sys.contains("node=node_7"))

        val userMsg = transport.receivedMessages.first().first { it.role == AgentMessageRole.USER }
        assertEquals(rawPrompt, userMsg.contentText)
        assertFalse(userMsg.contentText.contains("[ENTRY_ENVELOPE]"))
        assertFalse(
            transport.receivedMessages.flatten().any {
                it.role == AgentMessageRole.USER && it.contentText.contains("[ENTRY_ENVELOPE]")
            },
        )

        val st = session.state.value
        assertEquals(SessionEntryMode.RECORD_FOCUS, st.activeEntryMode)
        assertEquals(injected, st.lastInjectedMemories)
        assertNull(st.focusedBlock)

        // Without focus/override, the next turn defaults to the talk bar entry.
        session.sendMessage("今天喝了几杯咖啡")
        advanceUntilIdle()
        val second = engine.entryRequests.last()
        assertEquals(SessionEntryMode.TALK_BAR, second.mode)
        assertNull(second.focusedNodeId)
        assertNull(second.focusedRecordId)
        assertNull(second.focusedEntity)
        assertEquals(SessionEntryMode.TALK_BAR, session.state.value.activeEntryMode)
        assertEquals(2, engine.entryRequests.size)
        assertEquals(SessionEntryMode.TALK_BAR, engine.toolSchemaModeRequests.last())
    }

    @Test
    fun writeActionCardUndoWiresToEngineAndNeverPersistsUndoToken() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine().apply {
            dispatchHandler = { _, name, _ ->
                FfiAgentToolOutput(
                    ok = true,
                    toolName = name,
                    sideEffect = FfiAgentToolSideEffect.WRITE_UNDOABLE,
                    payloadJson = """{"ok":true,"island_id":"coffee","entity":"cup","record_id":"rec_9"}""",
                    undoToken = "undo_abc",
                    previewId = null,
                    errorCode = null,
                )
            }
        }
        val transport = FakeTransport { idx, _, _, _ ->
            if (idx == 0) {
                AgentLlmTurnResult.Success(
                    text = "",
                    toolCalls = listOf(
                        AgentToolCall(
                            id = "c1",
                            name = "add_record",
                            argsJson = """{"island_id":"coffee","entity":"cup","fields":{"note":"拿铁"}}""",
                        ),
                    ),
                )
            } else {
                AgentLlmTurnResult.Success(text = "已记下这杯拿铁。", toolCalls = emptyList())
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
        session.sendMessage("记一杯拿铁")
        advanceUntilIdle()

        val card = session.state.value.latestWriteActionCard
        assertNotNull(card)
        card!!
        assertEquals("add_record", card.toolName)
        assertEquals("coffee", card.islandId)
        assertEquals("咖啡因雷达", card.islandName)
        assertEquals("cup", card.entity)
        assertEquals("rec_9", card.recordId)
        assertTrue(card.summaryLabel.contains("咖啡因雷达"))
        assertEquals("undo_abc", card.undoToken)
        assertFalse(card.isUndone)
        assertEquals(card, session.state.value.qaCard?.writeActionCard)

        val persisted = card.toPersistentJsonObject()
        assertFalse(persisted.has("undo_token"))
        assertFalse(persisted.toString().contains("undo_abc"))
        val roundTrip = AgentWriteActionCard.fromJsonObject(persisted)
        assertNotNull(roundTrip)
        assertNull(roundTrip!!.undoToken)
        assertEquals("rec_9", roundTrip.recordId)
        assertTrue(engine.uiMetas.any { it?.contains("rec_9") == true })
        assertFalse(engine.uiMetas.any { it?.contains("undo_abc") == true })

        var undoCallback: Boolean? = null
        session.undoWriteActionCard(card) { undoCallback = it }
        advanceUntilIdle()
        assertEquals("undo_abc", engine.undoCalledWith)
        assertEquals(true, undoCallback)
        val undone = session.state.value.latestWriteActionCard
        assertNotNull(undone)
        assertTrue(undone!!.isUndone)
        assertNull(undone.undoToken)
        assertTrue(session.state.value.qaCard?.writeActionCard?.isUndone == true)

        // Idempotent second call does not hit the engine again.
        engine.undoCalledWith = null
        var secondCallback: Boolean? = null
        session.undoWriteActionCard(undone) { secondCallback = it }
        advanceUntilIdle()
        assertNull(engine.undoCalledWith)
        assertEquals(true, secondCallback)

        // Expired / token-less card surfaces the gentle expired notice.
        var expiredCallback: Boolean? = null
        session.undoWriteActionCard(card.copy(undoToken = null)) { expiredCallback = it }
        advanceUntilIdle()
        assertEquals(false, expiredCallback)
        assertEquals(AgentHumanCopy.expiredUndoNotice(true), session.state.value.notice?.message)
    }

    @Test
    fun memorySuggestionRequiresExplicitOptInAndNeverWritesSilently() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val candidate = AgentMemorySuggestion(
            keySlug = "pref_wechat_pay",
            category = "preference",
            content = "记账默认用微信支付",
            reason = "你多次提到用微信支付",
        )
        val engine = FakeEngine().apply { memoryCandidates = listOf(candidate) }
        val transport = FakeTransport { _, _, _, _ ->
            AgentLlmTurnResult.Success(text = "好的，已经帮你记下。", toolCalls = emptyList())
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

        session.sendMessage("以后记账默认用微信支付")
        advanceUntilIdle()
        assertEquals(candidate, session.state.value.pendingMemorySuggestion)
        assertTrue(engine.savedMemories.isEmpty())

        session.acceptMemorySuggestion()
        advanceUntilIdle()
        assertNull(session.state.value.pendingMemorySuggestion)
        assertEquals(1, engine.savedMemories.size)
        assertEquals(candidate, engine.savedMemories.single())
        assertTrue(
            session.state.value.lastInjectedMemories.any {
                it.memoryId == candidate.keySlug && it.content == candidate.content
            },
        )
        assertEquals("已记住这条习惯", session.state.value.toast?.message)

        // Already-saved habits are never re-surfaced.
        engine.savedMemorySlugs = setOf(candidate.keySlug)
        session.sendMessage("记账还是默认用微信支付")
        advanceUntilIdle()
        assertNull(session.state.value.pendingMemorySuggestion)
        assertEquals(1, engine.savedMemories.size)

        // Dismissed suggestions are not re-surfaced in the same session.
        engine.savedMemorySlugs = emptySet()
        val other = AgentMemorySuggestion("pref_morning", "preference", "早上常喝美式")
        engine.memoryCandidates = listOf(other)
        session.sendMessage("早上来杯美式")
        advanceUntilIdle()
        assertEquals(other, session.state.value.pendingMemorySuggestion)
        session.dismissMemorySuggestion()
        assertNull(session.state.value.pendingMemorySuggestion)
        assertEquals(1, engine.savedMemories.size)
        session.sendMessage("明天早上还是美式")
        advanceUntilIdle()
        assertNull(session.state.value.pendingMemorySuggestion)
    }

    @Test
    fun reasoningFallbackSetsGentleNotice() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine()
        val transport = FakeTransport { _, _, _, _ ->
            AgentLlmTurnResult.Success(
                text = "已完成。",
                toolCalls = emptyList(),
                reasoningFallbackApplied = true,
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
        session.sendMessage("你好")
        advanceUntilIdle()

        assertEquals(AgentHumanCopy.reasoningFallbackNotice(true), session.state.value.notice?.message)
        assertEquals("已完成。", session.state.value.qaCard?.answerText)
    }

    @Test
    fun keyboardDismissPolicyDistinguishesTapsScrollsAndA7Holds() {
        val slop = 24f
        assertTrue(KeyboardDismissPolicy.shouldDismissOnTap(0f, 0f, 100L, slop))
        assertTrue(KeyboardDismissPolicy.shouldDismissOnTap(10f, 10f, 249L, slop))
        assertTrue(KeyboardDismissPolicy.shouldDismissOnTap(-5f, -5f, 0L, slop))
        assertFalse("A7 long-press hold must never dismiss keyboard", KeyboardDismissPolicy.shouldDismissOnTap(0f, 0f, 250L, slop))
        assertFalse(KeyboardDismissPolicy.shouldDismissOnTap(0f, 0f, 450L, slop))
        assertFalse("Drag beyond touch slop is not an outside tap", KeyboardDismissPolicy.shouldDismissOnTap(24f, 0f, 100L, slop))
        assertFalse(KeyboardDismissPolicy.shouldDismissOnTap(20f, 20f, 100L, slop))
        assertFalse(KeyboardDismissPolicy.shouldDismissOnTap(0f, 0f, 100L, slop, insideFocusedInput = true))

        assertTrue(KeyboardDismissPolicy.shouldDismissOnPreScroll(30f, slop))
        assertTrue(KeyboardDismissPolicy.shouldDismissOnPreScroll(-30f, slop))
        assertFalse(KeyboardDismissPolicy.shouldDismissOnPreScroll(24f, slop))
        assertFalse(KeyboardDismissPolicy.shouldDismissOnPreScroll(10f, slop))
        assertFalse(KeyboardDismissPolicy.shouldDismissOnPreScroll(0f, slop))
    }

    @Test
    fun reasoningCapabilityRoundTripsAndValidatesSelection() {
        val explicit = ModelReasoningCapability(
            support = ReasoningCapabilitySupport.EXPLICIT_LEVELS,
            availableLevels = listOf("low", "medium", "high"),
            defaultLevel = "medium",
            parameterStyle = ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT,
        )
        assertEquals(explicit, ModelReasoningCapability.fromJson(explicit.toJson()))
        assertTrue(explicit.isSelectionValid("low"))
        assertTrue(explicit.isSelectionValid(null))
        assertTrue(explicit.isSelectionValid("  "))
        assertFalse(explicit.isSelectionValid("ultra"))

        val booleanCap = ModelReasoningCapability(
            support = ReasoningCapabilitySupport.BOOLEAN_TOGGLE,
            parameterStyle = ReasoningParameterStyle.ANTHROPIC_THINKING,
        )
        assertTrue(booleanCap.isSelectionValid(ModelReasoningCapability.SENTINEL_ON))
        assertTrue(booleanCap.isSelectionValid(ModelReasoningCapability.SENTINEL_OFF))
        assertFalse(booleanCap.isSelectionValid("low"))
        assertNull(ModelReasoningCapability.fromJson(null))
        assertNull(ModelReasoningCapability.fromJson("not-json"))

        val unsupported = ModelReasoningCapability(support = ReasoningCapabilitySupport.UNSUPPORTED_OR_OMITTED)
        assertTrue(unsupported.isSelectionValid(null))
        assertTrue(unsupported.isSelectionValid(""))
        assertFalse(unsupported.isSelectionValid("low"))

        assertEquals("深度", ModelReasoningCapability.displayLabelForLevel("high", true))
        assertEquals("High", ModelReasoningCapability.displayLabelForLevel("high", false))
        assertEquals("极深", ModelReasoningCapability.displayLabelForLevel("xhigh", true))
        assertEquals("开启思考", ModelReasoningCapability.displayLabelForLevel(ModelReasoningCapability.SENTINEL_ON, true))
        assertEquals("Thinking On", ModelReasoningCapability.displayLabelForLevel(ModelReasoningCapability.SENTINEL_ON, false))
        assertEquals("Thinking Off", ModelReasoningCapability.displayLabelForLevel(ModelReasoningCapability.SENTINEL_OFF, false))
        assertEquals("custom-tier", ModelReasoningCapability.displayLabelForLevel("custom-tier", true))
    }

    @Test
    fun reasoningErrorDetectionAndOllamaShowParsingAreMetadataDriven() {
        assertTrue(
            LlmHttpClient.shouldStripReasoningOnError(
                400,
                """{"error":{"message":"Unsupported parameter: reasoning_effort"}}""",
            ),
        )
        assertTrue(
            LlmHttpClient.shouldStripReasoningOnError(
                422,
                """{"detail":[{"type":"extra_forbidden","loc":["body","generationConfig","thinkingConfig"]}]}""",
            ),
        )
        assertTrue(LlmHttpClient.shouldStripReasoningOnError(400, """{"error":"Unknown field output_config"}"""))
        assertTrue(
            LlmHttpClient.shouldStripReasoningOnError(
                400,
                """{"error":{"type":"invalid_request_error","message":"bad effort"}}""",
            ),
        )
        assertFalse(
            LlmHttpClient.shouldStripReasoningOnError(
                500,
                """{"error":{"message":"Unsupported parameter: reasoning_effort"}}""",
            ),
        )
        assertFalse(LlmHttpClient.shouldStripReasoningOnError(400, """{"error":{"message":"context length exceeded"}}"""))
        assertFalse(LlmHttpClient.shouldStripReasoningOnError(null, "reasoning_effort"))

        val explicit = LlmHttpClient.parseOllamaShowCapability(
            """{"thinking_levels":["low","high"],"default_thinking_level":"high"}""",
        )
        assertNotNull(explicit)
        assertEquals(ReasoningCapabilitySupport.EXPLICIT_LEVELS, explicit!!.support)
        assertEquals(listOf("low", "high"), explicit.availableLevels)
        assertEquals("high", explicit.defaultLevel)
        assertEquals(ReasoningParameterStyle.OLLAMA_THINK, explicit.parameterStyle)

        val toggle = LlmHttpClient.parseOllamaShowCapability("""{"capabilities":["completion","thinking"]}""")
        assertNotNull(toggle)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, toggle!!.support)
        assertEquals(ReasoningParameterStyle.OLLAMA_THINK, toggle.parameterStyle)
        assertTrue(toggle.availableLevels.isEmpty())

        assertNull(LlmHttpClient.parseOllamaShowCapability("""{"capabilities":["completion"]}"""))
        assertNull(LlmHttpClient.parseOllamaShowCapability("not json"))

        assertEquals(
            "http://127.0.0.1:11434/api/show",
            LlmHttpClient.buildOllamaRootUrl("http://127.0.0.1:11434/v1", "/api/show"),
        )
        assertEquals(
            "http://127.0.0.1:11434/api/show",
            LlmHttpClient.buildOllamaRootUrl("http://127.0.0.1:11434/v1/", "/api/show"),
        )
        assertEquals(
            "http://localhost:11434/api/show",
            LlmHttpClient.buildOllamaRootUrl("http://localhost:11434", "/api/show"),
        )
    }

    @Test
    fun providerModelMetadataExtractionUsesZeroModelNameGuessing() {
        val openAiBody = """
            {"data":[
              {"id":"bare-model","object":"model","owned_by":"x"},
              {"id":"meta-model","supported_reasoning_efforts":["low","medium","high"],"default_reasoning_effort":"medium"},
              {"id":"nested-model","reasoning":{"levels":["low","high"]}},
              {"id":"param-model","supported_parameters":["temperature","reasoning_effort"]}
            ]}
        """.trimIndent()
        val openAi = LlmHttpClient.extractReasoningCapabilitiesById(FfiProtocolFamily.OPEN_AI_COMPATIBLE, openAiBody)
        assertFalse(openAi.containsKey("bare-model"))
        val meta = openAi["meta-model"]
        assertNotNull(meta)
        assertEquals(ReasoningCapabilitySupport.EXPLICIT_LEVELS, meta!!.support)
        assertEquals(listOf("low", "medium", "high"), meta.availableLevels)
        assertEquals("medium", meta.defaultLevel)
        assertEquals(ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT, meta.parameterStyle)
        val nested = openAi["nested-model"]
        assertNotNull(nested)
        assertEquals(listOf("low", "high"), nested!!.availableLevels)
        assertEquals(ReasoningParameterStyle.OPEN_AI_NESTED_REASONING, nested.parameterStyle)
        val param = openAi["param-model"]
        assertNotNull(param)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, param!!.support)
        assertEquals(ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT, param.parameterStyle)

        val anthropicBody = """
            {"data":[
              {"id":"bare-claude","type":"model"},
              {"id":"claude-effort","capabilities":{"effort":{"levels":["low","high"],"default":"high"}}},
              {"id":"claude-think","capabilities":{"thinking":{"supported":true}}}
            ]}
        """.trimIndent()
        val anthropic = LlmHttpClient.extractReasoningCapabilitiesById(FfiProtocolFamily.ANTHROPIC_MESSAGES, anthropicBody)
        assertFalse(anthropic.containsKey("bare-claude"))
        val effort = anthropic["claude-effort"]
        assertNotNull(effort)
        assertEquals(ReasoningCapabilitySupport.EXPLICIT_LEVELS, effort!!.support)
        assertEquals(listOf("low", "high"), effort.availableLevels)
        assertEquals("high", effort.defaultLevel)
        assertEquals(ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT, effort.parameterStyle)
        val think = anthropic["claude-think"]
        assertNotNull(think)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, think!!.support)
        assertEquals(ReasoningParameterStyle.ANTHROPIC_THINKING, think.parameterStyle)

        val geminiBody = """
            {"models":[
              {"name":"models/gemini-x","supportedThinkingLevels":["low","high"],"defaultThinkingLevel":"high"},
              {"name":"models/gemini-budget","thinking":true,"thinkingBudget":{"min":0,"max":8192}},
              {"name":"models/gemini-bare"}
            ]}
        """.trimIndent()
        val gemini = LlmHttpClient.extractReasoningCapabilitiesById(FfiProtocolFamily.GEMINI_GENERATE_CONTENT, geminiBody)
        assertFalse(gemini.containsKey("models/gemini-bare"))
        val geminiExplicit = gemini["gemini-x"]
        assertNotNull(geminiExplicit)
        assertEquals(geminiExplicit, gemini["models/gemini-x"])
        assertEquals(ReasoningCapabilitySupport.EXPLICIT_LEVELS, geminiExplicit!!.support)
        assertEquals(listOf("low", "high"), geminiExplicit.availableLevels)
        assertEquals("high", geminiExplicit.defaultLevel)
        assertEquals(ReasoningParameterStyle.GEMINI_THINKING_LEVEL, geminiExplicit.parameterStyle)
        val geminiBudget = gemini["gemini-budget"]
        assertNotNull(geminiBudget)
        assertEquals(ReasoningCapabilitySupport.BOOLEAN_TOGGLE, geminiBudget!!.support)
        assertEquals(ReasoningParameterStyle.GEMINI_THINKING_BUDGET, geminiBudget.parameterStyle)
        assertEquals(0, geminiBudget.budgetMin)
        assertEquals(8192, geminiBudget.budgetMax)

        val bare = JSONObject("""{"id":"some-model","object":"model","owned_by":"x"}""")
        assertNull(LlmHttpClient.extractReasoningCapability(FfiProtocolFamily.OPEN_AI_COMPATIBLE, bare))
        assertNull(LlmHttpClient.extractReasoningCapability(FfiProtocolFamily.ANTHROPIC_MESSAGES, bare))
        assertNull(LlmHttpClient.extractReasoningCapability(FfiProtocolFamily.GEMINI_GENERATE_CONTENT, bare))
    }

    @Test
    fun reasoningSerializationHandlesAllProtocolStylesWithoutMutatingBlankEffort() {
        val base = """{"model":"m","messages":[{"role":"user","content":"hi"}]}"""
        assertEquals(
            base,
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.OPEN_AI_COMPATIBLE,
                base,
                null,
                ReasoningParameterStyle.NONE,
            ),
        )
        assertEquals(
            base,
            AgentSseTransport.applyingReasoningParametersIfPossible(
                FfiProtocolFamily.OPEN_AI_COMPATIBLE,
                base,
                "   ",
                ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT,
            ),
        )

        fun apply(
            protocol: FfiProtocolFamily,
            effort: String?,
            style: ReasoningParameterStyle,
            body: String = base,
            budgetMin: Int? = null,
            budgetMax: Int? = null,
        ): JSONObject = JSONObject(
            AgentSseTransport.applyingReasoningParametersIfPossible(
                protocol, body, effort, style, budgetMin, budgetMax,
            ),
        )

        // OpenAI-compatible variants
        assertEquals("high", apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, "high", ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT).getString("reasoning_effort"))
        assertEquals("medium", apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, ModelReasoningCapability.SENTINEL_ON, ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT).getString("reasoning_effort"))
        assertEquals("none", apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, ModelReasoningCapability.SENTINEL_OFF, ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT).getString("reasoning_effort"))
        assertEquals("high", apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, "high", ReasoningParameterStyle.NONE).getString("reasoning_effort"))

        val nestedHigh = apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, "high", ReasoningParameterStyle.OPEN_AI_NESTED_REASONING)
        assertEquals("high", nestedHigh.getJSONObject("reasoning").getString("effort"))
        assertTrue(apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, ModelReasoningCapability.SENTINEL_ON, ReasoningParameterStyle.OPEN_AI_NESTED_REASONING).getJSONObject("reasoning").getBoolean("enabled"))
        assertFalse(apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, ModelReasoningCapability.SENTINEL_OFF, ReasoningParameterStyle.OPEN_AI_NESTED_REASONING).getJSONObject("reasoning").getBoolean("enabled"))

        val ollamaOn = apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, ModelReasoningCapability.SENTINEL_ON, ReasoningParameterStyle.OLLAMA_THINK)
        assertTrue(ollamaOn.getBoolean("think"))
        assertFalse(ollamaOn.has("reasoning_effort"))
        val ollamaOff = apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, ModelReasoningCapability.SENTINEL_OFF, ReasoningParameterStyle.OLLAMA_THINK)
        assertFalse(ollamaOff.getBoolean("think"))
        val ollamaExplicit = apply(FfiProtocolFamily.OPEN_AI_COMPATIBLE, "high", ReasoningParameterStyle.OLLAMA_THINK)
        assertEquals("high", ollamaExplicit.getString("reasoning_effort"))
        assertFalse(ollamaExplicit.has("think"))

        // Anthropic output_config effort
        val anthropicEffort = apply(FfiProtocolFamily.ANTHROPIC_MESSAGES, "high", ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT)
        assertEquals("high", anthropicEffort.getJSONObject("output_config").getString("effort"))
        val anthropicDefaultStyle = apply(FfiProtocolFamily.ANTHROPIC_MESSAGES, "high", ReasoningParameterStyle.NONE)
        assertEquals("high", anthropicDefaultStyle.getJSONObject("output_config").getString("effort"))
        assertFalse(apply(FfiProtocolFamily.ANTHROPIC_MESSAGES, ModelReasoningCapability.SENTINEL_OFF, ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT).has("output_config"))

        // Anthropic thinking budget + temperature/max_tokens protocol constraints
        val anthropicBody = """{"model":"claude","temperature":0.7,"max_tokens":1024,"messages":[]}"""
        val anthropicThinking = apply(
            FfiProtocolFamily.ANTHROPIC_MESSAGES,
            "high",
            ReasoningParameterStyle.ANTHROPIC_THINKING,
            anthropicBody,
            budgetMin = 4096,
        )
        val thinkingObj = anthropicThinking.getJSONObject("thinking")
        assertEquals("enabled", thinkingObj.getString("type"))
        assertEquals(4096, thinkingObj.getInt("budget_tokens"))
        assertFalse(anthropicThinking.has("temperature"))
        assertEquals(6144, anthropicThinking.getInt("max_tokens"))
        val anthropicOff = apply(
            FfiProtocolFamily.ANTHROPIC_MESSAGES,
            ModelReasoningCapability.SENTINEL_OFF,
            ReasoningParameterStyle.ANTHROPIC_THINKING,
            anthropicBody,
        )
        assertEquals("disabled", anthropicOff.getJSONObject("thinking").getString("type"))

        // Gemini thinkingLevel never emits thinkingBudget alongside it
        val geminiLevel = apply(FfiProtocolFamily.GEMINI_GENERATE_CONTENT, "high", ReasoningParameterStyle.GEMINI_THINKING_LEVEL)
        val geminiLevelCfg = geminiLevel.getJSONObject("generationConfig").getJSONObject("thinkingConfig")
        assertEquals("high", geminiLevelCfg.getString("thinkingLevel"))
        assertFalse(geminiLevelCfg.has("thinkingBudget"))
        val geminiDefaultStyle = apply(FfiProtocolFamily.GEMINI_GENERATE_CONTENT, "high", ReasoningParameterStyle.NONE)
        assertEquals("high", geminiDefaultStyle.getJSONObject("generationConfig").getJSONObject("thinkingConfig").getString("thinkingLevel"))
        val geminiLevelSentinel = apply(FfiProtocolFamily.GEMINI_GENERATE_CONTENT, ModelReasoningCapability.SENTINEL_ON, ReasoningParameterStyle.GEMINI_THINKING_LEVEL)
        assertFalse(geminiLevelSentinel.has("generationConfig"))

        // Gemini thinkingBudget mapping
        val budgetOff = apply(FfiProtocolFamily.GEMINI_GENERATE_CONTENT, ModelReasoningCapability.SENTINEL_OFF, ReasoningParameterStyle.GEMINI_THINKING_BUDGET)
        assertEquals(0, budgetOff.getJSONObject("generationConfig").getJSONObject("thinkingConfig").getInt("thinkingBudget"))
        val budgetOn = apply(
            FfiProtocolFamily.GEMINI_GENERATE_CONTENT,
            ModelReasoningCapability.SENTINEL_ON,
            ReasoningParameterStyle.GEMINI_THINKING_BUDGET,
            budgetMin = 1024,
            budgetMax = 4096,
        )
        assertEquals(2560, budgetOn.getJSONObject("generationConfig").getJSONObject("thinkingConfig").getInt("thinkingBudget"))
        val budgetExplicit = apply(
            FfiProtocolFamily.GEMINI_GENERATE_CONTENT,
            "2048",
            ReasoningParameterStyle.GEMINI_THINKING_BUDGET,
            budgetMin = 1024,
            budgetMax = 4096,
        )
        assertEquals(2048, budgetExplicit.getJSONObject("generationConfig").getJSONObject("thinkingConfig").getInt("thinkingBudget"))
        val budgetOnNoBounds = apply(
            FfiProtocolFamily.GEMINI_GENERATE_CONTENT,
            ModelReasoningCapability.SENTINEL_ON,
            ReasoningParameterStyle.GEMINI_THINKING_BUDGET,
        )
        assertFalse(budgetOnNoBounds.has("generationConfig"))
    }

    // --- Item 79: Today Space cross-island context isolation ---

    @Test
    fun todaySpaceDetachesIslandAndRestoresItOnExit() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine().apply {
            entryContextBuilder = { req ->
                SessionEntryContext(
                    mode = req.mode,
                    contextEnvelope = "",
                    allowedToolNames = AgentHumanCopy.modeAllowedTools(req.mode).toList(),
                    injectedMemories = emptyList(),
                    activeIslandName = null,
                    estimatedTokens = 0,
                )
            }
        }
        val transport = FakeTransport { _, _, _, _ ->
            AgentLlmTurnResult.Success(text = "ok", toolCalls = emptyList())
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
        session.sendMessage("在咖啡岛问一句")
        advanceUntilIdle()
        assertEquals("coffee", engine.entryRequests.last().activeIslandId)

        // Entering Today Space must detach the island -> global request.
        session.attachIsland(null)
        advanceUntilIdle()
        session.sendMessage("今日空间的全局问题")
        advanceUntilIdle()
        assertNull(engine.entryRequests.last().activeIslandId)

        // Exiting back to the island restores the scoped routing.
        session.attachIsland("coffee")
        advanceUntilIdle()
        session.sendMessage("回到咖啡岛再问")
        advanceUntilIdle()
        assertEquals("coffee", engine.entryRequests.last().activeIslandId)
    }

    // --- Item 80: injected-memory toggle/delete delegation ---

    @Test
    fun injectedMemoryToggleAndDeleteDelegateAndDeleteUpdatesState() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val injected = listOf(
            InjectedMemoryRef("mem_1", "style_layout", "喜欢紧凑布局"),
            InjectedMemoryRef("mem_2", "unit_threshold", "咖啡按杯"),
        )
        val engine = FakeEngine().apply {
            entryContextBuilder = { req ->
                SessionEntryContext(
                    mode = req.mode,
                    contextEnvelope = "",
                    allowedToolNames = AgentHumanCopy.modeAllowedTools(req.mode).toList(),
                    injectedMemories = injected,
                    activeIslandName = "coffee",
                    estimatedTokens = 10,
                )
            }
        }
        val transport = FakeTransport { _, _, _, _ ->
            AgentLlmTurnResult.Success(text = "ok", toolCalls = emptyList())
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
        session.sendMessage("注入习惯的一轮")
        advanceUntilIdle()
        assertEquals(2, session.state.value.lastInjectedMemories.size)

        session.setInjectedMemoryEnabled("mem_1", false)
        advanceUntilIdle()
        assertTrue(engine.toggledMemories.contains("mem_1" to false))

        val deleteResults = mutableListOf<Boolean>()
        session.deleteInjectedMemory("mem_2") { ok -> deleteResults.add(ok) }
        advanceUntilIdle()
        assertTrue(engine.deletedMemories.contains("mem_2"))
        assertEquals(listOf(true), deleteResults)
        assertEquals(1, session.state.value.lastInjectedMemories.size)
        assertEquals("mem_1", session.state.value.lastInjectedMemories.single().memoryId)
    }

    @Test
    fun memoryAdminFailureDoesNotRemoveInjectedMemory() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine().apply {
            memoryAdminResult = false
            entryContextBuilder = { req ->
                SessionEntryContext(
                    mode = req.mode,
                    contextEnvelope = "",
                    allowedToolNames = emptyList(),
                    injectedMemories = listOf(InjectedMemoryRef("mem_x", "style_layout", "x")),
                    activeIslandName = null,
                    estimatedTokens = 0,
                )
            }
        }
        val transport = FakeTransport { _, _, _, _ ->
            AgentLlmTurnResult.Success(text = "ok", toolCalls = emptyList())
        }
        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )
        session.sendMessage("seed")
        advanceUntilIdle()
        assertEquals(1, session.state.value.lastInjectedMemories.size)

        val results = mutableListOf<Boolean>()
        session.deleteInjectedMemory("mem_x") { results.add(it) }
        advanceUntilIdle()
        assertEquals(listOf(false), results)
        // State is retained because persistence failed.
        assertEquals(1, session.state.value.lastInjectedMemories.size)
    }

    // Item115 (C-LEAK-01 / B-ABANDON-RESIDUE-01): composer draft isolation.

    private fun makeDraftTestSession(
        scope: kotlinx.coroutines.CoroutineScope,
        dispatcher: kotlinx.coroutines.CoroutineDispatcher,
    ): Pair<HolmAgentSession, FakeEngine> {
        val engine = FakeEngine()
        val transport = FakeTransport { _, _, _, _ ->
            AgentLlmTurnResult.Success(text = "ok", toolCalls = emptyList())
        }
        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = scope,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )
        return session to engine
    }

    private fun dummyPendingImage(): AgentPendingImage = AgentPendingImage(
        attachmentId = "att_item115",
        mainJpegBytes = ByteArray(2) { 1 },
        thumbJpegBytes = ByteArray(2) { 2 },
        width = 1,
        height = 1,
        dataUrl = "data:image/jpeg;base64,AA==",
    )

    @Test
    fun item115IslandSwitchBumpsResetTickAndClearsPendingImage() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val (session, _) = makeDraftTestSession(this, dispatcher)

        session.attachIsland("handoff_island")
        advanceUntilIdle()
        val tickOnA = session.draftResetTick.value
        assertTrue("initial null->island attach is a context change", tickOnA >= 1)

        session.attachPendingImage(dummyPendingImage())
        assertNotNull(session.state.value.pendingImage)

        // C-LEAK-01: switch to the next island must discard the media and
        // signal the Compose text state to reset via the tick.
        session.attachIsland("life_lab_island")
        assertEquals(tickOnA + 1, session.draftResetTick.value)
        assertNull(session.state.value.pendingImage)
        advanceUntilIdle()

        // Same-id re-attach after the session loaded is a no-op for the draft.
        val tickOnB = session.draftResetTick.value
        session.attachIsland("life_lab_island")
        assertEquals(tickOnB, session.draftResetTick.value)
    }

    @Test
    fun item115SwitchingBackDoesNotRetriggerResetButKeepsDraftClear() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val (session, _) = makeDraftTestSession(this, dispatcher)

        session.attachIsland("island_a")
        advanceUntilIdle()
        val tickA = session.draftResetTick.value

        session.attachIsland("island_b")
        val tickB = session.draftResetTick.value
        assertEquals(tickA + 1, tickB)
        advanceUntilIdle()

        // Round-trip back to A is another real context change: the tick moves
        // again and no stale media is resurrected.
        session.attachIsland("island_a")
        assertEquals(tickB + 1, session.draftResetTick.value)
        assertNull(session.state.value.pendingImage)
    }

    @Test
    fun item115StartNewSessionResetsDraftWithinSameIsland() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val (session, _) = makeDraftTestSession(this, dispatcher)

        session.attachIsland("reading_island")
        advanceUntilIdle()
        session.attachPendingImage(dummyPendingImage())
        val tickBefore = session.draftResetTick.value

        // B-ABANDON-RESIDUE-01: "新对话" must clear text (via tick key) and
        // pending media even though the island id is unchanged.
        session.startNewSession()
        assertEquals(tickBefore + 1, session.draftResetTick.value)
        assertNull(session.state.value.pendingImage)
        advanceUntilIdle()
    }

    @Test
    fun item115ResetComposerDraftClearsMediaAndTicks() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val (session, _) = makeDraftTestSession(this, dispatcher)

        session.attachPendingImage(dummyPendingImage())
        assertNotNull(session.state.value.pendingImage)
        val tickBefore = session.draftResetTick.value

        session.resetComposerDraft()

        assertEquals(tickBefore + 1, session.draftResetTick.value)
        assertNull(session.state.value.pendingImage)
    }

    @Test
    fun item115ResetDoesNotDeleteSentHistory() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val (session, engine) = makeDraftTestSession(this, dispatcher)

        session.attachIsland("island_a")
        advanceUntilIdle()
        val activeId = session.state.value.sessionId
        assertNotNull(activeId)
        engine.appendAgentMessage(
            sessionId = activeId!!,
            role = "user",
            contentText = "already sent",
            toolCallsJson = null,
            toolCallId = null,
            toolName = null,
            uiMetaJson = null,
            nowMs = 1L,
        )
        advanceUntilIdle()

        // A reset touches only composer draft state; the session row and its
        // persisted messages remain available for history rollback.
        session.resetComposerDraft()
        assertEquals(activeId, session.state.value.sessionId)
        assertEquals(1, engine.messages.size)
        assertEquals("already sent", engine.messages.single().contentText)
    }

    @Test
    fun item115ResetConversationSurfaceClearsBubblesAndStepsButKeepsHistory() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine()
        val transport = FakeTransport { idx, _, _, _ ->
            if (idx == 0) {
                AgentLlmTurnResult.Success(
                    text = "",
                    toolCalls = listOf(AgentToolCall(id = "t115", name = "query_records", argsJson = "{}")),
                )
            } else {
                AgentLlmTurnResult.Success(text = "读书打卡小岛已建好", toolCalls = emptyList())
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

        session.attachIsland("reading_island")
        advanceUntilIdle()
        val activeId = session.state.value.sessionId!!

        session.sendMessage("做一个读书打卡小岛")
        advanceUntilIdle()

        // The run produced visible bubbles and at least one process/tool step.
        assertTrue("expected conversation bubbles", session.state.value.messages.isNotEmpty())
        assertTrue("expected tool steps", session.state.value.toolSteps.isNotEmpty())
        val persistedBefore = engine.messages.count { it.sessionId == activeId }
        assertTrue("expected persisted sent messages", persistedBefore >= 2)

        // B-ABANDON-RESIDUE-01: explicit abandon clears the whole surface.
        session.resetConversationSurface()
        assertEquals(emptyList<AgentConversationMessage>(), session.state.value.messages)
        assertEquals(emptyList<AgentToolStep>(), session.state.value.toolSteps)
        assertNull(session.state.value.statusLabel)
        assertFalse(session.state.value.isRunning)

        // Sent history is untouched in the store and stays recoverable.
        assertEquals(persistedBefore, engine.messages.count { it.sessionId == activeId })
    }

    // Item115 P1 (checker rework, C-LEAK-01 follow-up): a late image
    // preparation result from island A must not re-attach after an A->B switch,
    // so the A image can never be submitted to B's agent. These tests exercise
    // the exact guard seam the AgentTalkBar photo callback invokes with the
    // generation captured at pick time (AgentImageResizer needs Android
    // Bitmap/Context and is covered by the full assembleDebug/gate instead).

    @Test
    fun item115P1StaleLateImageAfterIslandSwitchIsRejectedAndUnsubmittable() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val (session, _) = makeDraftTestSession(this, dispatcher)

        session.attachIsland("island_a")
        advanceUntilIdle()
        // Generation captured by the picker when the user chose the A image.
        val generationAtPickOnA = session.draftResetTick.value

        // User switches A -> B while the compression coroutine is in flight.
        session.attachIsland("island_b")
        advanceUntilIdle()
        val generationOnB = session.draftResetTick.value
        assertTrue("A->B must bump the draft generation", generationOnB > generationAtPickOnA)

        // The slow preparation finally succeeds and its callback fires late.
        val accepted = session.attachPendingImageIfCurrent(
            dummyPendingImage(),
            generationAtPickOnA,
        )
        assertFalse("stale A result must be discarded after switch", accepted)
        assertNull(session.state.value.pendingImage)

        // Submitting B's draft must carry no A media.
        session.sendMessage("看看这张图")
        advanceUntilIdle()

        val userMessage = session.state.value.messages.first {
            it.role == AgentMessageRole.USER
        }
        assertNull("A image must not be sent to B as attachment", userMessage.attachmentRef)
        assertNull("A image data must not be sent to B", userMessage.imageDataUrl)
    }

    @Test
    fun item115P1SameGenerationLateImageStillAttaches() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val (session, _) = makeDraftTestSession(this, dispatcher)

        session.attachIsland("island_a")
        advanceUntilIdle()
        val generationAtPick = session.draftResetTick.value

        // Normal completion while the context is unchanged still attaches.
        val accepted = session.attachPendingImageIfCurrent(dummyPendingImage(), generationAtPick)
        assertTrue("same-generation result must attach", accepted)
        assertNotNull(session.state.value.pendingImage)
        assertEquals("att_item115", session.state.value.pendingImage?.attachmentId)
    }

    @Test
    fun item115P1AfterResetOldGenerationRejectedButNewPickAttaches() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val (session, _) = makeDraftTestSession(this, dispatcher)

        session.attachIsland("island_a")
        advanceUntilIdle()
        val oldGeneration = session.draftResetTick.value

        // New chat / abandon within the same island resets the draft.
        session.resetComposerDraft()
        val newGeneration = session.draftResetTick.value
        assertEquals(oldGeneration + 1, newGeneration)

        // The in-flight result from the pre-reset generation is stale...
        assertFalse(
            session.attachPendingImageIfCurrent(dummyPendingImage(), oldGeneration),
        )
        assertNull(session.state.value.pendingImage)

        // ...while a fresh pick under the new generation attaches normally.
        assertTrue(
            session.attachPendingImageIfCurrent(dummyPendingImage(), newGeneration),
        )
        assertNotNull(session.state.value.pendingImage)
        assertEquals("att_item115", session.state.value.pendingImage?.attachmentId)
    }

    // Item115 P2 (same C-LEAK-01 scope, checker full-entry audit): two MORE
    // late-write channels live inside runLoop itself — the save-pending-image
    // writeback and the image-strip-retry writeback. attachIsland clears the
    // draft and bumps the tick but does NOT cancel activeJob, so a switch that
    // lands inside the blocking save or the first LLM round-trip lets the stale
    // continuation resurrect A's image into B's pendingImage. These tests pin
    // the generation guard with real IO threads + latches (the blocking save
    // cannot be driven by StandardTestDispatcher).

    private fun unsavedPendingImage(): AgentPendingImage = AgentPendingImage(
        attachmentId = null,
        mainJpegBytes = ByteArray(2) { 1 },
        thumbJpegBytes = ByteArray(2) { 2 },
        width = 1,
        height = 1,
        dataUrl = "data:image/jpeg;base64,AA==",
    )

    private fun waitForCondition(timeoutMs: Long = 15_000, condition: () -> Boolean) {
        val deadline = System.currentTimeMillis() + timeoutMs
        while (System.currentTimeMillis() < deadline) {
            if (condition()) return
            Thread.sleep(10)
        }
        assertTrue("condition not met within ${timeoutMs}ms", condition())
    }

    private fun newIoDraftSession(
        scope: CoroutineScope,
        engine: FakeEngine,
        transport: FakeTransport,
    ): HolmAgentSession = HolmAgentSession(
        engine = engine,
        transport = transport,
        configProvider = { configuredLlm },
        scope = scope,
        ioDispatcher = Dispatchers.IO,
        isChineseProvider = { true },
    )

    @Test
    fun item115P2LateRunLoopSaveWritebackAfterSwitchKeepsBDraftEmptyAndUnsubmittable() {
        val ioScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        try {
            val engine = FakeEngine()
            val aTurnEntered = CountDownLatch(1)
            val bTurnEntered = CountDownLatch(1)
            val transport = FakeTransport { idx, _, _, _ ->
                when (idx) {
                    0 -> {
                        aTurnEntered.countDown()
                        AgentLlmTurnResult.Success(text = "ok", toolCalls = emptyList())
                    }
                    else -> {
                        bTurnEntered.countDown()
                        AgentLlmTurnResult.Success(text = "b ok", toolCalls = emptyList())
                    }
                }
            }
            val session = newIoDraftSession(ioScope, engine, transport)

            session.attachIsland("island_a")
            waitForCondition { session.state.value.sessionId != null }
            val tickOnA = session.draftResetTick.value

            // Block engine.savePendingImage until the test has switched islands.
            val saveEntered = CountDownLatch(1)
            val releaseSave = CountDownLatch(1)
            engine.savePendingImageHandler = { _, _ ->
                saveEntered.countDown()
                releaseSave.await(15, TimeUnit.SECONDS)
                "att_saved_a"
            }

            session.attachPendingImage(unsavedPendingImage())
            session.sendMessage("A 岛选图后发送")
            assertTrue("savePendingImage must be reached", saveEntered.await(10, TimeUnit.SECONDS))

            // Switch lands while the save is blocked: clear + tick bump, no job cancel.
            session.attachIsland("island_b")
            assertTrue("A->B must bump generation", session.draftResetTick.value > tickOnA)
            assertNull(session.state.value.pendingImage)

            releaseSave.countDown()
            assertTrue("A turn must run after save", aTurnEntered.await(10, TimeUnit.SECONDS))
            // The guarded :754 writeback has already executed before sendTurn.
            assertNull(
                "stale A save must not write A image back into B's pendingImage",
                session.state.value.pendingImage,
            )
            waitForCondition { !session.state.value.isRunning }

            // A's own sent message legitimately carries the saved ref; that is
            // history on A, not B's draft.
            val aUserMessage = transport.receivedMessages[0]
                .filter { it.role == AgentMessageRole.USER }.last()
            assertEquals("att_saved_a", aUserMessage.attachmentRef)

            // B plain-text send must carry neither ref nor inline A image.
            session.sendMessage("B 岛纯文本")
            assertTrue("B turn must run", bTurnEntered.await(10, TimeUnit.SECONDS))
            val bUserMessage = transport.receivedMessages[1]
                .filter { it.role == AgentMessageRole.USER }.last()
            assertNull("B must not carry A attachment ref", bUserMessage.attachmentRef)
            assertNull("B must not carry A image data", bUserMessage.imageDataUrl)
            assertNull(session.state.value.pendingImage)
        } finally {
            ioScope.cancel()
        }
    }

    @Test
    fun item115P2LateStripRetryWritebackAfterSwitchIsRejected() {
        val ioScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        try {
            val engine = FakeEngine()
            val firstTurnEntered = CountDownLatch(1)
            val releaseFirstTurn = CountDownLatch(1)
            val retryTurnEntered = CountDownLatch(1)
            val bTurnEntered = CountDownLatch(1)
            val transport = FakeTransport { idx, _, _, _ ->
                when (idx) {
                    0 -> {
                        firstTurnEntered.countDown()
                        releaseFirstTurn.await(15, TimeUnit.SECONDS)
                        AgentLlmTurnResult.Failure(
                            errorMessage = "model rejects image",
                            httpStatus = 400,
                            shouldStripImages = true,
                        )
                    }
                    1 -> {
                        retryTurnEntered.countDown()
                        AgentLlmTurnResult.Success(text = "ok", toolCalls = emptyList())
                    }
                    else -> {
                        bTurnEntered.countDown()
                        AgentLlmTurnResult.Success(text = "b ok", toolCalls = emptyList())
                    }
                }
            }
            val session = newIoDraftSession(ioScope, engine, transport)

            session.attachIsland("island_a")
            waitForCondition { session.state.value.sessionId != null }
            val tickOnA = session.draftResetTick.value

            // Already-saved A image skips the blocking save branch; the wide
            // window is the first full LLM round-trip below.
            session.attachPendingImage(dummyPendingImage())
            session.sendMessage("A 岛图片触发降级重试")
            assertTrue("first turn must be reached", firstTurnEntered.await(10, TimeUnit.SECONDS))

            // Switch while the first round-trip is in flight.
            session.attachIsland("island_b")
            assertTrue("A->B must bump generation", session.draftResetTick.value > tickOnA)
            assertNull(session.state.value.pendingImage)

            releaseFirstTurn.countDown()
            assertTrue("strip retry turn must run", retryTurnEntered.await(10, TimeUnit.SECONDS))
            // The guarded :908 writeback ran before the retry sendTurn.
            assertNull(
                "strip-retry must not resurrect A image into B's pendingImage",
                session.state.value.pendingImage,
            )
            waitForCondition { !session.state.value.isRunning }

            session.sendMessage("B 岛纯文本")
            assertTrue("B turn must run", bTurnEntered.await(10, TimeUnit.SECONDS))
            val bUserMessage = transport.receivedMessages[2]
                .filter { it.role == AgentMessageRole.USER }.last()
            assertNull("B must not carry A attachment ref", bUserMessage.attachmentRef)
            assertNull("B must not carry A image data", bUserMessage.imageDataUrl)
            assertNull(session.state.value.pendingImage)
        } finally {
            ioScope.cancel()
        }
    }

    @Test
    fun item115P2SameGenerationRunLoopSaveWritebackPreservesAttachment() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val engine = FakeEngine()
        engine.savePendingImageHandler = { _, _ -> "att_saved_a" }
        val transport = FakeTransport { _, _, _, _ ->
            AgentLlmTurnResult.Success(text = "ok", toolCalls = emptyList())
        }
        val session = HolmAgentSession(
            engine = engine,
            transport = transport,
            configProvider = { configuredLlm },
            scope = this,
            ioDispatcher = dispatcher,
            isChineseProvider = { true },
        )

        session.attachIsland("island_a")
        advanceUntilIdle()
        session.attachPendingImage(unsavedPendingImage())
        session.sendMessage("A 岛同代际发送")
        advanceUntilIdle()

        // Normal same-generation flow keeps the saved reference on the draft...
        assertEquals("att_saved_a", session.state.value.pendingImage?.attachmentId)
        // ...and the sent user message carries it too.
        val userMessage = session.state.value.messages.first {
            it.role == AgentMessageRole.USER
        }
        assertEquals("att_saved_a", userMessage.attachmentRef)
    }
}
