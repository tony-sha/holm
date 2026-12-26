package app.holm.agent

import org.json.JSONArray
import org.json.JSONObject

/**
 * Lifecycle phase of a single agent tool step. Drives icon / color / content
 * description. Mirrors the Apple `AgentToolStepPhase` spec.
 */
enum class AgentToolStepPhase {
    RUNNING,
    SUCCEEDED,
    FAILED,
    CANCELLED,
}

/**
 * Immutable input for semantic copy resolution. The mapper is pure: it only
 * reads JSON argument/result snapshots and never touches the engine, so the
 * full table is unit-testable in both locales and every phase.
 */
data class AgentToolSemanticSnapshot(
    val toolName: String,
    val phase: AgentToolStepPhase,
    val isChinese: Boolean = true,
    val argsJson: String? = null,
    val resultJson: String? = null,
    val activeIslandId: String? = null,
    val activeIslandName: String? = null,
    val errorCode: String? = null,
    val errorMessage: String? = null,
    val routedFromOtherIsland: Boolean = false,
)

/** Resolved, ready-to-render semantic copy for one tool step. */
data class AgentToolSemanticCopy(
    /** Primary one-line human description for the current phase. Never a bare tool name. */
    val main: String,
    /** Optional humanized parameter summary for the expandable detail area. */
    val paramsDetail: String? = null,
    /** Preserved underlying error text (must never be dropped from the UI). */
    val errorMessage: String? = null,
    /** Full accessibility label including state and error. */
    val accessibilityLabel: String = main,
)

/**
 * One observable tool step surfaced in the TalkBar process card. `toolName` /
 * `errorCode` are retained for identity and tests but are NOT rendered in the
 * default human copy.
 */
data class AgentToolStep(
    val id: String,
    val toolName: String,
    val phase: AgentToolStepPhase,
    val label: String,
    val accessibilityLabel: String,
    val paramsDetail: String? = null,
    val errorMessage: String? = null,
    val argsJson: String? = null,
    val resultJson: String? = null,
    val errorCode: String? = null,
) {
    val isTerminal: Boolean
        get() = phase == AgentToolStepPhase.SUCCEEDED ||
            phase == AgentToolStepPhase.FAILED ||
            phase == AgentToolStepPhase.CANCELLED
}

/**
 * Single deterministic source of truth for what each agent tool is doing / has
 * just done. Covers the complete callable universe: the 27 Rust-catalog tools
 * (`AGENT_TOOL_CATALOG`) plus the client-side `web_search` tool = 28. Unknown
 * tools fall back to safe generic copy. Ported from Apple `AgentToolSemantics`.
 */
object AgentToolSemantics {

    /** The 27 Rust-catalog tool names, in catalog order. */
    val catalogToolNames: List<String> = listOf(
        // memory
        "list_memories", "save_memory", "forget_memory",
        // todos / reminders
        "list_todos", "create_todo", "complete_todo", "schedule_reminder",
        // islands / records / analysis
        "list_islands", "get_island_schema", "query_records", "aggregate_records",
        "prepare_pin_mini_widget", "get_recent_activity",
        "add_record", "update_record", "delete_record",
        "propose_batch_mutation", "export_html", "sync_markdown",
        // style / layout / preview / revisions
        "set_theme", "apply_layout_tweak", "get_ir_guide", "patch_island",
        "create_island", "dry_run_preview", "list_revisions", "preview_rollback",
    )

    /** Every tool the agent may actually invoke: Rust catalog + client web search. */
    val allToolNames: List<String> = catalogToolNames + "web_search"

    /** Known bundled entity ids with user-facing labels. Unknown ids are humanized. */
    val entityVocabulary: Map<String, Pair<String, String>> = mapOf(
        "transaction" to ("收支流水" to "transactions"),
        "entry" to ("咖啡因记录" to "caffeine entries"),
        "decision_entry" to ("选择记录" to "decisions"),
        "checkins" to ("习惯打卡" to "check-ins"),
        "experiment_log" to ("实验日志" to "experiments"),
        "object_item" to ("器物陈列" to "objects"),
        "care_log" to ("保养记录" to "care logs"),
        "rule_check" to ("试行打卡" to "rule checks"),
        "manual_chapter" to ("说明书章节" to "manual chapters"),
        "memory_candidate" to ("偏好记忆" to "memory candidates"),
        "handoff_task" to ("交接事项" to "handoff tasks"),
        "preference_note" to ("偏好记录" to "preference notes"),
    )

