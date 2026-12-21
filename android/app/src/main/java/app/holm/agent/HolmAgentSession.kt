package app.holm.agent

import app.holm.core.LlmConfig
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import uniffi.holm_ffi.FfiAgentToolContext
import uniffi.holm_ffi.FfiAgentToolProfile
import uniffi.holm_ffi.FfiAgentToolSideEffect
import java.util.Locale
import java.util.TimeZone
import java.util.UUID

/**
 * Pure native Pi-style HolmAgentCore session shared across the bottom floating talk bar,
 * draggable Shaper sheet, and canvas long-press focus menu (Design v3 §2.1).
 *
 * Guarantees:
 * - No 6-turn hard cap; runs until finished, paused by 3x identical-error stall detection,
 *   or safety cap `maxTurns = 30` (extendable by +15 via [continueAfterMaxTurns]).
 * - Steering messages submitted while running are queued and injected before the next turn.
 * - Immediate cancellation on [stop] preserves undo tokens and sandbox preview drafts.
 * - Context compaction at 60% window with zero extra cloud calls.
 * - JSON Protocol fallback (HTTP 400/404/422/501 and HTTP 200 envelope) without replaying writes.
 * - Plain-text model image rejection gracefully strips images and keeps local attachment intact.
 * - All SQLite / FFI calls execute strictly off the main thread on [ioDispatcher].
 */
