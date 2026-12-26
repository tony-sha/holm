package app.holm.agent

import app.holm.core.LlmConfig
import app.holm.network.LlmHttpClient
import app.holm.network.ModelReasoningCapability
import app.holm.network.ReasoningParameterStyle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import uniffi.holm_ffi.FfiAgentChatParseOutcome
import uniffi.holm_ffi.FfiAgentChatRequestParams
import uniffi.holm_ffi.FfiLlmHttpRequestSpec
import uniffi.holm_ffi.FfiProtocolFamily
import uniffi.holm_ffi.hubBuildAgentChatRequest
import uniffi.holm_ffi.hubParseAgentChatResponse
import uniffi.holm_ffi.hubParseAgentSseChunk
import uniffi.holm_ffi.hubShouldFallbackToJsonProtocol
import uniffi.holm_ffi.hubShouldStripImagesOnError
import kotlin.coroutines.coroutineContext

/**
 * Streaming SSE + JSON-fallback transport wrapping `LlmHttpClient` (OkHttp) and zero-network
 * Rust `holm-model-hub` codecs (`hubBuildAgentChatRequest` / `hubParseAgentSseChunk`).
 *
 * Strictly executes networking on `Dispatchers.IO` and supports immediate coroutine cancellation.
 */
class AgentSseTransport(
    private val llmClient: LlmHttpClient,
    private val compactMenuProvider: (SessionEntryMode) -> String,
    private val supportsVision: (LlmConfig) -> Boolean = { true },
    private val forceJsonProtocol: (LlmConfig) -> Boolean = { false },
    private val preferNativeWebSearch: () -> Boolean = { false },
    private val onReasoningFallbackReset: ((LlmConfig) -> Unit)? = null,
) : AgentTransport {

    override suspend fun sendTurn(
        config: LlmConfig,
        systemPrompt: String,
        messages: List<AgentConversationMessage>,
        toolsJson: String?,
        useJsonProtocol: Boolean,
        stripImages: Boolean,
        onTextDelta: (String) -> Unit,
        entryMode: SessionEntryMode,
    ): AgentLlmTurnResult = sendTurnInternal(
        config = config,
        systemPrompt = systemPrompt,
        messages = messages,
        toolsJson = toolsJson,
        useJsonProtocol = useJsonProtocol,
        stripImages = stripImages,
        suppressReasoning = false,
        entryMode = entryMode,
        onTextDelta = onTextDelta,
    )

    private suspend fun sendTurnInternal(
        config: LlmConfig,
        systemPrompt: String,
        messages: List<AgentConversationMessage>,
        toolsJson: String?,
        useJsonProtocol: Boolean,
        stripImages: Boolean,
        suppressReasoning: Boolean,
        entryMode: SessionEntryMode,
        onTextDelta: (String) -> Unit,
    ): AgentLlmTurnResult = withContext(Dispatchers.IO) {
        val protocol = LlmHttpClient.parseProtocol(config.protocolFamily)
        val effectiveApiKey = resolveEffectiveApiKey(config)
        val effectiveJsonMode = useJsonProtocol || forceJsonProtocol(config)
        val effectiveStripImages = stripImages || !supportsVision(config)
        val effectiveSystem = if (effectiveJsonMode) {
            AgentLoopMechanics.buildJsonProtocolSystemPrompt(systemPrompt, compactMenuProvider(entryMode))
        } else {
            systemPrompt
        }
        val ffiMessages = messages.map { msg ->
            if (effectiveStripImages) msg.copy(imageDataUrl = null).toFfi() else msg.toFfi()
        }

        val reasoningEffort = if (suppressReasoning) null else config.effectiveReasoningEffort
        val reasoningStyle = if (reasoningEffort == null) {
            ReasoningParameterStyle.NONE
        } else {
            resolveReasoningStyle(config, reasoningEffort, protocol)
        }
        val wireReasoningEffort = reasoningEffort?.let {
            resolvedReasoningWireValue(
                raw = it,
                style = reasoningStyle,
                budgetMin = config.reasoningBudgetMin,
                budgetMax = config.reasoningBudgetMax,
            )
        }

        fun buildSpec(
            effort: String?,
            style: ReasoningParameterStyle?,
        ): FfiLlmHttpRequestSpec = hubBuildAgentChatRequest(
            FfiAgentChatRequestParams(
                protocol = protocol,
                baseUrl = config.baseUrl,
                modelId = config.modelId,
                systemPrompt = effectiveSystem,
                messages = ffiMessages,
                toolsJson = if (effectiveJsonMode) null else toolsJson,
                stream = true,
                temperature = 0.2,
                maxTokens = null,
                timeoutSecs = 120u,
                hasApiKey = effectiveApiKey.isNotBlank(),
                isReasoningModel = null,
                reasoningEffort = effort,
                reasoningStyle = style?.let { ReasoningParameterStyle.toFfi(it) },
            ),
        )

        val builtSpec = runCatching {
            if (wireReasoningEffort != null) {
                buildSpec(wireReasoningEffort, reasoningStyle)
            } else {
                buildSpec(null, null)
            }
        }.getOrElse { err ->
            return@withContext AgentLlmTurnResult.Failure(
                errorMessage = err.message ?: "请求构造失败",
            )
        }
        val spec = if (preferNativeWebSearch() && builtSpec.bodyJson != null) {
            builtSpec.copy(bodyJson = applyingNativeWebSearchIfPossible(protocol, builtSpec.bodyJson!!))
        } else {
            builtSpec
        }

        val textBuffer = StringBuilder()
        val toolAccumulator = AndroidToolCallDeltaAccumulator()
        var lastFinishReason: String? = null

        val response = try {
            llmClient.executeAgentRequest(
                protocol = protocol,
                spec = spec,
                apiKey = effectiveApiKey,
                onSseDataLine = { dataLine ->
                    coroutineContext.ensureActive()
                    val chunk = hubParseAgentSseChunk(protocol, dataLine)
                    if (chunk.textDelta.isNotEmpty()) {
                        textBuffer.append(chunk.textDelta)
                        if (!effectiveJsonMode) {
                            onTextDelta(chunk.textDelta)
                        }
                    }
                    toolAccumulator.ingest(
                        chunk.toolCallDeltas.map { AgentToolCall(id = it.id, name = it.name, argsJson = it.argsJson) },
                    )
                    if (!chunk.finishReason.isNullOrBlank()) {
                        lastFinishReason = chunk.finishReason
                    }
                },
            )
        } catch (ce: CancellationException) {
            throw ce
        } catch (t: Throwable) {
            return@withContext AgentLlmTurnResult.Failure(
                errorMessage = t.message ?: "网络连接中断",
            )
        }

        when (response) {
            is LlmHttpClient.AgentHttpResult.Error -> {
                // Single lossless automatic retry stripping reasoning on HTTP 400/422 (Design v2 §3.4.3).
                if (reasoningEffort != null &&
                    !suppressReasoning &&
                    LlmHttpClient.shouldStripReasoningOnError(response.httpStatus, response.rawBody)
                ) {
                    onReasoningFallbackReset?.invoke(config)
                    val retry = sendTurnInternal(
                        config = config.copy(
                            reasoningEffort = null,
                            reasoningStyle = null,
                            manualReasoningEffortOverride = null,
                        ),
                        systemPrompt = systemPrompt,
                        messages = messages,
                        toolsJson = toolsJson,
                        useJsonProtocol = useJsonProtocol,
                        stripImages = stripImages,
                        suppressReasoning = true,
                        entryMode = entryMode,
                        onTextDelta = onTextDelta,
                    )
                    return@withContext when (retry) {
                        is AgentLlmTurnResult.Success -> retry.copy(reasoningFallbackApplied = true)
                        is AgentLlmTurnResult.Failure -> retry
                    }
                }
                val statusShort = response.httpStatus?.toUShort()
                val shouldJson = !effectiveJsonMode && hubShouldFallbackToJsonProtocol(statusShort, response.rawBody)
                val shouldStrip = !effectiveStripImages && hubShouldStripImagesOnError(statusShort, response.rawBody)
                AgentLlmTurnResult.Failure(
                    errorMessage = "${response.mapped.title}: ${response.mapped.message}",
                    mappedError = response.mapped,
                    httpStatus = response.httpStatus,
                    rawBody = response.rawBody,
                    shouldFallbackJsonProtocol = shouldJson,
                    shouldStripImages = shouldStrip,
                )
            }

            is LlmHttpClient.AgentHttpResult.SseCompleted -> {
                val calls = toolAccumulator.finalizedCalls()
                AgentLlmTurnResult.Success(
                    text = textBuffer.toString(),
                    toolCalls = calls,
                    finishReason = lastFinishReason,
                    usedJsonProtocol = effectiveJsonMode,
                    strippedImages = effectiveStripImages,
                )
            }

            is LlmHttpClient.AgentHttpResult.JsonBody -> {
                when (val parsed = hubParseAgentChatResponse(protocol, response.rawBody)) {
                    is FfiAgentChatParseOutcome.Failed -> {
                        val shouldJson = !effectiveJsonMode &&
                            hubShouldFallbackToJsonProtocol(200u, response.rawBody)
                        AgentLlmTurnResult.Failure(
                            errorMessage = "${parsed.error.title}: ${parsed.error.message}",
                            mappedError = parsed.error,
                            httpStatus = 200,
                            rawBody = response.rawBody,
                            shouldFallbackJsonProtocol = shouldJson,
                        )
                    }
                    is FfiAgentChatParseOutcome.Parsed -> {
                        val resp = parsed.response
                        if (!effectiveJsonMode && resp.text.isNotEmpty()) {
                            onTextDelta(resp.text)
                        }
                        AgentLlmTurnResult.Success(
                            text = resp.text,
                            toolCalls = resp.toolCalls.map { AgentToolCall.fromFfi(it) },
                            finishReason = resp.finishReason,
                            usedJsonProtocol = effectiveJsonMode,
                            strippedImages = effectiveStripImages,
                        )
                    }
                }
            }
        }
    }

    private data class MutableToolCall(
        var id: String,
        var name: String,
        val args: StringBuilder,
    )

    companion object {
        /**
         * Resolves the effective wire parameter style for the active provider/protocol.
         * Mirrors Apple `ModelProfile.fallbackWireStyle` for cold-start/manual-override states
         * where no provider-declared capability style was persisted.
         */
        internal fun resolveReasoningStyle(
            config: LlmConfig,
            rawEffort: String,
            protocol: FfiProtocolFamily,
        ): ReasoningParameterStyle {
            val stored = config.reasoningStyle?.trim()?.takeIf { it.isNotEmpty() }
            if (stored != null) return ReasoningParameterStyle.fromWire(stored)
            val isBooleanSentinel = rawEffort == ModelReasoningCapability.SENTINEL_ON ||
                rawEffort == ModelReasoningCapability.SENTINEL_OFF
            if (config.providerId.equals("ollama", ignoreCase = true)) {
                return ReasoningParameterStyle.OLLAMA_THINK
            }
            return when (protocol) {
                FfiProtocolFamily.OPEN_AI_COMPATIBLE -> {
                    if (config.providerId.equals("openrouter", ignoreCase = true) && isBooleanSentinel) {
                        ReasoningParameterStyle.OPEN_AI_NESTED_REASONING
                    } else {
                        ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT
                    }
                }
                FfiProtocolFamily.ANTHROPIC_MESSAGES -> {
                    if (isBooleanSentinel) {
                        ReasoningParameterStyle.ANTHROPIC_THINKING
                    } else {
                        ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT
                    }
                }
                FfiProtocolFamily.GEMINI_GENERATE_CONTENT -> {
                    if (isBooleanSentinel || rawEffort.toIntOrNull() != null) {
                        ReasoningParameterStyle.GEMINI_THINKING_BUDGET
                    } else {
                        ReasoningParameterStyle.GEMINI_THINKING_LEVEL
                    }
                }
            }
        }

        /**
         * Normalizes provider-dynamic reasoning input for the zero-network Rust wire serializer.
         * Mirrors Apple `AgentSseTransport.resolvedReasoningWireValue`: resolves budget-based
         * boolean toggles (`AnthropicThinking` / `GeminiThinkingBudget`) into the numeric wire
         * budget when the vendor exposed `budget_min..budget_max`.
         */
        internal fun resolvedReasoningWireValue(
            raw: String,
            style: ReasoningParameterStyle,
            budgetMin: Int?,
            budgetMax: Int?,
        ): String {
            val trimmed = raw.trim()
            if (trimmed != ModelReasoningCapability.SENTINEL_ON) return trimmed
            return when (style) {
                ReasoningParameterStyle.ANTHROPIC_THINKING -> {
                    if (budgetMin != null) maxOf(1024, budgetMin).toString() else trimmed
                }
                ReasoningParameterStyle.GEMINI_THINKING_BUDGET -> {
                    if (budgetMin != null && budgetMax != null && budgetMax >= budgetMin) {
                        ((budgetMin.toLong() + budgetMax.toLong()) / 2L).toString()
                    } else {
                        trimmed
                    }
                }
                else -> trimmed
            }
        }

        /**
         * Injects provider-native search hints into outgoing JSON request bodies when
         * the user enables "Prefer model built-in search" (mirrors Apple AgentSseTransport).
         */
        fun applyingNativeWebSearchIfPossible(
            protocol: FfiProtocolFamily,
            bodyJson: String,
        ): String {
            val json = runCatching { JSONObject(bodyJson) }.getOrNull() ?: return bodyJson
            var modified = false
            when (protocol) {
                FfiProtocolFamily.GEMINI_GENERATE_CONTENT -> {
                    val tools = json.optJSONArray("tools") ?: JSONArray()
                    val alreadyHasSearch = (0 until tools.length()).any { i ->
                        tools.optJSONObject(i)?.has("google_search") == true
                    }
                    if (!alreadyHasSearch) {
                        tools.put(JSONObject().put("google_search", JSONObject()))
                        json.put("tools", tools)
                        modified = true
                    }
                }
                FfiProtocolFamily.ANTHROPIC_MESSAGES -> {
                    val tools = json.optJSONArray("tools") ?: JSONArray()
                    val alreadyHasSearch = (0 until tools.length()).any { i ->
                        tools.optJSONObject(i)?.optString("type")?.startsWith("web_search") == true
                    }
                    if (!alreadyHasSearch) {
                        tools.put(
                            JSONObject()
                                .put("type", "web_search_20250305")
                                .put("name", "web_search")
                                .put("max_uses", 3),
                        )
                        json.put("tools", tools)
                        modified = true
                    }
                }
                FfiProtocolFamily.OPEN_AI_COMPATIBLE -> {
                    if (!json.has("web_search_options")) {
                        json.put(
                            "web_search_options",
                            JSONObject().put("search_context_size", "low"),
                        )
                        modified = true
                    }
                }
            }
            return if (modified) json.toString() else bodyJson
        }

        /**
         * Cross-protocol wire serialization matching Design v2 §3.4.2.
         * Leaves [bodyJson] byte-for-byte untouched when [reasoningEffort] is null/blank.
         */
        fun applyingReasoningParametersIfPossible(
            protocol: FfiProtocolFamily,
            bodyJson: String,
            reasoningEffort: String?,
            reasoningStyle: ReasoningParameterStyle,
            budgetMin: Int? = null,
            budgetMax: Int? = null,
        ): String {
            val raw = reasoningEffort?.trim()?.takeIf { it.isNotEmpty() } ?: return bodyJson
            val json = runCatching { JSONObject(bodyJson) }.getOrNull() ?: return bodyJson
            val effectiveStyle = if (reasoningStyle != ReasoningParameterStyle.NONE) {
                reasoningStyle
            } else {
                when (protocol) {
                    FfiProtocolFamily.OPEN_AI_COMPATIBLE -> ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT
                    FfiProtocolFamily.ANTHROPIC_MESSAGES -> ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT
                    FfiProtocolFamily.GEMINI_GENERATE_CONTENT -> ReasoningParameterStyle.GEMINI_THINKING_LEVEL
                }
            }

            when (protocol) {
                FfiProtocolFamily.OPEN_AI_COMPATIBLE -> when (effectiveStyle) {
                    ReasoningParameterStyle.OPEN_AI_NESTED_REASONING -> {
                        val nested = when (raw) {
                            ModelReasoningCapability.SENTINEL_ON -> JSONObject().put("enabled", true)
                            ModelReasoningCapability.SENTINEL_OFF -> JSONObject().put("enabled", false)
                            else -> JSONObject().put("effort", raw)
                        }
                        json.put("reasoning", nested)
                    }
                    ReasoningParameterStyle.OLLAMA_THINK -> when (raw) {
                        ModelReasoningCapability.SENTINEL_ON -> json.put("think", true)
                        ModelReasoningCapability.SENTINEL_OFF -> json.put("think", false)
                        else -> json.put("reasoning_effort", raw)
                    }
                    else -> when (raw) {
                        ModelReasoningCapability.SENTINEL_ON -> json.put("reasoning_effort", "medium")
                        ModelReasoningCapability.SENTINEL_OFF -> json.put("reasoning_effort", "none")
                        else -> json.put("reasoning_effort", raw)
                    }
                }

                FfiProtocolFamily.ANTHROPIC_MESSAGES -> when (effectiveStyle) {
                    ReasoningParameterStyle.ANTHROPIC_THINKING -> {
                        when (raw) {
                            ModelReasoningCapability.SENTINEL_OFF -> {
                                json.put("thinking", JSONObject().put("type", "disabled"))
                            }
                            else -> {
                                val budget = raw.toIntOrNull()?.takeIf { it >= 1024 }
                                    ?: budgetMin?.takeIf { it >= 1024 }
                                    ?: 2048
                                json.put(
                                    "thinking",
                                    JSONObject()
                                        .put("type", "enabled")
                                        .put("budget_tokens", budget),
                                )
                                // Anthropic protocol constraint: remove non-1 temperature and raise max_tokens > budget.
                                if (json.has("temperature")) {
                                    val temp = json.optDouble("temperature", 1.0)
                                    if (temp != 1.0) {
                                        json.remove("temperature")
                                    }
                                }
                                val currentMax = json.optInt("max_tokens", 0)
                                if (currentMax <= budget) {
                                    json.put("max_tokens", budget + 2048)
                                }
                            }
                        }
                    }
                    else -> {
                        if (raw != ModelReasoningCapability.SENTINEL_ON && raw != ModelReasoningCapability.SENTINEL_OFF) {
                            json.put("output_config", JSONObject().put("effort", raw))
                        }
                    }
                }

                FfiProtocolFamily.GEMINI_GENERATE_CONTENT -> {
                    val genCfg = json.optJSONObject("generationConfig") ?: JSONObject()
                    when (effectiveStyle) {
                        ReasoningParameterStyle.GEMINI_THINKING_LEVEL -> {
                            // Strictly mutually exclusive: NEVER send thinkingBudget alongside thinkingLevel.
                            if (raw != ModelReasoningCapability.SENTINEL_ON && raw != ModelReasoningCapability.SENTINEL_OFF) {
                                genCfg.put("thinkingConfig", JSONObject().put("thinkingLevel", raw))
                                json.put("generationConfig", genCfg)
                            }
                        }
                        ReasoningParameterStyle.GEMINI_THINKING_BUDGET -> {
                            val tc = JSONObject()
                            when {
                                raw == ModelReasoningCapability.SENTINEL_OFF -> tc.put("thinkingBudget", 0)
                                raw == ModelReasoningCapability.SENTINEL_ON -> {
                                    if (budgetMin != null && budgetMax != null && budgetMax >= budgetMin) {
                                        tc.put("thinkingBudget", (budgetMin + budgetMax) / 2)
                                    }
                                }
                                else -> raw.toIntOrNull()?.takeIf { it >= 0 }?.let { tc.put("thinkingBudget", it) }
                            }
                            if (tc.length() > 0) {
                                genCfg.put("thinkingConfig", tc)
                                json.put("generationConfig", genCfg)
                            }
                        }
                        else -> Unit
                    }
                }
            }
            return json.toString()
        }

        fun resolveEffectiveApiKey(config: LlmConfig): String =
            LlmHttpClient.resolveEffectiveApiKey(config)
    }
}