    fun copy(snapshot: AgentToolSemanticSnapshot): AgentToolSemanticCopy {
        val isEn = !snapshot.isChinese
        // Legacy/dead catalog name alias -> current canonical tool.
        val normalizedName = if (snapshot.toolName == "pin_mini_widget") {
            "prepare_pin_mini_widget"
        } else {
            snapshot.toolName
        }
        val normalized = snapshot.copy(toolName = normalizedName)
        val ctx = Context(normalized, isEn)

        // Amount clarification is a question to the user, not a hard failure.
        if (snapshot.phase == AgentToolStepPhase.FAILED &&
            (snapshot.errorCode == "AMOUNT_NOT_PROVIDED_IN_USER_INPUT" ||
                snapshot.errorCode == "INVALID_AMOUNT")
        ) {
            val main = AgentHumanCopy.confirmingAmountLabel(snapshot.isChinese)
            return makeCopy(main, ctx, AgentToolStepPhase.FAILED, if (isEn) "needs confirmation" else "待确认")
        }

        val main: String = when (normalizedName) {
            // MARK: Memory
            "list_memories" -> ctx.phaseCopy(
                run = if (isEn) "Checking saved preferences…" else "正在查看已保存的偏好…",
                ok = if (isEn) "Reviewed saved preferences" else "已查看偏好习惯",
                fail = if (isEn) "Couldn't check saved preferences" else "查看偏好习惯失败",
                cancel = if (isEn) "Cancelled checking preferences" else "已取消查看偏好",
            )
            "save_memory" -> ctx.phaseCopy(
                run = if (isEn) "Remembering this preference…" else "正在记住这个偏好…",
                ok = if (isEn) "Preference saved" else "已记住这个偏好",
                fail = if (isEn) "Couldn't save this preference" else "没能记住这个偏好",
                cancel = if (isEn) "Cancelled saving preference" else "已取消记住偏好",
            )
            "forget_memory" -> ctx.phaseCopy(
                run = if (isEn) "Removing that preference…" else "正在移除这条偏好…",
                ok = if (isEn) "Preference removed" else "已移除这条偏好",
                fail = if (isEn) "Couldn't remove that preference" else "没能移除这条偏好",
                cancel = if (isEn) "Cancelled removing preference" else "已取消移除偏好",
            )

            // MARK: Todos / reminders
            "list_todos" -> {
                val n = ctx.resultCount()
                if (n != null && n > 0) {
                    ctx.phaseCopy(
                        run = if (isEn) "Checking your to-do list…" else "正在查看待办清单…",
                        ok = if (isEn) "Reviewed $n to-do${if (n == 1) "" else "s"}" else "已查看 $n 条待办",
                        fail = if (isEn) "Couldn't check the to-do list" else "查看待办清单失败",
                        cancel = if (isEn) "Cancelled checking to-dos" else "已取消查看待办",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Checking your to-do list…" else "正在查看待办清单…",
                        ok = if (isEn) "Reviewed your to-do list" else "已查看待办清单",
                        fail = if (isEn) "Couldn't check the to-do list" else "查看待办清单失败",
                        cancel = if (isEn) "Cancelled checking to-dos" else "已取消查看待办",
                    )
                }
            }
            "create_todo" -> {
                val title = ctx.title()
                if (title != null) {
                    ctx.phaseCopy(
                        run = if (isEn) "Adding to-do \"$title\"…" else "正在添加待办「$title」…",
                        ok = if (isEn) "Added to-do \"$title\"" else "已添加待办「$title」",
                        fail = if (isEn) "Couldn't add to-do \"$title\"" else "没能添加待办「$title」",
                        cancel = if (isEn) "Cancelled adding to-do" else "已取消添加待办",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Adding a to-do item…" else "正在添加这条待办…",
                        ok = if (isEn) "To-do added" else "已记下这条待办",
                        fail = if (isEn) "Couldn't add the to-do" else "没能添加这条待办",
                        cancel = if (isEn) "Cancelled adding to-do" else "已取消添加待办",
                    )
                }
            }
            "complete_todo" -> ctx.phaseCopy(
                run = if (isEn) "Checking off that to-do…" else "正在完成这条待办…",
                ok = if (isEn) "To-do completed" else "已完成这条待办",
                fail = if (isEn) "Couldn't complete that to-do" else "没能完成这条待办",
                cancel = if (isEn) "Cancelled completing to-do" else "已取消完成待办",
            )
            "schedule_reminder" -> {
                val title = ctx.title()
                if (title != null) {
                    ctx.phaseCopy(
                        run = if (isEn) "Setting reminder \"$title\"…" else "正在设置提醒「$title」…",
                        ok = if (isEn) "Reminder set for \"$title\"" else "已设好提醒「$title」",
                        fail = if (isEn) "Couldn't set reminder \"$title\"" else "没能设置提醒「$title」",
                        cancel = if (isEn) "Cancelled setting reminder" else "已取消设置提醒",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Setting up a reminder…" else "正在设定提醒…",
                        ok = if (isEn) "Reminder set" else "已设好提醒",
                        fail = if (isEn) "Couldn't set the reminder" else "没能设好提醒",
                        cancel = if (isEn) "Cancelled setting reminder" else "已取消设置提醒",
                    )
                }
            }

            // MARK: Islands / schema
            "list_islands" -> {
                val n = ctx.resultCount()
                if (n != null && n > 0) {
                    ctx.phaseCopy(
                        run = if (isEn) "Looking through your islands…" else "正在查看你的小岛…",
                        ok = if (isEn) "Found $n island${if (n == 1) "" else "s"}" else "已查看 $n 个小岛",
                        fail = if (isEn) "Couldn't list your islands" else "查看小岛列表失败",
                        cancel = if (isEn) "Cancelled listing islands" else "已取消查看小岛",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Looking through your islands…" else "正在查看你的小岛…",
                        ok = if (isEn) "Reviewed your islands" else "已查看小岛列表",
                        fail = if (isEn) "Couldn't list your islands" else "查看小岛列表失败",
                        cancel = if (isEn) "Cancelled listing islands" else "已取消查看小岛",
                    )
                }
            }
            "get_island_schema" -> {
                val island = ctx.islandName()
                if (island != null) {
                    ctx.phaseCopy(
                        run = if (isEn) "Checking the structure of \"$island\"…" else "正在查看「$island」的结构…",
                        ok = if (isEn) "Checked the structure of \"$island\"" else "已查看「$island」的结构",
                        fail = if (isEn) "Couldn't check \"$island\"'s structure" else "查看「$island」结构失败",
                        cancel = if (isEn) "Cancelled checking \"$island\"'s structure" else "已取消查看「$island」结构",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Checking this island's structure…" else "正在查看小岛结构…",
                        ok = if (isEn) "Checked the island structure" else "已查看小岛结构",
                        fail = if (isEn) "Couldn't check the island structure" else "查看小岛结构失败",
                        cancel = if (isEn) "Cancelled checking the structure" else "已取消查看小岛结构",
                    )
                }
            }

            // MARK: Records / analysis
            "query_records" -> queryRecordsCopy(ctx, isEn)
            "aggregate_records" -> {
                val island = ctx.islandName()
                if (island != null) {
                    ctx.phaseCopy(
                        run = if (isEn) "Calculating the summary for \"$island\"…" else "正在计算「$island」的汇总…",
                        ok = if (isEn) "Calculated the summary for \"$island\"" else "已算出「$island」的汇总",
                        fail = if (isEn) "Couldn't calculate the summary for \"$island\"" else "计算「$island」汇总失败",
                        cancel = if (isEn) "Cancelled the summary calculation" else "已取消计算汇总",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Calculating your summary…" else "正在计算汇总…",
                        ok = if (isEn) "Calculated the summary" else "已计算出汇总结果",
                        fail = if (isEn) "Couldn't calculate the summary" else "计算汇总失败",
                        cancel = if (isEn) "Cancelled the summary calculation" else "已取消计算汇总",
                    )
                }
            }
            "prepare_pin_mini_widget" -> {
                val island = ctx.islandName()
                if (island != null) {
                    ctx.phaseCopy(
                        run = if (isEn) "Preparing a home-card preview for \"$island\"…" else "正在准备「$island」的首页卡片预览…",
                        ok = if (isEn) "Home-card preview ready for \"$island\"" else "已准备好「$island」的首页卡片预览",
                        fail = if (isEn) "Couldn't prepare the home-card preview" else "准备首页卡片预览失败",
                        cancel = if (isEn) "Cancelled the home-card preview" else "已取消准备卡片预览",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Preparing a home-card preview…" else "正在准备首页卡片预览…",
                        ok = if (isEn) "Home-card preview ready" else "已准备好首页卡片预览",
                        fail = if (isEn) "Couldn't prepare the home-card preview" else "准备首页卡片预览失败",
                        cancel = if (isEn) "Cancelled the home-card preview" else "已取消准备卡片预览",
                    )
                }
            }
            "get_recent_activity" -> ctx.phaseCopy(
                run = if (isEn) "Reviewing recent activity…" else "正在查看最近动态…",
                ok = if (isEn) "Reviewed recent activity" else "已查看最近动态",
                fail = if (isEn) "Couldn't load recent activity" else "查看最近动态失败",
                cancel = if (isEn) "Cancelled reviewing activity" else "已取消查看最近动态",
            )
            "add_record" -> addRecordCopy(ctx, isEn)
            "update_record" -> ctx.phaseCopy(
                run = if (isEn) "Updating that record…" else "正在修改这条记录…",
                ok = if (isEn) "Record updated" else "已更新这条记录",
                fail = if (isEn) "Couldn't update the record" else "修改记录失败",
                cancel = if (isEn) "Cancelled updating the record" else "已取消修改记录",
            )
            "delete_record" -> ctx.phaseCopy(
                run = if (isEn) "Removing that record…" else "正在删除这条记录…",
                ok = if (isEn) "Record removed" else "已删除这条记录",
                fail = if (isEn) "Couldn't remove the record" else "删除记录失败",
                cancel = if (isEn) "Cancelled removing the record" else "已取消删除记录",
            )
            "propose_batch_mutation" -> ctx.phaseCopy(
                run = if (isEn) "Preparing a batch-change review list…" else "正在整理批量改动清单…",
                ok = if (isEn) "Batch changes ready for your review" else "已整理好批量改动清单，等你确认",
                fail = if (isEn) "Couldn't prepare the batch changes" else "整理批量改动清单失败",
                cancel = if (isEn) "Cancelled the batch changes" else "已取消批量改动",
            )
            "export_html" -> {
                val island = ctx.islandName()
                if (island != null) {
                    ctx.phaseCopy(
                        run = if (isEn) "Preparing a webpage export for \"$island\"…" else "正在导出「$island」的网页…",
                        ok = if (isEn) "Webpage export ready for \"$island\"" else "已生成「$island」的网页导出",
                        fail = if (isEn) "Couldn't export the webpage" else "网页导出失败",
                        cancel = if (isEn) "Cancelled the webpage export" else "已取消网页导出",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Preparing a webpage export…" else "正在准备网页导出…",
                        ok = if (isEn) "Webpage export ready" else "已生成网页导出",
                        fail = if (isEn) "Couldn't export the webpage" else "网页导出失败",
                        cancel = if (isEn) "Cancelled the webpage export" else "已取消网页导出",
                    )
                }
            }
            "sync_markdown" -> ctx.phaseCopy(
                run = if (isEn) "Preparing Markdown sync…" else "正在同步 Markdown 笔记…",
                ok = if (isEn) "Markdown sync ready" else "Markdown 同步已准备好",
                fail = if (isEn) "Markdown sync failed" else "Markdown 同步失败",
                cancel = if (isEn) "Cancelled Markdown sync" else "已取消 Markdown 同步",
            )

            // MARK: Style / layout / preview / revisions
            "set_theme" -> previewCopy(ctx, isEn, if (isEn) "theme" else "主题")
            "apply_layout_tweak" -> ctx.phaseCopy(
                run = if (isEn) "Adjusting the layout and building a preview…" else "正在调整布局并生成预览…",
                ok = if (isEn) "Layout preview ready" else "已生成布局修改预览",
                fail = if (isEn) "Couldn't apply the layout tweak" else "调整布局失败",
                cancel = if (isEn) "Cancelled the layout tweak" else "已取消布局调整",
            )
            "get_ir_guide" -> {
                val topic = ctx.topic()
                if (topic != null) {
                    ctx.phaseCopy(
                        run = if (isEn) "Looking up the design guide for \"$topic\"…" else "正在查看「$topic」的样式指南…",
                        ok = if (isEn) "Found the design guide for \"$topic\"" else "已查看「$topic」的样式指南",
                        fail = if (isEn) "Couldn't load the design guide" else "查看样式指南失败",
                        cancel = if (isEn) "Cancelled reading the guide" else "已取消查看指南",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Checking available styles and layouts…" else "正在查看样式与布局指南…",
                        ok = if (isEn) "Reviewed the design options" else "已查看可用的样式与布局",
                        fail = if (isEn) "Couldn't load the design guide" else "查看样式指南失败",
                        cancel = if (isEn) "Cancelled reading the guide" else "已取消查看指南",
                    )
                }
            }
            "patch_island" -> previewCopy(ctx, isEn, if (isEn) "changes" else "修改")
            "create_island" -> {
                val title = ctx.title()
                if (title != null) {
                    ctx.phaseCopy(
                        run = if (isEn) "Creating \"$title\" and building a preview…" else "正在创建「$title」并生成预览…",
                        ok = if (isEn) "\"$title\" created with a preview" else "已创建「$title」并生成预览",
                        fail = if (isEn) "Couldn't create \"$title\"" else "创建「$title」失败",
                        cancel = if (isEn) "Cancelled creating the island" else "已取消创建小岛",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Creating the island and building a preview…" else "正在创建小岛并生成预览…",
                        ok = if (isEn) "Island created with a preview" else "已创建小岛并生成预览",
                        fail = if (isEn) "Couldn't create the island" else "创建小岛失败",
                        cancel = if (isEn) "Cancelled creating the island" else "已取消创建小岛",
                    )
                }
            }
            "dry_run_preview" -> ctx.phaseCopy(
                run = if (isEn) "Safely checking the changes…" else "正在安全核对改动…",
                ok = if (isEn) "Change check complete" else "改动核对完成",
                fail = if (isEn) "Change check found a problem" else "改动核对未通过",
                cancel = if (isEn) "Cancelled the change check" else "已取消改动核对",
            )
            "list_revisions" -> {
                val island = ctx.islandName()
                if (island != null) {
                    ctx.phaseCopy(
                        run = if (isEn) "Looking through past versions of \"$island\"…" else "正在查看「$island」的历史版本…",
                        ok = if (isEn) "Reviewed past versions of \"$island\"" else "已查看「$island」的历史版本",
                        fail = if (isEn) "Couldn't load past versions" else "查看历史版本失败",
                        cancel = if (isEn) "Cancelled reviewing versions" else "已取消查看历史版本",
                    )
                } else {
                    ctx.phaseCopy(
                        run = if (isEn) "Looking through past versions…" else "正在查看历史版本…",
                        ok = if (isEn) "Reviewed past versions" else "已查看历史版本",
                        fail = if (isEn) "Couldn't load past versions" else "查看历史版本失败",
                        cancel = if (isEn) "Cancelled reviewing versions" else "已取消查看历史版本",
                    )
                }
            }
            "preview_rollback" -> ctx.phaseCopy(
                run = if (isEn) "Previewing that earlier version…" else "正在预览历史版本…",
                ok = if (isEn) "Rollback preview ready" else "已生成历史版本预览",
                fail = if (isEn) "Couldn't preview that version" else "预览历史版本失败",
                cancel = if (isEn) "Cancelled the rollback preview" else "已取消版本预览",
            )

            // MARK: Client-side web search
            "web_search" -> webSearchCopy(ctx, isEn)

            // MARK: Unknown / future tools — safe fallback, never a raw name as primary.
            else -> ctx.phaseCopy(
                run = if (isEn) "Working on it…" else "正在处理…",
                ok = if (isEn) "Done" else "已完成",
                fail = if (isEn) "That step didn't finish" else "这一步没有完成",
                cancel = if (isEn) "Step cancelled" else "这一步已取消",
            )
        }

        return makeCopy(main, ctx, snapshot.phase, accessibilityState = null)
    }

