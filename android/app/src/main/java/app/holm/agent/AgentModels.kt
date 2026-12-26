package app.holm.agent

import app.holm.core.LlmConfig
import org.json.JSONArray
import org.json.JSONObject
import uniffi.holm_ffi.FfiAgentChatMessage
import uniffi.holm_ffi.FfiAgentMessage
import uniffi.holm_ffi.FfiAgentMessageRole
import uniffi.holm_ffi.FfiAgentRoutine
import uniffi.holm_ffi.FfiAgentRoutineRun
import uniffi.holm_ffi.FfiAgentSession
import uniffi.holm_ffi.FfiAgentTodo
import uniffi.holm_ffi.FfiAgentToolCall
import uniffi.holm_ffi.FfiAgentToolContext
import uniffi.holm_ffi.FfiAgentToolOutput
import uniffi.holm_ffi.FfiAgentToolProfile
import uniffi.holm_ffi.FfiAgentToolSideEffect
import uniffi.holm_ffi.FfiLlmMappedError
import uniffi.holm_ffi.FfiResolvedArena
import uniffi.holm_ffi.FfiSmartFormFillResult
import uniffi.holm_ffi.FfiSmartFormMode
import uniffi.holm_ffi.FfiUpsertAgentRoutineInput
import java.nio.charset.StandardCharsets
import java.util.UUID

/**
 * First-class entry mode carrying explicit user intent into Turn-1 context building
 * and mode-scoped tool narrowing (Design v2 §2.2).
 */
enum class SessionEntryMode(val wireName: String) {
    TALK_BAR("talk_bar"),
    CREATE_ISLAND("create_island"),
    SHAPE_ISLAND("shape_island"),
    SHAPE_NODE("shape_node"),
    RECORD_FOCUS("record_focus");

    companion object {
        fun fromWire(value: String?): SessionEntryMode =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: TALK_BAR
    }
}

data class SessionEntryRequest(
    val mode: SessionEntryMode,
    val activeIslandId: String? = null,
    val focusedNodeId: String? = null,
    val focusedRecordId: String? = null,
    val focusedEntity: String? = null,
    val focusedDisplayLabel: String? = null,
    val includeMemories: Boolean = true,
    val locale: String = "zh-Hans",
    val nowMs: Long = System.currentTimeMillis(),
    val tzOffsetSecs: Int = 0,
)

data class InjectedMemoryRef(
    val memoryId: String,
    val category: String,
    val content: String,
)

data class SessionEntryContext(
    val mode: SessionEntryMode,
    val contextEnvelope: String,
    val allowedToolNames: List<String>,
    val injectedMemories: List<InjectedMemoryRef> = emptyList(),
    val activeIslandName: String? = null,
    val estimatedTokens: Int = 0,
)

/**
 * Inline write-action confirmation card embedded in the final assistant bubble (Design v2 §2.3.2).
 * Note: [undoToken] is strictly ephemeral in-memory and NEVER serialized to `ui_meta_json`.
 */
data class AgentWriteActionCard(
    val toolName: String,
    val islandId: String,
    val islandName: String,
    val entity: String,
    val recordId: String,
    val summaryLabel: String,
    val undoToken: String? = null,
    val isUndone: Boolean = false,
) {
    fun toPersistentJsonObject(): JSONObject = JSONObject().apply {
        put("tool_name", toolName)
        put("island_id", islandId)
        put("island_name", islandName)
        put("entity", entity)
        put("record_id", recordId)
        put("summary_label", summaryLabel)
        put("is_undone", isUndone)
        // undo_token is strictly omitted from persistence.
    }

    companion object {
        fun fromJsonObject(obj: JSONObject): AgentWriteActionCard? {
            val tool = obj.optString("tool_name").trim()
            val island = obj.optString("island_id").trim()
            val summary = obj.optString("summary_label").trim()
            if (tool.isEmpty() || island.isEmpty() || summary.isEmpty()) return null
            return AgentWriteActionCard(
                toolName = tool,
                islandId = island,
                islandName = obj.optString("island_name").ifBlank { island },
                entity = obj.optString("entity"),
                recordId = obj.optString("record_id"),
                summaryLabel = summary,
                undoToken = null,
                isUndone = obj.optBoolean("is_undone", false),
            )
        }
    }
}

/**
 * Lightweight, strictly opt-in preference memory candidate surfaced below a completed bubble (Design v2 §2.5.1).
 */
data class AgentMemorySuggestion(
    val keySlug: String,
    val category: String,
    val content: String,
    val reason: String = "",
)

/**
 * Pure JVM-testable representation of a tool call issued by the model.
 */
data class AgentToolCall(
    val id: String,
    val name: String,
    val argsJson: String,
) {
    fun toFfi(): FfiAgentToolCall = FfiAgentToolCall(id = id, name = name, argsJson = argsJson)

    companion object {
        fun fromFfi(v: FfiAgentToolCall): AgentToolCall =
            AgentToolCall(id = v.id, name = v.name, argsJson = v.argsJson)
    }
}

enum class AgentMessageRole(val wireName: String) {
    SYSTEM("system"),
    USER("user"),
    ASSISTANT("assistant"),
    TOOL("tool");

    fun toFfi(): FfiAgentMessageRole = when (this) {
        SYSTEM -> FfiAgentMessageRole.SYSTEM
        USER -> FfiAgentMessageRole.USER
        ASSISTANT -> FfiAgentMessageRole.ASSISTANT
        TOOL -> FfiAgentMessageRole.TOOL
    }

    companion object {
        fun fromWire(value: String): AgentMessageRole = when (value.lowercase()) {
            "system" -> SYSTEM
            "assistant" -> ASSISTANT
            "tool" -> TOOL
            else -> USER
        }
    }
}

/**
 * In-memory conversation message carried through the loop and mirrored to SQLite v7.
 * Note: [imageDataUrl] is transient in-memory only and NEVER written into `ui_meta_json`.
 */
