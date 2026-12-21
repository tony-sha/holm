//! Unified zero-network tool catalog, system prompt, compact JSON-protocol menu,
//! and synchronous tool dispatcher for HolmAgentCore (Design v3 §3).
//!
//! INVARIANTS:
//! - `holm-agent-bridge/Cargo.toml` stays untouched (ZERO `holm-html` dependency!).
//!   `export_html` and `sync_markdown` only build & validate confirmation proposals here;
//!   actual HTML compilation and safe root-contained disk writes live in `crates/holm-ffi/src/agent.rs`.
//! - `SHAPER_SYSTEM_PROMPT` stays untouched (`<= 1,385`).
//! - `AGENT_LOOP_SYSTEM_PROMPT <= 950` est tokens (target `<= 900`).
//! - `agent_tool_schemas_json(Full) <= 2,000` est tokens; `Core <= 1,000` est tokens.
//! - `render_compact_tools_menu(Full) <= 900` est tokens; `Core <= 550` est tokens.
//! - `save_memory` uses digit-free short letter hashes (`i:<8letters>:<12letters>` / `g:<12letters>`)
//!   so it stays <= 23 chars (`<< 64`) and can never trigger `contains_long_digit_sequence`.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use holm_expr::EvalClock;
use holm_ir::{IslandIr, PatchBundle, PatchOp};
use holm_runtime::agent_activity::{collect_recent_activity, redact_attachment_ids};
use holm_runtime::dry_run_preview::run_dry_run_preview;
use holm_runtime::evolution::{prepare_layout_tweak, LayoutTweakOp};
use holm_runtime::ir_entity_binding;
use holm_storage::{
    validate_memory_input, BatchMutationOp, BatchMutationUndoEntry, HolmStorage, MemoryCategory,
    RecordFilter,
};
use holm_validator::validate_candidate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::normalize::normalize_output;
use crate::theme_normalize::{normalize_theme_object, THEME_SELECTION_GUIDE};

/// Hard token cap for `AGENT_LOOP_SYSTEM_PROMPT` (Design v3 §3).
pub const AGENT_LOOP_PROMPT_TOKEN_LIMIT: usize = 950;
/// Hard token cap for the full tool schema JSON array (Design v3 P1-7).
pub const AGENT_TOOLS_SCHEMA_TOKEN_LIMIT: usize = 2_000;
/// Hard token cap for the compact `core` tool schema JSON array (< 8K context windows).
pub const CORE_TOOLS_SCHEMA_TOKEN_LIMIT: usize = 1_000;
/// Hard token cap for compact JSON-protocol menu (full).
pub const FULL_COMPACT_MENU_TOKEN_LIMIT: usize = 900;
/// Hard token cap for compact JSON-protocol menu (core).
pub const CORE_COMPACT_MENU_TOKEN_LIMIT: usize = 550;

/// Maximum records returned by `query_records`.
pub const DEFAULT_QUERY_RECORDS_LIMIT: usize = 30;
pub const MAX_QUERY_RECORDS_LIMIT: usize = 50;
/// Maximum serialized byte size of a `query_records` tool response.
pub const MAX_QUERY_RECORDS_BYTES: usize = 48 * 1024;
/// Maximum items in a single `propose_batch_mutation` call.
pub const MAX_BATCH_MUTATION_ITEMS: usize = 200;

/// Concise, zero-jargon system prompt for HolmAgentCore (`<= 950` est tokens).
pub const AGENT_LOOP_SYSTEM_PROMPT: &str = r#"你是 Holm 的本地智能助手，帮用户记录数据、查询统计、管理待办/提醒/偏好，以及调整小岛主题、布局与结构。

工作原则：
1. 语气自然亲切、简洁务实。禁止向用户提及工具名、JSON、IR、Arena、Token、Gate、Agent、Shaper 等内部术语。
2. 写单条记录、记忆、待办或提醒时可直接执行并简短回报；若明显属于另一个小岛，自动路由到对应小岛并说明。用户明确要求「记一个…/记录…/add…」且内容清楚时，直接选当前岛最匹配实体并补全合理默认值（如今日日期）调用 add_record 落库，勿为可选字段反复追问。
3. 换主题（set_theme）、调布局（apply_layout_tweak）、改结构（patch_island）、建新岛（create_island）或回滚（preview_rollback）一律只生成预览，等待用户点击应用。
4. 批量增改删（>=2 条）必须走 propose_batch_mutation 展示旧值→新值确认；export_html / sync_markdown 仅生成确认提案，不得臆造移动端绝对路径。
5. 遇到未知字段且用户未决定时，先提示用户选择「放备注」或「新增字段」。
6. 查询默认小批量返回，统计优先用 aggregate_records；修改前确保枚举与字段名对齐 get_island_schema。
7. 涉及时间/提醒时基于上下文中的本地时间与时区换算，拒绝过去时间。
8. 修改主题优先调用 set_theme，使用规范字段：style、accent、surface、typography、density、banner。
9. 若连续遇到相同错误，停止重试并用自然语言向用户说明卡点。"#;

/// Tool exposure profile based on model context window size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentToolProfile {
    Full,
    Core,
}

/// Side-effect classification for every registered tool (Design v3 §1.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentToolSideEffect {
    Read,
    WriteUndoable,
    SandboxPreview,
    BatchConfirm,
}

/// Per-invocation execution context passed from the host layer into Rust tool dispatch.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AgentToolContext {
    pub active_island_id: Option<String>,
    pub focused_node_id: Option<String>,
    pub focused_record_id: Option<String>,
    pub attached_image_ref: Option<String>,
    pub attachments_root: Option<PathBuf>,
    pub allowed_export_roots: Vec<PathBuf>,
    pub session_id: Option<String>,
    pub now_ms: i64,
    pub tz_offset_secs: i32,
    pub locale: String,
    pub run_mutation_count: u32,
    pub platform_uses_file_picker: bool,
}

/// Metadata entry describing one tool in the unified catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentToolMeta {
    pub name: &'static str,
    pub side_effect: AgentToolSideEffect,
    pub in_core: bool,
    pub compact_sig: &'static str,
}

