package app.holm.network

import app.holm.core.LlmConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import okhttp3.Call
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import uniffi.holm_ffi.FfiAuthInjection
import uniffi.holm_ffi.FfiChatParseOutcome
import uniffi.holm_ffi.FfiChatRequestParams
import uniffi.holm_ffi.FfiHttpMethod
import uniffi.holm_ffi.FfiLlmHttpRequestSpec
import uniffi.holm_ffi.FfiLlmMappedError
import uniffi.holm_ffi.FfiProtocolFamily
import uniffi.holm_ffi.FfiTransportErrorKind
import uniffi.holm_ffi.hubBuildChatRequest
import uniffi.holm_ffi.hubBuildProbeRequest
import uniffi.holm_ffi.hubMapLlmError
import uniffi.holm_ffi.hubParseChatResponse
import java.io.IOException
import java.net.ConnectException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLException
import kotlin.coroutines.resume

sealed interface LlmCallResult {
    data class Success(val content: String) : LlmCallResult
    data class Failure(val error: FfiLlmMappedError) : LlmCallResult
}

/**
 * Client-side HTTP transport for OpenAI-compatible / Anthropic / Gemini BYOK requests.
 * Request payloads & response parsing are strictly delegated to zero-network Rust `holm-model-hub`.
 */
