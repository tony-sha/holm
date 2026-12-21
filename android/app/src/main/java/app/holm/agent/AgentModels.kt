package app.holm.agent

import app.holm.core.LlmConfig
import uniffi.holm_ffi.FfiAgentChatMessage
import uniffi.holm_ffi.FfiAgentMessage
import uniffi.holm_ffi.FfiAgentMessageRole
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
import java.util.UUID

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

    fun toUiMetaJson(extraPreviewId: String? = null): String? {
        val parts = mutableListOf<String>()
        attachmentRef?.takeIf { HEX_64_REGEX.matches(it) }?.let {
            parts.add("\"attachment_id\":\"$it\"")
        }
        extraPreviewId?.takeIf { it.isNotBlank() }?.let {
            parts.add("\"preview_id\":\"${escapeJson(it)}\"")
        }
        if (parts.isEmpty()) return null
        return "{${parts.joinToString(",")}}"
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

        private fun escapeJson(raw: String): String =
            raw.replace("\\", "\\\\").replace("\"", "\\\"")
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
)

/**
 * Q&A card shown above the bottom pill bar, collapsible to a tiny "上次问答" chip.
 */
data class AgentQaCard(
    val id: String = UUID.randomUUID().toString(),
    val question: String,
    val answerText: String,
    val isStreaming: Boolean = false,
    val isCollapsed: Boolean = false,
)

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
    ): AgentLlmTurnResult
}

/**
 * Human-readable Chinese/English status strings that strictly obey the zero-jargon redline
 * (Design v3 §1.2): never exposes raw tool names, JSON, IR, Arena, Token, or loop mechanics.
 */
object AgentHumanCopy {
    fun toolStatusLabel(toolName: String, isChinese: Boolean): String = when (toolName) {
        "list_islands" -> if (isChinese) "正在查看你的小岛…" else "Checking your islands…"
        "get_island_schema" -> if (isChinese) "正在了解小岛结构…" else "Reading island layout…"
        "query_records" -> if (isChinese) "正在翻看最近记录…" else "Looking through recent entries…"
        "aggregate_records" -> if (isChinese) "正在汇总数据…" else "Summarizing numbers…"
        "get_recent_activity" -> if (isChinese) "正在翻看最近 7 天动态…" else "Reviewing recent activity…"
        "list_memories" -> if (isChinese) "正在回看你的偏好…" else "Checking your preferences…"
        "save_memory" -> if (isChinese) "正在记住这条偏好…" else "Saving preference…"
        "forget_memory" -> if (isChinese) "正在移除这条偏好…" else "Removing preference…"
        "list_todos" -> if (isChinese) "正在查看待办清单…" else "Checking your to-dos…"
        "create_todo" -> if (isChinese) "正在记下待办…" else "Adding to-do…"
        "complete_todo" -> if (isChinese) "正在标记完成…" else "Marking done…"
        "schedule_reminder" -> if (isChinese) "正在设定提醒…" else "Setting reminder…"
        "add_record" -> if (isChinese) "正在记下这条记录…" else "Saving entry…"
        "update_record" -> if (isChinese) "正在更新记录…" else "Updating entry…"
        "delete_record" -> if (isChinese) "正在移除记录…" else "Removing entry…"
        "propose_batch_mutation" -> if (isChinese) "正在整理批量改动预览…" else "Preparing batch review…"
        "export_html" -> if (isChinese) "正在准备导出网页…" else "Preparing HTML export…"
        "sync_markdown" -> if (isChinese) "正在准备同步文档…" else "Preparing Markdown sync…"
        "set_theme" -> if (isChinese) "正在调整主题预览…" else "Preparing theme preview…"
        "apply_layout_tweak" -> if (isChinese) "正在调整布局预览…" else "Preparing layout preview…"
        "patch_island" -> if (isChinese) "正在调整小岛结构…" else "Updating island preview…"
        "create_island" -> if (isChinese) "正在构思新小岛…" else "Drafting new island…"
        "dry_run_preview" -> if (isChinese) "正在用你的真实数据试跑预览…" else "Testing preview with your data…"
        "list_revisions" -> if (isChinese) "正在查看历史版本…" else "Checking history…"
        "preview_rollback" -> if (isChinese) "正在准备历史预览…" else "Preparing history preview…"
        "get_ir_guide" -> if (isChinese) "正在参考设计规范…" else "Checking design guide…"
        else -> if (isChinese) "正在处理中…" else "Working on it…"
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

    fun connectModelButton(isChinese: Boolean): String = if (isChinese) "去连接模型" else "Connect Model"

    fun placeholderForIsland(islandName: String?, tick: Int, isChinese: Boolean): String {
        val name = islandName?.trim().orEmpty()
        val lower = name.lowercase()
        val zh = when {
            lower.contains("咖啡") || lower.contains("coffee") || lower.contains("caffeine") ->
                listOf("记一杯冰美式…", "这周喝了多少咖啡因…", "换成复古掌机主题…")
            lower.contains("账") || lower.contains("消费") || lower.contains("expense") || lower.contains("花销") ->
                listOf("记今天打车 38 元…", "查本周餐饮花销…", "超预算加个进度条…")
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
