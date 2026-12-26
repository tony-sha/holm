package app.holm.shaper

import app.holm.core.HolmAndroidEngine
import app.holm.network.LlmCallResult
import app.holm.network.LlmHttpClient
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.holm_ffi.FfiChangeSummaryItem
import uniffi.holm_ffi.FfiDiagnosticError
import uniffi.holm_ffi.FfiResolvedArena
import uniffi.holm_ffi.FfiShapeMode
import uniffi.holm_ffi.FfiShapeStep
import uniffi.holm_ffi.FfiUnsupportedAlternative

sealed interface ShaperUiState {
    data object Idle : ShaperUiState

    data class Running(
        val sessionId: String?,
        val attempt: Int,
        val stageLabel: String,
    ) : ShaperUiState

    data class PreviewReady(
        val sessionId: String,
        val summary: String,
        val changeItems: List<FfiChangeSummaryItem>,
        val previewArena: FfiResolvedArena,
        val degradationNote: String?,
    ) : ShaperUiState

    data class Unsupported(
        val reason: String,
        val alternatives: List<FfiUnsupportedAlternative>,
    ) : ShaperUiState

    data class Failed(
        val message: String,
        val diagnostics: List<FfiDiagnosticError>,
    ) : ShaperUiState

    data object MissingModel : ShaperUiState
}

/**
 * Preview carrier & thin proxy for `HolmAgentSession` sandbox previews, while preserving the
 * 3-parameter constructor signature (`HolmApplication.kt:34`) and legacy offline regression shell.
 */
class ShaperController(
    private val engine: HolmAndroidEngine,
    private val llmClient: LlmHttpClient,
    private val backgroundScope: CoroutineScope,
) {
    private val _state = MutableStateFlow<ShaperUiState>(ShaperUiState.Idle)
    val state: StateFlow<ShaperUiState> = _state.asStateFlow()

    private var activeJob: Job? = null
    private var activeSessionId: String? = null

    fun startShape(
        mode: FfiShapeMode,
        instruction: String,
    ) {
        val config = engine.keyStore.getLlmConfig()
        if (!config.isConfigured) {
            _state.value = ShaperUiState.MissingModel
            return
        }
        val trimmed = instruction.trim()
        if (trimmed.isEmpty()) return

        activeJob?.cancel()
        activeJob = backgroundScope.launch {
            _state.value = ShaperUiState.Running(sessionId = null, attempt = 1, stageLabel = "Starting")
            val initialStep = runCatching {
                withContext(Dispatchers.IO) {
                    engine.beginShape(mode = mode, instruction = trimmed, injectMemories = true)
                }
            }.getOrElse { err ->
                _state.value = ShaperUiState.Failed(err.message ?: "未能开始生成预览，请稍后重试", emptyList())
                return@launch
            }
            driveLoop(initialStep)
        }
    }

    /**
     * Shows a sandbox preview produced directly by `HolmAgentSession` inside the draggable sheet.
     */
    fun showAgentSandboxPreview(
        previewId: String,
        summary: String,
        previewArena: FfiResolvedArena,
        changeItems: List<FfiChangeSummaryItem> = emptyList(),
        degradationNote: String? = null,
    ) {
        activeSessionId = previewId
        _state.value = ShaperUiState.PreviewReady(
            sessionId = previewId,
            summary = summary,
            changeItems = changeItems,
            previewArena = previewArena,
            degradationNote = degradationNote,
        )
    }

    private suspend fun driveLoop(initial: FfiShapeStep) {
        var step: FfiShapeStep = initial
        val config = engine.keyStore.getLlmConfig()

        while (true) {
            when (step) {
                is FfiShapeStep.NeedLlm -> {
                    activeSessionId = step.sessionId
                    _state.value = ShaperUiState.Running(
                        sessionId = step.sessionId,
                        attempt = step.attempt.toInt(),
                        stageLabel = step.stageLabel,
                    )
                    when (
                        val call = llmClient.chatCompletion(
                            config = config,
                            systemPrompt = step.systemPrompt,
                            userPrompt = step.userPrompt,
                        )
                    ) {
                        is LlmCallResult.Failure -> {
                            _state.value = ShaperUiState.Failed(
                                message = "${call.error.title}: ${call.error.message}",
                                diagnostics = emptyList(),
                            )
                            return
                        }
                        is LlmCallResult.Success -> {
                            step = runCatching {
                                withContext(Dispatchers.IO) {
                                    engine.stepShape(step.sessionId, call.content)
                                }
                            }.getOrElse { err ->
                                _state.value = ShaperUiState.Failed(err.message ?: "生成预览时遇到问题，请重试", emptyList())
                                return
                            }
                        }
                    }
                }
                is FfiShapeStep.ReadyForPreview -> {
                    activeSessionId = step.sessionId
                    _state.value = ShaperUiState.PreviewReady(
                        sessionId = step.sessionId,
                        summary = step.summary,
                        changeItems = step.changeItems,
                        previewArena = step.previewArena,
                        degradationNote = step.degradationNote,
                    )
                    return
                }
                is FfiShapeStep.UnsupportedCapability -> {
                    activeSessionId = null
                    _state.value = ShaperUiState.Unsupported(
                        reason = step.reason,
                        alternatives = step.alternatives,
                    )
                    return
                }
                is FfiShapeStep.Failed -> {
                    activeSessionId = null
                    _state.value = ShaperUiState.Failed(
                        message = step.message,
                        diagnostics = step.diagnostics,
                    )
                    return
                }
            }
        }
    }

    suspend fun renderAgentSandboxPreview(previewId: String): FfiResolvedArena? =
        withContext(Dispatchers.IO) {
            runCatching { engine.renderAgentSandboxPreview(previewId) }.getOrNull()
        }

    suspend fun confirmAgentSandboxPreview(previewId: String): String =
        withContext(Dispatchers.IO) {
            engine.confirmAgentSandboxPreview(previewId).islandId
        }

    suspend fun discardAgentSandboxPreview(previewId: String): Boolean =
        withContext(Dispatchers.IO) {
            runCatching { engine.discardAgentSandboxPreview(previewId) }.getOrDefault(false)
        }

    suspend fun commitPreview(): String? {
        val sessionId = activeSessionId ?: return null
        val rev = withContext(Dispatchers.IO) {
            engine.commitShape(sessionId)
        }
        activeSessionId = null
        _state.value = ShaperUiState.Idle
        return rev.islandId
    }

    fun discardPreview() {
        val sessionId = activeSessionId
        activeJob?.cancel()
        activeSessionId = null
        if (sessionId != null) {
            backgroundScope.launch(Dispatchers.IO) {
                engine.discardShape(sessionId)
            }
        }
        _state.value = ShaperUiState.Idle
    }
}