/// Complete registry of the 26 HolmAgentCore tools (Design v3 §3.1–§3.4).
pub const AGENT_TOOL_CATALOG: &[AgentToolMeta] = &[
    // 3.1 Memory
    AgentToolMeta {
        name: "list_memories",
        side_effect: AgentToolSideEffect::Read,
        in_core: true,
        compact_sig: "list_memories(scope?,category?)",
    },
    AgentToolMeta {
        name: "save_memory",
        side_effect: AgentToolSideEffect::WriteUndoable,
        in_core: true,
        compact_sig: "save_memory(category,content,scope?)",
    },
    AgentToolMeta {
        name: "forget_memory",
        side_effect: AgentToolSideEffect::WriteUndoable,
        in_core: false,
        compact_sig: "forget_memory(memory_id)",
    },
    // 3.2 Todos & reminders
    AgentToolMeta {
        name: "list_todos",
        side_effect: AgentToolSideEffect::Read,
        in_core: true,
        compact_sig: "list_todos(status?,island_id?,limit?)",
    },
    AgentToolMeta {
        name: "create_todo",
        side_effect: AgentToolSideEffect::WriteUndoable,
        in_core: true,
        compact_sig: "create_todo(title,due_at?,island_id?,note?)",
    },
    AgentToolMeta {
        name: "complete_todo",
        side_effect: AgentToolSideEffect::WriteUndoable,
        in_core: false,
        compact_sig: "complete_todo(todo_id)",
    },
    AgentToolMeta {
        name: "schedule_reminder",
        side_effect: AgentToolSideEffect::WriteUndoable,
        in_core: false,
        compact_sig: "schedule_reminder(title,trigger_at,island_id?)",
    },
    // 3.3 Data, cross-island activity, batch, export & sync
    AgentToolMeta {
        name: "list_islands",
        side_effect: AgentToolSideEffect::Read,
        in_core: true,
        compact_sig: "list_islands()",
    },
    AgentToolMeta {
        name: "get_island_schema",
        side_effect: AgentToolSideEffect::Read,
        in_core: true,
        compact_sig: "get_island_schema(island_id)",
    },
    AgentToolMeta {
        name: "query_records",
        side_effect: AgentToolSideEffect::Read,
        in_core: true,
        compact_sig: "query_records(island_id,entity?,limit?)",
    },
    AgentToolMeta {
        name: "aggregate_records",
        side_effect: AgentToolSideEffect::Read,
        in_core: true,
        compact_sig: "aggregate_records(island_id,entity,metric,field?)",
    },
    AgentToolMeta {
        name: "get_recent_activity",
        side_effect: AgentToolSideEffect::Read,
        in_core: true,
        compact_sig: "get_recent_activity(days?,limit?,island_id?)",
    },
    AgentToolMeta {
        name: "add_record",
        side_effect: AgentToolSideEffect::WriteUndoable,
        in_core: true,
        compact_sig: "add_record(island_id,entity,fields,attach_pending_image?)",
    },
    AgentToolMeta {
        name: "update_record",
        side_effect: AgentToolSideEffect::WriteUndoable,
        in_core: false,
        compact_sig: "update_record(island_id,entity,record_id,fields)",
    },
    AgentToolMeta {
        name: "delete_record",
        side_effect: AgentToolSideEffect::WriteUndoable,
        in_core: false,
        compact_sig: "delete_record(island_id,entity,record_id)",
    },
    AgentToolMeta {
        name: "propose_batch_mutation",
        side_effect: AgentToolSideEffect::BatchConfirm,
        in_core: false,
        compact_sig: "propose_batch_mutation(summary,items)",
    },
    AgentToolMeta {
        name: "export_html",
        side_effect: AgentToolSideEffect::BatchConfirm,
        in_core: false,
        compact_sig: "export_html(island_id,mode?,locale?,output_path?)",
    },
    AgentToolMeta {
        name: "sync_markdown",
        side_effect: AgentToolSideEffect::BatchConfirm,
        in_core: false,
        compact_sig: "sync_markdown(island_id,entity?,folder_path?,direction,policy?)",
    },
    // 3.4 Style, layout, dry-run & rollback
    AgentToolMeta {
        name: "set_theme",
        side_effect: AgentToolSideEffect::SandboxPreview,
        in_core: true,
        compact_sig: "set_theme(island_id,style,accent?,surface?,typography?,density?,banner?)",
    },
    AgentToolMeta {
        name: "apply_layout_tweak",
        side_effect: AgentToolSideEffect::SandboxPreview,
        in_core: false,
        compact_sig: "apply_layout_tweak(island_id,op,view_id?,node_id?,...)",
    },
    AgentToolMeta {
        name: "get_ir_guide",
        side_effect: AgentToolSideEffect::Read,
        in_core: false,
        compact_sig: "get_ir_guide(topic)",
    },
    AgentToolMeta {
        name: "patch_island",
        side_effect: AgentToolSideEffect::SandboxPreview,
        in_core: false,
        compact_sig: "patch_island(island_id,ops,summary)",
    },
    AgentToolMeta {
        name: "create_island",
        side_effect: AgentToolSideEffect::SandboxPreview,
        in_core: false,
        compact_sig: "create_island(ir_json,summary)",
    },
    AgentToolMeta {
        name: "dry_run_preview",
        side_effect: AgentToolSideEffect::Read,
        in_core: true,
        compact_sig: "dry_run_preview(island_id?,candidate_ir_json?,ops?)",
    },
    AgentToolMeta {
        name: "list_revisions",
        side_effect: AgentToolSideEffect::Read,
        in_core: false,
        compact_sig: "list_revisions(island_id,limit?)",
    },
    AgentToolMeta {
        name: "preview_rollback",
        side_effect: AgentToolSideEffect::SandboxPreview,
        in_core: false,
        compact_sig: "preview_rollback(island_id,rev_id)",
    },
];

/// Looks up metadata for a registered tool by name.
#[must_use]
pub fn lookup_tool_meta(name: &str) -> Option<&'static AgentToolMeta> {
    AGENT_TOOL_CATALOG.iter().find(|t| t.name == name)
}

/// Builds a compact OpenAI-compatible `tools[]` JSON schema definition for the given profile.
/// Guaranteed to stay within `AGENT_TOOLS_SCHEMA_TOKEN_LIMIT` (2,000) for `Full` and
/// `CORE_TOOLS_SCHEMA_TOKEN_LIMIT` (1,000) for `Core`.
#[must_use]
pub fn agent_tool_schemas(profile: AgentToolProfile) -> Vec<Value> {
    let fn_def = |name: &str, desc: &str, props: Value, req: &[&str]| -> Value {
        json!({
            "type": "function",
            "function": {
                "name": name,
                "description": desc,
                "parameters": {
                    "type": "object",
                    "properties": props,
                    "required": req
                }
            }
        })
    };

    let all = vec![
        fn_def(
            "list_memories",
            "List prefs",
            json!({"scope":{"type":"string"},"category":{"type":"string"}}),
            &[],
        ),
        fn_def(
            "save_memory",
            "Save pref",
            json!({"category":{"type":"string"},"content":{"type":"string"},"scope":{"type":"string"}}),
            &["category", "content"],
        ),
        fn_def(
            "forget_memory",
            "Delete pref",
            json!({"memory_id":{"type":"string"}}),
            &["memory_id"],
        ),
        fn_def(
            "list_todos",
            "List todos",
            json!({"status":{"type":"string"},"island_id":{"type":"string"},"limit":{"type":"integer"}}),
            &[],
        ),
        fn_def(
            "create_todo",
            "Add todo",
            json!({"title":{"type":"string"},"due_at":{"type":"string"},"island_id":{"type":"string"},"note":{"type":"string"}}),
            &["title"],
        ),
        fn_def(
            "complete_todo",
            "Done todo",
            json!({"todo_id":{"type":"string"}}),
            &["todo_id"],
        ),
        fn_def(
            "schedule_reminder",
            "Set reminder",
            json!({"title":{"type":"string"},"trigger_at":{"type":"string"},"island_id":{"type":"string"}}),
            &["title", "trigger_at"],
        ),
        fn_def("list_islands", "List islands", json!({}), &[]),
        fn_def(
            "get_island_schema",
            "Island schema",
            json!({"island_id":{"type":"string"}}),
            &["island_id"],
        ),
        fn_def(
            "query_records",
            "Query rows",
            json!({"island_id":{"type":"string"},"entity":{"type":"string"},"filter":{"type":"object"},"sort":{"type":"string"},"limit":{"type":"integer"}}),
            &["island_id"],
        ),
        fn_def(
            "aggregate_records",
            "Aggregate rows",
            json!({"island_id":{"type":"string"},"entity":{"type":"string"},"metric":{"type":"string"},"field":{"type":"string"},"group_by":{"type":"string"}}),
            &["island_id", "entity", "metric"],
        ),
        fn_def(
            "get_recent_activity",
            "Recent activity",
            json!({"days":{"type":"integer"},"limit":{"type":"integer"},"island_id":{"type":"string"}}),
            &[],
        ),
        fn_def(
            "add_record",
            "Insert row",
            json!({"island_id":{"type":"string"},"entity":{"type":"string"},"fields":{"type":"object"},"attach_pending_image":{"type":"boolean"}}),
            &["island_id", "entity", "fields"],
        ),
        fn_def(
            "update_record",
            "Update 1 row",
            json!({"island_id":{"type":"string"},"entity":{"type":"string"},"record_id":{"type":"string"},"fields":{"type":"object"}}),
            &["island_id", "entity", "record_id", "fields"],
        ),
        fn_def(
            "delete_record",
            "Delete 1 row",
            json!({"island_id":{"type":"string"},"entity":{"type":"string"},"record_id":{"type":"string"}}),
            &["island_id", "entity", "record_id"],
        ),
        fn_def(
            "propose_batch_mutation",
            "Batch preview",
            json!({"summary":{"type":"string"},"items":{"type":"array","items":{"type":"object"}}}),
            &["summary", "items"],
        ),
        fn_def(
            "export_html",
            "Propose HTML export",
            json!({"island_id":{"type":"string"},"mode":{"type":"string","enum":["template_synthetic","full_archive"]},"locale":{"type":"string"},"suggested_name":{"type":"string"},"output_path":{"type":"string"}}),
            &["island_id"],
        ),
        fn_def(
            "sync_markdown",
            "Propose MD sync",
            json!({"island_id":{"type":"string"},"entity":{"type":"string"},"folder_path":{"type":"string"},"direction":{"type":"string","enum":["export","bidirectional"]},"policy":{"type":"string","enum":["prefer_holm","prefer_markdown","skip_conflicts"]}}),
            &["island_id", "direction"],
        ),
        fn_def(
            "set_theme",
            "Preview theme",
            json!({"island_id":{"type":"string"},"style":{"type":"string","enum":["native","editorial_paper","swiss_brutal","cyber_telemetry","bento_glass","eink_mono","washi_journal","retro_arcade","film_studio","botanical_zen","blueprint_arch","warm_clay"]},"accent":{"type":"string"},"surface":{"type":"string","enum":["auto","clean","textured","glass","flat"]},"typography":{"type":"string","enum":["auto","sans","serif","mono","rounded"]},"density":{"type":"string","enum":["comfortable","compact"]},"banner":{"type":"string","enum":["none","horizon","grid","dots","wash"]}}),
            &["island_id", "style"],
        ),
        fn_def(
            "apply_layout_tweak",
            "Preview layout tweak",
            json!({"island_id":{"type":"string"},"op":{"type":"string"},"view_id":{"type":"string"},"node_id":{"type":"string"},"layout":{"type":"string"},"column":{"type":"string"},"new_title":{"type":"string"},"columns":{"type":"integer"},"chart_type":{"type":"string"}}),
            &["island_id", "op"],
        ),
        fn_def(
            "get_ir_guide",
            "IR guide slice",
            json!({"topic":{"type":"string"}}),
            &["topic"],
        ),
        fn_def(
            "patch_island",
            "Preview IR patch",
            json!({"island_id":{"type":"string"},"ops":{"type":"array","items":{"type":"object"}},"summary":{"type":"string"}}),
            &["island_id", "ops", "summary"],
        ),
        fn_def(
            "create_island",
            "Preview new island",
            json!({"ir_json":{"type":"string"},"summary":{"type":"string"}}),
            &["ir_json", "summary"],
        ),
        fn_def(
            "dry_run_preview",
            "Dry-run render check",
            json!({"island_id":{"type":"string"},"candidate_ir_json":{"type":"string"},"ops":{"type":"array","items":{"type":"object"}}}),
            &[],
        ),
        fn_def(
            "list_revisions",
            "List revisions",
            json!({"island_id":{"type":"string"},"limit":{"type":"integer"}}),
            &["island_id"],
        ),
        fn_def(
            "preview_rollback",
            "Preview rollback",
            json!({"island_id":{"type":"string"},"rev_id":{"type":"string"}}),
            &["island_id", "rev_id"],
        ),
    ];

    match profile {
        AgentToolProfile::Full => all,
        AgentToolProfile::Core => all
            .into_iter()
            .filter(|t| {
                let name = t["function"]["name"].as_str().unwrap_or("");
                lookup_tool_meta(name).is_some_and(|m| m.in_core)
            })
            .collect(),
    }
}