    /** Builds the render model for one step id from a snapshot. */
    fun toStep(id: String, snapshot: AgentToolSemanticSnapshot): AgentToolStep {
        val resolved = copy(snapshot)
        return AgentToolStep(
            id = id,
            toolName = snapshot.toolName,
            phase = snapshot.phase,
            label = resolved.main,
            accessibilityLabel = resolved.accessibilityLabel,
            paramsDetail = resolved.paramsDetail,
            errorMessage = resolved.errorMessage,
            argsJson = snapshot.argsJson,
            resultJson = snapshot.resultJson,
            errorCode = snapshot.errorCode,
        )
    }

    // MARK: - Tool-specific builders

    private fun queryRecordsCopy(ctx: Context, isEn: Boolean): String {
        val island = ctx.islandName()
        val entity = ctx.entityName()
        val count = ctx.resultCount()
        return when (ctx.phase) {
            AgentToolStepPhase.RUNNING -> when {
                island != null && entity != null ->
                    if (isEn) "Looking through $entity in \"$island\"…" else "正在查看「$island」的$entity…"
                island != null ->
                    if (isEn) "Looking through records in \"$island\"…" else "正在查看「$island」的记录…"
                entity != null ->
                    if (isEn) "Looking through $entity…" else "正在查看$entity…"
                else -> if (isEn) "Looking through recent records…" else "正在查看最近记录…"
            }
            AgentToolStepPhase.SUCCEEDED -> {
                val countSuffix = if (count != null && count > 0) {
                    if (isEn) " ($count)" else "（$count 条）"
                } else ""
                when {
                    island != null && entity != null ->
                        if (isEn) "Reviewed $entity in \"$island\"$countSuffix" else "已查看「$island」的$entity$countSuffix"
                    island != null ->
                        if (isEn) "Reviewed records in \"$island\"$countSuffix" else "已查看「$island」的记录$countSuffix"
                    entity != null ->
                        if (isEn) "Reviewed $entity$countSuffix" else "已查看$entity$countSuffix"
                    else -> if (isEn) "Reviewed recent records$countSuffix" else "已查看最近记录$countSuffix"
                }
            }
            AgentToolStepPhase.FAILED ->
                if (isEn) "Couldn't look through the records" else "查看记录失败"
            AgentToolStepPhase.CANCELLED ->
                if (isEn) "Cancelled looking through records" else "已取消查看记录"
        }
    }

