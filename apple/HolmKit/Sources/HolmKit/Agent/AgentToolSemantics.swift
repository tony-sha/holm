import Foundation

// MARK: - Agent Tool Semantics (User-Readable Progress Copy)
//
// Single deterministic source of truth for what each agent tool is doing / has
// just done. The mapping covers the complete callable tool universe: the 27
// tools in `crates/holm-agent-bridge/src/agent_tools.rs` (`AGENT_TOOL_CATALOG`)
// plus the client-side `web_search` tool.
//
// The mapper is pure: it only reads JSON argument/result snapshots and never
// touches the engine, so the full table is unit-testable in both locales and
// for every lifecycle phase. Unknown tools fall back to safe generic copy.

/// Lifecycle phase of a single tool step. Drives icon / color / VoiceOver state.
public enum AgentToolStepPhase: String, Sendable, Equatable {
    case running
    case succeeded
    case failed
    case cancelled
}

/// Immutable input for semantic copy resolution.
public struct AgentToolSemanticSnapshot: Sendable, Equatable {
    public var toolName: String
    public var phase: AgentToolStepPhase
    public var locale: String
    /// Raw tool-call arguments JSON (`AgentToolCall.argsJson`).
    public var argsJson: String?
    /// Raw tool result payload JSON (`AgentToolOutputModel.payloadJson`).
    public var resultJson: String?
    public var activeIslandId: String?
    public var activeIslandName: String?
    public var errorCode: String?
    public var errorMessage: String?
    public var routedFromOtherIsland: Bool

    public init(
        toolName: String,
        phase: AgentToolStepPhase,
        locale: String = "zh-Hans",
        argsJson: String? = nil,
        resultJson: String? = nil,
        activeIslandId: String? = nil,
        activeIslandName: String? = nil,
        errorCode: String? = nil,
        errorMessage: String? = nil,
        routedFromOtherIsland: Bool = false
    ) {
        self.toolName = toolName
        self.phase = phase
        self.locale = locale
        self.argsJson = argsJson
        self.resultJson = resultJson
        self.activeIslandId = activeIslandId
        self.activeIslandName = activeIslandName
        self.errorCode = errorCode
        self.errorMessage = errorMessage
        self.routedFromOtherIsland = routedFromOtherIsland
    }
}

/// Resolved, ready-to-render semantic copy for one tool step.
public struct AgentToolSemanticCopy: Sendable, Equatable {
    /// Primary one-line human description for the current phase. Never a bare tool name.
    public var main: String
    /// Optional humanized parameter summary for the expandable detail area.
    public var paramsDetail: String?
    /// Preserved underlying error text (must never be dropped from the UI).
    public var errorMessage: String?
    /// Full VoiceOver label including state and error.
    public var accessibilityLabel: String

    public init(
        main: String,
        paramsDetail: String? = nil,
        errorMessage: String? = nil,
        accessibilityLabel: String? = nil
    ) {
        self.main = main
        self.paramsDetail = paramsDetail
        self.errorMessage = errorMessage
        self.accessibilityLabel = accessibilityLabel ?? main
    }
}

public enum AgentToolSemantics {
    /// The 27 Rust-catalog tool names, in catalog order.
    public static let catalogToolNames: [String] = [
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
    ]

    /// Every tool the agent may actually invoke: Rust catalog + client web search.
    public static let allToolNames: [String] = catalogToolNames + ["web_search"]

    /// Known bundled entity ids with user-facing labels (seeds + common English keys).
    /// Unknown ids are humanized rather than leaked raw where possible.
    public static let entityVocabulary: [String: (zh: String, en: String)] = [
        "transaction": ("收支流水", "transactions"),
        "entry": ("咖啡因记录", "caffeine entries"),
        "decision_entry": ("选择记录", "decisions"),
        "checkins": ("习惯打卡", "check-ins"),
        "experiment_log": ("实验日志", "experiments"),
        "object_item": ("器物陈列", "objects"),
        "care_log": ("保养记录", "care logs"),
        "rule_check": ("试行打卡", "rule checks"),
        "manual_chapter": ("说明书章节", "manual chapters"),
        "memory_candidate": ("偏好记忆", "memory candidates"),
        "handoff_task": ("交接事项", "handoff tasks"),
        "preference_note": ("偏好记录", "preference notes"),
    ]