/// Serializes tool schemas as compact JSON string.
#[must_use]
pub fn agent_tool_schemas_json(profile: AgentToolProfile) -> String {
    serde_json::to_string(&agent_tool_schemas(profile)).unwrap_or_else(|_| "[]".to_string())
}

/// Renders the compact text tool menu injected ONLY in JSON-protocol fallback mode (Design v3 P1-7).
#[must_use]
pub fn render_compact_tools_menu(profile: AgentToolProfile) -> String {
    let mut lines = Vec::new();
    lines.push("Tools (reply ONLY JSON: {\"action\":\"tool_call\",\"tool\":\"...\",\"args\":{...}} or {\"action\":\"tool_calls\",\"calls\":[{\"id\":\"...\",\"tool\":\"...\",\"args\":{...}}]} max 5, or {\"action\":\"final\",\"reply\":\"...\"}):".to_string());
    for tool in AGENT_TOOL_CATALOG {
        if profile == AgentToolProfile::Core && !tool.in_core {
            continue;
        }
        lines.push(format!("- {}", tool.compact_sig));
    }
    lines.join("\n")
}

/// Deterministic FNV-1a 64-bit hash encoded purely as lowercase ASCII letters `'a'..='p'`
/// (ZERO digits!) so generated memory slugs can NEVER trigger `contains_long_digit_sequence`.
fn letter_hash_chars(input: &str, len: usize) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut out = String::with_capacity(len);
    for i in 0..len {
        let nibble = ((hash >> ((i % 16) * 4)) & 0x0f) as u8;
        out.push((b'a' + nibble) as char);
    }
    out
}

/// Formats a fixed-length, collision-resistant, digit-free `shaper_memories.key_slug`:
/// - `island:<id>` -> `i:<8letters>:<12letters>` (exact length 23 <= 64)
/// - global        -> `g:<12letters>` (exact length 14 <= 64)
#[must_use]
pub fn format_memory_key_slug(scope: Option<&str>, content: &str) -> String {
    let content_tag = letter_hash_chars(content.trim(), 12);
    if let Some(raw_scope) = scope {
        if let Some(island_id) = raw_scope.strip_prefix("island:") {
            let trimmed = island_id.trim();
            if !trimmed.is_empty() {
                let island_tag = letter_hash_chars(trimmed, 8);
                return format!("i:{island_tag}:{content_tag}");
            }
        }
    }
    format!("g:{content_tag}")
}

/// Normalizes a `set_theme` argument object, mapping tolerant aliases (`accent_color` -> `accent`,
/// `font` -> `typography`) before calling [`normalize_theme_object`].
pub fn normalize_set_theme_args(args: &Value) -> Result<Map<String, Value>, String> {
    let mut map = args
        .as_object()
        .cloned()
        .ok_or_else(|| "set_theme args must be an object".to_string())?;
    map.remove("island_id");
    if let Some(alias) = map.remove("accent_color") {
        map.entry("accent".to_string()).or_insert(alias);
    }
    if let Some(alias) = map.remove("font") {
        map.entry("typography".to_string()).or_insert(alias);
    }
    let mut theme_val = Value::Object(map);
    let _edits = normalize_theme_object(&mut theme_val);
    let mut normalized = theme_val.as_object().cloned().unwrap_or_default();
    // Retain only canonical ThemeSpec keys.
    normalized.retain(|k, _| {
        matches!(
            k.as_str(),
            "style" | "accent" | "surface" | "typography" | "density" | "banner"
        )
    });
    if !normalized.contains_key("style") {
        return Err("set_theme requires a valid canonical 'style' field".to_string());
    }
    Ok(normalized)
}

/// Markdown conflict policy string canonicalizer matching `FfiMarkdownConflictPolicy::{PreferFile, PreferHolm, Skip}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMarkdownConflictPolicy {
    PreferHolm,
    PreferFile,
    Skip,
}

impl AgentMarkdownConflictPolicy {
    pub fn parse(raw: Option<&str>) -> Result<Self, String> {
        match raw.unwrap_or("skip_conflicts").trim() {
            "prefer_holm" | "holm" => Ok(Self::PreferHolm),
            "prefer_markdown" | "prefer_file" | "file" => Ok(Self::PreferFile),
            "skip_conflicts" | "skip" => Ok(Self::Skip),
            other => Err(format!(
                "invalid policy '{other}' (expected prefer_holm, prefer_markdown, or skip_conflicts)"
            )),
        }
    }
}

/// Stored undo entry inside [`AgentUndoLedger`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentUndoEntry {
    DeleteRecord {
        island_id: String,
        entity: String,
        record_id: String,
    },
    RestoreRecordFields {
        island_id: String,
        entity: String,
        record_id: String,
        schema_rev: i64,
        previous_payload: BTreeMap<String, Value>,
    },
    RestoreDeletedRecord {
        island_id: String,
        entity: String,
        record_id: String,
    },
    DeleteMemory {
        memory_id: String,
    },
    RestoreMemory {
        memory_id: String,
        category: MemoryCategory,
        key_slug: String,
        content: String,
        enabled: bool,
    },
    DeleteTodo {
        todo_id: String,
    },
    SetTodoStatus {
        todo_id: String,
        status: String,
    },
    CancelReminder {
        reminder_id: String,
    },
    Batch {
        entries: Vec<BatchMutationUndoEntry>,
    },
}

/// Pending confirmation or sandbox preview stored in [`AgentToolState`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentPendingItem {
    SandboxPreview {
        island_id: Option<String>,
        summary: String,
        candidate_ir_json: String,
        patch_json: Option<String>,
        is_create: bool,
    },
    BatchConfirm {
        summary: String,
        ops: Vec<BatchMutationOp>,
    },
    ExportHtmlConfirm {
        island_id: String,
        mode: String,
        locale: String,
        suggested_name: Option<String>,
        output_path: Option<String>,
    },
    SyncMarkdownConfirm {
        island_id: String,
        entity: String,
        folder_path: Option<String>,
        direction: String,
        policy: AgentMarkdownConflictPolicy,
    },
}

/// In-memory undo ledger and preview/confirmation store held on `HolmEngine`.
#[derive(Debug, Default)]
pub struct AgentToolState {
    next_id: u64,
    pub undos: HashMap<String, AgentUndoEntry>,
    pub pending: HashMap<String, AgentPendingItem>,
}

impl AgentToolState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_undo(&mut self, entry: AgentUndoEntry) -> String {
        self.next_id += 1;
        let token = format!("undo_{}", self.next_id);
        self.undos.insert(token.clone(), entry);
        token
    }

    pub fn insert_pending(&mut self, item: AgentPendingItem) -> String {
        self.next_id += 1;
        let id = format!("prev_{}", self.next_id);
        self.pending.insert(id.clone(), item);
        id
    }
}

/// Outcome returned by [`dispatch_agent_tool`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentToolOutput {
    pub ok: bool,
    pub tool_name: String,
    pub side_effect: AgentToolSideEffect,
    pub payload_json: String,
    pub undo_token: Option<String>,
    pub preview_id: Option<String>,
    pub error_code: Option<String>,
}