    private fun addRecordCopy(ctx: Context, isEn: Boolean): String {
        if (ctx.phase == AgentToolStepPhase.SUCCEEDED && ctx.routedFromOtherIsland) {
            return if (isEn) "Saved to the matching island" else "已归入对应小岛"
        }
        val island = ctx.islandName()
        val entity = ctx.entityName()
        return when (ctx.phase) {
            AgentToolStepPhase.RUNNING -> when {
                island != null && entity != null ->
                    if (isEn) "Saving a $entity to \"$island\"…" else "正在为「$island」记下一条$entity…"
                island != null ->
                    if (isEn) "Saving a record to \"$island\"…" else "正在记录到「$island」…"
                else -> if (isEn) "Saving a new record…" else "正在为你记下这条记录…"
            }
            AgentToolStepPhase.SUCCEEDED -> {
                if (ctx.routedFromOtherIsland) {
                    if (isEn) "Saved to the matching island" else "已归入对应小岛"
                } else when {
                    island != null && entity != null ->
                        if (isEn) "Saved a $entity to \"$island\"" else "已在「$island」记下一条$entity"
                    island != null ->
                        if (isEn) "Saved 1 record to \"$island\"" else "已记到「$island」 1 条记录"
                    else -> if (isEn) "Saved 1 record" else "已为你记下 1 条记录"
                }
            }
            AgentToolStepPhase.FAILED ->
                if (isEn) "Couldn't save the record" else "记录保存失败"
            AgentToolStepPhase.CANCELLED ->
                if (isEn) "Cancelled saving the record" else "已取消记录"
        }
    }