    // MARK: - Entry Point

    public static func copy(for snapshot: AgentToolSemanticSnapshot) -> AgentToolSemanticCopy {
        let isEn = snapshot.locale.lowercased().hasPrefix("en")
        // Legacy/dead catalog name alias → current canonical tool.
        let normalizedName = snapshot.toolName == "pin_mini_widget"
            ? "prepare_pin_mini_widget"
            : snapshot.toolName
        var normalized = snapshot
        normalized.toolName = normalizedName
        let ctx = Context(snapshot: normalized, isEn: isEn)

        // Amount clarification is a question to the user, not a hard failure.
        if snapshot.phase == .failed,
           snapshot.errorCode == "AMOUNT_NOT_PROVIDED_IN_USER_INPUT"
            || snapshot.errorCode == "INVALID_AMOUNT" {
            let main = AgentStatusCopy.confirmingAmountLabel(locale: snapshot.locale)
            return makeCopy(main: main, ctx: ctx, phase: .failed, accessibilityState: isEn ? "needs confirmation" : "待确认")
        }

        let main: String
        switch normalized.toolName {
        // MARK: Memory
        case "list_memories":
            main = ctx.phaseCopy(
                run: isEn ? "Checking saved preferences…" : "正在查看已保存的偏好…",
                ok: isEn ? "Reviewed saved preferences" : "已查看偏好习惯",
                fail: isEn ? "Couldn't check saved preferences" : "查看偏好习惯失败",
                cancel: isEn ? "Cancelled checking preferences" : "已取消查看偏好"
            )
        case "save_memory":
            main = ctx.phaseCopy(
                run: isEn ? "Remembering this preference…" : "正在记住这个偏好…",
                ok: isEn ? "Preference saved" : "已记住这个偏好",
                fail: isEn ? "Couldn't save this preference" : "没能记住这个偏好",
                cancel: isEn ? "Cancelled saving preference" : "已取消记住偏好"
            )
        case "forget_memory":
            main = ctx.phaseCopy(
                run: isEn ? "Removing that preference…" : "正在移除这条偏好…",
                ok: isEn ? "Preference removed" : "已移除这条偏好",
                fail: isEn ? "Couldn't remove that preference" : "没能移除这条偏好",
                cancel: isEn ? "Cancelled removing preference" : "已取消移除偏好"
            )

        // MARK: Todos / reminders
        case "list_todos":
            if let n = ctx.resultCount, n > 0 {
                main = ctx.phaseCopy(
                    run: isEn ? "Checking your to-do list…" : "正在查看待办清单…",
                    ok: isEn ? "Reviewed \(n) to-do\(n == 1 ? "" : "s")" : "已查看 \(n) 条待办",
                    fail: isEn ? "Couldn't check the to-do list" : "查看待办清单失败",
                    cancel: isEn ? "Cancelled checking to-dos" : "已取消查看待办"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Checking your to-do list…" : "正在查看待办清单…",
                    ok: isEn ? "Reviewed your to-do list" : "已查看待办清单",
                    fail: isEn ? "Couldn't check the to-do list" : "查看待办清单失败",
                    cancel: isEn ? "Cancelled checking to-dos" : "已取消查看待办"
                )
            }
        case "create_todo":
            if let title = ctx.title {
                main = ctx.phaseCopy(
                    run: isEn ? "Adding to-do \"\(title)\"…" : "正在添加待办「\(title)」…",
                    ok: isEn ? "Added to-do \"\(title)\"" : "已添加待办「\(title)」",
                    fail: isEn ? "Couldn't add to-do \"\(title)\"" : "没能添加待办「\(title)」",
                    cancel: isEn ? "Cancelled adding to-do" : "已取消添加待办"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Adding a to-do item…" : "正在添加这条待办…",
                    ok: isEn ? "To-do added" : "已记下这条待办",
                    fail: isEn ? "Couldn't add the to-do" : "没能添加这条待办",
                    cancel: isEn ? "Cancelled adding to-do" : "已取消添加待办"
                )
            }
        case "complete_todo":
            main = ctx.phaseCopy(
                run: isEn ? "Checking off that to-do…" : "正在完成这条待办…",
                ok: isEn ? "To-do completed" : "已完成这条待办",
                fail: isEn ? "Couldn't complete that to-do" : "没能完成这条待办",
                cancel: isEn ? "Cancelled completing to-do" : "已取消完成待办"
            )
        case "schedule_reminder":
            if let title = ctx.title {
                main = ctx.phaseCopy(
                    run: isEn ? "Setting reminder \"\(title)\"…" : "正在设置提醒「\(title)」…",
                    ok: isEn ? "Reminder set for \"\(title)\"" : "已设好提醒「\(title)」",
                    fail: isEn ? "Couldn't set reminder \"\(title)\"" : "没能设置提醒「\(title)」",
                    cancel: isEn ? "Cancelled setting reminder" : "已取消设置提醒"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Setting up a reminder…" : "正在设定提醒…",
                    ok: isEn ? "Reminder set" : "已设好提醒",
                    fail: isEn ? "Couldn't set the reminder" : "没能设好提醒",
                    cancel: isEn ? "Cancelled setting reminder" : "已取消设置提醒"
                )
            }

        // MARK: Islands / schema
        case "list_islands":
            if let n = ctx.resultCount, n > 0 {
                main = ctx.phaseCopy(
                    run: isEn ? "Looking through your islands…" : "正在查看你的小岛…",
                    ok: isEn ? "Found \(n) island\(n == 1 ? "" : "s")" : "已查看 \(n) 个小岛",
                    fail: isEn ? "Couldn't list your islands" : "查看小岛列表失败",
                    cancel: isEn ? "Cancelled listing islands" : "已取消查看小岛"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Looking through your islands…" : "正在查看你的小岛…",
                    ok: isEn ? "Reviewed your islands" : "已查看小岛列表",
                    fail: isEn ? "Couldn't list your islands" : "查看小岛列表失败",
                    cancel: isEn ? "Cancelled listing islands" : "已取消查看小岛"
                )
            }
        case "get_island_schema":
            if let island = ctx.islandName {
                main = ctx.phaseCopy(
                    run: isEn ? "Checking the structure of \"\(island)\"…" : "正在查看「\(island)」的结构…",
                    ok: isEn ? "Checked the structure of \"\(island)\"" : "已查看「\(island)」的结构",
                    fail: isEn ? "Couldn't check \"\(island)\"'s structure" : "查看「\(island)」结构失败",
                    cancel: isEn ? "Cancelled checking \"\(island)\"'s structure" : "已取消查看「\(island)」结构"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Checking this island's structure…" : "正在查看小岛结构…",
                    ok: isEn ? "Checked the island structure" : "已查看小岛结构",
                    fail: isEn ? "Couldn't check the island structure" : "查看小岛结构失败",
                    cancel: isEn ? "Cancelled checking the structure" : "已取消查看小岛结构"
                )
            }

        // MARK: Records / analysis
        case "query_records":
            main = queryRecordsCopy(ctx: ctx, isEn: isEn)
        case "aggregate_records":
            if let island = ctx.islandName {
                main = ctx.phaseCopy(
                    run: isEn ? "Calculating the summary for \"\(island)\"…" : "正在计算「\(island)」的汇总…",
                    ok: isEn ? "Calculated the summary for \"\(island)\"" : "已算出「\(island)」的汇总",
                    fail: isEn ? "Couldn't calculate the summary for \"\(island)\"" : "计算「\(island)」汇总失败",
                    cancel: isEn ? "Cancelled the summary calculation" : "已取消计算汇总"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Calculating your summary…" : "正在计算汇总…",
                    ok: isEn ? "Calculated the summary" : "已计算出汇总结果",
                    fail: isEn ? "Couldn't calculate the summary" : "计算汇总失败",
                    cancel: isEn ? "Cancelled the summary calculation" : "已取消计算汇总"
                )
            }
        case "prepare_pin_mini_widget":
            if let island = ctx.islandName {
                main = ctx.phaseCopy(
                    run: isEn ? "Preparing a home-card preview for \"\(island)\"…" : "正在准备「\(island)」的首页卡片预览…",
                    ok: isEn ? "Home-card preview ready for \"\(island)\"" : "已准备好「\(island)」的首页卡片预览",
                    fail: isEn ? "Couldn't prepare the home-card preview" : "准备首页卡片预览失败",
                    cancel: isEn ? "Cancelled the home-card preview" : "已取消准备卡片预览"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Preparing a home-card preview…" : "正在准备首页卡片预览…",
                    ok: isEn ? "Home-card preview ready" : "已准备好首页卡片预览",
                    fail: isEn ? "Couldn't prepare the home-card preview" : "准备首页卡片预览失败",
                    cancel: isEn ? "Cancelled the home-card preview" : "已取消准备卡片预览"
                )
            }
        case "get_recent_activity":
            main = ctx.phaseCopy(
                run: isEn ? "Reviewing recent activity…" : "正在查看最近动态…",
                ok: isEn ? "Reviewed recent activity" : "已查看最近动态",
                fail: isEn ? "Couldn't load recent activity" : "查看最近动态失败",
                cancel: isEn ? "Cancelled reviewing activity" : "已取消查看最近动态"
            )
        case "add_record":
            main = addRecordCopy(ctx: ctx, isEn: isEn)
        case "update_record":
            main = ctx.phaseCopy(
                run: isEn ? "Updating that record…" : "正在修改这条记录…",
                ok: isEn ? "Record updated" : "已更新这条记录",
                fail: isEn ? "Couldn't update the record" : "修改记录失败",
                cancel: isEn ? "Cancelled updating the record" : "已取消修改记录"
            )
        case "delete_record":
            main = ctx.phaseCopy(
                run: isEn ? "Removing that record…" : "正在删除这条记录…",
                ok: isEn ? "Record removed" : "已删除这条记录",
                fail: isEn ? "Couldn't remove the record" : "删除记录失败",
                cancel: isEn ? "Cancelled removing the record" : "已取消删除记录"
            )
        case "propose_batch_mutation":
            main = ctx.phaseCopy(
                run: isEn ? "Preparing a batch-change review list…" : "正在整理批量改动清单…",
                ok: isEn ? "Batch changes ready for your review" : "已整理好批量改动清单，等你确认",
                fail: isEn ? "Couldn't prepare the batch changes" : "整理批量改动清单失败",
                cancel: isEn ? "Cancelled the batch changes" : "已取消批量改动"
            )
        case "export_html":
            if let island = ctx.islandName {
                main = ctx.phaseCopy(
                    run: isEn ? "Preparing a webpage export for \"\(island)\"…" : "正在导出「\(island)」的网页…",
                    ok: isEn ? "Webpage export ready for \"\(island)\"" : "已生成「\(island)」的网页导出",
                    fail: isEn ? "Couldn't export the webpage" : "网页导出失败",
                    cancel: isEn ? "Cancelled the webpage export" : "已取消网页导出"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Preparing a webpage export…" : "正在准备网页导出…",
                    ok: isEn ? "Webpage export ready" : "已生成网页导出",
                    fail: isEn ? "Couldn't export the webpage" : "网页导出失败",
                    cancel: isEn ? "Cancelled the webpage export" : "已取消网页导出"
                )
            }
        case "sync_markdown":
            main = ctx.phaseCopy(
                run: isEn ? "Preparing Markdown sync…" : "正在同步 Markdown 笔记…",
                ok: isEn ? "Markdown sync ready" : "Markdown 同步已准备好",
                fail: isEn ? "Markdown sync failed" : "Markdown 同步失败",
                cancel: isEn ? "Cancelled Markdown sync" : "已取消 Markdown 同步"
            )

        // MARK: Style / layout / preview / revisions
        case "set_theme":
            main = previewCopy(ctx: ctx, isEn: isEn, action: isEn ? "theme" : "主题")
        case "apply_layout_tweak":
            main = ctx.phaseCopy(
                run: isEn ? "Adjusting the layout and building a preview…" : "正在调整布局并生成预览…",
                ok: isEn ? "Layout preview ready" : "已生成布局修改预览",
                fail: isEn ? "Couldn't apply the layout tweak" : "调整布局失败",
                cancel: isEn ? "Cancelled the layout tweak" : "已取消布局调整"
            )
        case "get_ir_guide":
            if let topic = ctx.topic {
                main = ctx.phaseCopy(
                    run: isEn ? "Looking up the design guide for \"\(topic)\"…" : "正在查看「\(topic)」的样式指南…",
                    ok: isEn ? "Found the design guide for \"\(topic)\"" : "已查看「\(topic)」的样式指南",
                    fail: isEn ? "Couldn't load the design guide" : "查看样式指南失败",
                    cancel: isEn ? "Cancelled reading the guide" : "已取消查看指南"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Checking available styles and layouts…" : "正在查看样式与布局指南…",
                    ok: isEn ? "Reviewed the design options" : "已查看可用的样式与布局",
                    fail: isEn ? "Couldn't load the design guide" : "查看样式指南失败",
                    cancel: isEn ? "Cancelled reading the guide" : "已取消查看指南"
                )
            }
        case "patch_island":
            main = previewCopy(ctx: ctx, isEn: isEn, action: isEn ? "changes" : "修改")
        case "create_island":
            if let title = ctx.title {
                main = ctx.phaseCopy(
                    run: isEn ? "Creating \"\(title)\" and building a preview…" : "正在创建「\(title)」并生成预览…",
                    ok: isEn ? "\"\(title)\" created with a preview" : "已创建「\(title)」并生成预览",
                    fail: isEn ? "Couldn't create \"\(title)\"" : "创建「\(title)」失败",
                    cancel: isEn ? "Cancelled creating the island" : "已取消创建小岛"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Creating the island and building a preview…" : "正在创建小岛并生成预览…",
                    ok: isEn ? "Island created with a preview" : "已创建小岛并生成预览",
                    fail: isEn ? "Couldn't create the island" : "创建小岛失败",
                    cancel: isEn ? "Cancelled creating the island" : "已取消创建小岛"
                )
            }
        case "dry_run_preview":
            main = ctx.phaseCopy(
                run: isEn ? "Safely checking the changes…" : "正在安全核对改动…",
                ok: isEn ? "Change check complete" : "改动核对完成",
                fail: isEn ? "Change check found a problem" : "改动核对未通过",
                cancel: isEn ? "Cancelled the change check" : "已取消改动核对"
            )
        case "list_revisions":
            if let island = ctx.islandName {
                main = ctx.phaseCopy(
                    run: isEn ? "Looking through past versions of \"\(island)\"…" : "正在查看「\(island)」的历史版本…",
                    ok: isEn ? "Reviewed past versions of \"\(island)\"" : "已查看「\(island)」的历史版本",
                    fail: isEn ? "Couldn't load past versions" : "查看历史版本失败",
                    cancel: isEn ? "Cancelled reviewing versions" : "已取消查看历史版本"
                )
            } else {
                main = ctx.phaseCopy(
                    run: isEn ? "Looking through past versions…" : "正在查看历史版本…",
                    ok: isEn ? "Reviewed past versions" : "已查看历史版本",
                    fail: isEn ? "Couldn't load past versions" : "查看历史版本失败",
                    cancel: isEn ? "Cancelled reviewing versions" : "已取消查看历史版本"
                )
            }
        case "preview_rollback":
            main = ctx.phaseCopy(
                run: isEn ? "Previewing that earlier version…" : "正在预览历史版本…",
                ok: isEn ? "Rollback preview ready" : "已生成历史版本预览",
                fail: isEn ? "Couldn't preview that version" : "预览历史版本失败",
                cancel: isEn ? "Cancelled the rollback preview" : "已取消版本预览"
            )

        // MARK: Client-side web search
        case "web_search":
            main = webSearchCopy(ctx: ctx, isEn: isEn)

        // MARK: Unknown / future tools — safe semantic fallback, never a raw name as primary.
        default:
            main = ctx.phaseCopy(
                run: isEn ? "Working on it…" : "正在处理…",
                ok: isEn ? "Done" : "已完成",
                fail: isEn ? "That step didn't finish" : "这一步没有完成",
                cancel: isEn ? "Step cancelled" : "这一步已取消"
            )
        }

        return makeCopy(main: main, ctx: ctx, phase: snapshot.phase, accessibilityState: nil)
    }