/**
 * Ordered streaming tool-call accumulator matching Apple's `ToolCallDeltaAccumulator` (P1-2 / P1-3).
 * Tracks both real provider IDs (`call_xxx` / `toolu_xxx`) and positional indices (`idx_N`,
 * plus Anthropic `idx_N:toolu_xxx` markers) so argument deltas always concatenate onto the exact slot.
 */
internal class AndroidToolCallDeltaAccumulator {
    private data class Slot(
        var id: String,
        var name: String,
        val args: StringBuilder = StringBuilder(),
    )

    private val slots = mutableListOf<Slot>()
    private val idToSlotIndex = mutableMapOf<String, Int>()

    fun ingest(deltas: List<AgentToolCall>) {
        for (delta in deltas) {
            val (explicitIndex, realId) = parseIndexedId(delta.id)
            val indexedKey = explicitIndex?.let { "idx_$it" } ?: realId
            val existingIdx = resolveSlotIndex(realId, indexedKey, explicitIndex, delta.name)
            if (existingIdx != null) {
                val slot = slots[existingIdx]
                if (realId.isNotEmpty() && !realId.startsWith("idx_") && slot.id.startsWith("idx_")) {
                    idToSlotIndex[realId] = existingIdx
                    slot.id = realId
                }
                if (explicitIndex != null) {
                    idToSlotIndex["idx_$explicitIndex"] = existingIdx
                }
                if (delta.name.isNotEmpty()) {
                    slot.name = delta.name
                }
                if (delta.argsJson.isNotEmpty()) {
                    slot.args.append(delta.argsJson)
                }
            } else {
                val newIdx = slots.size
                val resolvedId = when {
                    realId.isNotEmpty() -> realId
                    indexedKey.isNotEmpty() -> indexedKey
                    else -> "call_$newIdx"
                }
                slots.add(Slot(id = resolvedId, name = delta.name, args = StringBuilder(delta.argsJson)))
                idToSlotIndex[resolvedId] = newIdx
                if (explicitIndex != null) {
                    idToSlotIndex["idx_$explicitIndex"] = newIdx
                } else {
                    idToSlotIndex["idx_$newIdx"] = newIdx
                }
            }
        }
    }

    fun finalizedCalls(): List<AgentToolCall> =
        slots
            .filter { it.name.isNotBlank() }
            .map { slot ->
                val trimmed = slot.args.toString().trim()
                AgentToolCall(
                    id = slot.id,
                    name = slot.name,
                    argsJson = trimmed.ifEmpty { "{}" },
                )
            }

    private fun resolveSlotIndex(
        realId: String,
        indexedKey: String,
        explicitIndex: Int?,
        name: String,
    ): Int? {
        if (realId.isNotEmpty()) {
            idToSlotIndex[realId]?.let { return it }
        }
        if (indexedKey.isNotEmpty()) {
            idToSlotIndex[indexedKey]?.let { return it }
        }
        if (explicitIndex == null && name.isEmpty() && realId.isEmpty() && slots.isNotEmpty()) {
            return slots.lastIndex
        }
        return null
    }

    private fun parseIndexedId(raw: String): Pair<Int?, String> {
        if (!raw.startsWith("idx_")) return null to raw
        val rest = raw.removePrefix("idx_")
        val colon = rest.indexOf(':')
        return if (colon >= 0) {
            rest.substring(0, colon).toIntOrNull() to rest.substring(colon + 1)
        } else {
            rest.toIntOrNull() to ""
        }
    }
}
