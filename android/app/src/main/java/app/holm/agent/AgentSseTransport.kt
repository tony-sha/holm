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
        val toolAccumulators = LinkedHashMap<String, MutableToolCall>()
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
                    chunk.toolCallDeltas.forEachIndexed { idx, delta ->
                        val key = delta.id.ifBlank { "idx_$idx" }
                        val acc = toolAccumulators.getOrPut(key) {
                            MutableToolCall(id = key, name = delta.name, args = StringBuilder())
                        }
                        if (delta.name.isNotBlank()) acc.name = delta.name
                        if (delta.argsJson.isNotEmpty()) acc.args.append(delta.argsJson)
                    }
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
                val calls = toolAccumulators.values
                    .filter { it.name.isNotBlank() }
                    .map { AgentToolCall(id = it.id, name = it.name, argsJson = it.args.toString().ifBlank { "{}" }) }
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
        val id: String,
        var name: String,
        val args: StringBuilder,
    )
}