class HolmAgentSession(
    private val engine: AgentEngineBridge,
    private val transport: AgentTransport,
    private val configProvider: () -> LlmConfig,
    private val scope: CoroutineScope,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val isChineseProvider: () -> Boolean = { Locale.getDefault().language.startsWith("zh") },
    private val allowedExportRootsProvider: () -> List<String> = { emptyList() },
    private val contextWindowTokens: Int = AgentLoopMechanics.DEFAULT_CONTEXT_WINDOW_TOKENS,
    private val initialMaxTurns: Int = AgentLoopMechanics.DEFAULT_MAX_TURNS,
    private val onDataMutated: (islandId: String?) -> Unit = {},
    private val onOpenShaperRequested: (AgentSandboxPreview) -> Unit = {},
    private val onReminderReconcileNeeded: (() -> Unit)? = null,
    private val nowMsProvider: () -> Long = { System.currentTimeMillis() },
) {
    private val _state = MutableStateFlow(AgentUiState())
    val state: StateFlow<AgentUiState> = _state.asStateFlow()

    private var activeIslandId: String? = null
    private var activeJob: Job? = null
    private val activeJobLock = Any()
    private val steeringQueue = ArrayDeque<AgentConversationMessage>()
    private val stallDetector = AgentLoopMechanics.StallDetector()
    private var currentMaxTurns = initialMaxTurns
    private var runMutationCount = 0
    private var pendingStripImages = false
    private var forceJsonProtocol = false
    private var jsonFormatRetriesUsed = 0
    private val completedWriteCallIds = mutableSetOf<String>()

    /**
     * Loads or creates the persistent SQLite v7 session for [islandId] (`null` = global session).
     */
    fun attachIsland(islandId: String?) {
        if (activeIslandId == islandId && _state.value.sessionId != null) return
        activeIslandId = islandId
        scope.launch {
            val loaded = withContext(ioDispatcher) {
                runCatching {
                    val session = engine.getActiveAgentSession(islandId)
                        ?: engine.createAgentSession(islandId, "", nowMsProvider())
                    val persisted = engine.listAgentMessages(session.sessionId).map { row ->
                        AgentConversationMessage.fromFfi(
                            msg = row,
                            parsedToolCalls = AgentLoopMechanics.decodeToolCallsJson(row.toolCallsJson),
                        )
                    }
                    session.sessionId to persisted
                }.getOrNull()
            }
            if (loaded != null && activeIslandId == islandId) {
                _state.update {
                    it.copy(
                        sessionId = loaded.first,
                        messages = loaded.second,
                        pausedForMaxTurns = false,
                        pausedReason = null,
                        focusedBlock = null,
                    )
                }
            }
        }
    }

    /**
     * Starts a fresh session without deleting any previously saved island records or history.
     */
    fun startNewSession() {
        stop()
        val islandId = activeIslandId
        stallDetector.reset()
        steeringQueue.clear()
        completedWriteCallIds.clear()
        forceJsonProtocol = false
        pendingStripImages = false
        jsonFormatRetriesUsed = 0
        runMutationCount = 0
        currentMaxTurns = initialMaxTurns
        scope.launch {
            val newSessionId = withContext(ioDispatcher) {
                runCatching { engine.createAgentSession(islandId, "", nowMsProvider()).sessionId }.getOrNull()
            }
            _state.update {
                AgentUiState(
                    sessionId = newSessionId,
                    focusedBlock = null,
                    pendingImage = null,
                )
            }
        }
    }

    fun setCanvasFocus(focus: AgentCanvasFocus?) {
        _state.update { it.copy(focusedBlock = focus) }
    }

    fun attachPendingImage(image: AgentPendingImage?) {
        _state.update { it.copy(pendingImage = image) }
    }

    fun collapseQaCard() {
        _state.update { st ->
            st.copy(qaCard = st.qaCard?.copy(isCollapsed = true))
        }
    }

    fun expandQaCard() {
        _state.update { st ->
            st.copy(qaCard = st.qaCard?.copy(isCollapsed = false))
        }
    }

    fun dismissQaCard() {
        _state.update { it.copy(qaCard = null) }
    }

    fun dismissToast() {
        _state.update { it.copy(toast = null) }
    }

    fun dismissNotice() {
        _state.update { it.copy(notice = null) }
    }

    fun dismissConfirmation() {
        _state.update { it.copy(pendingConfirmation = null) }
    }

    fun dismissSchemaChoice() {
        _state.update { it.copy(pendingSchemaChoice = null) }
    }

    fun consumeShaperHandoff() {
        _state.update { it.copy(shouldOpenShaperSheet = false) }
    }

    fun clearSandboxPreview() {
        _state.update { it.copy(pendingSandboxPreview = null, shouldOpenShaperSheet = false) }
    }

    /**
     * Prepares a deterministic `PatchOp::UiInsertNode` preview for pinning a Q&A mini-widget
     * onto its target island's home view and opens the confirmation preview sheet.
     * Never mutates the live island silently.
     */
    fun pinMiniWidget(payload: MiniWidgetPayload) {
        val targetIslandId = payload.targetIslandId.ifBlank { activeIslandId ?: return }
        val isZh = isChineseProvider()
        scope.launch {
            val prep = withContext(ioDispatcher) {
                runCatching {
                    engine.preparePinMiniWidget(targetIslandId, payload, nowMsProvider())
                }.getOrNull()
            }
            val safeBundle = prep?.patchBundleJson ?: payload.toPatchBundleJson()
            val preview = AgentSandboxPreview(
                previewId = prep?.previewId ?: "local_pin_${UUID.randomUUID().toString().take(8)}",
                islandId = targetIslandId,
                toolName = "patch_island",
                summary = prep?.summary ?: if (isZh) {
                    "将「${payload.title}」钉到首页"
                } else {
                    "Pin \"${payload.title}\" to home"
                },
                scopeLabel = if (isZh) "首页布局" else "Home layout",
                dryRunPassed = prep?.dryRunPassed ?: false,
                patchBundleJson = safeBundle,
            )
            _state.update {
                it.copy(
                    pendingSandboxPreview = preview,
                    shouldOpenShaperSheet = true,
                )
            }
            onOpenShaperRequested(preview)
        }
    }

    /**
     * Routes a read-only routine briefing card's "预览调整" action into the sandbox preview flow.
     */
    fun triggerRoutineBriefingPreview(run: AgentRoutineRunItem) {
        val widget = run.parsedMiniWidget()
        if (widget != null) {
            pinMiniWidget(widget)
            return
        }
        val targetIslandId = run.islandId ?: activeIslandId
        val isZh = isChineseProvider()
        val preview = AgentSandboxPreview(
            previewId = "routine_preview_${run.runId.take(8)}",
            islandId = targetIslandId,
            toolName = "patch_island",
            summary = if (isZh) "基于「${run.title}」预览调整" else "Preview adjustment from \"${run.title}\"",
            scopeLabel = if (isZh) "结构" else "Layout",
            dryRunPassed = true,
        )
        _state.update {
            it.copy(
                pendingSandboxPreview = preview,
                shouldOpenShaperSheet = true,
            )
        }
        onOpenShaperRequested(preview)
    }

    /**
     * Cancels any in-flight SSE/network call immediately while keeping undo toasts and drafts intact.
     */
    fun stop() {
        val jobToCancel = synchronized(activeJobLock) {
            val j = activeJob
            activeJob = null
            j
        }
        jobToCancel?.cancel()
        synchronized(steeringQueue) {
            steeringQueue.clear()
        }
        _state.update {
            it.copy(
                isRunning = false,
                statusLabel = null,
                streamingText = "",
                steeringQueuedCount = 0,
            )
        }
    }

    /**
     * Submits a user message. If the loop is already running, queues it as a Steering update
     * that is injected cleanly before the next turn without aborting completed writes.
     */
    fun sendMessage(rawText: String) {
        val text = rawText.trim()
        val pendingImg = _state.value.pendingImage
        if (text.isEmpty() && pendingImg == null) return

        val isZh = isChineseProvider()
        val config = configProvider()
        if (!config.isConfigured) {
            _state.update {
                it.copy(
                    notice = AgentGentleNotice(
                        message = AgentHumanCopy.connectModelBody(isZh),
                        showConnectModelAction = true,
                    ),
                )
            }
            return
        }

        val focused = _state.value.focusedBlock
        val enrichedText = buildString {
            if (focused != null) {
                append("[Focused block: node_id=${focused.nodeId}")
                focused.recordId?.let { append(", record_id=$it") }
                append(", label=\"${focused.label}\"]\n")
            }
            append(text.ifEmpty { if (isZh) "请帮我识别这张图片并处理。" else "Please analyze this image." })
        }

        val userMsg = AgentConversationMessage(
            role = AgentMessageRole.USER,
            contentText = enrichedText,
            imageDataUrl = pendingImg?.dataUrl,
            attachmentRef = pendingImg?.attachmentId,
            createdAtMs = nowMsProvider(),
        )

        if (_state.value.isRunning) {
            synchronized(steeringQueue) {
                steeringQueue.addLast(userMsg)
            }
            _state.update {
                it.copy(
                    pendingImage = null,
                    steeringQueuedCount = synchronized(steeringQueue) { steeringQueue.size },
                    statusLabel = if (isZh) "已收到补充，将在下一步加入…" else "Queued for the next step…",
                )
            }
            return
        }

        stallDetector.reset()
        completedWriteCallIds.clear()
        runMutationCount = 0
        jsonFormatRetriesUsed = 0
        currentMaxTurns = initialMaxTurns

        val launched = scope.launch {
            runLoop(initialUserMessage = userMsg, config = config, isContinuing = false)
        }
        synchronized(activeJobLock) {
            activeJob = launched
        }
    }

    /**
     * Extends the safety turn budget by +15 turns after pausing at [initialMaxTurns].
     */
    fun continueAfterMaxTurns() {
        if (_state.value.isRunning) return
        val config = configProvider()
        if (!config.isConfigured) return
        currentMaxTurns += AgentLoopMechanics.CONTINUE_TURN_EXTENSION
        _state.update { it.copy(pausedForMaxTurns = false, pausedReason = null) }
        val launched = scope.launch {
            runLoop(initialUserMessage = null, config = config, isContinuing = true)
        }
        synchronized(activeJobLock) {
            activeJob = launched
        }
    }

    /**
     * Reverts a single write or batch mutation using its Rust-issued `undo_token`.
     */
    fun undoAction(undoToken: String, onComplete: ((Boolean) -> Unit)? = null) {
        scope.launch {
            val ok = withContext(ioDispatcher) {
                runCatching { engine.undoAgentAction(undoToken, nowMsProvider()) }.getOrDefault(false)
            }
            if (ok) {
                _state.update { it.copy(toast = null) }
                onDataMutated(activeIslandId)
            }
            onComplete?.invoke(ok)
        }
    }

    /**
     * Confirms a pending batch mutation, HTML export, or Markdown sync proposal.
     */
    fun confirmPendingAction(
        targetPath: String? = null,
        onResult: ((Result<String>) -> Unit)? = null,
    ) {
        val pending = _state.value.pendingConfirmation ?: return
        _state.update { it.copy(pendingConfirmation = null) }
        scope.launch {
            val result = withContext(ioDispatcher) {
                runCatching {
                    val now = nowMsProvider()
                    val roots = allowedExportRootsProvider()
                    val tz = TimeZone.getDefault().getOffset(now) / 1000
                    when (pending.toolName) {
                        "export_html" -> engine.confirmAgentExportHtml(
                            previewId = pending.previewId,
                            targetPath = requireNotNull(targetPath) { "Missing target path" },
                            allowedRoots = roots,
                            nowMs = now,
                            tzOffsetSecs = tz,
                        )
                        "sync_markdown" -> engine.confirmAgentSyncMarkdown(
                            previewId = pending.previewId,
                            targetFolder = requireNotNull(targetPath) { "Missing target folder" },
                            allowedRoots = roots,
                            nowMs = now,
                        )
                        else -> engine.confirmAgentBatchMutation(
                            previewId = pending.previewId,
                            nowMs = now,
                        )
                    }
                }
            }
            val isZh = isChineseProvider()
            result.onSuccess {
                onDataMutated(pending.islandId ?: activeIslandId)
                _state.update {
                    it.copy(
                        toast = AgentActionToast(
                            message = if (isZh) "已完成：${pending.summary}" else "Done: ${pending.summary}",
                            targetIslandId = pending.islandId ?: activeIslandId,
                        ),
                    )
                }
            }.onFailure { err ->
                _state.update {
                    it.copy(
                        notice = AgentGentleNotice(
                            message = err.message ?: if (isZh) "未能完成这次改动，请重试。" else "Could not complete this change.",
                        ),
                    )
                }
            }
            onResult?.invoke(result)
        }
    }

    /**
     * Resolves a `SCHEMA_CHOICE_REQUIRED` prompt by asking the session to either store the extra
     * detail in notes or propose adding the field via the Shaper preview sheet.
     */
    fun resolveSchemaChoice(addField: Boolean) {
        val choice = _state.value.pendingSchemaChoice ?: return
        _state.update { it.copy(pendingSchemaChoice = null) }
        val isZh = isChineseProvider()
        if (addField) {
            scope.launch {
                val displayIsland = withContext(ioDispatcher) {
                    engine.islandDisplayName(choice.islandId)
                }
                val followUp = if (isZh) {
                    "请先在「$displayIsland」中顺手新增字段 ${choice.unknownFields.joinToString("、")}，生成预览后再一并记下：${choice.originalPrompt}"
                } else {
                    "Add fields ${choice.unknownFields.joinToString(", ")} to $displayIsland with a preview, then save: ${choice.originalPrompt}"
                }
                sendMessage(followUp)
            }
        } else {
            val followUp = if (isZh) {
                "不新增字段，把多余信息放进备注并直接记下：${choice.originalPrompt}"
            } else {
                "Do not add new fields; put extra details in the note field and save: ${choice.originalPrompt}"
            }
            sendMessage(followUp)
        }
    }

    private suspend fun runLoop(
        initialUserMessage: AgentConversationMessage?,
        config: LlmConfig,
        isContinuing: Boolean,
    ) {
        val isZh = isChineseProvider()
        val sessionId = ensureSessionId()
        val history = _state.value.messages.toMutableList()
        var pendingLocalImage = _state.value.pendingImage

        if (initialUserMessage != null) {
            val savedImgRef = if (pendingLocalImage != null && pendingLocalImage.attachmentId == null) {
                withContext(ioDispatcher) {
                    runCatching { engine.savePendingImage(pendingLocalImage, nowMsProvider()) }.getOrNull()
                }
            } else {
                pendingLocalImage?.attachmentId
            }
            val msgWithRef = if (savedImgRef != null && initialUserMessage.attachmentRef == null) {
                initialUserMessage.copy(attachmentRef = savedImgRef)
            } else {
                initialUserMessage
            }
            history.add(msgWithRef)
            persistMessage(sessionId, msgWithRef)
            _state.update {
                it.copy(
                    isRunning = true,
                    statusLabel = if (isZh) "正在思考…" else "Thinking…",
                    streamingText = "",
                    pendingImage = if (savedImgRef != null) pendingLocalImage?.copy(attachmentId = savedImgRef) else null,
                    pausedForMaxTurns = false,
                    pausedReason = null,
                    messages = history.toList(),
                )
            }
            pendingLocalImage = _state.value.pendingImage
        } else if (isContinuing) {
            _state.update {
                it.copy(
                    isRunning = true,
                    statusLabel = if (isZh) "继续处理中…" else "Continuing…",
                    streamingText = "",
                )
            }
        }

        val profile = if (AgentLoopMechanics.shouldUseCoreToolProfile(contextWindowTokens)) {
            FfiAgentToolProfile.CORE
        } else {
            FfiAgentToolProfile.FULL
        }
        val (systemPrompt, toolsJson) = withContext(ioDispatcher) {
            engine.agentSystemPrompt() to engine.agentToolSchemasJson(profile)
        }

        var loggedRecordInRun = false
        var lastWriteToast: AgentActionToast? = null
        var openedShaperInRun = false
        var pendingMiniWidgetForRun: MiniWidgetPayload? = null
        var turnsUsed = if (isContinuing) _state.value.turnCount else 0
        var lastUserQuestion = initialUserMessage?.contentText.orEmpty()

        try {
            while (true) {
                // Inject queued Steering messages before the next turn starts.
                val steered = drainSteering()
                if (steered.isNotEmpty()) {
                    for (sMsg in steered) {
                        history.add(sMsg)
                        persistMessage(sessionId, sMsg)
                        lastUserQuestion = sMsg.contentText
                    }
                    _state.update {
                        it.copy(
                            steeringQueuedCount = 0,
                            messages = history.toList(),
                            statusLabel = if (isZh) "已结合你的补充继续…" else "Updating with your note…",
                        )
                    }
                }

                if (turnsUsed >= currentMaxTurns) {
                    _state.update {
                        it.copy(
                            isRunning = false,
                            statusLabel = null,
                            pausedForMaxTurns = true,
                            pausedReason = AgentHumanCopy.maxTurnsPausedMessage(isZh),
                            turnCount = turnsUsed,
                        )
                    }
                    return
                }

                // Compact history locally at 60% window with zero cloud requests.
                val (compacted, didCompact) = AgentLoopMechanics.compactIfNeeded(
                    systemPrompt = systemPrompt,
                    messages = history,
                    contextWindowTokens = contextWindowTokens,
                )
                if (didCompact) {
                    history.clear()
                    history.addAll(compacted)
                    _state.update {
                        it.copy(
                            compactCount = it.compactCount + 1,
                            messages = history.toList(),
                            notice = AgentGentleNotice(message = AgentHumanCopy.compactedNotice(isZh)),
                        )
                    }
                }

                turnsUsed += 1
                _state.update { it.copy(streamingText = "", turnCount = turnsUsed) }

                val streamBuilder = StringBuilder()
                var turnResult = transport.sendTurn(
                    config = config,
                    systemPrompt = systemPrompt,
                    messages = history,
                    toolsJson = toolsJson,
                    useJsonProtocol = forceJsonProtocol,
                    stripImages = pendingStripImages,
                    onTextDelta = { delta ->
                        streamBuilder.append(delta)
                        _state.update { it.copy(streamingText = streamBuilder.toString()) }
                    },
                )

                // Plain-text model image rejection -> strip image_data_url & retry text-only gently.
                if (turnResult is AgentLlmTurnResult.Failure && turnResult.shouldStripImages && !pendingStripImages) {
                    pendingStripImages = true
                    _state.update {
                        it.copy(
                            notice = AgentGentleNotice(message = AgentHumanCopy.imageFallbackNotice(isZh)),
                            pendingImage = pendingLocalImage,
                        )
                    }
                    turnResult = transport.sendTurn(
                        config = config,
                        systemPrompt = systemPrompt,
                        messages = history,
                        toolsJson = toolsJson,
                        useJsonProtocol = forceJsonProtocol,
                        stripImages = true,
                        onTextDelta = { delta ->
                            streamBuilder.append(delta)
                            _state.update { it.copy(streamingText = streamBuilder.toString()) }
                        },
                    )
                }

                // HTTP 400/404/422/501 tools unsupported -> switch to JSON Protocol fallback.
                if (turnResult is AgentLlmTurnResult.Failure && turnResult.shouldFallbackJsonProtocol && !forceJsonProtocol) {
                    forceJsonProtocol = true
                    _state.update { it.copy(jsonProtocolActive = true) }
                    turnResult = transport.sendTurn(
                        config = config,
                        systemPrompt = systemPrompt,
                        messages = history,
                        toolsJson = null,
                        useJsonProtocol = true,
                        stripImages = pendingStripImages,
                        onTextDelta = {},
                    )
                }

                val okTurn = when (turnResult) {
                    is AgentLlmTurnResult.Failure -> {
                        val stalled = stallDetector.recordError("model_turn", turnResult.httpStatus?.toString(), turnResult.errorMessage)
                        _state.update {
                            it.copy(
                                isRunning = false,
                                statusLabel = null,
                                streamingText = "",
                                notice = AgentGentleNotice(
                                    message = if (stalled) {
                                        AgentHumanCopy.stallPausedMessage(isZh)
                                    } else {
                                        turnResult.errorMessage.ifBlank {
                                            if (isZh) "暂时连不上模型，请稍后再试。" else "Could not reach the model right now."
                                        }
                                    },
                                ),
                            )
                        }
                        return
                    }
                    is AgentLlmTurnResult.Success -> turnResult
                }

                // Resolve tool calls (native or HTTP-200 JSON Protocol envelope).
                var resolvedText = okTurn.text
                var resolvedCalls = okTurn.toolCalls
                if (resolvedCalls.isEmpty()) {
                    val parsed = AgentLoopMechanics.parseJsonProtocolEnvelope(
                        rawText = okTurn.text,
                        requireEnvelope = okTurn.usedJsonProtocol || forceJsonProtocol,
                    )
                    when (parsed) {
                        is AgentLoopMechanics.JsonProtocolParseResult.ToolCalls -> {
                            forceJsonProtocol = true
                            resolvedCalls = parsed.calls
                            resolvedText = ""
                            _state.update { it.copy(jsonProtocolActive = true) }
                        }
                        is AgentLoopMechanics.JsonProtocolParseResult.Final -> {
                            resolvedText = parsed.reply
                            resolvedCalls = emptyList()
                        }
                        is AgentLoopMechanics.JsonProtocolParseResult.Invalid -> {
                            val stalled = stallDetector.recordError("json_protocol", "INVALID_JSON", parsed.reason)
                            if (stalled) {
                                _state.update {
                                    it.copy(
                                        isRunning = false,
                                        statusLabel = null,
                                        streamingText = "",
                                        notice = AgentGentleNotice(message = AgentHumanCopy.stallPausedMessage(isZh)),
                                    )
                                }
                                return
                            }
                            if (jsonFormatRetriesUsed < 1) {
                                jsonFormatRetriesUsed += 1
                                val correction = AgentConversationMessage(
                                    role = AgentMessageRole.USER,
                                    contentText = "Please reply with ONLY a valid JSON envelope matching the tool protocol.",
                                )
                                history.add(correction)
                                persistMessage(sessionId, correction)
                                continue
                            }
                        }
                        AgentLoopMechanics.JsonProtocolParseResult.NotProtocolJson -> Unit
                    }
                }

                // Record assistant turn in history and SQLite v7.
                val assistantMsg = AgentConversationMessage(
                    role = AgentMessageRole.ASSISTANT,
                    contentText = resolvedText,
                    toolCalls = resolvedCalls,
                    createdAtMs = nowMsProvider(),
                )
                history.add(assistantMsg)
                persistMessage(
                    sessionId = sessionId,
                    message = assistantMsg,
                    miniWidget = if (resolvedCalls.isEmpty()) pendingMiniWidgetForRun else null,
                )

                // No more tool calls -> turn completed.
                if (resolvedCalls.isEmpty()) {
                    val steerPending = synchronized(steeringQueue) { steeringQueue.isNotEmpty() }
                    if (steerPending) continue

                    val trimmedReply = resolvedText.trim()
                    val isPureWrite = loggedRecordInRun && !openedShaperInRun &&
                        _state.value.pendingConfirmation == null &&
                        _state.value.pendingSchemaChoice == null &&
                        lastWriteToast != null &&
                        trimmedReply.length <= 120 &&
                        pendingMiniWidgetForRun == null

                    _state.update { st ->
                        st.copy(
                            isRunning = false,
                            statusLabel = null,
                            streamingText = "",
                            messages = history.toList(),
                            toast = lastWriteToast ?: st.toast,
                            qaCard = if (!isPureWrite && (trimmedReply.isNotEmpty() || pendingMiniWidgetForRun != null)) {
                                AgentQaCard(
                                    question = lastUserQuestion,
                                    answerText = trimmedReply,
                                    isStreaming = false,
                                    isCollapsed = false,
                                    miniWidget = pendingMiniWidgetForRun,
                                )
                            } else {
                                st.qaCard
                            },
                            focusedBlock = null,
                        )
                    }
                    return
                }

                // Execute tool calls sequentially against the zero-network Rust dispatcher.
                for (call in resolvedCalls.take(AgentLoopMechanics.MAX_JSON_PARALLEL_CALLS)) {
                    // Never replay already-executed write calls within the same run (by call ID or compact signature, P2-6).
                    val writeSig = "${call.name}|${call.argsJson.filterNot { it.isWhitespace() }}"
                    if (completedWriteCallIds.contains(call.id) || completedWriteCallIds.contains(writeSig)) continue

                    _state.update {
                        it.copy(
                            statusLabel = AgentHumanCopy.toolStatusLabel(call.name, isZh),
                        )
                    }

                    val now = nowMsProvider()
                    val tz = TimeZone.getDefault().getOffset(now) / 1000
                    val ctx = FfiAgentToolContext(
                        activeIslandId = activeIslandId,
                        focusedNodeId = _state.value.focusedBlock?.nodeId,
                        focusedRecordId = _state.value.focusedBlock?.recordId,
                        attachedImageRef = pendingLocalImage?.attachmentId,
                        allowedExportRoots = allowedExportRootsProvider(),
                        sessionId = sessionId,
                        nowMs = now,
                        tzOffsetSecs = tz,
                        locale = if (isZh) "zh-Hans" else "en",
                        runMutationCount = runMutationCount.toUInt(),
                        platformUsesFilePicker = true,
                    )

                    val toolOut = withContext(ioDispatcher) {
                        engine.dispatchAgentTool(ctx, call.name, call.argsJson)
                    }

                    if (toolOut.ok) {
                        stallDetector.recordSuccess()
                        if (call.name == "aggregate_records" || call.name == "query_records") {
                            MiniWidgetPayload.tryBuildFromToolResult(
                                toolName = call.name,
                                targetIslandId = extractIslandIdFromPayload(toolOut.payloadJson) ?: activeIslandId,
                                payloadJson = toolOut.payloadJson,
                                isChinese = isZh,
                            )?.let { widget ->
                                pendingMiniWidgetForRun = widget
                            }
                        }
                        if (call.name == "schedule_reminder") {
                            onReminderReconcileNeeded?.invoke()
                        }
                        if (AgentHumanCopy.isWriteTool(toolOut.sideEffect)) {
                            runMutationCount += 1
                            completedWriteCallIds.add(call.id)
                            completedWriteCallIds.add(writeSig)
                            loggedRecordInRun = true
                            val toast = buildWriteToast(call.name, toolOut.payloadJson, toolOut.undoToken, isZh)
                            if (toast != null) {
                                lastWriteToast = toast
                                _state.update { it.copy(toast = toast) }
                            }
                            onDataMutated(extractIslandIdFromPayload(toolOut.payloadJson) ?: activeIslandId)
                        }

                        if (AgentHumanCopy.isShaperHandoffTool(call.name) && toolOut.previewId != null) {
                            val preview = buildSandboxPreview(call.name, toolOut.previewId!!, toolOut.payloadJson, isZh)
                            openedShaperInRun = true
                            _state.update {
                                it.copy(
                                    pendingSandboxPreview = preview,
                                    shouldOpenShaperSheet = true,
                                )
                            }
                            onOpenShaperRequested(preview)
                        }

                        if (AgentHumanCopy.isConfirmationTool(call.name) && toolOut.previewId != null) {
                            val confirmation = buildConfirmationCard(call.name, toolOut.previewId!!, toolOut.payloadJson, isZh)
                            _state.update { it.copy(pendingConfirmation = confirmation) }
                        }
                    } else {
                        if (toolOut.errorCode == "SCHEMA_CHOICE_REQUIRED") {
                            val choice = buildSchemaChoiceCard(toolOut.payloadJson, call.argsJson, lastUserQuestion, isZh)
                            if (choice != null) {
                                _state.update { it.copy(pendingSchemaChoice = choice) }
                            }
                        }
                        val stalled = stallDetector.recordError(call.name, toolOut.errorCode, toolOut.payloadJson)
                        if (stalled) {
                            _state.update {
                                it.copy(
                                    isRunning = false,
                                    statusLabel = null,
                                    streamingText = "",
                                    notice = AgentGentleNotice(message = AgentHumanCopy.stallPausedMessage(isZh)),
                                )
                            }
                            return
                        }
                    }

                    val toolMsg = if (okTurn.usedJsonProtocol || forceJsonProtocol) {
                        AgentConversationMessage(
                            role = AgentMessageRole.USER,
                            contentText = AgentLoopMechanics.formatJsonProtocolToolResult(
                                callId = call.id,
                                toolName = call.name,
                                ok = toolOut.ok,
                                payloadJson = toolOut.payloadJson,
                            ),
                            toolCallId = call.id,
                            toolName = call.name,
                            createdAtMs = nowMsProvider(),
                        )
                    } else {
                        AgentConversationMessage(
                            role = AgentMessageRole.TOOL,
                            contentText = toolOut.payloadJson,
                            toolCallId = call.id,
                            toolName = call.name,
                            createdAtMs = nowMsProvider(),
                        )
                    }
                    history.add(toolMsg)
                    persistMessage(sessionId, toolMsg, extraPreviewId = toolOut.previewId)
                    _state.update { it.copy(messages = history.toList()) }
                }
            }
        } catch (ce: CancellationException) {
            val thisJob = kotlinx.coroutines.currentCoroutineContext()[Job]
            val ownsActive = synchronized(activeJobLock) {
                if (activeJob === thisJob) {
                    activeJob = null
                    true
                } else {
                    false
                }
            }
            if (ownsActive) {
                _state.update {
                    it.copy(
                        isRunning = false,
                        statusLabel = null,
                        streamingText = "",
                        steeringQueuedCount = 0,
                    )
                }
            }
            throw ce
        } catch (t: Throwable) {
            val thisJob = kotlinx.coroutines.currentCoroutineContext()[Job]
            val ownsActive = synchronized(activeJobLock) {
                if (activeJob === thisJob) {
                    activeJob = null
                    true
                } else {
                    false
                }
            }
            if (ownsActive) {
                _state.update {
                    it.copy(
                        isRunning = false,
                        statusLabel = null,
                        streamingText = "",
                        notice = AgentGentleNotice(
                            message = t.message?.takeIf { m -> m.isNotBlank() }
                                ?: if (isZh) "处理过程被打断，请稍后再试。" else "Something went wrong. Please try again.",
                        ),
                    )
                }
            }
        } finally {
            val thisJob = kotlinx.coroutines.currentCoroutineContext()[Job]
            synchronized(activeJobLock) {
                if (activeJob === thisJob) {
                    activeJob = null
                }
            }
        }
    }

    private suspend fun ensureSessionId(): String {
        _state.value.sessionId?.let { return it }
        val islandId = activeIslandId
        val created = withContext(ioDispatcher) {
            runCatching {
                engine.getActiveAgentSession(islandId)?.sessionId
                    ?: engine.createAgentSession(islandId, "", nowMsProvider()).sessionId
            }.getOrDefault(UUID.randomUUID().toString())
        }
        _state.update { it.copy(sessionId = created) }
        return created
    }

    private suspend fun persistMessage(
        sessionId: String,
        message: AgentConversationMessage,
        extraPreviewId: String? = null,
        miniWidget: MiniWidgetPayload? = null,
    ) {
        val toolCallsJson = AgentLoopMechanics.encodeToolCallsJson(message.toolCalls)
        val uiMetaJson = message.toUiMetaJson(extraPreviewId = extraPreviewId, miniWidget = miniWidget)
        withContext(ioDispatcher) {
            runCatching {
                engine.appendAgentMessage(
                    sessionId = sessionId,
                    role = message.role.wireName,
                    contentText = message.contentText,
                    toolCallsJson = toolCallsJson,
                    toolCallId = message.toolCallId,
                    toolName = message.toolName,
                    uiMetaJson = uiMetaJson,
                    nowMs = message.createdAtMs,
                )
            }
        }
    }

    private fun drainSteering(): List<AgentConversationMessage> = synchronized(steeringQueue) {
        if (steeringQueue.isEmpty()) return emptyList()
        val list = steeringQueue.toList()
        steeringQueue.clear()
        list
    }

    private suspend fun buildWriteToast(
        toolName: String,
        payloadJson: String,
        undoToken: String?,
        isZh: Boolean,
    ): AgentActionToast? {
        val obj = runCatching { JSONObject(payloadJson) }.getOrNull()
        val targetIslandId = obj?.optString("island_id")?.takeIf { it.isNotBlank() } ?: activeIslandId
        val routed = obj?.optBoolean("routed_from_other_island", false) == true
        val islandName = targetIslandId?.let { id ->
            withContext(ioDispatcher) { engine.islandDisplayName(id) }
        } ?: targetIslandId.orEmpty()
        val message = when (toolName) {
            "add_record" -> if (routed && islandName.isNotBlank()) {
                if (isZh) "已记入「$islandName」" else "Saved to \"$islandName\""
            } else {
                if (isZh) "已记下 1 条记录" else "Saved 1 entry"
            }
            "update_record" -> if (isZh) "已更新记录" else "Updated entry"
            "delete_record" -> if (isZh) "已移除记录" else "Removed entry"
            "save_memory" -> if (isZh) "已记住这条偏好" else "Preference saved"
            "forget_memory" -> if (isZh) "已移除这条偏好" else "Preference removed"
            "create_todo" -> if (isZh) "已记下待办" else "To-do added"
            "complete_todo" -> if (isZh) "已完成待办" else "To-do completed"
            "schedule_reminder" -> if (isZh) "已设定提醒" else "Reminder set"
            else -> return null
        }
        return AgentActionToast(
            message = message,
            targetIslandId = targetIslandId,
            routedFromOtherIsland = routed,
            undoToken = undoToken,
            durationMs = if (toolName == "add_record") 4_000L else 5_000L,
        )
    }

    private fun extractIslandIdFromPayload(payloadJson: String): String? =
        runCatching { JSONObject(payloadJson).optString("island_id").takeIf { it.isNotBlank() } }.getOrNull()

    private fun buildSandboxPreview(
        toolName: String,
        previewId: String,
        payloadJson: String,
        isZh: Boolean,
    ): AgentSandboxPreview {
        val obj = runCatching { JSONObject(payloadJson) }.getOrNull()
        val islandId = obj?.optString("island_id")?.takeIf { it.isNotBlank() } ?: activeIslandId
        val dryRunPassed = obj?.optJSONObject("dry_run")?.optBoolean("passed", true) ?: true
        val scopeLabel = when (toolName) {
            "set_theme" -> if (isZh) "主题" else "Theme"
            "apply_layout_tweak" -> if (isZh) "布局" else "Layout"
            "create_island" -> if (isZh) "新小岛" else "New Island"
            "preview_rollback" -> if (isZh) "历史回滚" else "Rollback"
            else -> if (isZh) "结构" else "Structure"
        }
        val summary = obj?.optString("summary")?.takeIf { it.isNotBlank() }
            ?: when (toolName) {
                "set_theme" -> if (isZh) "已准备好新主题预览" else "Theme preview is ready"
                "apply_layout_tweak" -> if (isZh) "已准备好布局调整预览" else "Layout preview is ready"
                "create_island" -> if (isZh) "已准备好新小岛预览" else "New island preview is ready"
                "preview_rollback" -> if (isZh) "已准备好历史版本预览" else "History preview is ready"
                else -> if (isZh) "已准备好修改预览" else "Changes preview is ready"
            }
        return AgentSandboxPreview(
            previewId = previewId,
            islandId = islandId,
            toolName = toolName,
            summary = summary,
            scopeLabel = scopeLabel,
            dryRunPassed = dryRunPassed,
        )
    }

    private fun buildConfirmationCard(
        toolName: String,
        previewId: String,
        payloadJson: String,
        isZh: Boolean,
    ): AgentPendingConfirmation {
        val obj = runCatching { JSONObject(payloadJson) }.getOrNull()
        val islandId = obj?.optString("island_id")?.takeIf { it.isNotBlank() } ?: activeIslandId
        val summary = obj?.optString("summary")?.takeIf { it.isNotBlank() }
            ?: when (toolName) {
                "export_html" -> if (isZh) "导出独立网页文件" else "Export HTML page"
                "sync_markdown" -> if (isZh) "同步到 Markdown 文件夹" else "Sync Markdown folder"
                else -> if (isZh) "批量整理记录" else "Batch update entries"
            }
        val details = mutableListOf<String>()
        val itemCount = obj?.optInt("item_count", -1) ?: -1
        if (itemCount > 0) {
            details.add(if (isZh) "共 $itemCount 条改动，确认后才会一次写入" else "$itemCount changes ready for review")
        }
        val suggestedName = obj?.optString("suggested_name")?.takeIf { it.isNotBlank() }
        val itemsArr = obj?.optJSONArray("items")
        if (itemsArr != null) {
            for (i in 0 until itemsArr.length().coerceAtMost(5)) {
                val item = itemsArr.optJSONObject(i) ?: continue
                val op = item.optString("op")
                val reason = item.optString("reason")
                val line = when (op) {
                    "delete" -> if (isZh) "移除一条记录${if (reason.isNotBlank()) "：$reason" else ""}" else "Remove entry"
                    "create" -> if (isZh) "新增一条记录${if (reason.isNotBlank()) "：$reason" else ""}" else "Add entry"
                    else -> if (isZh) "更新一条记录${if (reason.isNotBlank()) "：$reason" else ""}" else "Update entry"
                }
                details.add(line)
            }
        }
        return AgentPendingConfirmation(
            previewId = previewId,
            toolName = toolName,
            summary = summary,
            detailLines = details,
            suggestedFileName = suggestedName,
            islandId = islandId,
            exportMode = obj?.optString("mode")?.takeIf { it.isNotBlank() },
        )
    }

    private fun buildSchemaChoiceCard(
        payloadJson: String,
        argsJson: String,
        originalPrompt: String,
        isZh: Boolean,
    ): AgentSchemaChoiceCard? {
        val payloadObj = runCatching { JSONObject(payloadJson) }.getOrNull()
        val argsObj = runCatching { JSONObject(argsJson) }.getOrNull()
        val islandId = payloadObj?.optString("island_id")?.takeIf { it.isNotBlank() }
            ?: argsObj?.optString("island_id")?.takeIf { it.isNotBlank() }
            ?: activeIslandId
            ?: return null
        val entity = payloadObj?.optString("entity")?.takeIf { it.isNotBlank() }
            ?: argsObj?.optString("entity")?.takeIf { it.isNotBlank() }
            ?: return null
        val structuredUnknown = payloadObj?.optJSONArray("unknown_fields")?.let { arr ->
            (0 until arr.length()).mapNotNull { arr.optString(it).takeIf(String::isNotBlank) }
        }.orEmpty()
        val unknown = if (structuredUnknown.isNotEmpty()) {
            structuredUnknown
        } else {
            argsObj?.optJSONObject("fields")?.keys()?.asSequence()?.toList().orEmpty()
        }
        return AgentSchemaChoiceCard(
            islandId = islandId,
            entity = entity,
            originalPrompt = originalPrompt,
            unknownFields = unknown,
            noteSummary = if (isZh) "发现小岛里还没有这些字段，要顺手加上还是先放进备注？" else "Some details do not have fields yet. Add them or save as a note?",
        )
    }
}
