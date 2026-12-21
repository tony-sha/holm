package app.holm.agent

import org.json.JSONArray
import org.json.JSONObject
import java.security.MessageDigest

/**
 * Pure Kotlin mechanics shared by `HolmAgentSession` (Design v3 §2.1):
 * - Stall detection (3 identical `(tool_name, error_fingerprint)` stops the loop cleanly)
 * - Safety turn cap (`maxTurns = 30`, extendable by +15 on user Continue)
 * - Deterministic context compaction at 60% of window (0 cloud calls, preserves tool pairing)
 * - JSON Protocol fallback parsing (single `tool_call`, parallel `tool_calls <= 5`, `final`)
 */
object AgentLoopMechanics {
    const val DEFAULT_MAX_TURNS = 30
    const val CONTINUE_TURN_EXTENSION = 15
    const val STALL_REPEAT_LIMIT = 3
    const val DEFAULT_CONTEXT_WINDOW_TOKENS = 32_000
    const val COMPACT_THRESHOLD_RATIO = 0.60
    const val COMPACT_KEEP_RECENT_MESSAGES = 6
    const val MAX_JSON_PARALLEL_CALLS = 5
    const val SMALL_CONTEXT_CORE_THRESHOLD = 8_192

    fun estimateTokens(text: String): Int {
        if (text.isEmpty()) return 0
        var cjk = 0
        var other = 0
        for (ch in text) {
            if (ch.code >= 0x2E80) cjk++ else other++
        }
        return (cjk * 1.15 + other / 3.8).toInt().coerceAtLeast(1)
    }

    fun estimateMessagesTokens(systemPrompt: String, messages: List<AgentConversationMessage>): Int {
        var total = estimateTokens(systemPrompt)
        for (msg in messages) {
            total += 4 + estimateTokens(msg.contentText)
            for (call in msg.toolCalls) {
                total += 6 + estimateTokens(call.name) + estimateTokens(call.argsJson)
            }
        }
        return total
    }

    /**
     * Tracks repeated identical `(tool_name, error_fingerprint)` occurrences.
     * Any successful tool call or changed error resets the streak immediately.
     */
    class StallDetector(private val limit: Int = STALL_REPEAT_LIMIT) {
        private var lastKey: String? = null
        private var streak: Int = 0

        fun recordSuccess() {
            lastKey = null
            streak = 0
        }

        fun recordError(toolName: String, errorCode: String?, errorMessage: String): Boolean {
            val fingerprint = sha256Short("${errorCode.orEmpty()}|${errorMessage.trim().take(200)}")
            val key = "$toolName::$fingerprint"
            if (key == lastKey) {
                streak += 1
            } else {
                lastKey = key
                streak = 1
            }
            return streak >= limit
        }

        fun currentStreak(): Int = streak

        fun reset() {
            lastKey = null
            streak = 0
        }
    }

    private fun sha256Short(input: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(input.toByteArray(Charsets.UTF_8))
        return digest.take(6).joinToString("") { "%02x".format(it) }
    }

    /**
     * Compacts oversized older `tool` payloads when estimated tokens exceed 60% of [contextWindowTokens].
     * Always keeps the most recent [keepRecent] messages intact and preserves every `tool_calls` ↔ `tool`
     * pairing so providers never reject the history with HTTP 400.
     */
    fun compactIfNeeded(
        systemPrompt: String,
        messages: List<AgentConversationMessage>,
        contextWindowTokens: Int = DEFAULT_CONTEXT_WINDOW_TOKENS,
        keepRecent: Int = COMPACT_KEEP_RECENT_MESSAGES,
    ): Pair<List<AgentConversationMessage>, Boolean> {
        val threshold = (contextWindowTokens * COMPACT_THRESHOLD_RATIO).toInt()
        if (estimateMessagesTokens(systemPrompt, messages) <= threshold) {
            return messages to false
        }
        if (messages.size <= keepRecent) {
            return messages to false
        }

        val cutoff = (messages.size - keepRecent).coerceAtLeast(0)
        var changed = false
        val compacted = messages.mapIndexed { index, msg ->
            if (index >= cutoff) {
                msg
            } else if (msg.role == AgentMessageRole.TOOL && !msg.isCompacted && msg.contentText.length > 180) {
                changed = true
                val label = msg.toolName ?: "tool"
                val snippet = msg.contentText
                    .replace(Regex("\\s+"), " ")
                    .take(120)
                msg.copy(
                    contentText = "{\"compacted\":true,\"tool\":\"$label\",\"summary\":\"${escapeJson(snippet)}\"}",
                    isCompacted = true,
                )
            } else if (msg.role == AgentMessageRole.USER && msg.imageDataUrl != null) {
                changed = true
                msg.copy(imageDataUrl = null, isCompacted = true)
            } else {
                msg
            }
        }
        return compacted to changed
    }

    /**
     * Serializes `AgentToolCall` list into JSON suitable for SQLite `tool_calls_json`.
     */
    fun encodeToolCallsJson(calls: List<AgentToolCall>): String? {
        if (calls.isEmpty()) return null
        val arr = JSONArray()
        for (call in calls) {
            arr.put(
                JSONObject()
                    .put("id", call.id)
                    .put("name", call.name)
                    .put("args_json", call.argsJson),
            )
        }
        return arr.toString()
    }