    private fun previewCopy(ctx: Context, isEn: Boolean, action: String): String = when (ctx.phase) {
        AgentToolStepPhase.RUNNING -> {
            val island = ctx.islandName()
            if (island != null) {
                if (isEn) "Building a $action preview for \"$island\"…" else "正在生成「$island」的修改预览…"
            } else {
                if (isEn) "Building a live preview…" else "正在生成修改预览…"
            }
        }
        AgentToolStepPhase.SUCCEEDED -> {
            val island = ctx.islandName()
            if (island != null) {
                if (isEn) "Preview ready for \"$island\"" else "已生成「$island」的修改预览"
            } else {
                if (isEn) "Preview ready" else "已生成修改预览"
            }
        }
        AgentToolStepPhase.FAILED ->
            if (isEn) "Couldn't build the preview" else "生成修改预览失败"
        AgentToolStepPhase.CANCELLED ->
            if (isEn) "Cancelled the preview" else "已取消生成预览"
    }

    private fun webSearchCopy(ctx: Context, isEn: Boolean): String {
        val rawQuery = ctx.stringArg("query")
        val sanitized = rawQuery?.let { AgentWebSearchClient.sanitizeQuery(it) }
        val cleanQuery = sanitized?.trim()
        val shortQuery = if (cleanQuery.isNullOrEmpty()) null else truncate(cleanQuery, 28)
        return when (ctx.phase) {
            AgentToolStepPhase.RUNNING -> if (shortQuery != null) {
                if (isEn) "Searching the web for \"$shortQuery\"…" else "正在联网搜索「$shortQuery」…"
            } else {
                if (isEn) "Searching the web…" else "正在联网查一下…"
            }
            AgentToolStepPhase.SUCCEEDED -> if (shortQuery != null) {
                if (isEn) "Found reference info for \"$shortQuery\"" else "已查到「$shortQuery」的参考资料"
            } else {
                if (isEn) "Found reference info" else "已查到参考资料"
            }
            AgentToolStepPhase.FAILED ->
                if (isEn) "Web search failed" else "联网搜索失败"
            AgentToolStepPhase.CANCELLED ->
                if (isEn) "Cancelled the web search" else "已取消联网搜索"
        }
    }

