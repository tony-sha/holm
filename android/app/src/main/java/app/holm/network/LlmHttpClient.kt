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
import org.json.JSONArray
import org.json.JSONObject
import uniffi.holm_ffi.FfiAuthInjection
import uniffi.holm_ffi.FfiChatParseOutcome
import uniffi.holm_ffi.FfiChatRequestParams
import uniffi.holm_ffi.FfiHttpMethod
import uniffi.holm_ffi.FfiLlmHttpRequestSpec
import uniffi.holm_ffi.FfiLlmMappedError
import uniffi.holm_ffi.FfiModelReasoningCapability
import uniffi.holm_ffi.FfiModelsParseOutcome
import uniffi.holm_ffi.FfiProtocolFamily
import uniffi.holm_ffi.FfiReasoningCapabilitySupport
import uniffi.holm_ffi.FfiReasoningParameterStyle
import uniffi.holm_ffi.FfiTransportErrorKind
import uniffi.holm_ffi.hubBuildChatRequest
import uniffi.holm_ffi.hubBuildModelsRequest
import uniffi.holm_ffi.hubBuildProbeRequest
import uniffi.holm_ffi.hubMapLlmError
import uniffi.holm_ffi.hubParseChatResponse
import uniffi.holm_ffi.hubParseModelsResponse
import uniffi.holm_ffi.hubParseOllamaShowCapability
import uniffi.holm_ffi.hubParseOllamaTags
import uniffi.holm_ffi.hubShouldStripReasoningOnError
import java.io.IOException
import java.net.ConnectException
import java.net.SocketTimeoutException
import java.net.URI
import java.net.UnknownHostException
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLException
import kotlin.coroutines.resume

sealed interface LlmCallResult {
    data class Success(val content: String) : LlmCallResult
    data class Failure(val error: FfiLlmMappedError) : LlmCallResult
}

/**
 * 3-state provider-metadata-driven reasoning support (Design v2 §3.2.1).
 * Strictly zero hardcoded model-name guessing.
 */
enum class ReasoningCapabilitySupport(val wireName: String) {
    EXPLICIT_LEVELS("explicit_levels"),
    BOOLEAN_TOGGLE("boolean_toggle"),
    UNSUPPORTED_OR_OMITTED("unsupported_or_omitted");

    companion object {
        fun fromWire(value: String?): ReasoningCapabilitySupport = when (value?.lowercase()) {
            "explicit_levels" -> EXPLICIT_LEVELS
            "boolean_toggle" -> BOOLEAN_TOGGLE
            else -> UNSUPPORTED_OR_OMITTED
        }

        fun fromFfi(value: FfiReasoningCapabilitySupport): ReasoningCapabilitySupport = when (value) {
            FfiReasoningCapabilitySupport.EXPLICIT_LEVELS -> EXPLICIT_LEVELS
            FfiReasoningCapabilitySupport.BOOLEAN_TOGGLE -> BOOLEAN_TOGGLE
            FfiReasoningCapabilitySupport.UNSUPPORTED_OR_OMITTED -> UNSUPPORTED_OR_OMITTED
        }
    }
}

enum class ReasoningParameterStyle(val wireName: String) {
    NONE("none"),
    OPEN_AI_REASONING_EFFORT("openai_reasoning_effort"),
    OPEN_AI_NESTED_REASONING("openai_nested_reasoning"),
    ANTHROPIC_OUTPUT_CONFIG_EFFORT("anthropic_output_config_effort"),
    ANTHROPIC_THINKING("anthropic_thinking"),
    GEMINI_THINKING_LEVEL("gemini_thinking_level"),
    GEMINI_THINKING_BUDGET("gemini_thinking_budget"),
    OLLAMA_THINK("ollama_think");