impl AgentToolOutput {
    fn ok(
        tool_name: &str,
        side_effect: AgentToolSideEffect,
        payload: Value,
        undo_token: Option<String>,
        preview_id: Option<String>,
    ) -> Self {
        Self {
            ok: true,
            tool_name: tool_name.to_string(),
            side_effect,
            payload_json: serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string()),
            undo_token,
            preview_id,
            error_code: None,
        }
    }

    pub(crate) fn err(
        tool_name: &str,
        side_effect: AgentToolSideEffect,
        code: &str,
        message: impl Into<String>,
    ) -> Self {
        let payload = json!({ "error": message.into(), "code": code });
        Self {
            ok: false,
            tool_name: tool_name.to_string(),
            side_effect,
            payload_json: serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string()),
            undo_token: None,
            preview_id: None,
            error_code: Some(code.to_string()),
        }
    }
}

/// Returns compact, focused IR guide slices on demand (`<= 600` est tokens each).
#[must_use]
pub fn get_ir_guide_slice(topic: &str) -> &'static str {
    match topic.trim() {
        "themes" => THEME_SELECTION_GUIDE,
        "patch_ops" => "PatchOps: theme.update {patch}, view.insert/remove/move/update, entity.add_field, query.upsert.",
        "primitives_core" => "Core primitives: page, section, row, column, text, metric_card, metric_grid, chart, data_list, form_sheet, button.",
        "primitives_creative" => "Creative primitives: heatmap_grid, timeline, kanban_board, quadrant_chart, stamp_grid, cover_shelf.",
        "primitives_media" => "Media primitives: media_gallery, image_pinboard, filmstrip.",
        "expressions" => "Expressions: use field names, ==, !=, &&, ||, aggregations (sum/avg/count/max/min/latest), and {{query_id.field}} templates.",
        "archetypes" => "Page archetypes (page.archetype): hero_cockpit (hero band + bento KPIs + list), editorial_magazine (serif masthead + single narrative + side notes), artifact_card (centered focus card + compact specs), journey_path (milestone rail + timeline), workbench_split (sidebar filters/lens + main canvas).",
        "node_style" => "ViewNode optional fields: node_style {surface:inherit|card|tinted|translucent|outlined|inverted, emphasis:subtle|default|elevated|hero, shape:theme_default|sharp|rounded|pill|chamfer, span:'1'|'2'|'full', row_span:1|2, pattern:none|dots|grid|diagonal|paper_grain|linen_weave|halftone_soft|terrazzo_subtle, motion:none|spring|float|pulse}; tone_expr (<=256B, row-level forbids aggregates; returns neutral|accent|positive|warning|critical|danger). Variants: metric_card (tile|hero|gauge|ring|spark|ticker), record_row (list|ticket|card|bubble|compact), section (card|bare|notebook|terminal).",
        "layout_v1" => "layout_frame: frame_kind bento_grid|tabs|carousel|view_lens, columns 2..4, state_key, data, tabs[{id,label,icon?}], lenses[{id,label,mode:kanban|quadrant|shelf|timeline|list,...}], snap, card_layout, children. cross_filter: {role:'source',channel,value_field} or {role:'target',channel,match_field} (ephemeral in-memory, no self-loop).",
        "micro_atoms" => "card_layout micro-atoms (max depth 3, max 6 children/container, max 16 nodes): row{spacing?,children}, col{spacing?,children}, micro_text{value,style?,max_lines?:1..3,tone_expr?}, micro_badge{label,icon?,tone_expr?}, micro_meter{current,target,kind?:bar|ring|dots,tone_expr?}, micro_thumb{field,aspect?:square|portrait|landscape}, micro_spark{data,mark?:line|bar|area,tone_expr?}, micro_spacer{weight?:1..4}.",
        "visual_plot" => "visual_plot: mark bar|line|area|point|arc|lollipop|band, data queries.<id>, x, y, band_low?, band_high? (required for band), reference_lines[{value,label?,tone?,dashed?}], annotations[{rule:peak|trough|anomaly|point_index,...}], title?, y_label?, tone?, cross_filter_key?, on_select?.",
        "living_primitives" => "pebble_jar: data, label_field, value_field?, date_field?, tone_field?, capacity<=60, jar_shape mason|flask|pill, shake_enabled?, on_pebble_tap?. living_scene: scene_kind live_vector|living_diorama, vector_preset liquid_cup|sprout_pot|budget_orb, value_expr?, max_expr?, secondary_expr?, diorama_rules[{aspect:flourish|weather|warmth|activity,expr,target_state?}]. creative_canvas: canvas_kind moodboard|native_sketch, data?, media_field?, caption_field?, x_field?, y_field?, angle_field?, sticker_field?, base_attachment_id?, on_save_sketch?, on_move_item?.",
        _ => "Island IR sections: meta, theme, entities, state, queries, actions, views, reminders. Keep IDs snake_case.",
    }
}

fn load_head_ir(storage: &HolmStorage, island_id: &str) -> Result<(i64, IslandIr), String> {
    let head = storage
        .get_head_revision(island_id)
        .map_err(|e| e.to_string())?;
    let ir: IslandIr = serde_json::from_str(&head.ir_json).map_err(|e| e.to_string())?;
    Ok((head.schema_rev, ir))
}

fn strip_record_sync_meta(payload: &BTreeMap<String, Value>) -> Map<String, Value> {
    let mut map = Map::new();
    for (k, v) in payload {
        if k.starts_with("sync_")
            || k == "hlc_ts"
            || k == "field_hlcs_json"
            || k == "deleted_hlc"
            || k == "device_id"
        {
            continue;
        }
        let cleaned = match v {
            Value::String(s) if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) => {
                Value::String("[图片附件]".to_string())
            }
            Value::String(s) => Value::String(redact_attachment_ids(s)),
            other => other.clone(),
        };
        map.insert(k.clone(), cleaned);
    }
    map
}