    // MARK: - Detail / accessibility assembly

    private fun makeCopy(
        main: String,
        ctx: Context,
        phase: AgentToolStepPhase,
        accessibilityState: String?,
    ): AgentToolSemanticCopy {
        val params = ctx.paramsDetail()
        val error = ctx.resolvedErrorMessage()
        val stateText = accessibilityState ?: when (phase) {
            AgentToolStepPhase.RUNNING -> if (ctx.isEn) "in progress" else "进行中"
            AgentToolStepPhase.SUCCEEDED -> if (ctx.isEn) "completed" else "已完成"
            AgentToolStepPhase.FAILED -> if (ctx.isEn) "failed" else "失败"
            AgentToolStepPhase.CANCELLED -> if (ctx.isEn) "cancelled" else "已取消"
        }
        var accessibility = "$stateText. $main"
        if (!error.isNullOrEmpty()) {
            accessibility += if (ctx.isEn) ". Error: $error" else "。错误：$error"
        }
        return AgentToolSemanticCopy(
            main = main,
            paramsDetail = params,
            errorMessage = error,
            accessibilityLabel = accessibility,
        )
    }

    /** Humanize an entity id using the vocabulary, then snake-case fallback (EN only). */
    fun humanizeEntity(id: String, isChinese: Boolean): String? {
        val trimmed = id.trim()
        if (trimmed.isEmpty()) return null
        entityVocabulary[trimmed]?.let { (zh, en) -> return if (isChinese) zh else en }
        if (isChinese) {
            // Unknown Chinese entity ids cannot be translated safely; callers omit the object.
            return null
        }
        // Match Swift String.capitalized: replace separators with spaces, title-case each word.
        return trimmed
            .replace("_", " ")
            .replace("-", " ")
            .split(" ")
            .filter { it.isNotEmpty() }
            .joinToString(" ") { word -> word.replaceFirstChar { it.uppercase() } }
    }