    // MARK: - Tool-specific builders

    private static func queryRecordsCopy(ctx: Context, isEn: Bool) -> String {
        let island = ctx.islandName
        let entity = ctx.entityName
        let count = ctx.resultCount
        switch ctx.phase {
        case .running:
            if let island, let entity {
                return isEn
                    ? "Looking through \(entity) in \"\(island)\"…"
                    : "正在查看「\(island)」的\(entity)…"
            }
            if let island {
                return isEn ? "Looking through records in \"\(island)\"…" : "正在查看「\(island)」的记录…"
            }
            if let entity {
                return isEn ? "Looking through \(entity)…" : "正在查看\(entity)…"
            }
            return isEn ? "Looking through recent records…" : "正在查看最近记录…"
        case .succeeded:
            let countSuffix: String
            if let count, count > 0 {
                countSuffix = isEn ? " (\(count))" : "（\(count) 条）"
            } else {
                countSuffix = ""
            }
            if let island, let entity {
                return isEn
                    ? "Reviewed \(entity) in \"\(island)\"\(countSuffix)"
                    : "已查看「\(island)」的\(entity)\(countSuffix)"
            }
            if let island {
                return isEn
                    ? "Reviewed records in \"\(island)\"\(countSuffix)"
                    : "已查看「\(island)」的记录\(countSuffix)"
            }
            if let entity {
                return isEn ? "Reviewed \(entity)\(countSuffix)" : "已查看\(entity)\(countSuffix)"
            }
            return isEn ? "Reviewed recent records\(countSuffix)" : "已查看最近记录\(countSuffix)"
        case .failed:
            return isEn ? "Couldn't look through the records" : "查看记录失败"
        case .cancelled:
            return isEn ? "Cancelled looking through records" : "已取消查看记录"
        }
    }