data class AgentConversationMessage(
    val id: String = UUID.randomUUID().toString(),
    val role: AgentMessageRole,
    val contentText: String,
    val toolCalls: List<AgentToolCall> = emptyList(),
    val toolCallId: String? = null,
    val toolName: String? = null,
    val imageDataUrl: String? = null,
    val attachmentRef: String? = null,
    val isCompacted: Boolean = false,
    val createdAtMs: Long = System.currentTimeMillis(),
) {
    fun toFfi(): FfiAgentChatMessage = FfiAgentChatMessage(
        role = role.toFfi(),
        contentText = contentText,
        toolCalls = toolCalls.map { it.toFfi() },
        toolCallId = toolCallId,
        toolName = toolName,
        imageDataUrl = imageDataUrl,
    )

    fun toUiMetaJson(
        extraPreviewId: String? = null,
        miniWidget: MiniWidgetPayload? = null,
        writeAction: AgentWriteActionCard? = null,
        existingUiMetaJson: String? = null,
    ): String? {
        // Non-destructive JSON Object merge (Design v2 P2-4): preserves existing keys like `mini_widget`.
        val obj = existingUiMetaJson
            ?.takeIf { it.isNotBlank() }
            ?.let { runCatching { JSONObject(it) }.getOrNull() }
            ?: JSONObject()
        attachmentRef?.takeIf { HEX_64_REGEX.matches(it) }?.let {
            obj.put("attachment_id", it)
        }
        extraPreviewId?.takeIf { it.isNotBlank() }?.let {
            obj.put("preview_id", it)
        }
        miniWidget?.takeIf { it.isSafeForUiMeta() }?.let {
            obj.put("mini_widget", it.toJsonObject())
        }
        writeAction?.let {
            obj.put("write_action", it.toPersistentJsonObject())
        }
        if (obj.length() == 0) return null
        val encoded = obj.toString()
        val byteLen = encoded.toByteArray(StandardCharsets.UTF_8).size
        if (byteLen >= MiniWidgetPayload.MAX_UI_META_BYTES) {
            obj.remove("mini_widget")
            return if (obj.length() == 0) null else obj.toString()
        }
        return encoded
    }

    companion object {
        private val HEX_64_REGEX = Regex("^[a-f0-9]{64}$")

        fun fromFfi(msg: FfiAgentMessage, parsedToolCalls: List<AgentToolCall>): AgentConversationMessage =
            AgentConversationMessage(
                id = msg.messageId,
                role = AgentMessageRole.fromWire(msg.role),
                contentText = msg.contentText,
                toolCalls = parsedToolCalls,
                toolCallId = msg.toolCallId,
                toolName = msg.toolName,
                imageDataUrl = null,
                attachmentRef = extractAttachmentIdFromMeta(msg.uiMetaJson),
                isCompacted = msg.isCompacted,
                createdAtMs = msg.createdAt,
            )

        fun extractAttachmentIdFromMeta(metaJson: String?): String? {
            if (metaJson.isNullOrBlank()) return null
            val match = Regex("\"attachment_id\"\\s*:\\s*\"([a-f0-9]{64})\"").find(metaJson)
            return match?.groupValues?.getOrNull(1)
        }
    }
}

/**
 * UI-safe toast emitted after a pure data write (auto-dismisses after 4s).
 */
data class AgentActionToast(
    val id: String = UUID.randomUUID().toString(),
    val message: String,
    val targetIslandId: String? = null,
    val routedFromOtherIsland: Boolean = false,
    val undoToken: String? = null,
    val durationMs: Long = 4_000L,
)

/**
 * Focused canvas context supplied by long-press ("问/改此块") without persistent buttons.
 */
data class AgentCanvasFocus(
    val nodeId: String,
    val recordId: String? = null,
    val label: String,
    val entity: String? = null,
    val entryMode: SessionEntryMode = if (recordId != null) SessionEntryMode.RECORD_FOCUS else SessionEntryMode.SHAPE_NODE,
)

/**
 * Attached local image pending upload/analysis. Only [attachmentId] (64-hex) is persisted.
 */
data class AgentPendingImage(
    val attachmentId: String?,
    val mainJpegBytes: ByteArray,
    val thumbJpegBytes: ByteArray,
    val width: Int,
    val height: Int,
    val dataUrl: String,
)

/**
 * Pending batch/export/sync confirmation shown inline for explicit human approval.
 */
data class AgentPendingConfirmation(
    val previewId: String,
    val toolName: String,
    val summary: String,
    val detailLines: List<String> = emptyList(),
    val suggestedFileName: String? = null,
    val islandId: String? = null,
    val exportMode: String? = null,
)

/**
 * Schema choice card shown when `add_record` encounters unknown fields.
 */
data class AgentSchemaChoiceCard(
    val islandId: String,
    val entity: String,
    val originalPrompt: String,
    val unknownFields: List<String>,
    val noteSummary: String,
)

/**
 * Pending sandbox preview handed off automatically to the draggable `ShaperSheet`.
 */
data class AgentSandboxPreview(
    val previewId: String,
    val islandId: String?,
    val toolName: String,
    val summary: String,
    val scopeLabel: String,
    val previewArena: FfiResolvedArena? = null,
    val dryRunPassed: Boolean = true,
    val patchBundleJson: String? = null,
    val changeLines: List<String> = emptyList(),
    val preservedRecordCount: Int = 0,
)

/**
 * Q&A card shown above the bottom pill bar, collapsible to a tiny "上次问答" chip.
 * Optionally embeds a native [miniWidget], a [writeActionCard] ("View / Undo"), or Today Space pin action.
 */
data class AgentQaCard(
    val id: String = UUID.randomUUID().toString(),
    val question: String,
    val answerText: String,
    val isStreaming: Boolean = false,
    val isCollapsed: Boolean = false,
    val miniWidget: MiniWidgetPayload? = null,
    val writeActionCard: AgentWriteActionCard? = null,
    val targetIslandIdForTodayPin: String? = null,
)

/**
 * Supported inline mini-widget kinds rendered natively inside chat bubbles (0 WebView).
 */
enum class MiniWidgetKind(val wireName: String) {
    METRIC_CARD("metric_card"),
    VISUAL_PLOT("visual_plot"),
    PROGRESS_BAR("progress_bar");

    companion object {
        fun fromWire(raw: String?): MiniWidgetKind = when (raw?.lowercase()) {
            "visual_plot", "chart", "plot" -> VISUAL_PLOT
            "progress_bar", "progress" -> PROGRESS_BAR
            else -> METRIC_CARD
        }
    }
}

data class MiniWidgetChartPoint(
    val label: String,
    val value: Double,
)

/**
 * Declarative mini-widget payload stored safely in `agent_messages.ui_meta_json`
 * (`< 65_536 B`, strictly zero `attachment_id`, zero `data:image/`, zero `;base64,`).
 */