/// Synchronously executes one HolmAgentCore tool call against `HolmStorage` (ZERO network!).
pub fn dispatch_agent_tool(
    storage: &HolmStorage,
    state: &mut AgentToolState,
    ctx: &AgentToolContext,
    tool_name: &str,
    args_json: &str,
) -> AgentToolOutput {
    let Some(meta) = lookup_tool_meta(tool_name) else {
        return AgentToolOutput::err(
            tool_name,
            AgentToolSideEffect::Read,
            "UNKNOWN_TOOL",
            format!("unknown tool: {tool_name}"),
        );
    };
    let args: Value = match serde_json::from_str(args_json) {
        Ok(v) => v,
        Err(e) => {
            return AgentToolOutput::err(
                tool_name,
                meta.side_effect,
                "INVALID_JSON",
                format!("invalid JSON args: {e}"),
            );
        }
    };

    match tool_name {
        "list_memories" => {
            let scope = args.get("scope").and_then(Value::as_str);
            let category = args.get("category").and_then(Value::as_str);
            let island_prefix = scope
                .and_then(|s| s.strip_prefix("island:"))
                .map(|id| format!("i:{}:", letter_hash_chars(id.trim(), 8)));
            match storage.list_shaper_memories(false) {
                Ok(rows) => {
                    let items: Vec<Value> = rows
                        .into_iter()
                        .filter(|m| category.is_none_or(|c| m.category.as_str() == c))
                        .filter(|m| {
                            island_prefix
                                .as_deref()
                                .is_none_or(|p| m.key_slug.starts_with(p))
                        })
                        .take(30)
                        .map(|m| {
                            json!({
                                "memory_id": m.memory_id,
                                "category": m.category.as_str(),
                                "key_slug": m.key_slug,
                                "content": m.content,
                                "enabled": m.enabled,
                            })
                        })
                        .collect();
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({ "memories": items }),
                        None,
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "save_memory" => {
            let Some(cat_str) = args.get("category").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "category required",
                );
            };
            let Some(content) = args.get("content").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "content required",
                );
            };
            let category = match MemoryCategory::parse(cat_str) {
                Ok(c) => c,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_ARG",
                        e.to_string(),
                    )
                }
            };
            let scope = args.get("scope").and_then(Value::as_str);
            let key_slug = format_memory_key_slug(scope, content);
            if let Err(e) = validate_memory_input(&key_slug, content) {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "PRIVACY_GUARD",
                    e.to_string(),
                );
            }
            match storage.upsert_shaper_memory(None, category, &key_slug, content, true, ctx.now_ms)
            {
                Ok(mem) => {
                    let undo = state.insert_undo(AgentUndoEntry::DeleteMemory {
                        memory_id: mem.memory_id.clone(),
                    });
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({ "memory_id": mem.memory_id, "key_slug": mem.key_slug, "content": mem.content }),
                        Some(undo),
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "forget_memory" => {
            let Some(memory_id) = args.get("memory_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "memory_id required",
                );
            };
            let existing = storage
                .list_shaper_memories(true)
                .ok()
                .and_then(|rows| rows.into_iter().find(|r| r.memory_id == memory_id));
            match storage.delete_shaper_memory(memory_id, ctx.now_ms) {
                Ok(_) => {
                    let undo = existing.map(|m| {
                        state.insert_undo(AgentUndoEntry::RestoreMemory {
                            memory_id: m.memory_id,
                            category: m.category,
                            key_slug: m.key_slug,
                            content: m.content,
                            enabled: m.enabled,
                        })
                    });
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({ "deleted": true, "memory_id": memory_id }),
                        undo,
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "list_todos" => {
            let status = args.get("status").and_then(Value::as_str);
            let island_id = args.get("island_id").and_then(Value::as_str);
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(30) as u32;
            match storage.list_agent_todos(status, island_id, limit) {
                Ok(todos) => AgentToolOutput::ok(
                    tool_name,
                    meta.side_effect,
                    json!({ "todos": todos }),
                    None,
                    None,
                ),
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "create_todo" => {
            let Some(title) = args.get("title").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "title required",
                );
            };
            let note = args.get("note").and_then(Value::as_str);
            let island_id = args.get("island_id").and_then(Value::as_str);
            if let Some(id) = island_id {
                if storage.get_island(id).ok().flatten().is_none() {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "NOT_FOUND",
                        format!("island not found: {id}"),
                    );
                }
            }
            let due_at_ms = args.get("due_at").and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
            });
            match storage.create_agent_todo(title, note, island_id, due_at_ms, ctx.now_ms) {
                Ok(todo) => {
                    let undo = state.insert_undo(AgentUndoEntry::DeleteTodo {
                        todo_id: todo.todo_id.clone(),
                    });
                    AgentToolOutput::ok(tool_name, meta.side_effect, json!(todo), Some(undo), None)
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "complete_todo" => {
            let Some(todo_id) = args.get("todo_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "todo_id required",
                );
            };
            let prev_status = storage
                .get_agent_todo(todo_id)
                .ok()
                .flatten()
                .map(|t| t.status)
                .unwrap_or_else(|| "open".to_string());
            match storage.update_agent_todo_status(todo_id, "done", ctx.now_ms) {
                Ok(true) => {
                    let undo = state.insert_undo(AgentUndoEntry::SetTodoStatus {
                        todo_id: todo_id.to_string(),
                        status: prev_status,
                    });
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({ "completed": true, "todo_id": todo_id }),
                        Some(undo),
                        None,
                    )
                }
                Ok(false) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "NOT_FOUND",
                    format!("todo not found: {todo_id}"),
                ),
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "schedule_reminder" => {
            let Some(title) = args.get("title").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "title required",
                );
            };
            let trigger_at_ms = args.get("trigger_at").and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
            });
            let Some(ts) = trigger_at_ms else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "INVALID_ARG",
                    "trigger_at must be epoch ms",
                );
            };
            if ts <= ctx.now_ms {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "PAST_TIME",
                    "reminder trigger_at must be in the future",
                );
            }
            let island_id = args.get("island_id").and_then(Value::as_str);
            if let Some(id) = island_id {
                if storage.get_island(id).ok().flatten().is_none() {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "NOT_FOUND",
                        format!("island not found: {id}"),
                    );
                }
            }
            match storage.create_agent_one_shot_reminder(title, island_id, ts, ctx.now_ms) {
                Ok(rem) => {
                    let identifier = format!("holm.rem.agent.{}", rem.reminder_id);
                    let undo = state.insert_undo(AgentUndoEntry::CancelReminder {
                        reminder_id: rem.reminder_id.clone(),
                    });
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({
                            "reminder_id": rem.reminder_id,
                            "identifier": identifier,
                            "island_id": rem.island_id.unwrap_or_else(|| "__global__".to_string()),
                            "deep_link_url": if island_id.is_some() { format!("holm://island/{}?view=home", island_id.unwrap_or_default()) } else { "holm://todos".to_string() },
                            "trigger_at_ms": rem.trigger_at_ms,
                        }),
                        Some(undo),
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "list_islands" => match storage.list_islands() {
            Ok(rows) => {
                let counts = storage.count_active_records_by_island().unwrap_or_default();
                let islands: Vec<Value> = rows
                    .into_iter()
                    .map(|r| {
                        let ir_opt = storage
                            .get_head_revision(&r.island_id)
                            .ok()
                            .and_then(|h| serde_json::from_str::<IslandIr>(&h.ir_json).ok());
                        json!({
                            "island_id": r.island_id,
                            "name": r.name,
                            "icon": ir_opt.as_ref().map(|ir| ir.meta.icon.as_str()),
                            "theme": ir_opt.as_ref().and_then(|ir| ir.theme.as_ref()),
                            "record_count": counts.get(&r.island_id).copied().unwrap_or(0),
                            "updated_at": r.updated_at,
                        })
                    })
                    .collect();
                AgentToolOutput::ok(
                    tool_name,
                    meta.side_effect,
                    json!({ "islands": islands }),
                    None,
                    None,
                )
            }
            Err(e) => {
                AgentToolOutput::err(tool_name, meta.side_effect, "STORAGE_ERROR", e.to_string())
            }
        },
        "get_island_schema" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            match load_head_ir(storage, island_id) {
                Ok((schema_rev, ir)) => {
                    let entities: BTreeMap<String, Value> = ir
                        .schema
                        .entities
                        .iter()
                        .map(|(ename, espec)| {
                            let fields: BTreeMap<String, Value> = espec
                                .fields
                                .iter()
                                .map(|(fname, fspec)| {
                                    (
                                        fname.clone(),
                                        json!({
                                            "type": fspec.field_type,
                                            "required": fspec.required,
                                            "values": fspec.enum_values,
                                        }),
                                    )
                                })
                                .collect();
                            (ename.clone(), json!({ "fields": fields }))
                        })
                        .collect();
                    let view_ids: Vec<&String> = ir.views.keys().collect();
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({
                            "island_id": island_id,
                            "name": ir.meta.name,
                            "schema_rev": schema_rev,
                            "theme": ir.theme,
                            "entities": entities,
                            "views": view_ids,
                        }),
                        None,
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            }
        }
        "query_records" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let (_, ir) = match load_head_ir(storage, island_id) {
                Ok(pair) => pair,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            let entity = args
                .get("entity")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| ir.schema.entities.keys().next().cloned());
            let Some(entity) = entity else {
                return AgentToolOutput::ok(
                    tool_name,
                    meta.side_effect,
                    json!({ "records": [] }),
                    None,
                    None,
                );
            };
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_QUERY_RECORDS_LIMIT as u64)
                .clamp(1, MAX_QUERY_RECORDS_LIMIT as u64) as usize;
            match storage.list_records(
                island_id,
                &entity,
                Some(&RecordFilter {
                    include_deleted: false,
                    limit: Some(limit),
                    ..Default::default()
                }),
            ) {
                Ok(rows) => {
                    let mut out = Vec::new();
                    let mut bytes = 2usize;
                    for r in rows {
                        let item = json!({
                            "record_id": r.record_id,
                            "entity": r.entity,
                            "fields": strip_record_sync_meta(&r.payload),
                            "updated_at": r.updated_at,
                        });
                        let item_len = item.to_string().len() + 1;
                        if bytes + item_len > MAX_QUERY_RECORDS_BYTES {
                            break;
                        }
                        bytes += item_len;
                        out.push(item);
                    }
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({ "island_id": island_id, "entity": entity, "records": out }),
                        None,
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "aggregate_records" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let Some(entity) = args.get("entity").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "entity required",
                );
            };
            let Some(metric) = args.get("metric").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "metric required",
                );
            };
            let field = args.get("field").and_then(Value::as_str);
            let rows = match storage.list_records(island_id, entity, None) {
                Ok(r) => r,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "STORAGE_ERROR",
                        e.to_string(),
                    )
                }
            };
            let nums: Vec<f64> = field
                .map(|f| {
                    rows.iter()
                        .filter_map(|r| r.payload.get(f).and_then(Value::as_f64))
                        .collect()
                })
                .unwrap_or_default();
            let result = match metric {
                "count" => json!(rows.len()),
                "sum" => json!(nums.iter().sum::<f64>()),
                "avg" => {
                    if nums.is_empty() {
                        Value::Null
                    } else {
                        json!(nums.iter().sum::<f64>() / nums.len() as f64)
                    }
                }
                "max" => nums
                    .into_iter()
                    .reduce(f64::max)
                    .map(|v| json!(v))
                    .unwrap_or(Value::Null),
                "min" => nums
                    .into_iter()
                    .reduce(f64::min)
                    .map(|v| json!(v))
                    .unwrap_or(Value::Null),
                "latest" => rows
                    .first()
                    .map(|r| json!(strip_record_sync_meta(&r.payload)))
                    .unwrap_or(Value::Null),
                other => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_ARG",
                        format!("unsupported metric: {other}"),
                    );
                }
            };
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({ "island_id": island_id, "entity": entity, "metric": metric, "value": result }),
                None,
                None,
            )
        }
        "get_recent_activity" => {
            let days = args.get("days").and_then(Value::as_u64).map(|v| v as u32);
            let limit = args.get("limit").and_then(Value::as_u64).map(|v| v as u32);
            let island_id = args.get("island_id").and_then(Value::as_str);
            match collect_recent_activity(storage, days, limit, island_id, ctx.now_ms) {
                Ok(report) => {
                    AgentToolOutput::ok(tool_name, meta.side_effect, json!(report), None, None)
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "RUNTIME_ERROR",
                    e.to_string(),
                ),
            }
        }
        "add_record" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let Some(entity) = args.get("entity").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "entity required",
                );
            };
            let Some(fields_obj) = args.get("fields").and_then(Value::as_object) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "fields object required",
                );
            };
            let (schema_rev, ir) = match load_head_ir(storage, island_id) {
                Ok(pair) => pair,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            let Some(entity_spec) = ir.schema.entities.get(entity) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "NOT_FOUND",
                    format!("entity not found: {entity}"),
                );
            };
            let unknown_fields: Vec<&String> = fields_obj
                .keys()
                .filter(|k| !entity_spec.fields.contains_key(*k))
                .collect();
            if !unknown_fields.is_empty() {
                let unknown_owned: Vec<String> = unknown_fields.into_iter().cloned().collect();
                let payload = json!({
                    "code": "SCHEMA_CHOICE_REQUIRED",
                    "island_id": island_id,
                    "entity": entity,
                    "unknown_fields": unknown_owned,
                    "error": format!("unknown fields on '{entity}': {unknown_owned:?}"),
                });
                return AgentToolOutput {
                    tool_name: tool_name.to_string(),
                    ok: false,
                    side_effect: meta.side_effect,
                    error_code: Some("SCHEMA_CHOICE_REQUIRED".to_string()),
                    payload_json: payload.to_string(),
                    undo_token: None,
                    preview_id: None,
                };
            }
            let payload: BTreeMap<String, Value> = fields_obj
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let binding = ir_entity_binding(&ir, entity);
            match storage
                .insert_record(island_id, entity, schema_rev, payload, &binding, ctx.now_ms)
            {
                Ok(rec) => {
                    let undo = state.insert_undo(AgentUndoEntry::DeleteRecord {
                        island_id: island_id.to_string(),
                        entity: entity.to_string(),
                        record_id: rec.record_id.clone(),
                    });
                    let routed = ctx
                        .active_island_id
                        .as_deref()
                        .is_some_and(|active| active != island_id);
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({
                            "record_id": rec.record_id,
                            "island_id": island_id,
                            "entity": entity,
                            "routed_from_other_island": routed,
                        }),
                        Some(undo),
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "update_record" => {
            if ctx.run_mutation_count >= 1 {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "BATCH_CONFIRM_REQUIRED",
                    "modifying >=2 records in one run requires propose_batch_mutation confirmation",
                );
            }
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let Some(entity) = args.get("entity").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "entity required",
                );
            };
            let Some(record_id) = args.get("record_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "record_id required",
                );
            };
            let Some(fields_obj) = args.get("fields").and_then(Value::as_object) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "fields object required",
                );
            };
            let (schema_rev, ir) = match load_head_ir(storage, island_id) {
                Ok(pair) => pair,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            let Some(entity_spec) = ir.schema.entities.get(entity) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "NOT_FOUND",
                    format!("entity not found: {entity}"),
                );
            };
            let unknown_fields: Vec<&String> = fields_obj
                .keys()
                .filter(|k| !entity_spec.fields.contains_key(*k))
                .collect();
            if !unknown_fields.is_empty() {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "INVALID_ARG",
                    format!("unknown fields on '{entity}': {unknown_fields:?}"),
                );
            }
            let prev = match storage.get_record(island_id, entity, record_id) {
                Ok(Some(r)) => r,
                Ok(None) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "NOT_FOUND",
                        "record not found",
                    )
                }
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "STORAGE_ERROR",
                        e.to_string(),
                    )
                }
            };
            let binding = ir_entity_binding(&ir, entity);
            let partial: BTreeMap<String, Value> = fields_obj
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            // Record explicit Null for keys added by this update so undo restores the exact prior key set (P2-2).
            let mut restore_payload = prev.payload.clone();
            for k in partial.keys() {
                restore_payload.entry(k.clone()).or_insert(Value::Null);
            }
            match storage.update_record(
                island_id, entity, record_id, schema_rev, partial, &binding, ctx.now_ms,
            ) {
                Ok(updated) => {
                    let undo = state.insert_undo(AgentUndoEntry::RestoreRecordFields {
                        island_id: island_id.to_string(),
                        entity: entity.to_string(),
                        record_id: record_id.to_string(),
                        schema_rev: prev.schema_rev,
                        previous_payload: restore_payload,
                    });
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({ "record_id": updated.record_id, "updated": true }),
                        Some(undo),
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "delete_record" => {
            if ctx.run_mutation_count >= 1 {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "BATCH_CONFIRM_REQUIRED",
                    "deleting >=2 records in one run requires propose_batch_mutation confirmation",
                );
            }
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let Some(entity) = args.get("entity").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "entity required",
                );
            };
            let Some(record_id) = args.get("record_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "record_id required",
                );
            };
            match storage.soft_delete_record(island_id, entity, record_id, ctx.now_ms) {
                Ok(()) => {
                    let undo = state.insert_undo(AgentUndoEntry::RestoreDeletedRecord {
                        island_id: island_id.to_string(),
                        entity: entity.to_string(),
                        record_id: record_id.to_string(),
                    });
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({ "record_id": record_id, "deleted": true }),
                        Some(undo),
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "propose_batch_mutation" => {
            let summary = args
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("批量调整")
                .to_string();
            let Some(items) = args.get("items").and_then(Value::as_array) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "items array required",
                );
            };
            if items.is_empty() || items.len() > MAX_BATCH_MUTATION_ITEMS {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "INVALID_ARG",
                    format!("items length must be 1..={MAX_BATCH_MUTATION_ITEMS}"),
                );
            }
            let mut ops = Vec::with_capacity(items.len());
            for item in items {
                let Some(op_str) = item.get("op").and_then(Value::as_str) else {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_ARG",
                        "item missing op",
                    );
                };
                let Some(island_id) = item.get("island_id").and_then(Value::as_str) else {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_ARG",
                        "item missing island_id",
                    );
                };
                let Some(entity) = item.get("entity").and_then(Value::as_str) else {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_ARG",
                        "item missing entity",
                    );
                };
                let (schema_rev, ir) = match load_head_ir(storage, island_id) {
                    Ok(pair) => pair,
                    Err(e) => {
                        return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e)
                    }
                };
                let binding = ir_entity_binding(&ir, entity);
                match op_str {
                    "create" => {
                        let fields = item
                            .get("fields")
                            .and_then(Value::as_object)
                            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                            .unwrap_or_default();
                        ops.push(BatchMutationOp::Create {
                            island_id: island_id.to_string(),
                            entity: entity.to_string(),
                            schema_rev,
                            fields,
                            binding,
                        });
                    }
                    "update" => {
                        let Some(record_id) = item.get("record_id").and_then(Value::as_str) else {
                            return AgentToolOutput::err(
                                tool_name,
                                meta.side_effect,
                                "INVALID_ARG",
                                "update item missing record_id",
                            );
                        };
                        let fields = item
                            .get("fields")
                            .and_then(Value::as_object)
                            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                            .unwrap_or_default();
                        ops.push(BatchMutationOp::Update {
                            island_id: island_id.to_string(),
                            entity: entity.to_string(),
                            record_id: record_id.to_string(),
                            schema_rev,
                            fields,
                            binding,
                        });
                    }
                    "delete" => {
                        let Some(record_id) = item.get("record_id").and_then(Value::as_str) else {
                            return AgentToolOutput::err(
                                tool_name,
                                meta.side_effect,
                                "INVALID_ARG",
                                "delete item missing record_id",
                            );
                        };
                        ops.push(BatchMutationOp::Delete {
                            island_id: island_id.to_string(),
                            entity: entity.to_string(),
                            record_id: record_id.to_string(),
                        });
                    }
                    other => {
                        return AgentToolOutput::err(
                            tool_name,
                            meta.side_effect,
                            "INVALID_ARG",
                            format!("unsupported batch op: {other}"),
                        );
                    }
                }
            }
            let count = ops.len();
            let preview_id = state.insert_pending(AgentPendingItem::BatchConfirm {
                summary: summary.clone(),
                ops,
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({ "preview_id": preview_id, "summary": summary, "item_count": count }),
                None,
                Some(preview_id),
            )
        }
        "export_html" => {
            // Proposal ONLY — holm-agent-bridge intentionally has ZERO holm-html dependency!
            // Actual compilation and root-contained O_NOFOLLOW write live in `crates/holm-ffi/src/agent.rs`.
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            if storage.get_island(island_id).ok().flatten().is_none() {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "NOT_FOUND",
                    format!("island not found: {island_id}"),
                );
            }
            let mode = args
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("template_synthetic")
                .to_string();
            if mode != "template_synthetic" && mode != "full_archive" {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "INVALID_ARG",
                    format!("invalid export mode '{mode}'; expected 'template_synthetic' or 'full_archive'"),
                );
            }
            let locale = args
                .get("locale")
                .and_then(Value::as_str)
                .unwrap_or(if ctx.locale.is_empty() {
                    "zh-Hans"
                } else {
                    &ctx.locale
                })
                .to_string();
            let suggested_name = args
                .get("suggested_name")
                .and_then(Value::as_str)
                .map(str::to_string);
            let output_path = args
                .get("output_path")
                .and_then(Value::as_str)
                .map(str::to_string);
            if ctx.platform_uses_file_picker && output_path.is_some() {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "PATH_DISALLOWED",
                    "mobile platforms must choose export destination via system file picker / SAF",
                );
            }
            let preview_id = state.insert_pending(AgentPendingItem::ExportHtmlConfirm {
                island_id: island_id.to_string(),
                mode: mode.clone(),
                locale: locale.clone(),
                suggested_name: suggested_name.clone(),
                output_path: output_path.clone(),
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({
                    "preview_id": preview_id,
                    "island_id": island_id,
                    "mode": mode,
                    "locale": locale,
                    "suggested_name": suggested_name,
                    "requires_confirm": true,
                }),
                None,
                Some(preview_id),
            )
        }
        "sync_markdown" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let (_, ir) = match load_head_ir(storage, island_id) {
                Ok(pair) => pair,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            let entity = match args.get("entity").and_then(Value::as_str) {
                Some(e) if ir.schema.entities.contains_key(e) => e.to_string(),
                Some(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_ENTITY",
                        format!(
                            "unknown entity '{e}', valid: {:?}",
                            ir.schema.entities.keys().collect::<Vec<_>>()
                        ),
                    );
                }
                None if ir.schema.entities.len() == 1 => ir
                    .schema
                    .entities
                    .keys()
                    .next()
                    .cloned()
                    .unwrap_or_default(),
                None => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "ENTITY_REQUIRED",
                        format!(
                            "island has multiple entities; specify one of: {:?}",
                            ir.schema.entities.keys().collect::<Vec<_>>()
                        ),
                    );
                }
            };
            let direction = args
                .get("direction")
                .and_then(Value::as_str)
                .unwrap_or("export");
            if !matches!(direction, "export" | "bidirectional") {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "INVALID_ARG",
                    "direction must be export or bidirectional",
                );
            }
            let policy = match AgentMarkdownConflictPolicy::parse(
                args.get("policy").and_then(Value::as_str),
            ) {
                Ok(p) => p,
                Err(e) => {
                    return AgentToolOutput::err(tool_name, meta.side_effect, "INVALID_ARG", e)
                }
            };
            let folder_path = args
                .get("folder_path")
                .and_then(Value::as_str)
                .map(str::to_string);
            if ctx.platform_uses_file_picker && folder_path.is_some() {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "PATH_DISALLOWED",
                    "mobile platforms must choose sync folder via system file picker / SAF",
                );
            }
            let preview_id = state.insert_pending(AgentPendingItem::SyncMarkdownConfirm {
                island_id: island_id.to_string(),
                entity: entity.clone(),
                folder_path: folder_path.clone(),
                direction: direction.to_string(),
                policy,
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({
                    "preview_id": preview_id,
                    "island_id": island_id,
                    "entity": entity,
                    "direction": direction,
                    "policy": policy,
                    "requires_confirm": true,
                }),
                None,
                Some(preview_id),
            )
        }
        "set_theme" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let (_, ir) = match load_head_ir(storage, island_id) {
                Ok(pair) => pair,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            let patch = match normalize_set_theme_args(&args) {
                Ok(p) => p,
                Err(e) => {
                    return AgentToolOutput::err(tool_name, meta.side_effect, "INVALID_ARG", e)
                }
            };
            let bundle = PatchBundle {
                summary: format!(
                    "切换主题为 {}",
                    patch
                        .get("style")
                        .and_then(Value::as_str)
                        .unwrap_or("native")
                ),
                ops: vec![PatchOp::ThemeUpdate {
                    patch: patch.clone(),
                }],
            };
            let candidate = match holm_ir::apply_patch_bundle(&ir, &bundle) {
                Ok(c) => c,
                Err(errs) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "PATCH_FAILED",
                        serde_json::to_string(&errs).unwrap_or_default(),
                    );
                }
            };
            let preview = run_dry_run_preview(
                storage,
                island_id,
                &candidate,
                ctx.now_ms,
                ctx.tz_offset_secs,
            );
            let candidate_ir_json = serde_json::to_string(&candidate).unwrap_or_default();
            let patch_json = serde_json::to_string(&bundle).ok();
            let preview_id = state.insert_pending(AgentPendingItem::SandboxPreview {
                island_id: Some(island_id.to_string()),
                summary: format!(
                    "切换主题为 {}",
                    patch
                        .get("style")
                        .and_then(Value::as_str)
                        .unwrap_or("native")
                ),
                candidate_ir_json,
                patch_json,
                is_create: false,
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({
                    "preview_id": preview_id,
                    "scope": "theme",
                    "theme_patch": patch,
                    "dry_run": preview.ok(),
                }),
                None,
                Some(preview_id),
            )
        }
        "apply_layout_tweak" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let (_, ir) = match load_head_ir(storage, island_id) {
                Ok(pair) => pair,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            let tweak_op: LayoutTweakOp =
                match serde_json::from_value(args.get("op").cloned().unwrap_or(Value::Null)) {
                    Ok(op) => op,
                    Err(e) => {
                        return AgentToolOutput::err(
                            tool_name,
                            meta.side_effect,
                            "INVALID_ARG",
                            format!("invalid layout tweak op: {e}"),
                        )
                    }
                };
            let clock = EvalClock::new(ctx.now_ms, ctx.tz_offset_secs);
            match prepare_layout_tweak(&ir, &tweak_op, Some((storage, island_id, clock))) {
                Ok(prepared) => {
                    let dry_run = run_dry_run_preview(
                        storage,
                        island_id,
                        &prepared.candidate_ir,
                        ctx.now_ms,
                        ctx.tz_offset_secs,
                    )
                    .ok();
                    let candidate_ir_json =
                        serde_json::to_string(&prepared.candidate_ir).unwrap_or_default();
                    let patch_json = serde_json::to_string(&prepared.patch_bundle).ok();
                    let preview_id = state.insert_pending(AgentPendingItem::SandboxPreview {
                        island_id: Some(island_id.to_string()),
                        summary: prepared.summary_zh.clone(),
                        candidate_ir_json,
                        patch_json,
                        is_create: false,
                    });
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({
                            "preview_id": preview_id,
                            "summary": prepared.summary_zh,
                            "dry_run": dry_run,
                        }),
                        None,
                        Some(preview_id),
                    )
                }
                Err(e) => {
                    AgentToolOutput::err(tool_name, meta.side_effect, "TWEAK_FAILED", e.to_string())
                }
            }
        }
        "get_ir_guide" => {
            let topic = args
                .get("topic")
                .and_then(Value::as_str)
                .unwrap_or("overview");
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({ "topic": topic, "guide": get_ir_guide_slice(topic) }),
                None,
                None,
            )
        }
        "patch_island" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let Some(ops_val) = args.get("ops") else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "ops required",
                );
            };
            let summary = args
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("调整小岛结构")
                .to_string();
            let (_, ir) = match load_head_ir(storage, island_id) {
                Ok(pair) => pair,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            let bundle_raw = json!({ "summary": summary, "ops": ops_val }).to_string();
            let normalized =
                match normalize_output(&bundle_raw, &crate::NormalizeContext::new(Some(&ir))) {
                    Ok(n) => n,
                    Err(e) => {
                        return AgentToolOutput::err(
                            tool_name,
                            meta.side_effect,
                            "INVALID_PATCH",
                            format!("{e:?}"),
                        )
                    }
                };
            let bundle: PatchBundle = match serde_json::from_value(normalized.value) {
                Ok(b) => b,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_PATCH",
                        e.to_string(),
                    )
                }
            };
            let candidate = match holm_ir::apply_patch_bundle(&ir, &bundle) {
                Ok(c) => c,
                Err(errs) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "PATCH_FAILED",
                        serde_json::to_string(&errs).unwrap_or_default(),
                    );
                }
            };
            let report = validate_candidate(
                Some(&ir),
                &candidate,
                Some(storage),
                ctx.now_ms,
                ctx.tz_offset_secs,
            );
            if !report.is_valid() {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "VALIDATION_FAILED",
                    serde_json::to_string(&report.errors).unwrap_or_default(),
                );
            }
            let dry_run = match run_dry_run_preview(
                storage,
                island_id,
                &candidate,
                ctx.now_ms,
                ctx.tz_offset_secs,
            ) {
                Ok(r) => r,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "DRY_RUN_FAILED",
                        e.to_string(),
                    )
                }
            };
            let candidate_ir_json = serde_json::to_string(&candidate).unwrap_or_default();
            let patch_json = serde_json::to_string(&bundle).ok();
            let preview_id = state.insert_pending(AgentPendingItem::SandboxPreview {
                island_id: Some(island_id.to_string()),
                summary: summary.clone(),
                candidate_ir_json,
                patch_json,
                is_create: false,
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({ "preview_id": preview_id, "summary": summary, "dry_run": dry_run }),
                None,
                Some(preview_id),
            )
        }
        "create_island" => {
            let Some(ir_json) = args.get("ir_json").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "ir_json required",
                );
            };
            let summary = args
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("创建新小岛")
                .to_string();
            let normalized = match normalize_output(ir_json, &crate::NormalizeContext::new(None)) {
                Ok(n) => n,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_IR",
                        format!("{e:?}"),
                    )
                }
            };
            let normalized_json = serde_json::to_string(&normalized.value).unwrap_or_default();
            let candidate: IslandIr = match serde_json::from_value(normalized.value) {
                Ok(c) => c,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_IR",
                        e.to_string(),
                    )
                }
            };
            let report = validate_candidate(None, &candidate, None, ctx.now_ms, ctx.tz_offset_secs);
            if !report.is_valid() {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "VALIDATION_FAILED",
                    serde_json::to_string(&report.errors).unwrap_or_default(),
                );
            }
            let preview_id = state.insert_pending(AgentPendingItem::SandboxPreview {
                island_id: Some(candidate.meta.island_id.clone()),
                summary: summary.clone(),
                candidate_ir_json: normalized_json,
                patch_json: None,
                is_create: true,
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({ "preview_id": preview_id, "island_id": candidate.meta.island_id, "summary": summary }),
                None,
                Some(preview_id),
            )
        }
        "dry_run_preview" => {
            let island_id = args
                .get("island_id")
                .and_then(Value::as_str)
                .or(ctx.active_island_id.as_deref())
                .unwrap_or("");
            if island_id.is_empty() {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            }
            let candidate: IslandIr = if let Some(raw_ir) =
                args.get("candidate_ir_json").and_then(Value::as_str)
            {
                match serde_json::from_str(raw_ir) {
                    Ok(ir) => ir,
                    Err(e) => {
                        return AgentToolOutput::err(
                            tool_name,
                            meta.side_effect,
                            "INVALID_IR",
                            e.to_string(),
                        )
                    }
                }
            } else {
                let (_, ir) = match load_head_ir(storage, island_id) {
                    Ok(pair) => pair,
                    Err(e) => {
                        return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e)
                    }
                };
                if let Some(ops_val) = args.get("ops") {
                    let bundle: PatchBundle = match serde_json::from_value(
                        json!({ "summary": "dry_run", "ops": ops_val }),
                    ) {
                        Ok(b) => b,
                        Err(e) => {
                            return AgentToolOutput::err(
                                tool_name,
                                meta.side_effect,
                                "INVALID_PATCH",
                                e.to_string(),
                            )
                        }
                    };
                    match holm_ir::apply_patch_bundle(&ir, &bundle) {
                        Ok(c) => c,
                        Err(errs) => {
                            return AgentToolOutput::err(
                                tool_name,
                                meta.side_effect,
                                "PATCH_FAILED",
                                serde_json::to_string(&errs).unwrap_or_default(),
                            );
                        }
                    }
                } else {
                    ir
                }
            };
            match run_dry_run_preview(
                storage,
                island_id,
                &candidate,
                ctx.now_ms,
                ctx.tz_offset_secs,
            ) {
                Ok(report) => {
                    AgentToolOutput::ok(tool_name, meta.side_effect, json!(report), None, None)
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "DRY_RUN_FAILED",
                    e.to_string(),
                ),
            }
        }
        "list_revisions" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(10)
                .clamp(1, 20) as usize;
            let head_rev_id = storage
                .get_head_revision(island_id)
                .map(|r| r.rev_id)
                .unwrap_or_default();
            match storage.list_revisions(island_id) {
                Ok(revs) => {
                    let items: Vec<Value> = revs
                        .into_iter()
                        .take(limit)
                        .map(|r| {
                            json!({
                                "rev_id": r.rev_id,
                                "parent_rev_id": r.parent_rev_id,
                                "schema_rev": r.schema_rev,
                                "summary": r.summary,
                                "created_at": r.created_at,
                                "is_head": r.rev_id == head_rev_id,
                            })
                        })
                        .collect();
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({ "revisions": items }),
                        None,
                        None,
                    )
                }
                Err(e) => AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                ),
            }
        }
        "preview_rollback" => {
            let Some(island_id) = args.get("island_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "island_id required",
                );
            };
            let Some(rev_id) = args.get("rev_id").and_then(Value::as_str) else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "rev_id required",
                );
            };
            let target_rev = match storage.list_revisions(island_id) {
                Ok(revs) => match revs.into_iter().find(|r| r.rev_id == rev_id) {
                    Some(r) => r,
                    None => {
                        return AgentToolOutput::err(
                            tool_name,
                            meta.side_effect,
                            "NOT_FOUND",
                            format!("revision not found: {rev_id}"),
                        )
                    }
                },
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "STORAGE_ERROR",
                        e.to_string(),
                    )
                }
            };
            let target_ir: IslandIr = match serde_json::from_str(&target_rev.ir_json) {
                Ok(ir) => ir,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_IR",
                        e.to_string(),
                    )
                }
            };
            let dry_run = run_dry_run_preview(
                storage,
                island_id,
                &target_ir,
                ctx.now_ms,
                ctx.tz_offset_secs,
            )
            .ok();
            let preview_id = state.insert_pending(AgentPendingItem::SandboxPreview {
                island_id: Some(island_id.to_string()),
                summary: format!("回滚至「{}」", target_rev.summary),
                candidate_ir_json: target_rev.ir_json,
                patch_json: None,
                is_create: false,
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({ "preview_id": preview_id, "rev_id": rev_id, "dry_run": dry_run }),
                None,
                Some(preview_id),
            )
        }
        _ => AgentToolOutput::err(
            tool_name,
            meta.side_effect,
            "UNIMPLEMENTED",
            "tool not implemented",
        ),
    }
}