    private static func addRecordCopy(ctx: Context, isEn: Bool) -> String {
        if ctx.phase == .succeeded && ctx.routedFromOtherIsland {
            return isEn ? "Saved to the matching island" : "已归入对应小岛"
        }
        let island = ctx.islandName
        let entity = ctx.entityName
        switch ctx.phase {
        case .running:
            if let island, let entity {
                return isEn ? "Saving a \(entity) to \"\(island)\"…" : "正在为「\(island)」记下一条\(entity)…"
            }
            if let island {
                return isEn ? "Saving a record to \"\(island)\"…" : "正在记录到「\(island)」…"
            }
            return isEn ? "Saving a new record…" : "正在为你记下这条记录…"
        case .succeeded:
            if ctx.routedFromOtherIsland {
                return isEn ? "Saved to the matching island" : "已归入对应小岛"
            }
            if let island, let entity {
                return isEn ? "Saved a \(entity) to \"\(island)\"" : "已在「\(island)」记下一条\(entity)"
            }
            if let island {
                return isEn ? "Saved 1 record to \"\(island)\"" : "已记到「\(island)」 1 条记录"
            }
            return isEn ? "Saved 1 record" : "已为你记下 1 条记录"
        case .failed:
            return isEn ? "Couldn't save the record" : "记录保存失败"
        case .cancelled:
            return isEn ? "Cancelled saving the record" : "已取消记录"
        }
    }