    companion object {
        fun fromWire(value: String?): ReasoningParameterStyle =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: NONE

        fun fromFfi(value: FfiReasoningParameterStyle?): ReasoningParameterStyle = when (value) {
            FfiReasoningParameterStyle.NONE, null -> NONE
            FfiReasoningParameterStyle.OPEN_AI_REASONING_EFFORT -> OPEN_AI_REASONING_EFFORT
            FfiReasoningParameterStyle.OPEN_AI_NESTED_REASONING -> OPEN_AI_NESTED_REASONING
            FfiReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT -> ANTHROPIC_OUTPUT_CONFIG_EFFORT
            FfiReasoningParameterStyle.ANTHROPIC_THINKING -> ANTHROPIC_THINKING
            FfiReasoningParameterStyle.GEMINI_THINKING_LEVEL -> GEMINI_THINKING_LEVEL
            FfiReasoningParameterStyle.GEMINI_THINKING_BUDGET -> GEMINI_THINKING_BUDGET
            FfiReasoningParameterStyle.OLLAMA_THINK -> OLLAMA_THINK
        }

        fun toFfi(value: ReasoningParameterStyle): FfiReasoningParameterStyle = when (value) {
            NONE -> FfiReasoningParameterStyle.NONE
            OPEN_AI_REASONING_EFFORT -> FfiReasoningParameterStyle.OPEN_AI_REASONING_EFFORT
            OPEN_AI_NESTED_REASONING -> FfiReasoningParameterStyle.OPEN_AI_NESTED_REASONING
            ANTHROPIC_OUTPUT_CONFIG_EFFORT -> FfiReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT
            ANTHROPIC_THINKING -> FfiReasoningParameterStyle.ANTHROPIC_THINKING
            GEMINI_THINKING_LEVEL -> FfiReasoningParameterStyle.GEMINI_THINKING_LEVEL
            GEMINI_THINKING_BUDGET -> FfiReasoningParameterStyle.GEMINI_THINKING_BUDGET
            OLLAMA_THINK -> FfiReasoningParameterStyle.OLLAMA_THINK
        }
    }
}

data class ModelReasoningCapability(
    val support: ReasoningCapabilitySupport,
    val availableLevels: List<String> = emptyList(),
    val defaultLevel: String? = null,
    val parameterStyle: ReasoningParameterStyle = ReasoningParameterStyle.NONE,
    val budgetMin: Int? = null,
    val budgetMax: Int? = null,
) {
    fun isSelectionValid(effort: String?): Boolean {
        val clean = effort?.trim()?.takeIf { it.isNotEmpty() } ?: return true
        return when (support) {
            ReasoningCapabilitySupport.EXPLICIT_LEVELS -> availableLevels.any { it == clean }
            ReasoningCapabilitySupport.BOOLEAN_TOGGLE -> clean == SENTINEL_ON || clean == SENTINEL_OFF
            ReasoningCapabilitySupport.UNSUPPORTED_OR_OMITTED -> false
        }
    }

    fun toJson(): String = JSONObject().apply {
        put("support", support.wireName)
        val arr = JSONArray()
        availableLevels.forEach { arr.put(it) }
        put("available_levels", arr)
        defaultLevel?.takeIf { it.isNotBlank() }?.let { put("default_level", it) }
        put("parameter_style", parameterStyle.wireName)
        budgetMin?.let { put("budget_min", it) }
        budgetMax?.let { put("budget_max", it) }
    }.toString()

    companion object {
        const val SENTINEL_ON = "__on__"
        const val SENTINEL_OFF = "__off__"

        fun fromFfi(value: FfiModelReasoningCapability): ModelReasoningCapability = ModelReasoningCapability(
            support = ReasoningCapabilitySupport.fromFfi(value.support),
            availableLevels = value.availableLevels.map { it.trim() }.filter { it.isNotEmpty() }.distinct(),
            defaultLevel = value.defaultLevel?.trim()?.takeIf { it.isNotEmpty() },
            parameterStyle = ReasoningParameterStyle.fromFfi(value.parameterStyle),
            budgetMin = value.budgetMin?.toLong()?.coerceAtMost(Int.MAX_VALUE.toLong())?.toInt(),
            budgetMax = value.budgetMax?.toLong()?.coerceAtMost(Int.MAX_VALUE.toLong())?.toInt(),
        )

        fun fromJson(raw: String?): ModelReasoningCapability? {
            if (raw.isNullOrBlank()) return null
            val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return null
            val support = ReasoningCapabilitySupport.fromWire(obj.optString("support"))
            val levels = mutableListOf<String>()
            obj.optJSONArray("available_levels")?.let { arr ->
                for (i in 0 until arr.length()) {
                    val v = arr.optString(i).trim()
                    if (v.isNotEmpty() && v !in levels) levels.add(v)
                }
            }
            return ModelReasoningCapability(
                support = support,
                availableLevels = levels,
                defaultLevel = obj.optString("default_level").takeIf { it.isNotBlank() && it != "null" },
                parameterStyle = ReasoningParameterStyle.fromWire(obj.optString("parameter_style")),
                budgetMin = if (obj.has("budget_min") && !obj.isNull("budget_min")) obj.optInt("budget_min") else null,
                budgetMax = if (obj.has("budget_max") && !obj.isNull("budget_max")) obj.optInt("budget_max") else null,
            )
        }

        /** Friendly bilingual label for known standard wire tokens; unknown provider tokens shown verbatim. */
        fun displayLabelForLevel(wireLevel: String, isChinese: Boolean): String = when (wireLevel.lowercase()) {
            "none" -> if (isChinese) "关闭" else "Off"
            "minimal" -> if (isChinese) "极轻" else "Minimal"
            "low" -> if (isChinese) "轻度" else "Low"
            "medium" -> if (isChinese) "均衡" else "Medium"
            "high" -> if (isChinese) "深度" else "High"
            "xhigh" -> if (isChinese) "极深" else "Extra High"
            "max" -> if (isChinese) "最高" else "Max"
            SENTINEL_ON -> if (isChinese) "开启思考" else "Thinking On"
            SENTINEL_OFF -> if (isChinese) "关闭思考" else "Thinking Off"
            else -> wireLevel
        }
    }
}

