package app.holm.agent

import app.holm.core.LlmConfig
import app.holm.network.LlmHttpClient
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import uniffi.holm_ffi.FfiAgentChatParseOutcome
import uniffi.holm_ffi.FfiAgentChatRequestParams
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
    private val compactMenuProvider: () -> String,
    private val supportsVision: (LlmConfig) -> Boolean = { true },
    private val forceJsonProtocol: (LlmConfig) -> Boolean = { false },
) : AgentTransport {

    override suspend fun sendTurn(
        config: LlmConfig,
        systemPrompt: String,
        messages: List<AgentConversationMessage>,
        toolsJson: String?,
        useJsonProtocol: Boolean,
        stripImages: Boolean,
        onTextDelta: (String) -> Unit,
    ): AgentLlmTurnResult = withContext(Dispatchers.IO) {
        val protocol = LlmHttpClient.parseProtocol(config.protocolFamily)
        val effectiveJsonMode = useJsonProtocol || forceJsonProtocol(config)
        val effectiveStripImages = stripImages || !supportsVision(config)
        val effectiveSystem = if (effectiveJsonMode) {
            AgentLoopMechanics.buildJsonProtocolSystemPrompt(systemPrompt, compactMenuProvider())
        } else {
            systemPrompt
        }
        val ffiMessages = messages.map { msg ->
            if (effectiveStripImages) msg.copy(imageDataUrl = null).toFfi() else msg.toFfi()
        }

        val spec = runCatching {
            hubBuildAgentChatRequest(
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
                    hasApiKey = config.apiKey.isNotBlank(),
                    isReasoningModel = null,
                ),
            )
        }.getOrElse { err ->
            return@withContext AgentLlmTurnResult.Failure(
                errorMessage = err.message ?: "请求构造失败",
            )
        }

        val textBuffer = StringBuilder()
        val toolAccumulator = AndroidToolCallDeltaAccumulator()
        var lastFinishReason: String? = null

        val response = try {
            llmClient.executeAgentRequest(
                protocol = protocol,
                spec = spec,
                apiKey = config.apiKey,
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