    private static func previewCopy(ctx: Context, isEn: Bool, action: String) -> String {
        switch ctx.phase {
        case .running:
            if let island = ctx.islandName {
                return isEn ? "Building a \(action) preview for \"\(island)\"…" : "正在生成「\(island)」的修改预览…"
            }
            return isEn ? "Building a live preview…" : "正在生成修改预览…"
        case .succeeded:
            if let island = ctx.islandName {
                return isEn ? "Preview ready for \"\(island)\"" : "已生成「\(island)」的修改预览"
            }
            return isEn ? "Preview ready" : "已生成修改预览"
        case .failed:
            return isEn ? "Couldn't build the preview" : "生成修改预览失败"
        case .cancelled:
            return isEn ? "Cancelled the preview" : "已取消生成预览"
        }
    }

    private static func webSearchCopy(ctx: Context, isEn: Bool) -> String {
        let rawQuery = ctx.stringArg("query")
        let query = rawQuery.map { AgentWebSearchSanitizer.sanitize($0) }
        let cleanQuery = query?.trimmingCharacters(in: .whitespacesAndNewlines)
        let shortQuery = cleanQuery?.isEmpty == false ? truncate(cleanQuery!, max: 28) : nil
        switch ctx.phase {
        case .running:
            if let shortQuery {
                return isEn ? "Searching the web for \"\(shortQuery)\"…" : "正在联网搜索「\(shortQuery)」…"
            }
            return isEn ? "Searching the web…" : "正在联网查一下…"
        case .succeeded:
            if let shortQuery {
                return isEn ? "Found reference info for \"\(shortQuery)\"" : "已查到「\(shortQuery)」的参考资料"
            }
            return isEn ? "Found reference info" : "已查到参考资料"
        case .failed:
            return isEn ? "Web search failed" : "联网搜索失败"
        case .cancelled:
            return isEn ? "Cancelled the web search" : "已取消联网搜索"
        }
    }