    fun truncate(text: String, max: Int): String {
        val collapsed = text.replace(Regex("\\s+"), " ").trim()
        if (collapsed.length <= max) return collapsed
        return collapsed.take(max) + "…"
    }
}

// MARK: - Step-list state transitions (pure reducers)

/** Replace the step with [step] by id, or append it if absent; preserves order. */
fun upsertToolStep(steps: List<AgentToolStep>, step: AgentToolStep): List<AgentToolStep> {
    val idx = steps.indexOfFirst { it.id == step.id }
    if (idx < 0) return steps + step
    val out = steps.toMutableList()
    out[idx] = step
    return out
}

/**
 * Transition every still-running step to [phase] (cancelled/failed) and
 * re-resolve its semantic copy. Terminal steps are left untouched. Used by
 * stop() / cancellation / unexpected-throw paths so no spinner is left forever.
 */
fun finalizeRunningToolSteps(
    steps: List<AgentToolStep>,
    phase: AgentToolStepPhase,
    isChinese: Boolean,
    activeIslandId: String?,
    activeIslandName: String?,
    errorMessage: String? = null,
): List<AgentToolStep> = steps.map { step ->
    if (step.phase != AgentToolStepPhase.RUNNING) {
        step
    } else {
        AgentToolSemantics.toStep(
            id = step.id,
            snapshot = AgentToolSemanticSnapshot(
                toolName = step.toolName,
                phase = phase,
                isChinese = isChinese,
                argsJson = step.argsJson,
                resultJson = step.resultJson,
                activeIslandId = activeIslandId,
                activeIslandName = activeIslandName,
                errorCode = step.errorCode,
                errorMessage = errorMessage ?: step.errorMessage,
            ),
        )
    }
}

// MARK: - Snapshot context (JSON reading)