class LlmHttpClient(
    private val baseClient: OkHttpClient = OkHttpClient(),
) {
    suspend fun chatCompletion(
        config: LlmConfig,
        systemPrompt: String,
        userPrompt: String,
        temperature: Double = 0.2,
        timeoutSecs: UInt = 240u,
    ): LlmCallResult = withContext(Dispatchers.IO) {
        val protocol = parseProtocol(config.protocolFamily)
        val spec = runCatching {
            hubBuildChatRequest(
                FfiChatRequestParams(
                    protocol = protocol,
                    baseUrl = config.baseUrl,
                    modelId = config.modelId,
                    systemPrompt = systemPrompt,
                    userPrompt = userPrompt,
                    temperature = temperature,
                    maxTokens = null,
                    timeoutSecs = timeoutSecs,
                    hasApiKey = config.apiKey.isNotBlank(),
                    isProbe = false,
                    isReasoningModel = null,
                ),
            )
        }.getOrElse { err ->
            return@withContext LlmCallResult.Failure(
                hubMapLlmError(protocol, null, err.message.orEmpty(), FfiTransportErrorKind.OTHER),
            )
        }
        executeSpec(protocol, spec, config.apiKey)
    }

    suspend fun probe(config: LlmConfig): LlmCallResult = withContext(Dispatchers.IO) {
        val protocol = parseProtocol(config.protocolFamily)
        val spec = runCatching {
            hubBuildProbeRequest(
                protocol = protocol,
                baseUrl = config.baseUrl,
                modelId = config.modelId,
                hasApiKey = config.apiKey.isNotBlank(),
                isReasoningModel = null,
            )
        }.getOrElse { err ->
            return@withContext LlmCallResult.Failure(
                hubMapLlmError(protocol, null, err.message.orEmpty(), FfiTransportErrorKind.OTHER),
            )
        }
        executeSpec(protocol, spec, config.apiKey)
    }

    sealed interface AgentHttpResult {
        data object SseCompleted : AgentHttpResult
        data class JsonBody(val rawBody: String) : AgentHttpResult
        data class Error(
            val httpStatus: Int?,
            val rawBody: String,
            val mapped: FfiLlmMappedError,
        ) : AgentHttpResult
    }

    /**
     * Executes a multi-turn / streaming SSE agent request built by zero-network Rust `holm-model-hub`.
     * Properly wires coroutine cancellation straight into OkHttp `Call.cancel()` so Stop aborts in <= 500ms.
     */
    suspend fun executeAgentRequest(
        protocol: FfiProtocolFamily,
        spec: FfiLlmHttpRequestSpec,
        apiKey: String,
        onSseDataLine: (String) -> Unit,
    ): AgentHttpResult = withContext(Dispatchers.IO) {
        val timeout = spec.timeoutSecs.toLong().coerceIn(5L, 300L)
        val callTimeout = (timeout + 60L).coerceAtMost(360L)
        val client = baseClient.newBuilder()
            .connectTimeout(timeout, TimeUnit.SECONDS)
            .readTimeout(timeout, TimeUnit.SECONDS)
            .writeTimeout(timeout, TimeUnit.SECONDS)
            .callTimeout(callTimeout, TimeUnit.SECONDS)
            .build()

        val reqBuilder = buildOkHttpRequest(spec, apiKey)
        val call = client.newCall(reqBuilder.build())

        suspendCancellableCoroutine { cont ->
            cont.invokeOnCancellation {
                call.cancel()
            }
            try {
                call.execute().use { resp ->
                    val contentType = resp.header("Content-Type").orEmpty().lowercase()
                    if (!resp.isSuccessful) {
                        val rawBody = resp.body?.string().orEmpty()
                        val mapped = hubMapLlmError(protocol, resp.code.toUShort(), rawBody, FfiTransportErrorKind.NONE)
                        cont.resume(AgentHttpResult.Error(resp.code, rawBody, mapped))
                        return@suspendCancellableCoroutine
                    }
                    if (contentType.contains("text/event-stream")) {
                        val source = resp.body?.source()
                        if (source == null) {
                            cont.resume(AgentHttpResult.SseCompleted)
                            return@suspendCancellableCoroutine
                        }
                        while (!source.exhausted() && cont.isActive) {
                            val line = source.readUtf8Line() ?: break
                            val trimmed = line.trim()
                            if (trimmed.startsWith("data:")) {
                                val dataPayload = trimmed.removePrefix("data:").trim()
                                if (dataPayload == "[DONE]") break
                                if (dataPayload.isNotEmpty()) {
                                    onSseDataLine(dataPayload)
                                }
                            }
                        }
                        if (cont.isActive) {
                            cont.resume(AgentHttpResult.SseCompleted)
                        }
                    } else {
                        val rawBody = resp.body?.string().orEmpty()
                        if (cont.isActive) {
                            cont.resume(AgentHttpResult.JsonBody(rawBody))
                        }
                    }
                }
            } catch (e: SocketTimeoutException) {
                if (cont.isActive) {
                    val mapped = hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.TIMED_OUT)
                    cont.resume(AgentHttpResult.Error(null, e.message.orEmpty(), mapped))
                }
            } catch (e: ConnectException) {
                if (cont.isActive) {
                    val mapped = hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.CANNOT_CONNECT)
                    cont.resume(AgentHttpResult.Error(null, e.message.orEmpty(), mapped))
                }
            } catch (e: UnknownHostException) {
                if (cont.isActive) {
                    val mapped = hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.NETWORK_OFFLINE)
                    cont.resume(AgentHttpResult.Error(null, e.message.orEmpty(), mapped))
                }
            } catch (e: SSLException) {
                if (cont.isActive) {
                    val mapped = hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.TLS_FAILURE)
                    cont.resume(AgentHttpResult.Error(null, e.message.orEmpty(), mapped))
                }
            } catch (e: IOException) {
                if (cont.isActive) {
                    val mapped = hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.OTHER)
                    cont.resume(AgentHttpResult.Error(null, e.message.orEmpty(), mapped))
                }
            }
        }
    }

    private fun buildOkHttpRequest(
        spec: FfiLlmHttpRequestSpec,
        apiKey: String,
    ): Request.Builder {
        val reqBuilder = Request.Builder().url(spec.url)
        spec.headers.forEach { entry ->
            reqBuilder.header(entry.name, entry.value)
        }
        if (apiKey.isNotBlank()) {
            when (spec.authInjection) {
                FfiAuthInjection.BEARER_AUTHORIZATION -> reqBuilder.header("Authorization", "Bearer $apiKey")
                FfiAuthInjection.X_API_KEY -> reqBuilder.header("x-api-key", apiKey)
                FfiAuthInjection.X_GOOG_API_KEY -> reqBuilder.header("x-goog-api-key", apiKey)
                FfiAuthInjection.NONE -> Unit
            }
        }
        when (spec.method) {
            FfiHttpMethod.GET -> reqBuilder.get()
            FfiHttpMethod.POST -> {
                val body = (spec.bodyJson ?: "{}").toRequestBody(JSON_MEDIA_TYPE)
                reqBuilder.post(body)
            }
        }
        return reqBuilder
    }

    private fun executeSpec(
        protocol: FfiProtocolFamily,
        spec: FfiLlmHttpRequestSpec,
        apiKey: String,
    ): LlmCallResult {
        val timeout = spec.timeoutSecs.toLong().coerceIn(5L, 300L)
        val callTimeout = (timeout + 60L).coerceAtMost(360L)
        val client = baseClient.newBuilder()
            .connectTimeout(timeout, TimeUnit.SECONDS)
            .readTimeout(timeout, TimeUnit.SECONDS)
            .writeTimeout(timeout, TimeUnit.SECONDS)
            .callTimeout(callTimeout, TimeUnit.SECONDS)
            .build()

        val reqBuilder = buildOkHttpRequest(spec, apiKey)

        return try {
            client.newCall(reqBuilder.build()).execute().use { resp ->
                val rawBody = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    LlmCallResult.Failure(
                        hubMapLlmError(protocol, resp.code.toUShort(), rawBody, FfiTransportErrorKind.NONE),
                    )
                } else {
                    when (val parsed = hubParseChatResponse(protocol, rawBody)) {
                        is FfiChatParseOutcome.Parsed -> LlmCallResult.Success(parsed.content)
                        is FfiChatParseOutcome.Failed -> LlmCallResult.Failure(parsed.error)
                    }
                }
            }
        } catch (e: SocketTimeoutException) {
            LlmCallResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.TIMED_OUT))
        } catch (e: ConnectException) {
            LlmCallResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.CANNOT_CONNECT))
        } catch (e: UnknownHostException) {
            LlmCallResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.NETWORK_OFFLINE))
        } catch (e: SSLException) {
            LlmCallResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.TLS_FAILURE))
        } catch (e: IOException) {
            LlmCallResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.OTHER))
        }
    }

    companion object {
        private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()

        fun parseProtocol(value: String): FfiProtocolFamily = when (value) {
            "AnthropicMessages" -> FfiProtocolFamily.ANTHROPIC_MESSAGES
            "GeminiGenerateContent" -> FfiProtocolFamily.GEMINI_GENERATE_CONTENT
            else -> FfiProtocolFamily.OPEN_AI_COMPATIBLE
        }
    }
}