    // MARK: - Detail / accessibility assembly

    private static func makeCopy(main: String, ctx: Context, phase: AgentToolStepPhase, accessibilityState: String?) -> AgentToolSemanticCopy {
        let params = ctx.paramsDetail()
        let error = ctx.resolvedErrorMessage()
        let stateText: String
        if let accessibilityState {
            stateText = accessibilityState
        } else {
            stateText = switch phase {
            case .running: ctx.isEn ? "in progress" : "进行中"
            case .succeeded: ctx.isEn ? "completed" : "已完成"
            case .failed: ctx.isEn ? "failed" : "失败"
            case .cancelled: ctx.isEn ? "cancelled" : "已取消"
            }
        }
        var accessibility = "\(stateText). \(main)"
        if let error, !error.isEmpty {
            accessibility += ctx.isEn ? ". Error: \(error)" : "。错误：\(error)"
        }
        return AgentToolSemanticCopy(
            main: main,
            paramsDetail: params,
            errorMessage: error,
            accessibilityLabel: accessibility
        )
    }

    // MARK: - Object helpers

    /// Humanize an entity id using the vocabulary, then snake-case fallback.
    public static func humanizeEntity(_ id: String, isEn: Bool) -> String? {
        let trimmed = id.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if let known = entityVocabulary[trimmed] {
            return isEn ? known.en : known.zh
        }
        if isEn {
            let words = trimmed
                .replacingOccurrences(of: "_", with: " ")
                .replacingOccurrences(of: "-", with: " ")
            return words.capitalized
        }
        // Unknown Chinese entity ids cannot be translated safely; callers omit the object.
        return nil
    }