/// Reverts a previously issued `undo_token` produced by [`dispatch_agent_tool`].
pub fn undo_agent_action(
    storage: &HolmStorage,
    state: &mut AgentToolState,
    undo_token: &str,
    now_ms: i64,
) -> Result<bool, String> {
    let Some(entry) = state.undos.remove(undo_token) else {
        return Ok(false);
    };
    match entry {
        AgentUndoEntry::DeleteRecord {
            island_id,
            entity,
            record_id,
        } => {
            storage
                .soft_delete_record(&island_id, &entity, &record_id, now_ms)
                .map_err(|e| e.to_string())?;
        }
        AgentUndoEntry::RestoreRecordFields {
            island_id,
            entity,
            record_id,
            schema_rev,
            previous_payload,
        } => {
            let (_, ir) = load_head_ir(storage, &island_id)?;
            let binding = ir_entity_binding(&ir, &entity);
            storage
                .update_record(
                    &island_id,
                    &entity,
                    &record_id,
                    schema_rev,
                    previous_payload,
                    &binding,
                    now_ms,
                )
                .map_err(|e| e.to_string())?;
        }
        AgentUndoEntry::RestoreDeletedRecord {
            island_id,
            entity,
            record_id,
        } => {
            storage
                .restore_record(&island_id, &entity, &record_id, now_ms)
                .map_err(|e| e.to_string())?;
        }
        AgentUndoEntry::DeleteMemory { memory_id } => {
            storage
                .delete_shaper_memory(&memory_id, now_ms)
                .map_err(|e| e.to_string())?;
        }
        AgentUndoEntry::RestoreMemory {
            memory_id,
            category,
            key_slug,
            content,
            enabled,
        } => {
            storage
                .upsert_shaper_memory(
                    Some(&memory_id),
                    category,
                    &key_slug,
                    &content,
                    enabled,
                    now_ms,
                )
                .map_err(|e| e.to_string())?;
        }
        AgentUndoEntry::DeleteTodo { todo_id } => {
            storage
                .delete_agent_todo(&todo_id)
                .map_err(|e| e.to_string())?;
        }
        AgentUndoEntry::SetTodoStatus { todo_id, status } => {
            storage
                .update_agent_todo_status(&todo_id, &status, now_ms)
                .map_err(|e| e.to_string())?;
        }
        AgentUndoEntry::CancelReminder { reminder_id } => {
            storage
                .update_agent_one_shot_reminder_status(&reminder_id, "cancelled")
                .map_err(|e| e.to_string())?;
        }
        AgentUndoEntry::Batch { entries } => {
            storage
                .undo_batch_mutations_tx(&entries, now_ms)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(true)
}