data class MiniWidgetPayload(
    val widgetKind: MiniWidgetKind,
    val targetIslandId: String,
    val title: String,
    val valueText: String = "",
    val subtitle: String? = null,
    val progress: Double? = null,
    val points: List<MiniWidgetChartPoint> = emptyList(),
    val suggestedQueryId: String? = null,
    val suggestedQueryJson: String? = null,
    val previewNodeJson: String? = null,
    val pinNodeJson: String? = null,
) {
    fun toJsonObject(): JSONObject = JSONObject().apply {
        put("widget_kind", widgetKind.wireName)
        put("target_island_id", targetIslandId)
        put("title", title)
        if (valueText.isNotBlank()) put("value_text", valueText)
        subtitle?.takeIf { it.isNotBlank() }?.let { put("subtitle", it) }
        progress?.let { put("progress", it.coerceIn(0.0, 1.0)) }
        if (points.isNotEmpty()) {
            val arr = JSONArray()
            points.take(MAX_PLOT_POINTS).forEach { pt ->
                arr.put(JSONObject().put("label", pt.label).put("value", pt.value))
            }
            put("points", arr)
        }
        suggestedQueryId?.takeIf { it.isNotBlank() }?.let { put("suggested_query_id", it) }
        suggestedQueryJson?.takeIf { it.isNotBlank() }?.let { put("suggested_query_json", it) }
        previewNodeJson?.takeIf { it.isNotBlank() }?.let { put("preview_node_json", it) }
        pinNodeJson?.takeIf { it.isNotBlank() }?.let { put("pin_node_json", it) }
    }

    fun toJsonString(): String = toJsonObject().toString()

    /**
     * Checks size & privacy safety constraints required by `ui_meta_json` / `widget_json`.
     */
    fun isSafeForUiMeta(maxBytes: Int = MAX_UI_META_BYTES): Boolean {
        val raw = toJsonString()
        if (raw.toByteArray(StandardCharsets.UTF_8).size >= maxBytes) return false
        val lower = raw.lowercase()
        if (lower.contains("data:image/") || lower.contains(";base64,")) return false
        if (HEX_64_EMBEDDED.containsMatchIn(lower)) return false
        return true
    }

    /**
     * Builds the canonical Rust `holm_agent_bridge::pin_widget::MiniWidgetPayload` JSON consumed
     * directly by `HolmEngine.preparePinMiniWidget`.
     */
    fun toRustMiniWidgetPayloadJson(
        targetIslandIdOverride: String = targetIslandId,
        nodeId: String = "pinned_${UUID.randomUUID().toString().take(8)}",
    ): String {
        val qId = suggestedQueryId?.takeIf { it.isNotBlank() }
        val qObj = suggestedQueryJson?.takeIf { it.isNotBlank() }?.let { runCatching { JSONObject(it) }.getOrNull() }
        val pinNodeObj = pinNodeJson?.let { runCatching { JSONObject(it) }.getOrNull() }
            ?: JSONObject().apply {
                put("id", nodeId)
                when (widgetKind) {
                    MiniWidgetKind.METRIC_CARD -> {
                        put("type", "metric_card")
                        put("label", title)
                        put("value", valueText.ifBlank { "—" })
                        subtitle?.let { put("subtitle", it) }
                    }
                    MiniWidgetKind.VISUAL_PLOT -> {
                        put("type", "visual_plot")
                        put("mark", "bar")
                        put("title", title)
                        put("data", "queries.${qId ?: "summary"}")
                        put("x", "label")
                        put("y", "value")
                    }
                    MiniWidgetKind.PROGRESS_BAR -> {
                        put("type", "progress_bar")
                        put("label", title)
                        put("current", (progress ?: 0.0).coerceIn(0.0, 1.0).toString())
                        put("target", "1")
                    }
                }
            }
        val previewNodeObj = JSONObject(pinNodeObj.toString()).put("id", "${nodeId}_preview")
        val root = JSONObject()
            .put("widget_kind", widgetKind.wireName)
            .put("target_island_id", targetIslandIdOverride)
            .put("title", title)
            .put("preview_node", previewNodeObj)
            .put("pin_node", pinNodeObj)
        if (qId != null && qObj != null) {
            root.put("suggested_query_id", qId)
            root.put("suggested_query", qObj)
        }
        return root.toString()
    }

    /**
     * Builds a deterministic `PatchBundle` JSON targeting `targetIslandId`'s home view.
     * Strictly emits `query.upsert` (`query_id`) and `ui.insert_node` (`view_id` + `anchor: {"position": "append"}`).
     */
    fun toPatchBundleJson(
        nodeId: String = "pinned_${UUID.randomUUID().toString().take(8)}",
        targetViewId: String = "home",
    ): String {
        val ops = JSONArray()
        val qId = suggestedQueryId?.takeIf { it.isNotBlank() }
        val qJson = suggestedQueryJson?.takeIf { it.isNotBlank() }
        if (qId != null && qJson != null) {
            runCatching { JSONObject(qJson) }.getOrNull()?.let { queryObj ->
                ops.put(
                    JSONObject()
                        .put("op", "query.upsert")
                        .put("query_id", qId)
                        .put("spec", queryObj),
                )
            }
        }
        val pinNodeObj = pinNodeJson?.let { runCatching { JSONObject(it) }.getOrNull() }
            ?: JSONObject().apply {
                put("id", nodeId)
                when (widgetKind) {
                    MiniWidgetKind.METRIC_CARD -> {
                        put("type", "metric_card")
                        put("label", title)
                        put("value", valueText.ifBlank { "—" })
                        subtitle?.let { put("subtitle", it) }
                    }
                    MiniWidgetKind.VISUAL_PLOT -> {
                        put("type", "visual_plot")
                        put("mark", "bar")
                        put("title", title)
                        put("data", "queries.${qId ?: "summary"}")
                        put("x", "label")
                        put("y", "value")
                    }
                    MiniWidgetKind.PROGRESS_BAR -> {
                        put("type", "progress_bar")
                        put("label", title)
                        put("current", (progress ?: 0.0).coerceIn(0.0, 1.0).toString())
                        put("target", "1")
                    }
                }
            }
        ops.put(
            JSONObject()
                .put("op", "ui.insert_node")
                .put("view_id", targetViewId)
                .put("parent_id", targetViewId)
                .put("anchor", JSONObject().put("position", "append"))
                .put("node", pinNodeObj),
        )
        return JSONObject()
            .put("version", 1)
            .put("summary", title)
            .put("ops", ops)
            .toString()
    }

    companion object {
        const val MAX_UI_META_BYTES = 65_536
        const val MAX_ROUTINE_WIDGET_BYTES = 8_192
        private const val MAX_PLOT_POINTS = 24
        private val HEX_64_EMBEDDED = Regex("\\b[a-f0-9]{64}\\b")

        fun fromJsonObject(obj: JSONObject): MiniWidgetPayload? {
            val targetId = obj.optString("target_island_id").trim()
            val title = obj.optString("title").trim()
            if (title.isEmpty()) return null
            val pts = mutableListOf<MiniWidgetChartPoint>()
            obj.optJSONArray("points")?.let { arr ->
                for (i in 0 until arr.length().coerceAtMost(MAX_PLOT_POINTS)) {
                    val p = arr.optJSONObject(i) ?: continue
                    val lbl = p.optString("label").ifBlank { "${i + 1}" }
                    val v = p.optDouble("value", Double.NaN)
                    if (!v.isNaN() && v.isFinite()) {
                        pts.add(MiniWidgetChartPoint(label = lbl, value = v))
                    }
                }
            }
            val payload = MiniWidgetPayload(
                widgetKind = MiniWidgetKind.fromWire(obj.optString("widget_kind")),
                targetIslandId = targetId,
                title = title,
                valueText = obj.optString("value_text"),
                subtitle = obj.optString("subtitle").takeIf { it.isNotBlank() },
                progress = if (obj.has("progress") && !obj.isNull("progress")) {
                    obj.optDouble("progress").takeIf { !it.isNaN() && it.isFinite() }?.coerceIn(0.0, 1.0)
                } else {
                    null
                },
                points = pts,
                suggestedQueryId = obj.optString("suggested_query_id").takeIf { it.isNotBlank() },
                suggestedQueryJson = obj.optString("suggested_query_json").takeIf { it.isNotBlank() },
                previewNodeJson = obj.optString("preview_node_json").takeIf { it.isNotBlank() },
                pinNodeJson = obj.optString("pin_node_json").takeIf { it.isNotBlank() },
            )
            return payload.takeIf { it.isSafeForUiMeta() }
        }

        fun fromJsonString(raw: String?, maxBytes: Int = MAX_UI_META_BYTES): MiniWidgetPayload? {
            if (raw.isNullOrBlank()) return null
            if (raw.toByteArray(StandardCharsets.UTF_8).size > maxBytes) return null
            val lower = raw.lowercase()
            if (lower.contains("data:image/") || lower.contains(";base64,") || HEX_64_EMBEDDED.containsMatchIn(lower)) {
                return null
            }
            val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return null
            val nested = obj.optJSONObject("mini_widget") ?: obj
            return fromJsonObject(nested)
        }

        /**
         * Attempts to derive a clean, zero-base64 inline mini-widget preview from a read tool result.
         */
        fun tryBuildFromToolResult(
            toolName: String,
            targetIslandId: String?,
            payloadJson: String,
            isChinese: Boolean,
        ): MiniWidgetPayload? {
            if (toolName != "aggregate_records" && toolName != "query_records") return null
            val islandId = targetIslandId?.takeIf { it.isNotBlank() } ?: return null
            val obj = runCatching { JSONObject(payloadJson) }.getOrNull() ?: return null

            if (toolName == "aggregate_records") {
                val explicitWidget = obj.optJSONObject("mini_widget")
                if (explicitWidget != null) {
                    fromJsonObject(explicitWidget)?.let { return it }
                }
                val groups = obj.optJSONArray("groups") ?: obj.optJSONArray("buckets") ?: obj.optJSONArray("rows")
                if (groups != null && groups.length() >= 2) {
                    val points = mutableListOf<MiniWidgetChartPoint>()
                    for (i in 0 until groups.length().coerceAtMost(MAX_PLOT_POINTS)) {
                        val row = groups.optJSONObject(i) ?: continue
                        val label = row.optString("label")
                            .ifBlank { row.optString("key") }
                            .ifBlank { row.optString("group") }
                            .ifBlank { "${i + 1}" }
                        val num = when {
                            row.has("value") -> row.optDouble("value", Double.NaN)
                            row.has("sum") -> row.optDouble("sum", Double.NaN)
                            row.has("count") -> row.optDouble("count", Double.NaN)
                            row.has("avg") -> row.optDouble("avg", Double.NaN)
                            else -> Double.NaN
                        }
                        if (!num.isNaN() && num.isFinite()) {
                            points.add(MiniWidgetChartPoint(label.take(10), num))
                        }
                    }
                    if (points.size >= 2) {
                        val title = obj.optString("title").ifBlank {
                            if (isChinese) "汇总图表" else "Summary Chart"
                        }
                        return MiniWidgetPayload(
                            widgetKind = MiniWidgetKind.VISUAL_PLOT,
                            targetIslandId = islandId,
                            title = title,
                            subtitle = if (isChinese) "${points.size} 组数据" else "${points.size} groups",
                            points = points,
                        ).takeIf { it.isSafeForUiMeta() }
                    }
                }
                val scalarVal = when {
                    obj.has("value") && !obj.isNull("value") -> obj.opt("value")?.toString()
                    obj.has("total") && !obj.isNull("total") -> obj.opt("total")?.toString()
                    obj.has("result") && !obj.isNull("result") -> obj.opt("result")?.toString()
                    obj.has("count") && !obj.isNull("count") -> obj.opt("count")?.toString()
                    else -> null
                }?.takeIf { it.isNotBlank() && it.length <= 32 }
                if (scalarVal != null) {
                    val field = obj.optString("field").takeIf { it.isNotBlank() }
                    val op = obj.optString("op").takeIf { it.isNotBlank() }
                    val title = obj.optString("title").ifBlank {
                        if (field != null && op != null) "$op · $field"
                        else if (isChinese) "汇总统计" else "Quick Metric"
                    }
                    val target = obj.optDouble("target", Double.NaN)
                    val numeric = scalarVal.toDoubleOrNull()
                    if (!target.isNaN() && target > 0.0 && numeric != null) {
                        return MiniWidgetPayload(
                            widgetKind = MiniWidgetKind.PROGRESS_BAR,
                            targetIslandId = islandId,
                            title = title,
                            valueText = scalarVal,
                            subtitle = if (isChinese) "目标 $target" else "Target $target",
                            progress = (numeric / target).coerceIn(0.0, 1.0),
                        ).takeIf { it.isSafeForUiMeta() }
                    }
                    return MiniWidgetPayload(
                        widgetKind = MiniWidgetKind.METRIC_CARD,
                        targetIslandId = islandId,
                        title = title,
                        valueText = scalarVal,
                        subtitle = obj.optString("period").takeIf { it.isNotBlank() },
                    ).takeIf { it.isSafeForUiMeta() }
                }
            }
            return null
        }
    }
}