    static func truncate(_ text: String, max: Int) -> String {
        let collapsed = text.replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if collapsed.count <= max { return collapsed }
        return String(collapsed.prefix(max)) + "…"
    }
}

// MARK: - Snapshot Context (JSON reading)

private struct Context {
    let snapshot: AgentToolSemanticSnapshot
    let isEn: Bool
    let args: [String: Any]
    let result: [String: Any]

    init(snapshot: AgentToolSemanticSnapshot, isEn: Bool) {
        self.snapshot = snapshot
        self.isEn = isEn
        self.args = Context.parse(snapshot.argsJson) ?? [:]
        self.result = Context.parse(snapshot.resultJson) ?? [:]
    }

    private static func parse(_ json: String?) -> [String: Any]? {
        guard let json, let data = json.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return nil }
        return obj
    }

    var phase: AgentToolStepPhase { snapshot.phase }
    var routedFromOtherIsland: Bool { snapshot.routedFromOtherIsland }

    func stringArg(_ key: String) -> String? {
        (args[key] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    func stringResult(_ key: String) -> String? {
        (result[key] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    var islandName: String? {
        if let name = stringResult("island_name"), !name.isEmpty { return name }
        if let name = stringResult("islandName"), !name.isEmpty { return name }
        let id = stringArg("island_id") ?? stringArg("target_island_id")
        if let id, let activeId = snapshot.activeIslandId, id == activeId,
           let active = snapshot.activeIslandName, !active.isEmpty {
            return active
        }
        // No explicit island id in args (or no active id to compare): the active
        // island name is still the best object, e.g. the StatusCopy facade path.
        if id == nil, let active = snapshot.activeIslandName, !active.isEmpty {
            return active
        }
        return nil
    }

    var entityId: String? { stringArg("entity") }

    var entityName: String? {
        guard let id = entityId else { return nil }
        if let known = AgentToolSemantics.entityVocabulary[id] {
            return isEn ? known.en : known.zh
        }
        if isEn {
            return AgentToolSemantics.humanizeEntity(id, isEn: true)
        }
        return nil
    }

    var title: String? {
        if let t = stringArg("title"), !t.isEmpty { return AgentToolSemantics.truncate(t, max: isEn ? 40 : 24) }
        if let s = stringArg("summary"), !s.isEmpty { return AgentToolSemantics.truncate(s, max: isEn ? 40 : 24) }
        if let c = stringArg("content"), !c.isEmpty { return AgentToolSemantics.truncate(c, max: isEn ? 40 : 24) }
        return nil
    }

    var topic: String? {
        guard let t = stringArg("topic"), !t.isEmpty else { return nil }
        return AgentToolSemantics.truncate(t, max: isEn ? 40 : 24)
    }

    var resultCount: Int? {
        if let n = result["count"] as? Int { return n }
        if let n = result["total"] as? Int { return n }
        if let n = result["item_count"] as? Int { return n }
        if let n = result["record_count"] as? Int { return n }
        for key in ["records", "items", "islands", "todos", "memories", "revisions", "entries", "results"] {
            if let arr = result[key] as? [Any] { return arr.count }
        }
        return nil
    }

    func resolvedErrorMessage() -> String? {
        if let explicit = snapshot.errorMessage?.trimmingCharacters(in: .whitespacesAndNewlines),
           !explicit.isEmpty {
            return AgentToolSemantics.truncate(explicit, max: 300)
        }
        if let err = stringResult("error"), !err.isEmpty {
            return AgentToolSemantics.truncate(err, max: 300)
        }
        if let msg = stringResult("message"), !msg.isEmpty, snapshot.phase == .failed {
            return AgentToolSemantics.truncate(msg, max: 300)
        }
        return nil
    }

    func paramsDetail() -> String? {
        var parts: [String] = []
        if let islandId = stringArg("island_id") ?? stringArg("target_island_id") {
            parts.append(isEn ? "island: \(islandId)" : "小岛 ID：\(islandId)")
        }
        if let entity = entityId {
            parts.append(isEn ? "entity: \(entity)" : "实体：\(entity)")
        }
        if let metric = stringArg("metric"), !metric.isEmpty {
            parts.append(isEn ? "metric: \(metric)" : "指标：\(metric)")
        }
        if let field = stringArg("field"), !field.isEmpty {
            parts.append(isEn ? "field: \(field)" : "字段：\(field)")
        }
        if let query = stringArg("query"), !query.isEmpty {
            parts.append(isEn ? "query: \(AgentToolSemantics.truncate(query, max: 80))"
                              : "关键词：\(AgentToolSemantics.truncate(query, max: 80))")
        }
        if let limit = args["limit"] as? Int {
            parts.append(isEn ? "limit: \(limit)" : "上限：\(limit)")
        }
        return parts.isEmpty ? nil : parts.joined(separator: "  ·  ")
    }

    /// Picks the phase-specific string from a run/ok/fail/cancel set.
    func phaseCopy(run: String, ok: String, fail: String, cancel: String) -> String {
        switch phase {
        case .running: return run
        case .succeeded: return ok
        case .failed: return fail
        case .cancelled: return cancel
        }
    }
}