private class Context(
    val snapshot: AgentToolSemanticSnapshot,
    val isEn: Boolean,
) {
    val phase: AgentToolStepPhase get() = snapshot.phase
    val routedFromOtherIsland: Boolean get() = snapshot.routedFromOtherIsland

    private val args: JSONObject = parse(snapshot.argsJson)
    private val result: JSONObject = parse(snapshot.resultJson)

    private fun parse(json: String?): JSONObject {
        if (json.isNullOrBlank()) return JSONObject()
        return runCatching { JSONObject(json) }.getOrDefault(JSONObject())
    }

    fun stringArg(key: String): String? =
        args.optString(key).trim().takeIf { it.isNotEmpty() && it != "null" }

    fun stringResult(key: String): String? =
        result.optString(key).trim().takeIf { it.isNotEmpty() && it != "null" }

    fun islandName(): String? {
        stringResult("island_name")?.let { return it }
        stringResult("islandName")?.let { return it }
        val id = stringArg("island_id") ?: stringArg("target_island_id")
        if (id != null && id == snapshot.activeIslandId) {
            snapshot.activeIslandName?.takeIf { it.isNotBlank() }?.let { return it }
        }
        if (id == null) {
            snapshot.activeIslandName?.takeIf { it.isNotBlank() }?.let { return it }
        }
        return null
    }

    fun entityId(): String? = stringArg("entity")

    fun entityName(): String? {
        val id = entityId() ?: return null
        AgentToolSemantics.entityVocabulary[id]?.let { (zh, en) -> return if (isEn) en else zh }
        if (isEn) return AgentToolSemantics.humanizeEntity(id, isChinese = false)
        return null
    }

    fun title(): String? {
        val max = if (isEn) 40 else 24
        stringArg("title")?.let { return AgentToolSemantics.truncate(it, max) }
        stringArg("summary")?.let { return AgentToolSemantics.truncate(it, max) }
        stringArg("content")?.let { return AgentToolSemantics.truncate(it, max) }
        return null
    }

    fun topic(): String? {
        val t = stringArg("topic") ?: return null
        return AgentToolSemantics.truncate(t, if (isEn) 40 else 24)
    }

    fun resultCount(): Int? {
        listOf("count", "total", "item_count", "record_count").forEach { key ->
            when (val v = result.opt(key)) {
                is Number -> return v.toInt()
            }
        }
        listOf("records", "items", "islands", "todos", "memories", "revisions", "entries", "results")
            .forEach { key ->
                val arr: JSONArray? = result.optJSONArray(key)
                if (arr != null) return arr.length()
            }
        return null
    }

    fun resolvedErrorMessage(): String? {
        snapshot.errorMessage?.trim()?.takeIf { it.isNotEmpty() }?.let {
            return AgentToolSemantics.truncate(it, 300)
        }
        stringResult("error")?.let { return AgentToolSemantics.truncate(it, 300) }
        if (phase == AgentToolStepPhase.FAILED) {
            stringResult("message")?.let { return AgentToolSemantics.truncate(it, 300) }
        }
        return null
    }

    fun paramsDetail(): String? {
        val parts = mutableListOf<String>()
        val islandId = stringArg("island_id") ?: stringArg("target_island_id")
        if (islandId != null) {
            parts.add(if (isEn) "island: $islandId" else "小岛 ID：$islandId")
        }
        entityId()?.let { entity ->
            parts.add(if (isEn) "entity: $entity" else "实体：$entity")
        }
        stringArg("metric")?.takeIf { it.isNotEmpty() }?.let { metric ->
            parts.add(if (isEn) "metric: $metric" else "指标：$metric")
        }
        stringArg("field")?.takeIf { it.isNotEmpty() }?.let { field ->
            parts.add(if (isEn) "field: $field" else "字段：$field")
        }
        stringArg("query")?.takeIf { it.isNotEmpty() }?.let { query ->
            parts.add(if (isEn) "query: ${AgentToolSemantics.truncate(query, 80)}"
            else "关键词：${AgentToolSemantics.truncate(query, 80)}")
        }
        when (val limit = args.opt("limit")) {
            is Number -> parts.add(if (isEn) "limit: ${limit.toInt()}" else "上限：${limit.toInt()}")
        }
        return parts.takeIf { it.isNotEmpty() }?.joinToString("  ·  ")
    }

    /** Picks the phase-specific string from a run/ok/fail/cancel set. */
    fun phaseCopy(run: String, ok: String, fail: String, cancel: String): String = when (phase) {
        AgentToolStepPhase.RUNNING -> run
        AgentToolStepPhase.SUCCEEDED -> ok
        AgentToolStepPhase.FAILED -> fail
        AgentToolStepPhase.CANCELLED -> cancel
    }
}