/**
 * Result of preparing a `PatchOp::UiInsertNode` pin preview for human confirmation in `ShaperSheet`.
 */
data class PinMiniWidgetPreview(
    val previewId: String?,
    val islandId: String,
    val title: String,
    val patchBundleJson: String,
    val summary: String,
    val dryRunPassed: Boolean,
)

/**
 * Strictly local, read-only proactive routine definition (SQLite v8 `agent_routines`).
 */
data class AgentRoutineItem(
    val routineId: String,
    val islandId: String?,
    val title: String,
    val promptText: String,
    val triggerKind: String,
    val triggerJson: String,
    val cooldownBucket: String,
    val lastFiredKey: String?,
    val enabled: Boolean,
    val readOnly: Boolean = true,
    val createdAt: Long,
    val updatedAt: Long,
) {
    val isSchedule: Boolean get() = triggerKind == "schedule"

    fun parsedDecisionCheckin(): DecisionCheckinSpec? = DecisionFollowupLogic.parseTriggerSpec(triggerJson)

    fun categoryTag(): RoutineCategoryTag = RoutineCategoryTag.resolve(
        triggerKind = triggerKind,
        triggerJson = triggerJson,
        cooldownBucket = cooldownBucket,
        islandId = islandId,
    )

    fun scheduleSummary(isChinese: Boolean): String {
        val obj = runCatching { JSONObject(triggerJson) }.getOrNull() ?: return triggerKind
        if (obj.optString("kind") == DecisionFollowupLogic.CHECKIN_KIND) {
            val dueMs = obj.optLong("due_at_ms", 0L)
            if (dueMs > 0L) {
                val fmt = java.text.SimpleDateFormat("MM-dd HH:mm", java.util.Locale.getDefault())
                val dueStr = fmt.format(java.util.Date(dueMs))
                return if (isChinese) "约定回访 · $dueStr" else "Check-in · $dueStr"
            }
            val days = obj.optInt("horizon_days", 14)
            return if (isChinese) "约定回访 · ${days} 天后" else "Check-in · in ${days}d"
        }
        return if (isSchedule) {
            val h = obj.optInt("hour", 9).coerceIn(0, 23)
            val m = obj.optInt("minute", 0).coerceIn(0, 59)
            val timeStr = String.format("%02d:%02d", h, m)
            val daysArr = obj.optJSONArray("weekdays")
            if (daysArr == null || daysArr.length() == 0) {
                if (isChinese) "每天 $timeStr" else "Daily $timeStr"
            } else {
                val labels = if (isChinese) {
                    listOf("", "一", "二", "三", "四", "五", "六", "日")
                } else {
                    listOf("", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")
                }
                val joined = (0 until daysArr.length())
                    .mapNotNull { idx -> daysArr.optInt(idx).takeIf { it in 1..7 }?.let { labels[it] } }
                    .joinToString(if (isChinese) "、" else ", ")
                if (isChinese) "每周$joined $timeStr" else "$joined $timeStr"
            }
        } else {
            val field = obj.optString("field").ifBlank { "value" }
            val op = obj.optString("op").ifBlank { ">" }
            val threshold = obj.opt("threshold")?.toString().orEmpty()
            "$field $op $threshold"
        }
    }

    companion object {
        fun fromFfi(row: FfiAgentRoutine): AgentRoutineItem = AgentRoutineItem(
            routineId = row.routineId,
            islandId = row.islandId,
            title = row.title,
            promptText = row.promptText,
            triggerKind = row.triggerKind,
            triggerJson = row.triggerJson,
            cooldownBucket = row.cooldownBucket,
            lastFiredKey = row.lastFiredKey,
            enabled = row.enabled,
            readOnly = row.readOnly,
            createdAt = row.createdAt,
            updatedAt = row.updatedAt,
        )
    }
}

/**
 * Read-only briefing inbox entry generated by a local proactive routine (SQLite v8 `agent_routine_runs`).
 */
data class AgentRoutineRunItem(
    val runId: String,
    val routineId: String,
    val islandId: String?,
    val dedupKey: String,
    val status: String,
    val title: String,
    val summaryMarkdown: String,
    val widgetJson: String?,
    val engineMode: String,
    val createdAt: Long,
) {
    val isUnread: Boolean get() = status == "unread"
    val isPinned: Boolean get() = status == "pinned"

    fun parsedMiniWidget(): MiniWidgetPayload? =
        MiniWidgetPayload.fromJsonString(widgetJson, maxBytes = MiniWidgetPayload.MAX_ROUTINE_WIDGET_BYTES)

    companion object {
        fun fromFfi(row: FfiAgentRoutineRun): AgentRoutineRunItem = AgentRoutineRunItem(
            runId = row.runId,
            routineId = row.routineId,
            islandId = row.islandId,
            dedupKey = row.dedupKey,
            status = row.status,
            title = row.title,
            summaryMarkdown = row.summaryMarkdown,
            widgetJson = row.widgetJson,
            engineMode = row.engineMode,
            createdAt = row.createdAt,
        )
    }
}

/**
 * Notice emitted gently when the model rejects images or fails over cleanly.
 */
data class AgentGentleNotice(
    val id: String = UUID.randomUUID().toString(),
    val message: String,
    val showConnectModelAction: Boolean = false,
)

/**
 * Snapshot of the active `HolmAgentSession` consumed by Compose UI.
 */
data class AgentUiState(
    val sessionId: String? = null,
    val isRunning: Boolean = false,
    val statusLabel: String? = null,
    val streamingText: String = "",
    val qaCard: AgentQaCard? = null,
    val toast: AgentActionToast? = null,
    val notice: AgentGentleNotice? = null,
    val pendingConfirmation: AgentPendingConfirmation? = null,
    val pendingSchemaChoice: AgentSchemaChoiceCard? = null,
    val pendingSandboxPreview: AgentSandboxPreview? = null,
    val pausedForMaxTurns: Boolean = false,
    val pausedReason: String? = null,
    val focusedBlock: AgentCanvasFocus? = null,
    val pendingImage: AgentPendingImage? = null,
    val messages: List<AgentConversationMessage> = emptyList(),
    val steeringQueuedCount: Int = 0,
    val jsonProtocolActive: Boolean = false,
    val compactCount: Int = 0,
    val turnCount: Int = 0,
    val shouldOpenShaperSheet: Boolean = false,
    val activeEntryMode: SessionEntryMode = SessionEntryMode.TALK_BAR,
    val lastInjectedMemories: List<InjectedMemoryRef> = emptyList(),
    /**
     * Semantic, human-readable tool steps for the current/last turn. Each step
     * carries a lifecycle phase and expandable params/error detail. The default
     * copy never exposes the raw tool name or error code.
     */
    val toolSteps: List<AgentToolStep> = emptyList(),
    val latestWriteActionCard: AgentWriteActionCard? = null,
    val pendingMemorySuggestion: AgentMemorySuggestion? = null,
)

/**
 * Result of a single LLM turn (either native tool_calls or JSON protocol fallback).
 */
sealed interface AgentLlmTurnResult {
    data class Success(
        val text: String,
        val toolCalls: List<AgentToolCall>,
        val finishReason: String? = null,
        val usedJsonProtocol: Boolean = false,
        val strippedImages: Boolean = false,
        val reasoningFallbackApplied: Boolean = false,
    ) : AgentLlmTurnResult

    data class Failure(
        val errorMessage: String,
        val mappedError: FfiLlmMappedError? = null,
        val httpStatus: Int? = null,
        val rawBody: String = "",
        val shouldFallbackJsonProtocol: Boolean = false,
        val shouldStripImages: Boolean = false,
    ) : AgentLlmTurnResult
}

/**
 * Abstraction over the Rust `HolmEngine` agent methods so `HolmAgentSession` can be
 * tested exhaustively on JVM without loading native `.so` libraries.
 */
interface AgentEngineBridge {
    fun agentSystemPrompt(): String
    fun agentToolSchemasJson(profile: FfiAgentToolProfile): String
    fun agentCompactToolsMenu(profile: FfiAgentToolProfile): String
    fun dispatchAgentTool(ctx: FfiAgentToolContext, toolName: String, argsJson: String): FfiAgentToolOutput
    fun undoAgentAction(undoToken: String, nowMs: Long): Boolean
    fun confirmAgentBatchMutation(previewId: String, nowMs: Long): String
    fun confirmAgentSandboxPreview(previewId: String, nowMs: Long): uniffi.holm_ffi.FfiAgentSandboxCommitResult =
        error("not implemented")
    fun discardAgentSandboxPreview(previewId: String): Boolean = false
    fun confirmAgentExportHtml(
        previewId: String,
        targetPath: String,
        allowedRoots: List<String>,
        nowMs: Long,
        tzOffsetSecs: Int,
    ): String
    fun confirmAgentSyncMarkdown(
        previewId: String,
        targetFolder: String,
        allowedRoots: List<String>,
        nowMs: Long,
    ): String
    fun createAgentSession(islandId: String?, title: String, nowMs: Long): FfiAgentSession
    fun getActiveAgentSession(islandId: String?): FfiAgentSession?
    fun listAgentSessions(islandId: String?, limit: UInt): List<FfiAgentSession>
    fun deleteAgentSession(sessionId: String): Boolean
    fun appendAgentMessage(
        sessionId: String,
        role: String,
        contentText: String,
        toolCallsJson: String?,
        toolCallId: String?,
        toolName: String?,
        uiMetaJson: String?,
        nowMs: Long,
    ): FfiAgentMessage
    fun listAgentMessages(sessionId: String): List<FfiAgentMessage>
    fun listAgentTodos(statusFilter: String?, islandId: String?, limit: UInt): List<FfiAgentTodo>
    fun createAgentTodo(title: String, note: String?, islandId: String?, dueAtMs: Long?, nowMs: Long): FfiAgentTodo
    fun updateAgentTodoStatus(todoId: String, status: String, nowMs: Long): Boolean
    fun islandDisplayName(islandId: String): String? = null
    fun savePendingImage(bytes: AgentPendingImage, nowMs: Long): String? = bytes.attachmentId

    // --- v0.6.0 Ask -> Pin to Island & Read-Only Routines ---
    fun preparePinMiniWidget(islandId: String, payload: MiniWidgetPayload, nowMs: Long): PinMiniWidgetPreview? = null
    fun dispatchReadonlyRoutineToolCall(
        ctx: FfiAgentToolContext,
        toolName: String,
        argsJson: String,
    ): FfiAgentToolOutput = error("not implemented")
    fun listAgentRoutines(islandId: String? = null, enabledOnly: Boolean = false): List<FfiAgentRoutine> = emptyList()
    fun upsertAgentRoutine(input: FfiUpsertAgentRoutineInput): FfiAgentRoutine = error("not implemented")
    fun setAgentRoutineEnabled(routineId: String, enabled: Boolean): Boolean = false
    fun deleteAgentRoutine(routineId: String): Boolean = false
    fun listAgentRoutineRuns(status: String? = null, limit: UInt = 50u): List<FfiAgentRoutineRun> = emptyList()
    fun updateAgentRoutineRunStatus(runId: String, status: String): Boolean = false

    // --- v1.0.0 Agent & Reasoning (default interface methods keep all test doubles 100% compatible) ---
    fun buildSessionEntryContext(req: SessionEntryRequest): SessionEntryContext? = null
    fun agentToolSchemasJsonForMode(profile: FfiAgentToolProfile, mode: SessionEntryMode): String =
        agentToolSchemasJson(profile)
    fun agentCompactToolsMenuForMode(profile: FfiAgentToolProfile, mode: SessionEntryMode): String =
        agentCompactToolsMenu(profile)
    fun renderAgentSandboxPreview(previewId: String, nowMs: Long, tzOffsetSecs: Int): FfiResolvedArena? = null
    fun extractMemoryCandidatesFromPrompt(prompt: String): List<AgentMemorySuggestion> = emptyList()
    fun listActiveShaperMemorySlugs(): Set<String> = emptySet()
    fun saveOptInMemory(suggestion: AgentMemorySuggestion, nowMs: Long): Boolean = false

    // Item 80: manage memories injected into this turn. Defaults keep fake/test
    // doubles and alternate bridges source-compatible; the real adapter overrides.
    fun setShaperMemoryEnabled(memoryId: String, enabled: Boolean): Boolean = false
    fun deleteShaperMemory(memoryId: String): Boolean = false
}

/**
 * Abstraction over smart-form FFI methods for clean unit testing.
 */
interface SmartFormEngineBridge {
    fun buildPromptContext(
        islandId: String,
        entity: String,
        mode: FfiSmartFormMode,
        userInput: String,
        currentValuesJson: String,
        nowMs: Long,
        tzOffsetSecs: Int,
    ): String

    fun validateAndMerge(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawModelJson: String,
    ): FfiSmartFormFillResult

    fun extractOffline(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawText: String,
        nowMs: Long,
        tzOffsetSecs: Int,
    ): FfiSmartFormFillResult
}

/**
 * Abstraction over multi-turn streaming transport so `HolmAgentSession` is decoupled from OkHttp.
 */
interface AgentTransport {
    suspend fun sendTurn(
        config: LlmConfig,
        systemPrompt: String,
        messages: List<AgentConversationMessage>,
        toolsJson: String?,
        useJsonProtocol: Boolean,
        stripImages: Boolean,
        onTextDelta: (String) -> Unit,
        entryMode: SessionEntryMode = SessionEntryMode.TALK_BAR,
    ): AgentLlmTurnResult
}

/**
 * Human-readable Chinese/English status strings that strictly obey the zero-jargon redline
 * (Design v3 §1.2): never exposes raw tool names, JSON, IR, Arena, Token, or loop mechanics.
 */
object AgentHumanCopy {
    fun toolStatusLabel(toolName: String, isChinese: Boolean): String =
        toolStatusLabel(toolName = toolName, islandName = null, isChinese = isChinese)

    fun toolStatusLabel(toolName: String, islandName: String?, isChinese: Boolean): String {
        val cleanName = islandName?.trim()?.takeIf { it.isNotEmpty() }
        return when (toolName) {
            "web_search" -> if (isChinese) "正在联网查一下…" else "Searching the web…"
            "pin_mini_widget" -> if (isChinese) "正在准备把卡片钉到首页…" else "Preparing to pin card to home…"
            "list_islands" -> if (isChinese) "正在查看你的小岛…" else "Checking your islands…"
            "get_island_schema" -> if (cleanName != null) {
                if (isChinese) "正在查看「$cleanName」的结构…" else "Checking structure of \"$cleanName\"…"
            } else {
                if (isChinese) "正在了解小岛结构…" else "Reading island layout…"
            }
            "query_records" -> if (cleanName != null) {
                if (isChinese) "正在翻看「$cleanName」的最近记录…" else "Looking through recent entries in \"$cleanName\"…"
            } else {
                if (isChinese) "正在翻看最近记录…" else "Looking through recent entries…"
            }
            "aggregate_records" -> if (cleanName != null) {
                if (isChinese) "正在汇总「$cleanName」的数据…" else "Summarizing numbers in \"$cleanName\"…"
            } else {
                if (isChinese) "正在汇总数据…" else "Summarizing numbers…"
            }
            "get_recent_activity" -> if (isChinese) "正在翻看最近 7 天动态…" else "Reviewing recent activity…"
            "list_memories" -> if (isChinese) "正在回看你的习惯…" else "Checking your preferences…"
            "save_memory" -> if (isChinese) "正在记住这条习惯…" else "Saving preference…"
            "forget_memory" -> if (isChinese) "正在移除这条习惯…" else "Removing preference…"
            "list_todos" -> if (isChinese) "正在查看待办清单…" else "Checking your to-dos…"
            "create_todo" -> if (isChinese) "正在记下待办…" else "Adding to-do…"
            "complete_todo" -> if (isChinese) "正在标记完成…" else "Marking done…"
            "schedule_reminder" -> if (isChinese) "正在设定提醒…" else "Setting reminder…"
            "add_record" -> if (cleanName != null) {
                if (isChinese) "正在记入「$cleanName」…" else "Saving entry to \"$cleanName\"…"
            } else {
                if (isChinese) "正在记下这条记录…" else "Saving entry…"
            }
            "update_record" -> if (isChinese) "正在更新记录…" else "Updating entry…"
            "delete_record" -> if (isChinese) "正在移除记录…" else "Removing entry…"
            "propose_batch_mutation" -> if (isChinese) "正在整理批量改动预览…" else "Preparing batch review…"
            "export_html" -> if (isChinese) "正在准备导出网页…" else "Preparing HTML export…"
            "sync_markdown" -> if (isChinese) "正在准备同步文档…" else "Preparing Markdown sync…"
            "set_theme" -> if (isChinese) "正在生成改动预览…" else "Building a live preview…"
            "apply_layout_tweak" -> if (isChinese) "正在生成改动预览…" else "Building a live preview…"
            "patch_island" -> if (isChinese) "正在生成改动预览…" else "Building a live preview…"
            "create_island" -> if (isChinese) "正在生成改动预览…" else "Building a live preview…"
            "dry_run_preview" -> if (isChinese) "正在核对改动安全性…" else "Checking changes safely with your data…"
            "list_revisions" -> if (isChinese) "正在查看历史版本…" else "Checking history…"
            "preview_rollback" -> if (isChinese) "正在准备历史预览…" else "Preparing history preview…"
            "get_ir_guide" -> if (isChinese) "正在参考设计规范…" else "Checking design guide…"
            else -> if (isChinese) "正在处理中…" else "Working on it…"
        }
    }

    fun readingContextLabel(isChinese: Boolean): String =
        if (isChinese) "正在读取当前页面信息…" else "Reading current page context…"

    fun buildingPreviewLabel(isChinese: Boolean): String =
        if (isChinese) "正在生成改动预览…" else "Building a live preview…"

    fun checkingSafetyLabel(isChinese: Boolean): String =
        if (isChinese) "正在核对改动安全性…" else "Checking changes safely with your data…"

    fun confirmingAmountLabel(isChinese: Boolean): String =
        if (isChinese) "需要和你确认一下具体金额…" else "Checking the exact amount with you…"

    fun reasoningFallbackNotice(isChinese: Boolean): String = if (isChinese) {
        "该模型暂不支持所选思考深度，已自动切换为厂商默认设置并继续处理。"
    } else {
        "This model doesn't support the selected thinking level. Switched back to provider default and continued."
    }

    fun expiredUndoNotice(isChinese: Boolean): String = if (isChinese) {
        "本次会话之前的改动请直接进入小岛修改或删除"
    } else {
        "Changes from an earlier session can be edited or deleted directly in the island."
    }

    fun memoriesInjectedLabel(count: Int, isChinese: Boolean): String = if (isChinese) {
        "本次参考了你的 $count 条习惯"
    } else {
        "Using $count of your habits"
    }

    // --- Item 80: this-turn injected-memory management panel ---
    fun memoryPanelTitle(isChinese: Boolean): String =
        if (isChinese) "本次参考的习惯" else "Habits used this time"

    fun manageAllHabitsLabel(isChinese: Boolean): String =
        if (isChinese) "管理全部习惯" else "Manage all habits"

    fun deleteInjectedMemoryLabel(isChinese: Boolean): String =
        if (isChinese) "删除" else "Delete"

    fun memoryToggleContentDescription(isChinese: Boolean, enabled: Boolean): String =
        if (isChinese) {
            if (enabled) "已启用，点击停用这条习惯" else "已停用，点击重新启用这条习惯"
        } else {
            if (enabled) "Enabled, tap to turn this habit off" else "Disabled, tap to turn this habit on"
        }

    fun memoryPanelEmptyLabel(isChinese: Boolean): String =
        if (isChinese) "本次参考的习惯已全部移除或停用。"
        else "All habits used this time were removed or turned off."

    fun preservedRecordsLabel(count: Int, isChinese: Boolean): String = if (isChinese) {
        "保留已有 $count 条记录，不受影响"
    } else {
        "Existing $count records remain untouched"
    }

    /**
     * Exact mode-scoped narrowing matrix over the 26-tool catalog (Design v2 §2.2.4).
     */
    fun modeAllowedTools(mode: SessionEntryMode): Set<String> = when (mode) {
        SessionEntryMode.TALK_BAR -> setOf(
            "list_memories", "save_memory", "forget_memory",
            "list_todos", "create_todo", "complete_todo", "schedule_reminder",
            "list_islands", "get_island_schema", "query_records", "aggregate_records", "get_recent_activity",
            "add_record", "update_record", "delete_record", "propose_batch_mutation",
            "export_html", "sync_markdown",
            "set_theme", "apply_layout_tweak", "get_ir_guide", "patch_island",
            "create_island", "dry_run_preview", "list_revisions", "preview_rollback",
        )
        SessionEntryMode.CREATE_ISLAND -> setOf(
            "list_memories", "save_memory", "forget_memory",
            "list_islands", "get_island_schema",
            "get_ir_guide", "create_island", "dry_run_preview",
        )
        SessionEntryMode.SHAPE_ISLAND -> setOf(
            "list_memories", "save_memory", "forget_memory",
            "list_islands", "get_island_schema", "query_records", "aggregate_records",
            "set_theme", "apply_layout_tweak", "get_ir_guide", "patch_island",
            "dry_run_preview", "list_revisions", "preview_rollback",
        )
        SessionEntryMode.SHAPE_NODE -> setOf(
            "list_memories", "save_memory", "forget_memory",
            "get_island_schema", "query_records", "aggregate_records",
            "set_theme", "apply_layout_tweak", "get_ir_guide", "patch_island",
            "dry_run_preview", "list_revisions", "preview_rollback",
        )
        SessionEntryMode.RECORD_FOCUS -> setOf(
            "list_memories", "create_todo", "schedule_reminder",
            "get_island_schema", "query_records",
            "add_record", "update_record", "delete_record", "propose_batch_mutation",
        )
    }

    fun modeAllowsClientWebSearch(mode: SessionEntryMode): Boolean = when (mode) {
        SessionEntryMode.TALK_BAR, SessionEntryMode.CREATE_ISLAND, SessionEntryMode.RECORD_FOCUS -> true
        SessionEntryMode.SHAPE_ISLAND, SessionEntryMode.SHAPE_NODE -> false
    }

    fun stallPausedMessage(isChinese: Boolean): String = if (isChinese) {
        "尝试多次未顺利完成，换种说法或手动微调试试。"
    } else {
        "Tried a few times without progress. Try rephrasing or adjusting manually."
    }

    fun maxTurnsPausedMessage(isChinese: Boolean): String = if (isChinese) {
        "这一步比较复杂，已先暂停下来，点「继续」可以接着处理。"
    } else {
        "This request is taking several steps. Tap Continue to keep going."
    }

    fun imageFallbackNotice(isChinese: Boolean): String = if (isChinese) {
        "当前模型暂不支持看图，已保留本地图片供保存时挂载，可补充文字或换视觉模型。"
    } else {
        "This model cannot read images yet. Your photo is kept locally for saving; add text or switch to a vision model."
    }

    fun compactedNotice(isChinese: Boolean): String = if (isChinese) {
        "历史较长，已自动整理要点。"
    } else {
        "Earlier chat was summarized to stay fast."
    }

    fun connectModelTitle(isChinese: Boolean): String = if (isChinese) {
        "连接模型即可开启更多能力"
    } else {
        "Connect a model to unlock more"
    }

    fun connectModelBody(isChinese: Boolean): String = if (isChinese) {
        "当前已安静切换为本地快捷模式，普通记录照常可用；开启智能估算、识图或深度问答只需 1 步设置。"
    } else {
        "Offline quick mode is active for everyday logging. Set up a model in one step for estimates, photo reading, and deeper answers."
    }

    fun webSearchDoneLabel(isChinese: Boolean): String =
        if (isChinese) "已查到参考资料" else "Found reference info"

    fun connectModelButton(isChinese: Boolean): String = if (isChinese) "去 AI 设置" else "Open AI Settings"

    fun placeholderForIsland(islandName: String?, tick: Int, isChinese: Boolean): String {
        val name = islandName?.trim().orEmpty()
        val lower = name.lowercase()
        val zh = when {
            lower.contains("咖啡") || lower.contains("coffee") || lower.contains("caffeine") ->
                listOf("记一杯冰美式…", "这周喝了多少咖啡因…", "换成复古掌机主题…")
            lower.contains("账") || lower.contains("消费") || lower.contains("expense") || lower.contains("花销") ->
                listOf("记今天打车 38 元…", "查本周餐饮花销…", "超预算加个进度条…")
            // Personal manual / handbook islands (e.g. 个人说明书) must get a
            // handbook-themed placeholder rather than the generic name branch
            // (Item111 F-COPY-01, parity with Apple AgentTalkPlaceholder).
            lower.contains("说明书") || lower.contains("手册") || lower.contains("指南") ||
                lower.contains("manual") || lower.contains("handbook") || lower.contains("guidebook") ->
                listOf(
                    "我喜欢先看结论再看细节…",
                    "补一节我习惯的协作方式…",
                    "按说明书结构整理我的偏好…",
                )
            lower.contains("习惯") || lower.contains("habit") ->
                listOf("今天早睡打卡…", "看看最近 7 天坚持情况…", "换成和纸手账风格…")
            name.isNotBlank() ->
                listOf("记一笔、问统计，或说说怎么改「$name」…", "我最近在所有小岛做了什么…", "换成复古掌机主题…")
            else ->
                listOf("随手记一笔、问统计，或说说想要的小岛…", "我最近在所有小岛做了什么…", "创建一个喝水打卡小岛…")
        }
        val en = when {
            lower.contains("coffee") || lower.contains("caffeine") ->
                listOf("Log an iced americano…", "Caffeine total this week…", "Switch to retro arcade theme…")
            lower.contains("expense") || lower.contains("spend") ->
                listOf("Taxi 38 today…", "This week's food spending…", "Add a budget progress bar…")
            lower.contains("manual") || lower.contains("handbook") || lower.contains("guidebook") ||
                lower.contains("说明书") || lower.contains("手册") || lower.contains("指南") ->
                listOf(
                    "I prefer conclusions before details…",
                    "Add a section about how I work…",
                    "Organize my preferences by manual structure…",
                )
            name.isNotBlank() ->
                listOf("Log, ask, or reshape \"$name\"…", "What did I do across my islands?", "Switch to washi journal theme…")
            else ->
                listOf("Log anything, ask, or describe a new island…", "Recent activity across islands…", "Create a hydration tracker…")
        }
        val list = if (isChinese) zh else en
        return list[Math.floorMod(tick, list.size)]
    }

    fun isWriteTool(sideEffect: FfiAgentToolSideEffect): Boolean =
        sideEffect == FfiAgentToolSideEffect.WRITE_UNDOABLE

    fun isShaperHandoffTool(toolName: String): Boolean =
        toolName == "set_theme" ||
            toolName == "apply_layout_tweak" ||
            toolName == "patch_island" ||
            toolName == "create_island" ||
            toolName == "preview_rollback"

    fun isConfirmationTool(toolName: String): Boolean =
        toolName == "propose_batch_mutation" ||
            toolName == "export_html" ||
            toolName == "sync_markdown"
}