    fun decodeToolCallsJson(raw: String?): List<AgentToolCall> {
        if (raw.isNullOrBlank()) return emptyList()
        return runCatching {
            val arr = JSONArray(raw)
            buildList {
                for (i in 0 until arr.length()) {
                    val obj = arr.optJSONObject(i) ?: continue
                    val id = obj.optString("id").ifBlank { "call_$i" }
                    val name = obj.optString("name").trim()
                    if (name.isEmpty()) continue
                    val args = obj.optString("args_json").ifBlank { "{}" }
                    add(AgentToolCall(id = id, name = name, argsJson = args))
                }
            }
        }.getOrDefault(emptyList())
    }

    /**
     * Formats a tool result for deterministic `role: user` backfill in JSON Protocol mode.
     */
    fun formatJsonProtocolToolResult(callId: String, toolName: String, ok: Boolean, payloadJson: String): String =
        "[TOOL_RESULT call_id=\"$callId\" name=\"$toolName\" ok=$ok]\n$payloadJson"

    /**
     * Appends the compact tools menu to the system prompt for JSON Protocol fallback.
     */
    fun buildJsonProtocolSystemPrompt(baseSystemPrompt: String, compactMenu: String): String = buildString {
        append(baseSystemPrompt.trim())
        append("\n\nJSON tool protocol:\n")
        append("Reply with ONLY a single JSON object using one of these shapes:\n")
        append("1) {\"action\":\"tool_call\",\"id\":\"c1\",\"tool\":\"<name>\",\"args\":{...}}\n")
        append("2) {\"action\":\"tool_calls\",\"calls\":[{\"id\":\"c1\",\"tool\":\"<name>\",\"args\":{...}}]} (max 5)\n")
        append("3) {\"action\":\"final\",\"reply\":\"<natural reply for the user>\"}\n")
        append("Available tools:\n")
        append(compactMenu.trim())
    }

    sealed interface JsonProtocolParseResult {
        data class ToolCalls(val calls: List<AgentToolCall>) : JsonProtocolParseResult
        data class Final(val reply: String) : JsonProtocolParseResult
        data class Invalid(val reason: String) : JsonProtocolParseResult
        data object NotProtocolJson : JsonProtocolParseResult
    }

    /**
     * Parses a model text response against the JSON Protocol envelope (Design v3 §2.1 P1-7).
     * Returns [JsonProtocolParseResult.NotProtocolJson] when plain prose is received outside forced mode.
     */
    fun parseJsonProtocolEnvelope(rawText: String, requireEnvelope: Boolean): JsonProtocolParseResult {
        val cleaned = stripMarkdownCodeFence(rawText).trim()
        if (!cleaned.startsWith("{")) {
            return if (requireEnvelope) {
                JsonProtocolParseResult.Invalid("Expected JSON object envelope")
            } else {
                JsonProtocolParseResult.NotProtocolJson
            }
        }
        val obj = runCatching { JSONObject(cleaned) }.getOrElse {
            return if (requireEnvelope) {
                JsonProtocolParseResult.Invalid("Malformed JSON envelope")
            } else {
                JsonProtocolParseResult.NotProtocolJson
            }
        }
        return when (val action = obj.optString("action")) {
            "tool_call" -> {
                val tool = obj.optString("tool").trim()
                if (tool.isEmpty()) {
                    JsonProtocolParseResult.Invalid("Missing tool name")
                } else {
                    val id = obj.optString("id").ifBlank { "jp_call_1" }
                    val args = obj.optJSONObject("args")?.toString()
                        ?: obj.optString("args_json").ifBlank { "{}" }
                    JsonProtocolParseResult.ToolCalls(listOf(AgentToolCall(id = id, name = tool, argsJson = args)))
                }
            }
            "tool_calls" -> {
                val arr = obj.optJSONArray("calls")
                    ?: return JsonProtocolParseResult.Invalid("Missing calls array")
                val calls = mutableListOf<AgentToolCall>()
                val limit = arr.length().coerceAtMost(MAX_JSON_PARALLEL_CALLS)
                for (i in 0 until limit) {
                    val item = arr.optJSONObject(i) ?: continue
                    val tool = item.optString("tool").trim()
                    if (tool.isEmpty()) continue
                    val id = item.optString("id").ifBlank { "jp_call_${i + 1}" }
                    val args = item.optJSONObject("args")?.toString()
                        ?: item.optString("args_json").ifBlank { "{}" }
                    calls.add(AgentToolCall(id = id, name = tool, argsJson = args))
                }
                if (calls.isEmpty()) {
                    JsonProtocolParseResult.Invalid("Empty calls array")
                } else {
                    JsonProtocolParseResult.ToolCalls(calls)
                }
            }
            "final" -> {
                val reply = obj.optString("reply").trim()
                JsonProtocolParseResult.Final(reply)
            }
            else -> {
                if (requireEnvelope) {
                    JsonProtocolParseResult.Invalid("Unknown action: $action")
                } else {
                    JsonProtocolParseResult.NotProtocolJson
                }
            }
        }
    }

    /**
     * Checks whether a model ID is a likely small-context local model (< 8K window)
     * that should switch to the `core` tool subset.
     */
    fun shouldUseCoreToolProfile(contextWindowTokens: Int): Boolean =
        contextWindowTokens < SMALL_CONTEXT_CORE_THRESHOLD

    fun stripMarkdownCodeFence(raw: String): String {
        val trimmed = raw.trim()
        if (!trimmed.startsWith("```")) return trimmed
        val lines = trimmed.lines()
        if (lines.size <= 2) return trimmed.removePrefix("```").removeSuffix("```").trim()
        return lines.drop(1).dropLastWhile { it.trim() == "```" }.joinToString("\n").trim()
    }

    private fun escapeJson(raw: String): String =
        raw.replace("\\", "\\\\").replace("\"", "\\\"")
}