data class DiscoveredModelOption(
    val modelId: String,
    val displayName: String,
    val ownedBy: String? = null,
    val parameterSize: String? = null,
    val reasoningCapability: ModelReasoningCapability? = null,
)

sealed interface FetchModelsResult {
    data class Success(val models: List<DiscoveredModelOption>) : FetchModelsResult
    data class Failure(val error: FfiLlmMappedError) : FetchModelsResult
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
        val effectiveApiKey = resolveEffectiveApiKey(config)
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
                    hasApiKey = effectiveApiKey.isNotBlank(),
                    isProbe = false,
                    isReasoningModel = null,
                ),
            )
        }.getOrElse { err ->
            return@withContext LlmCallResult.Failure(
                hubMapLlmError(protocol, null, err.message.orEmpty(), FfiTransportErrorKind.OTHER),
            )
        }
        executeSpec(protocol, spec, effectiveApiKey)
    }

    suspend fun probe(config: LlmConfig): LlmCallResult = withContext(Dispatchers.IO) {
        val protocol = parseProtocol(config.protocolFamily)
        val effectiveApiKey = resolveEffectiveApiKey(config)
        val spec = runCatching {
            hubBuildProbeRequest(
                protocol = protocol,
                baseUrl = config.baseUrl,
                modelId = config.modelId,
                hasApiKey = effectiveApiKey.isNotBlank(),
                isReasoningModel = null,
            )
        }.getOrElse { err ->
            return@withContext LlmCallResult.Failure(
                hubMapLlmError(protocol, null, err.message.orEmpty(), FfiTransportErrorKind.OTHER),
            )
        }
        executeSpec(protocol, spec, effectiveApiKey)
    }

    /**
     * Fetches the live model catalog from the provider's `/models` (or Ollama `/api/tags`) endpoint,
     * extracting 100% provider-declared reasoning metadata with ZERO hardcoded model-name tables.
     */
    suspend fun fetchModels(config: LlmConfig): FetchModelsResult = withContext(Dispatchers.IO) {
        val protocol = parseProtocol(config.protocolFamily)
        val effectiveApiKey = resolveEffectiveApiKey(config)
        val isOllama = config.providerId.equals("ollama", ignoreCase = true) ||
            config.baseUrl.contains(":11434")
        val spec = if (isOllama) {
            val tagsUrl = buildOllamaRootUrl(config.baseUrl, "/api/tags")
            FfiLlmHttpRequestSpec(
                method = FfiHttpMethod.GET,
                url = tagsUrl,
                headers = emptyList(),
                authInjection = FfiAuthInjection.NONE,
                bodyJson = null,
                timeoutSecs = 15u,
            )
        } else {
            runCatching {
                hubBuildModelsRequest(
                    protocol = protocol,
                    baseUrl = config.baseUrl,
                    hasApiKey = effectiveApiKey.isNotBlank(),
                )
            }.getOrElse { err ->
                return@withContext FetchModelsResult.Failure(
                    hubMapLlmError(protocol, null, err.message.orEmpty(), FfiTransportErrorKind.OTHER),
                )
            }
        }

        val timeout = spec.timeoutSecs.toLong().coerceIn(5L, 30L)
        val client = baseClient.newBuilder()
            .connectTimeout(timeout, TimeUnit.SECONDS)
            .readTimeout(timeout, TimeUnit.SECONDS)
            .writeTimeout(timeout, TimeUnit.SECONDS)
            .callTimeout(timeout + 10L, TimeUnit.SECONDS)
            .build()
        val req = buildOkHttpRequest(spec, effectiveApiKey).build()

        try {
            client.newCall(req).execute().use { resp ->
                val rawBody = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    return@withContext FetchModelsResult.Failure(
                        hubMapLlmError(protocol, resp.code.toUShort(), rawBody, FfiTransportErrorKind.NONE),
                    )
                }
                val parsed = if (isOllama) {
                    hubParseOllamaTags(rawBody)
                } else {
                    hubParseModelsResponse(protocol, rawBody)
                }
                when (parsed) {
                    is FfiModelsParseOutcome.Failed -> FetchModelsResult.Failure(parsed.error)
                    is FfiModelsParseOutcome.Parsed -> {
                        val options = parsed.models.map { m ->
                            val cleanId = m.rawId.trim()
                            DiscoveredModelOption(
                                modelId = cleanId,
                                displayName = m.displayHint?.takeIf { it.isNotBlank() } ?: cleanId,
                                ownedBy = m.ownedBy,
                                parameterSize = m.parameterSize,
                                reasoningCapability = m.reasoningCapability?.let { ModelReasoningCapability.fromFfi(it) },
                            )
                        }
                        FetchModelsResult.Success(options)
                    }
                }
            }
        } catch (e: SocketTimeoutException) {
            FetchModelsResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.TIMED_OUT))
        } catch (e: ConnectException) {
            FetchModelsResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.CANNOT_CONNECT))
        } catch (e: UnknownHostException) {
            FetchModelsResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.NETWORK_OFFLINE))
        } catch (e: SSLException) {
            FetchModelsResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.TLS_FAILURE))
        } catch (e: IOException) {
            FetchModelsResult.Failure(hubMapLlmError(protocol, null, e.message.orEmpty(), FfiTransportErrorKind.OTHER))
        }
    }

    /**
     * Queries local Ollama `POST /api/show {"model":"<id>"}` to discover provider-declared
     * `capabilities: ["thinking"]` or `thinking_levels` (Design v2 §3.2.2).
     */
    suspend fun fetchOllamaShowCapability(
        baseUrl: String,
        modelId: String,
    ): ModelReasoningCapability? = withContext(Dispatchers.IO) {
        val cleanModel = modelId.trim()
        if (cleanModel.isEmpty()) return@withContext null
        val showUrl = buildOllamaRootUrl(baseUrl, "/api/show")
        val client = baseClient.newBuilder()
            .connectTimeout(5, TimeUnit.SECONDS)
            .readTimeout(5, TimeUnit.SECONDS)
            .writeTimeout(5, TimeUnit.SECONDS)
            .callTimeout(8, TimeUnit.SECONDS)
            .build()
        val body = JSONObject().put("model", cleanModel).toString().toRequestBody(JSON_MEDIA_TYPE)
        val req = Request.Builder().url(showUrl).post(body).build()
        runCatching {
            client.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val rawBody = resp.body?.string().orEmpty()
                parseOllamaShowCapability(rawBody)
            }
        }.getOrNull()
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

    internal fun buildOkHttpRequest(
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
        const val LOCAL_GATEWAY_DEFAULT_BEARER_TOKEN = "local"
        private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()

        fun parseProtocol(value: String): FfiProtocolFamily = when (value) {
            "AnthropicMessages" -> FfiProtocolFamily.ANTHROPIC_MESSAGES
            "GeminiGenerateContent" -> FfiProtocolFamily.GEMINI_GENERATE_CONTENT
            else -> FfiProtocolFamily.OPEN_AI_COMPATIBLE
        }

        fun isLocalLoopbackUrl(rawUrl: String): Boolean {
            val trimmed = rawUrl.trim()
            if (trimmed.isEmpty()) return false
            val uri = runCatching { URI(trimmed) }.getOrNull() ?: return false
            val scheme = uri.scheme?.lowercase() ?: return false
            if (scheme != "http" && scheme != "https") return false
            val host = uri.host?.lowercase()?.trim('[', ']') ?: return false
            return host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "10.0.2.2"
        }

        fun isDefaultLocalGatewayEndpoint(rawUrl: String): Boolean {
            if (!isLocalLoopbackUrl(rawUrl)) return false
            val uri = runCatching { URI(rawUrl.trim()) }.getOrNull() ?: return false
            return uri.port == 3425
        }

        /**
         * Resolves the outgoing API key for an LLM request, injecting the placeholder `"local"`
         * bearer token strictly for keyless OpenAI-compatible local gateway endpoints
         * (`providerId == "local_gateway"` or loopback port `:3425`). Never leaks to cloud/external hosts
         * or other local engines (Ollama / LM Studio / MLX).
         */
        fun resolveEffectiveApiKey(config: LlmConfig): String {
            val trimmed = config.apiKey.trim()
            if (trimmed.isNotEmpty()) {
                return trimmed
            }
            if (config.requiresApiKey) {
                return ""
            }
            if (parseProtocol(config.protocolFamily) != FfiProtocolFamily.OPEN_AI_COMPATIBLE) {
                return ""
            }
            if (!isLocalLoopbackUrl(config.baseUrl)) {
                return ""
            }
            if (config.providerId.equals("local_gateway", ignoreCase = true) || isDefaultLocalGatewayEndpoint(config.baseUrl)) {
                return LOCAL_GATEWAY_DEFAULT_BEARER_TOKEN
            }
            return ""
        }

        internal fun buildOllamaRootUrl(baseUrl: String, path: String): String {
            val trimmed = baseUrl.trim().trimEnd('/')
            val root = runCatching {
                val uri = URI(trimmed)
                val scheme = uri.scheme ?: "http"
                val authority = uri.rawAuthority
                if (!authority.isNullOrBlank()) "$scheme://$authority" else trimmed.removeSuffix("/v1")
            }.getOrDefault(trimmed.removeSuffix("/v1"))
            return "$root$path"
        }

        /**
         * Pure metadata parser for Ollama `/api/show` JSON. Zero model-name guessing.
         * Delegates to zero-network Rust `hub_parse_ollama_show_capability` via UniFFI.
         */
        fun parseOllamaShowCapability(rawBody: String): ModelReasoningCapability? =
            runCatching { hubParseOllamaShowCapability(rawBody) }
                .fold(
                    onSuccess = { ffi -> ffi?.let { ModelReasoningCapability.fromFfi(it) } },
                    onFailure = { parseOllamaShowCapabilityFallback(rawBody) },
                )

        /**
         * Detects HTTP 400/422 errors indicating the provider rejected a reasoning parameter (Design v2 §3.4.3).
         * Delegates to zero-network Rust `should_strip_reasoning_on_error` via UniFFI.
         */
        fun shouldStripReasoningOnError(httpStatus: Int?, rawBody: String): Boolean =
            runCatching { hubShouldStripReasoningOnError(httpStatus?.toUShort(), rawBody) }
                .getOrElse { shouldStripReasoningOnErrorFallback(httpStatus, rawBody) }

        // Host JVM unit tests do not ship the Android JNI library; these fallbacks mirror the
        // zero-network Rust parsers byte-for-byte so JVM tests exercise identical semantics.
        private fun parseOllamaShowCapabilityFallback(rawBody: String): ModelReasoningCapability? {
            val obj = runCatching { JSONObject(rawBody) }.getOrNull() ?: return null
            val levels = extractStringList(obj.optJSONArray("thinking_levels"))
                .ifEmpty { extractStringList(obj.optJSONArray("supported_thinking_levels")) }
            if (levels.isNotEmpty()) {
                return ModelReasoningCapability(
                    support = ReasoningCapabilitySupport.EXPLICIT_LEVELS,
                    availableLevels = levels,
                    defaultLevel = obj.optString("default_thinking_level").takeIf { it.isNotBlank() && it != "null" },
                    parameterStyle = ReasoningParameterStyle.OLLAMA_THINK,
                )
            }
            val caps = extractStringList(obj.optJSONArray("capabilities"))
            if (caps.any { it.equals("thinking", ignoreCase = true) }) {
                return ModelReasoningCapability(
                    support = ReasoningCapabilitySupport.BOOLEAN_TOGGLE,
                    availableLevels = emptyList(),
                    parameterStyle = ReasoningParameterStyle.OLLAMA_THINK,
                )
            }
            return null
        }

        private fun shouldStripReasoningOnErrorFallback(httpStatus: Int?, rawBody: String): Boolean {
            if (httpStatus != 400 && httpStatus != 422) return false
            val lower = rawBody.lowercase()
            val directMarkers = listOf(
                "reasoning_effort",
                "reasoning",
                "thinkingconfig",
                "thinking_level",
                "thinking_budget",
                "output_config",
                "budget_tokens",
                "unsupported_parameter",
                "unknown field",
                "extra_forbidden",
            )
            if (directMarkers.any { lower.contains(it) }) return true
            if (lower.contains("invalid_request_error") && (lower.contains("effort") || lower.contains("think"))) {
                return true
            }
            return false
        }

        /**
         * Extracts provider-declared reasoning capabilities by model ID from a raw `/models` response body.
         * Strictly inspects JSON metadata fields only — ZERO model-name heuristics!
         */
        fun extractReasoningCapabilitiesById(
            protocol: FfiProtocolFamily,
            rawBody: String,
        ): Map<String, ModelReasoningCapability> {
            val root = runCatching { JSONObject(rawBody) }.getOrNull() ?: return emptyMap()
            val items = root.optJSONArray("data")
                ?: root.optJSONArray("models")
                ?: return emptyMap()
            val out = LinkedHashMap<String, ModelReasoningCapability>()
            for (i in 0 until items.length()) {
                val item = items.optJSONObject(i) ?: continue
                val id = item.optString("id")
                    .ifBlank { item.optString("name") }
                    .ifBlank { item.optString("model") }
                    .trim()
                if (id.isEmpty()) continue
                val cap = extractReasoningCapability(protocol, item) ?: continue
                out[id] = cap
                if (id.startsWith("models/")) {
                    out[id.removePrefix("models/")] = cap
                }
            }
            return out
        }

        /**
         * Cross-ecosystem metadata extraction matching Design v2 §3.2.2 exactly.
         * Bare `{id, object, owned_by}` objects MUST return `null` regardless of model name.
         */
        fun extractReasoningCapability(
            protocol: FfiProtocolFamily,
            item: JSONObject,
        ): ModelReasoningCapability? {
            return when (protocol) {
                FfiProtocolFamily.GEMINI_GENERATE_CONTENT -> extractGeminiCapability(item)
                FfiProtocolFamily.ANTHROPIC_MESSAGES -> extractAnthropicCapability(item)
                FfiProtocolFamily.OPEN_AI_COMPATIBLE -> extractOpenAiCompatibleCapability(item)
            }
        }

        private fun extractGeminiCapability(item: JSONObject): ModelReasoningCapability? {
            val thinkingObj = item.optJSONObject("thinking")
            val budgetObj = item.optJSONObject("thinkingBudget")
                ?: thinkingObj?.optJSONObject("budget")
            val minBudget = budgetObj?.optInt("min", -1)?.takeIf { it >= 0 }
                ?: thinkingObj?.optInt("budget_min", -1)?.takeIf { it >= 0 }
                ?: thinkingObj?.optInt("minBudget", -1)?.takeIf { it >= 0 }
                ?: thinkingObj?.optInt("budgetMin", -1)?.takeIf { it >= 0 }
            val maxBudget = budgetObj?.optInt("max", -1)?.takeIf { it > 0 }
                ?: thinkingObj?.optInt("budget_max", -1)?.takeIf { it > 0 }
                ?: thinkingObj?.optInt("maxBudget", -1)?.takeIf { it > 0 }
                ?: thinkingObj?.optInt("budgetMax", -1)?.takeIf { it > 0 }
            val def = item.optString("defaultThinkingLevel")
                .ifBlank { thinkingObj?.optString("default").orEmpty() }
                .ifBlank { thinkingObj?.optString("defaultLevel").orEmpty() }
                .takeIf { it.isNotBlank() && it != "null" }

            val explicit = extractStringList(item.optJSONArray("supportedThinkingLevels"))
                .ifEmpty { extractStringList(item.optJSONArray("thinkingLevels")) }
                .ifEmpty { extractStringList(thinkingObj?.optJSONArray("levels")) }
            if (explicit.isNotEmpty()) {
                return ModelReasoningCapability(
                    support = ReasoningCapabilitySupport.EXPLICIT_LEVELS,
                    availableLevels = explicit,
                    defaultLevel = def,
                    parameterStyle = ReasoningParameterStyle.GEMINI_THINKING_LEVEL,
                    budgetMin = minBudget,
                    budgetMax = maxBudget,
                )
            }
            val thinkingVal = item.opt("thinking")
            val thinkingEnabled = thinkingVal == true ||
                (thinkingObj != null && thinkingObj.optBoolean("supported", true))
            val budgetVal = item.opt("thinkingBudget")
            val hasBudget = budgetObj != null ||
                budgetVal == true ||
                budgetVal is Number ||
                minBudget != null ||
                maxBudget != null
            if (thinkingEnabled || hasBudget) {
                return ModelReasoningCapability(
                    support = ReasoningCapabilitySupport.BOOLEAN_TOGGLE,
                    availableLevels = emptyList(),
                    defaultLevel = def,
                    parameterStyle = ReasoningParameterStyle.GEMINI_THINKING_BUDGET,
                    budgetMin = minBudget,
                    budgetMax = maxBudget,
                )
            }
            return null
        }

        private fun extractAnthropicCapability(item: JSONObject): ModelReasoningCapability? {
            val caps = item.optJSONObject("capabilities")
            val effortObj = caps?.optJSONObject("effort")
            val thinkingObj = caps?.optJSONObject("thinking")
            val def = effortObj?.optString("default")
                ?.takeIf { it.isNotBlank() && it != "null" }
                ?: thinkingObj?.optString("default")?.takeIf { it.isNotBlank() && it != "null" }
            val minBudget = thinkingObj?.optInt("budget_min", -1)?.takeIf { it >= 0 }
                ?: thinkingObj?.optInt("min_budget_tokens", -1)?.takeIf { it >= 0 }
                ?: item.optInt("min_budget_tokens", -1)?.takeIf { it >= 0 }
            val maxBudget = thinkingObj?.optInt("budget_max", -1)?.takeIf { it > 0 }
                ?: thinkingObj?.optInt("max_budget_tokens", -1)?.takeIf { it > 0 }
                ?: item.optInt("max_budget_tokens", -1)?.takeIf { it > 0 }
            val explicit = extractStringList(effortObj?.optJSONArray("levels"))
                .ifEmpty { extractStringList(thinkingObj?.optJSONArray("levels")) }
                .ifEmpty { extractStringList(item.optJSONArray("supported_effort_levels")) }
                .ifEmpty { extractStringList(item.optJSONArray("effort_levels")) }
            if (explicit.isNotEmpty()) {
                return ModelReasoningCapability(
                    support = ReasoningCapabilitySupport.EXPLICIT_LEVELS,
                    availableLevels = explicit,
                    defaultLevel = def,
                    parameterStyle = ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT,
                    budgetMin = minBudget,
                    budgetMax = maxBudget,
                )
            }
            val thinkingSupported = thinkingObj?.optBoolean("supported", false) == true ||
                item.opt("thinking") == true
            val effortSupported = effortObj?.optBoolean("supported", false) == true
            if (thinkingSupported || effortSupported) {
                return ModelReasoningCapability(
                    support = ReasoningCapabilitySupport.BOOLEAN_TOGGLE,
                    availableLevels = emptyList(),
                    defaultLevel = def,
                    parameterStyle = if (thinkingSupported) {
                        ReasoningParameterStyle.ANTHROPIC_THINKING
                    } else {
                        ReasoningParameterStyle.ANTHROPIC_OUTPUT_CONFIG_EFFORT
                    },
                    budgetMin = minBudget,
                    budgetMax = maxBudget,
                )
            }
            return null
        }

        private fun extractOpenAiCompatibleCapability(item: JSONObject): ModelReasoningCapability? {
            val caps = item.optJSONObject("capabilities")
            val nestedReasoning = item.optJSONObject("reasoning")
            val nestedThinking = item.optJSONObject("thinking")
            val supportedParams = extractStringList(item.optJSONArray("supported_parameters"))

            val explicitCandidates = listOf(
                item.optJSONArray("supported_reasoning_efforts"),
                item.optJSONArray("reasoning_efforts"),
                item.optJSONArray("reasoning_effort_levels"),
                item.optJSONArray("reasoning_levels"),
                item.optJSONArray("supported_reasoning_levels"),
                item.optJSONArray("thinking_levels"),
                item.optJSONArray("effort_levels"),
                item.optJSONArray("supported_effort_levels"),
                caps?.optJSONObject("reasoning")?.optJSONArray("levels"),
                caps?.optJSONObject("effort")?.optJSONArray("levels"),
                caps?.optJSONArray("reasoning_efforts"),
                nestedThinking?.optJSONArray("levels"),
                nestedReasoning?.optJSONArray("levels"),
            )
            val explicit = explicitCandidates.firstNotNullOfOrNull { arr ->
                val list = extractStringList(arr)
                list.takeIf { it.isNotEmpty() }
            }.orEmpty()

            val defaultLevel = item.optString("default_reasoning_effort")
                .ifBlank { item.optJSONObject("default_parameters")?.optString("reasoning_effort").orEmpty() }
                .ifBlank { nestedReasoning?.optString("default").orEmpty() }
                .ifBlank { caps?.optJSONObject("effort")?.optString("default").orEmpty() }
                .takeIf { it.isNotBlank() && it != "null" }

            if (explicit.isNotEmpty()) {
                val usesNested = nestedReasoning?.optJSONArray("levels") != null ||
                    (supportedParams.any { it.equals("reasoning", ignoreCase = true) } &&
                        supportedParams.none { it.equals("reasoning_effort", ignoreCase = true) })
                return ModelReasoningCapability(
                    support = ReasoningCapabilitySupport.EXPLICIT_LEVELS,
                    availableLevels = explicit,
                    defaultLevel = defaultLevel,
                    parameterStyle = if (usesNested) {
                        ReasoningParameterStyle.OPEN_AI_NESTED_REASONING
                    } else {
                        ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT
                    },
                )
            }

            val hasEffortParam = supportedParams.any { it.equals("reasoning_effort", ignoreCase = true) }
            val hasNestedParam = supportedParams.any {
                it.equals("reasoning", ignoreCase = true) || it.equals("include_reasoning", ignoreCase = true)
            }
            if (hasEffortParam || hasNestedParam) {
                return ModelReasoningCapability(
                    support = ReasoningCapabilitySupport.BOOLEAN_TOGGLE,
                    availableLevels = emptyList(),
                    defaultLevel = defaultLevel,
                    parameterStyle = if (hasEffortParam) {
                        ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT
                    } else {
                        ReasoningParameterStyle.OPEN_AI_NESTED_REASONING
                    },
                )
            }
            val hasBoolFlag = item.opt("supports_reasoning") == true ||
                caps?.optJSONObject("reasoning")?.optBoolean("supported", false) == true ||
                caps?.optJSONObject("thinking")?.optBoolean("supported", false) == true ||
                caps?.optJSONObject("effort")?.optBoolean("supported", false) == true
            if (hasBoolFlag) {
                return ModelReasoningCapability(
                    support = ReasoningCapabilitySupport.BOOLEAN_TOGGLE,
                    availableLevels = emptyList(),
                    defaultLevel = defaultLevel,
                    parameterStyle = ReasoningParameterStyle.OPEN_AI_REASONING_EFFORT,
                )
            }
            return null
        }

        private fun extractStringList(arr: JSONArray?): List<String> {
            if (arr == null) return emptyList()
            val out = mutableListOf<String>()
            for (i in 0 until arr.length()) {
                val raw = when (val entry = arr.opt(i)) {
                    is String -> entry
                    is JSONObject -> entry.optString("effort").ifBlank { entry.optString("level") }
                    else -> null
                } ?: continue
                val clean = raw.trim()
                if (clean.isNotEmpty() && clean !in out) {
                    out.add(clean)
                }
            }
            return out
        }
    }
}
