package app.holm.agent

import app.holm.core.LlmConfig
import app.holm.core.WebSearchConfig
import app.holm.primitives.HolmFormHelpers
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
    private val webSearchClient: AgentWebSearchExecutor? = null,
    private val webSearchConfigProvider: () -> WebSearchConfig = { WebSearchConfig(enabled = false) },
) {
    private val _state = MutableStateFlow(AgentUiState())
    val state: StateFlow<AgentUiState> = _state.asStateFlow()

    /**
     * Item115: monotonic reset signal for the composer's local text state.
     * It increments whenever the unsent draft must be discarded: an island
     * context switch, a new conversation, or preview abandon. The Compose
     * talk bar keys its `remember`ed input on this so the text resets even
     * when the island id itself is unchanged ("新对话" inside one island).
     */
    private val _draftResetTick = MutableStateFlow(0)
    val draftResetTick: StateFlow<Int> = _draftResetTick.asStateFlow()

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
    private val dismissedMemorySlugs = mutableSetOf<String>()
    private var currentUserTurnText: String = ""
    private var currentUserTurnHasImage: Boolean = false
    private var currentEntryMode: SessionEntryMode = SessionEntryMode.TALK_BAR

    /** Display name of the active island for the current run, used by semantic tool steps. */
    @Volatile
    private var lastActiveIslandDisplayName: String? = null

    /**
     * Loads or creates the persistent SQLite v7 session for [islandId] (`null` = global session).
     */
    fun attachIsland(islandId: String?) {
        val contextChanged = activeIslandId != islandId
        if (!contextChanged && _state.value.sessionId != null) return
        activeIslandId = islandId
        // Item115 (C-LEAK-01): unsent text/media belong to the previous island
        // context. Clear them on a real context change so they can never show or
        // be sent from the new island. Same-id re-attach (e.g. refresh) keeps
        // the composer intact.
        if (contextChanged) resetComposerDraft()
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
                        toolSteps = emptyList(),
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
        // Item115 (B-ABANDON-RESIDUE-01): reset the composer text/media now,
        // not only after the async session row is created.
        resetComposerDraft()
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

    /**
     * Item115: discard the current unsent composer draft (text + pending media)
     * and bump the reset tick so UI-local input state is cleared. Sent
     * conversation history is intentionally untouched.
     */
    fun resetComposerDraft() {
        _draftResetTick.value += 1
        _state.update { it.copy(pendingImage = null) }
    }

    /**
     * Item115 P1 (C-LEAK-01 follow-up): attach an asynchronously prepared
     * image only when [generation] — the [draftResetTick] value captured at
     * pick time — is still the active draft generation.
     *
     * Image reading/resizing runs on IO and can finish after the user has
     * switched island, started a new conversation or abandoned a preview;
     * every such reset bumps the tick via [resetComposerDraft]. A stale
     * result is therefore dropped here instead of being written back into the
     * new island's `pendingImage` (which would let A-island media be sent to
     * the B-island agent). Returns false when the result is stale.
     */
    fun attachPendingImageIfCurrent(image: AgentPendingImage, generation: Int): Boolean {
        if (generation != _draftResetTick.value) return false
        attachPendingImage(image)
        return true
    }

    /**
     * Item115 (B-ABANDON-RESIDUE-01): clear the visible conversation surface for
     * an explicit preview abandon / draft close — stale bubbles, the tool-step
     * failure summary and transient cards. This is UI state only; persisted
     * messages remain in SQLite and are reloaded by [attachIsland] or history
     * rollback, so no sent history is deleted.
     */
    fun resetConversationSurface() {
        stop()
        _state.update {
            it.copy(
                isRunning = false,
                statusLabel = null,
                streamingText = "",
                messages = emptyList(),
                toolSteps = emptyList(),
                steeringQueuedCount = 0,
                qaCard = null,
                notice = null,
                pendingConfirmation = null,
                pendingSchemaChoice = null,
                pausedForMaxTurns = false,
                pausedReason = null,
                focusedBlock = null,
                latestWriteActionCard = null,
                pendingMemorySuggestion = null,
            )
        }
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

    fun dismissWriteActionCard() {
        _state.update { it.copy(latestWriteActionCard = null) }
    }

    fun dismissMemorySuggestion() {
        val slug = _state.value.pendingMemorySuggestion?.keySlug
        if (!slug.isNullOrBlank()) {
            dismissedMemorySlugs.add(slug)
        }
        _state.update { it.copy(pendingMemorySuggestion = null) }
    }

    /**
     * Explicit opt-in confirmation for a surfaced habit suggestion (Design v2 §2.5.1).
     * Never called automatically.
     */
    fun acceptMemorySuggestion() {
        val suggestion = _state.value.pendingMemorySuggestion ?: return
        val isZh = isChineseProvider()
        _state.update { it.copy(pendingMemorySuggestion = null) }
        scope.launch {
            val saved = withContext(ioDispatcher) {
                runCatching { engine.saveOptInMemory(suggestion, nowMsProvider()) }.getOrDefault(false)
            }
            if (saved) {
                _state.update { st ->
                    val alreadyPresent = st.lastInjectedMemories.any { it.content == suggestion.content }
                    val updatedMemories = if (alreadyPresent) {
                        st.lastInjectedMemories
                    } else {
                        st.lastInjectedMemories + InjectedMemoryRef(
                            memoryId = suggestion.keySlug,
                            category = suggestion.category,
                            content = suggestion.content,
                        )
                    }
                    st.copy(
                        lastInjectedMemories = updatedMemories,
                        toast = AgentActionToast(
                            message = if (isZh) "已记住这条习惯" else "Saved habit",
                            durationMs = 3_000L,
                        ),
                    )
                }
            }
        }
    }

    /**
     * Item 80: persist an on/off toggle for one of the habits injected into
     * this turn. The transparent panel owns the per-turn enabled view; the
     * persisted flag keeps future turns from injecting a disabled habit.
     */
    fun setInjectedMemoryEnabled(
        memoryId: String,
        enabled: Boolean,
        onResult: ((Boolean) -> Unit)? = null,
    ) {
        if (memoryId.isBlank()) {
            onResult?.invoke(false)
            return
        }
        scope.launch {
            val ok = withContext(ioDispatcher) {
                runCatching { engine.setShaperMemoryEnabled(memoryId, enabled) }.getOrDefault(false)
            }
            onResult?.invoke(ok)
        }
    }

    /**
     * Item 80: permanently delete one of this turn's injected habits and drop
     * it from the injection list so the capsule count/panel stay consistent.
     */
    fun deleteInjectedMemory(
        memoryId: String,
        onResult: ((Boolean) -> Unit)? = null,
    ) {
        if (memoryId.isBlank()) {
            onResult?.invoke(false)
            return
        }
        scope.launch {
            val ok = withContext(ioDispatcher) {
                runCatching { engine.deleteShaperMemory(memoryId) }.getOrDefault(false)
            }
            if (ok) {
                _state.update { st ->
                    st.copy(lastInjectedMemories = st.lastInjectedMemories.filterNot { it.memoryId == memoryId })
                }
            }
            onResult?.invoke(ok)
        }
    }

    /**
     * Idempotent undo for an inline write-action card ("查看 / 撤销", Design v2 §2.3.2).
     */
    fun undoWriteActionCard(card: AgentWriteActionCard, onComplete: ((Boolean) -> Unit)? = null) {
        if (card.isUndone) {
            onComplete?.invoke(true)
            return
        }
        val isZh = isChineseProvider()
        val token = card.undoToken
        if (token.isNullOrBlank()) {
            _state.update {
                it.copy(notice = AgentGentleNotice(message = AgentHumanCopy.expiredUndoNotice(isZh)))
            }
            onComplete?.invoke(false)
            return
        }
        scope.launch {
            val ok = withContext(ioDispatcher) {
                runCatching { engine.undoAgentAction(token, nowMsProvider()) }.getOrDefault(false)
            }
            if (ok) {
                val undoneCard = card.copy(isUndone = true, undoToken = null)
                _state.update { st ->
                    st.copy(
                        toast = null,
                        latestWriteActionCard = if (st.latestWriteActionCard?.recordId == card.recordId) undoneCard else st.latestWriteActionCard,
                        qaCard = st.qaCard?.let { qa ->
                            if (qa.writeActionCard?.recordId == card.recordId) {
                                qa.copy(writeActionCard = undoneCard)
                            } else {
                                qa
                            }
                        },
                    )
                }
                onDataMutated(card.islandId.ifBlank { activeIslandId })
            } else {
                _state.update {
                    it.copy(notice = AgentGentleNotice(message = AgentHumanCopy.expiredUndoNotice(isZh)))
                }
            }
            onComplete?.invoke(ok)
        }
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
                toolSteps = finalizeRunningToolSteps(
                    it.toolSteps,
                    AgentToolStepPhase.CANCELLED,
                    isChineseProvider(),
                    activeIslandId,
                    lastActiveIslandDisplayName,
                ),
            )
        }
    }

    /**
     * Submits a user message. If the loop is already running, queues it as a Steering update
     * that is injected cleanly before the next turn without aborting completed writes.
     *
     * Entry context (`entryMode`, focused block/record) is injected strictly into the Turn-1
     * developer/system envelope — NEVER concatenated into user-visible chat bubbles (Design v2 §2.2.1).
     */
    fun sendMessage(
        rawText: String,
        entryModeOverride: SessionEntryMode? = null,
    ) {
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
        val resolvedMode = entryModeOverride
            ?: focused?.entryMode
            ?: SessionEntryMode.TALK_BAR
        val cleanText = text.ifEmpty { if (isZh) "请帮我识别这张图片并处理。" else "Please analyze this image." }

        val userMsg = AgentConversationMessage(
            role = AgentMessageRole.USER,
            contentText = cleanText,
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

        currentUserTurnText = text
        currentUserTurnHasImage = pendingImg != null
        currentEntryMode = resolvedMode

        stallDetector.reset()
        completedWriteCallIds.clear()
        runMutationCount = 0
        jsonFormatRetriesUsed = 0
        currentMaxTurns = initialMaxTurns

        _state.update {
            it.copy(
                activeEntryMode = resolvedMode,
                pendingMemorySuggestion = null,
            )
        }

        val launched = scope.launch {
            runLoop(
                initialUserMessage = userMsg,
                config = config,
                isContinuing = false,
                entryMode = resolvedMode,
                capturedFocus = focused,
            )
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
            runLoop(
                initialUserMessage = null,
                config = config,
                isContinuing = true,
                entryMode = currentEntryMode,
                capturedFocus = _state.value.focusedBlock,
            )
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
        entryMode: SessionEntryMode = SessionEntryMode.TALK_BAR,
        capturedFocus: AgentCanvasFocus? = null,
    ) {
        val isZh = isChineseProvider()
        val sessionId = ensureSessionId()
        val history = _state.value.messages.toMutableList()
        var pendingLocalImage = _state.value.pendingImage
        // Item115 P2 (C-LEAK-01 residual): generation of the draft context this
        // run started in. The blocking savePendingImage call and the first full
        // LLM round-trip are both wide windows during which the user can switch
        // island / start a new chat / abandon, which bump the reset tick.
        // Late writebacks are gated on this token below.
        val generationAtRunStart = _draftResetTick.value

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
                    statusLabel = AgentHumanCopy.readingContextLabel(isZh),
                    streamingText = "",
                    toolSteps = emptyList(),
                    // The save completed late. Reattach the saved reference only
                    // when this run still belongs to the active generation;
                    // otherwise a switch/reset already cleared the draft and the
                    // stale continuation must preserve the CURRENT context's
                    // pendingImage (B's own draft), never resurrect A's image.
                    pendingImage = if (generationAtRunStart == _draftResetTick.value) {
                        if (savedImgRef != null) pendingLocalImage?.copy(attachmentId = savedImgRef) else null
                    } else {
                        it.pendingImage
                    },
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
        val webSearchCfg = webSearchConfigProvider()
        val modeAllowsWeb = AgentHumanCopy.modeAllowsClientWebSearch(entryMode)
        val allowWebSearch = modeAllowsWeb && webSearchClient != null && webSearchCfg.enabled
        val useNativeWebSearch = allowWebSearch && webSearchCfg.preferNativeModelSearch
        val injectClientWebSearch = allowWebSearch && !useNativeWebSearch

        val nowAtStart = nowMsProvider()
        val tzAtStart = TimeZone.getDefault().getOffset(nowAtStart) / 1000
        val entryRequest = SessionEntryRequest(
            mode = entryMode,
            activeIslandId = activeIslandId,
            focusedNodeId = capturedFocus?.nodeId,
            focusedRecordId = capturedFocus?.recordId,
            focusedEntity = capturedFocus?.entity,
            focusedDisplayLabel = capturedFocus?.label,
            includeMemories = true,
            locale = if (isZh) "zh-Hans" else "en",
            nowMs = nowAtStart,
            tzOffsetSecs = tzAtStart,
        )

        val (systemPrompt, toolsJson, entryContext) = withContext(ioDispatcher) {
            val basePrompt = engine.agentSystemPrompt()
            val ctx = runCatching { engine.buildSessionEntryContext(entryRequest) }.getOrNull()
            val effectivePrompt = if (ctx != null && ctx.contextEnvelope.isNotBlank()) {
                "$basePrompt\n\n${ctx.contextEnvelope}"
            } else {
                basePrompt
            }
            val baseTools = engine.agentToolSchemasJsonForMode(profile, entryMode)
            val effectiveTools = AgentWebSearchClient.injectWebSearchToolSchema(baseTools, injectClientWebSearch)
            Triple(effectivePrompt, effectiveTools, ctx)
        }

        val activeIslandDisplayName = entryContext?.activeIslandName
            ?: activeIslandId?.let { id -> withContext(ioDispatcher) { engine.islandDisplayName(id) } }
        lastActiveIslandDisplayName = activeIslandDisplayName

        if (entryContext != null) {
            _state.update {
                it.copy(
                    lastInjectedMemories = entryContext.injectedMemories,
                    statusLabel = if (isZh) "正在思考…" else "Thinking…",
                )
            }
        } else {
            _state.update { it.copy(statusLabel = if (isZh) "正在思考…" else "Thinking…") }
        }

        var loggedRecordInRun = false
        var lastWriteToast: AgentActionToast? = null
        var lastWriteActionCard: AgentWriteActionCard? = null
        var openedShaperInRun = false
        var pendingMiniWidgetForRun: MiniWidgetPayload? = null
        var lastReadTargetIslandId: String? = null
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
                    entryMode = entryMode,
                )

                // Plain-text model image rejection -> strip image_data_url & retry text-only gently.
                if (turnResult is AgentLlmTurnResult.Failure && turnResult.shouldStripImages && !pendingStripImages) {
                    pendingStripImages = true
                    _state.update {
                        it.copy(
                            notice = AgentGentleNotice(message = AgentHumanCopy.imageFallbackNotice(isZh)),
                            // The first LLM round-trip can outlive an island
                            // switch / reset. Reattach the image for the strip
                            // retry only in the same generation; otherwise keep
                            // the new context's draft untouched.
                            pendingImage = if (generationAtRunStart == _draftResetTick.value) {
                                pendingLocalImage
                            } else {
                                it.pendingImage
                            },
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
                        entryMode = entryMode,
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
                        entryMode = entryMode,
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
                    is AgentLlmTurnResult.Success -> {
                        if (turnResult.reasoningFallbackApplied) {
                            _state.update {
                                it.copy(
                                    notice = AgentGentleNotice(
                                        message = AgentHumanCopy.reasoningFallbackNotice(isZh),
                                    ),
                                )
                            }
                        }
                        turnResult
                    }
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
                    writeAction = if (resolvedCalls.isEmpty()) lastWriteActionCard else null,
                )

                // No more tool calls -> turn completed.
                if (resolvedCalls.isEmpty()) {
                    val steerPending = synchronized(steeringQueue) { steeringQueue.isNotEmpty() }
                    if (steerPending) continue

                    // Opt-in local-only habit extraction (zero silent write, Design v2 §2.5.1).
                    val candidateSuggestion = if (lastUserQuestion.isNotBlank()) {
                        withContext(ioDispatcher) {
                            val savedSlugs = runCatching { engine.listActiveShaperMemorySlugs() }.getOrDefault(emptySet())
                            runCatching { engine.extractMemoryCandidatesFromPrompt(lastUserQuestion) }
                                .getOrDefault(emptyList())
                                .firstOrNull { cand ->
                                    cand.keySlug !in savedSlugs && cand.keySlug !in dismissedMemorySlugs
                                }
                        }
                    } else {
                        null
                    }

                    val trimmedReply = resolvedText.trim()
                    val isPureWrite = loggedRecordInRun && !openedShaperInRun &&
                        _state.value.pendingConfirmation == null &&
                        _state.value.pendingSchemaChoice == null &&
                        lastWriteToast != null &&
                        lastWriteActionCard == null &&
                        trimmedReply.length <= 120 &&
                        pendingMiniWidgetForRun == null

                    val targetForTodayPin = if (activeIslandId == null) {
                        pendingMiniWidgetForRun?.targetIslandId?.takeIf { it.isNotBlank() }
                            ?: lastReadTargetIslandId
                    } else {
                        null
                    }

                    val shouldShowCard = !isPureWrite && (
                        trimmedReply.isNotEmpty() ||
                            pendingMiniWidgetForRun != null ||
                            lastWriteActionCard != null
                        )

                    _state.update { st ->
                        st.copy(
                            isRunning = false,
                            statusLabel = null,
                            streamingText = "",
                            messages = history.toList(),
                            toast = lastWriteToast ?: st.toast,
                            latestWriteActionCard = lastWriteActionCard ?: st.latestWriteActionCard,
                            pendingMemorySuggestion = candidateSuggestion,
                            qaCard = if (shouldShowCard) {
                                AgentQaCard(
                                    question = lastUserQuestion,
                                    answerText = trimmedReply.ifEmpty {
                                        lastWriteActionCard?.summaryLabel.orEmpty()
                                    },
                                    isStreaming = false,
                                    isCollapsed = false,
                                    miniWidget = pendingMiniWidgetForRun,
                                    writeActionCard = lastWriteActionCard,
                                    targetIslandIdForTodayPin = targetForTodayPin,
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
                            statusLabel = AgentHumanCopy.toolStatusLabel(call.name, activeIslandDisplayName, isZh),
                            toolSteps = upsertToolStep(
                                it.toolSteps,
                                AgentToolSemantics.toStep(
                                    id = call.id,
                                    snapshot = AgentToolSemanticSnapshot(
                                        toolName = call.name,
                                        phase = AgentToolStepPhase.RUNNING,
                                        isChinese = isZh,
                                        argsJson = call.argsJson,
                                        activeIslandId = activeIslandId,
                                        activeIslandName = activeIslandDisplayName,
                                    ),
                                ),
                            ),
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
                        userTurnText = currentUserTurnText,
                        userTurnHasImage = currentUserTurnHasImage,
                    )

                    val guardFailure = validateLedgerAmountGuard(
                        toolName = call.name,
                        argsJson = call.argsJson,
                        activeIslandId = activeIslandId,
                        userTurnText = currentUserTurnText,
                        userTurnHasImage = currentUserTurnHasImage,
                    )

                    val toolOut = if (guardFailure != null) {
                        _state.update {
                            it.copy(statusLabel = AgentHumanCopy.confirmingAmountLabel(isZh))
                        }
                        guardFailure
                    } else if (call.name == "web_search") {
                        val activeCfg = webSearchConfigProvider()
                        val parsedArgs = runCatching { JSONObject(call.argsJson) }.getOrNull()
                        val rawQuery = parsedArgs?.optString("query").orEmpty()
                        val maxRes = parsedArgs?.optInt("max_results", AgentWebSearchClient.MAX_RESULTS)
                            ?.coerceIn(1, AgentWebSearchClient.MAX_RESULTS)
                            ?: AgentWebSearchClient.MAX_RESULTS
                        val outcome = if (webSearchClient != null && activeCfg.enabled) {
                            webSearchClient.search(
                                rawQuery = rawQuery,
                                maxResults = maxRes,
                                config = activeCfg,
                                isChinese = isZh,
                            )
                        } else {
                            WebSearchOutcome(
                                ok = false,
                                query = AgentWebSearchClient.sanitizeQuery(rawQuery),
                                offline = true,
                                message = if (isZh) {
                                    "当前未开启联网搜索，请基于已有信息回答或提示用户确认。"
                                } else {
                                    "Web search is turned off. Answer from existing info or ask the user to confirm."
                                },
                            )
                        }
                        if (outcome.ok) {
                            _state.update { it.copy(statusLabel = AgentHumanCopy.webSearchDoneLabel(isZh)) }
                        }
                        uniffi.holm_ffi.FfiAgentToolOutput(
                            ok = true, // Offline/empty search degrades gracefully without triggering stall or red error box.
                            toolName = "web_search",
                            sideEffect = FfiAgentToolSideEffect.READ,
                            payloadJson = outcome.toToolPayloadJson(isZh),
                            undoToken = null,
                            previewId = null,
                            errorCode = null,
                        )
                    } else {
                        withContext(ioDispatcher) {
                            engine.dispatchAgentTool(ctx, call.name, call.argsJson)
                        }
                    }

                    val terminalPhase = if (toolOut.ok) {
                        AgentToolStepPhase.SUCCEEDED
                    } else {
                        AgentToolStepPhase.FAILED
                    }
                    val routedFromOtherIsland = runCatching {
                        JSONObject(toolOut.payloadJson).optBoolean("routed_from_other_island", false)
                    }.getOrDefault(false)
                    _state.update {
                        it.copy(
                            toolSteps = upsertToolStep(
                                it.toolSteps,
                                AgentToolSemantics.toStep(
                                    id = call.id,
                                    snapshot = AgentToolSemanticSnapshot(
                                        toolName = call.name,
                                        phase = terminalPhase,
                                        isChinese = isZh,
                                        argsJson = call.argsJson,
                                        resultJson = toolOut.payloadJson,
                                        activeIslandId = activeIslandId,
                                        activeIslandName = activeIslandDisplayName,
                                        errorCode = toolOut.errorCode,
                                        routedFromOtherIsland = routedFromOtherIsland,
                                    ),
                                ),
                            ),
                        )
                    }

                    if (toolOut.ok) {
                        stallDetector.recordSuccess()
                        if (call.name == "aggregate_records" || call.name == "query_records") {
                            val targetIsl = extractIslandIdFromPayload(toolOut.payloadJson) ?: activeIslandId
                            if (!targetIsl.isNullOrBlank()) {
                                lastReadTargetIslandId = targetIsl
                            }
                            MiniWidgetPayload.tryBuildFromToolResult(
                                toolName = call.name,
                                targetIslandId = targetIsl,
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
                            buildWriteActionCard(call.name, toolOut.payloadJson, toolOut.undoToken, isZh)?.let { card ->
                                lastWriteActionCard = card
                                _state.update { it.copy(latestWriteActionCard = card) }
                            }
                            onDataMutated(extractIslandIdFromPayload(toolOut.payloadJson) ?: activeIslandId)
                        }

                        if (AgentHumanCopy.isShaperHandoffTool(call.name) && toolOut.previewId != null) {
                            val previewArena = withContext(ioDispatcher) {
                                runCatching {
                                    engine.renderAgentSandboxPreview(toolOut.previewId!!, now, tz)
                                }.getOrNull()
                            }
                            val preview = buildSandboxPreview(
                                toolName = call.name,
                                previewId = toolOut.previewId!!,
                                payloadJson = toolOut.payloadJson,
                                isZh = isZh,
                                previewArena = previewArena,
                            )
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
                        toolSteps = finalizeRunningToolSteps(
                            it.toolSteps,
                            AgentToolStepPhase.CANCELLED,
                            isZh,
                            activeIslandId,
                            activeIslandDisplayName,
                        ),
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
                val failureMessage = t.message?.takeIf { m -> m.isNotBlank() }
                _state.update {
                    it.copy(
                        isRunning = false,
                        statusLabel = null,
                        streamingText = "",
                        toolSteps = finalizeRunningToolSteps(
                            it.toolSteps,
                            AgentToolStepPhase.FAILED,
                            isZh,
                            activeIslandId,
                            activeIslandDisplayName,
                            failureMessage,
                        ),
                        notice = AgentGentleNotice(
                            message = failureMessage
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
        writeAction: AgentWriteActionCard? = null,
    ) {
        val toolCallsJson = AgentLoopMechanics.encodeToolCallsJson(message.toolCalls)
        val uiMetaJson = message.toUiMetaJson(
            extraPreviewId = extraPreviewId,
            miniWidget = miniWidget,
            writeAction = writeAction,
        )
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

    private suspend fun buildWriteActionCard(
        toolName: String,
        payloadJson: String,
        undoToken: String?,
        isZh: Boolean,
    ): AgentWriteActionCard? {
        if (toolName != "add_record" && toolName != "update_record" && toolName != "delete_record") {
            return null
        }
        val obj = runCatching { JSONObject(payloadJson) }.getOrNull()
        val targetIslandId = obj?.optString("island_id")?.takeIf { it.isNotBlank() } ?: activeIslandId ?: return null
        val islandName = withContext(ioDispatcher) { engine.islandDisplayName(targetIslandId) } ?: targetIslandId
        val entity = obj?.optString("entity").orEmpty()
        val recordId = obj?.optString("record_id").orEmpty()
        val summaryLabel = when (toolName) {
            "add_record" -> if (isZh) "已记入「$islandName」" else "Saved to \"$islandName\""
            "update_record" -> if (isZh) "已更新「$islandName」的记录" else "Updated entry in \"$islandName\""
            else -> if (isZh) "已移除「$islandName」的记录" else "Removed entry from \"$islandName\""
        }
        return AgentWriteActionCard(
            toolName = toolName,
            islandId = targetIslandId,
            islandName = islandName,
            entity = entity,
            recordId = recordId,
            summaryLabel = summaryLabel,
            undoToken = undoToken,
            isUndone = false,
        )
    }

    private fun extractIslandIdFromPayload(payloadJson: String): String? =
        runCatching { JSONObject(payloadJson).optString("island_id").takeIf { it.isNotBlank() } }.getOrNull()

    private fun buildSandboxPreview(
        toolName: String,
        previewId: String,
        payloadJson: String,
        isZh: Boolean,
        previewArena: uniffi.holm_ffi.FfiResolvedArena? = null,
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
        val changeLines = mutableListOf<String>()
        obj?.optJSONArray("change_lines")?.let { arr ->
            for (i in 0 until arr.length().coerceAtMost(5)) {
                val line = arr.optString(i).trim()
                if (line.isNotEmpty()) changeLines.add(line)
            }
        }
        val preservedCount = obj?.optInt("preserved_record_count", 0)?.coerceAtLeast(0) ?: 0
        return AgentSandboxPreview(
            previewId = previewId,
            islandId = islandId,
            toolName = toolName,
            summary = summary,
            scopeLabel = scopeLabel,
            previewArena = previewArena,
            dryRunPassed = dryRunPassed,
            changeLines = changeLines,
            preservedRecordCount = preservedCount,
        )
    }

    companion object {
        /**
         * Deterministic tool-layer anti-fabrication ledger amount guardrail mirroring Rust Design v2 §2.3.1:
         * - Only guards `daily_ledger` / `transaction` on `add_record` and `update_record` (when `fields` contains `amount`).
         * - Non-amount `update_record` (e.g. note/category) ALWAYS passes with zero false positives.
         * - Attached images bypass the literal-number text check.
         * - Supports Arabic + Chinese numerals with generalized non-currency classifier exclusion.
         */
        fun validateLedgerAmountGuard(
            toolName: String,
            argsJson: String,
            activeIslandId: String?,
            userTurnText: String?,
            userTurnHasImage: Boolean,
        ): uniffi.holm_ffi.FfiAgentToolOutput? {
            if (toolName != "add_record" && toolName != "update_record") return null
            val args = runCatching { JSONObject(argsJson) }.getOrNull() ?: return null
            val targetIsland = args.optString("island_id").ifBlank { activeIslandId.orEmpty() }
            val entity = args.optString("entity")
            if (targetIsland != "daily_ledger" && entity != "transaction") return null

            val fields = args.optJSONObject("fields") ?: JSONObject()
            val hasAmountKey = fields.has("amount")
            if (toolName == "update_record" && !hasAmountKey) {
                return null
            }

            // Rule 1: Positive finite amount validation
            val rawAmount = if (hasAmountKey && !fields.isNull("amount")) fields.opt("amount") else null
            val parsedAmount = when (rawAmount) {
                is Number -> rawAmount.toDouble()
                is String -> rawAmount.trim().toDoubleOrNull()
                else -> null
            }
            if (parsedAmount == null || !parsedAmount.isFinite() || parsedAmount <= 0.0) {
                val payload = JSONObject()
                    .put("ok", false)
                    .put("code", "INVALID_AMOUNT")
                    .put("field", "amount")
                    .put("error", "金额必须为大于 0 的有效数字，请向用户确认实际金额。")
                    .toString()
                return uniffi.holm_ffi.FfiAgentToolOutput(
                    ok = false,
                    toolName = toolName,
                    sideEffect = FfiAgentToolSideEffect.WRITE_UNDOABLE,
                    payloadJson = payload,
                    undoToken = null,
                    previewId = null,
                    errorCode = "INVALID_AMOUNT",
                )
            }

            // Rule 2: Anti-fabrication user input check (bypassed when an image is attached or no text provided)
            if (!userTurnHasImage && userTurnText != null && !HolmFormHelpers.textContainsPositiveAmountLiteral(userTurnText)) {
                val payload = JSONObject()
                    .put("ok", false)
                    .put("code", "AMOUNT_NOT_PROVIDED_IN_USER_INPUT")
                    .put("field", "amount")
                    .put("error", "用户本轮消息中未提供具体金额数字，禁止猜测或虚构金额。请用友好自然的语气向用户确认实际金额后再记录。")
                    .toString()
                return uniffi.holm_ffi.FfiAgentToolOutput(
                    ok = false,
                    toolName = toolName,
                    sideEffect = FfiAgentToolSideEffect.WRITE_UNDOABLE,
                    payloadJson = payload,
                    undoToken = null,
                    previewId = null,
                    errorCode = "AMOUNT_NOT_PROVIDED_IN_USER_INPUT",
                )
            }
            return null
        }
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
