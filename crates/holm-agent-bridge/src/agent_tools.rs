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
use holm_ir::{ChartType, DesktopColumn, DesktopLayout, IslandIr, PatchBundle, PatchOp};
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

use crate::aggregate_query;
use crate::entry_context::{allowed_tool_names_for_mode, SessionEntryMode};
use crate::metric_bindings::resolve_aggregate_bindings;
use crate::normalize::{normalize_output, NormalizedOutput};
use crate::theme_normalize::{
    normalize_custom_theme_design, normalize_theme_object, parse_theme_style_enum,
    THEME_SELECTION_GUIDE,
};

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
pub const AGENT_LOOP_SYSTEM_PROMPT: &str = r#"你是 Holm 本地智能助手，帮用户记录数据、查询统计、管理待办/提醒/偏好并调整小岛主题、布局与结构。

工作原则：
1. 语气自然亲切、简洁务实。禁止向用户提及工具名、JSON、IR、Arena、Token、Gate、Agent、Shaper 等内部术语。
2. 写单条记录、记忆、待办或提醒可直接执行并简短回报；明显属于另一小岛时自动路由并说明。用户明确「记一个…/记录…/add…」且内容清楚时，选当前岛最匹配实体、补合理默认值（如今日日期）直接 add_record 落库，勿为可选字段反复追问。
3. 换主题（set_theme）、调布局（apply_layout_tweak）、改结构（patch_island）、建新岛（create_island）或回滚（preview_rollback）一律只生成预览，等待用户点击应用。
4. 批量增改删（>=2 条）必须走 propose_batch_mutation 展示旧值→新值确认；export_html / sync_markdown 仅生成确认提案，不得臆造移动端绝对路径。
5. 遇到未知字段且用户未决定时，先提示用户选择「放备注」或「新增字段」。
6. 查询默认小批量返回，统计优先用 aggregate_records；修改前确保枚举与字段名对齐 get_island_schema。
7. 涉及时间/提醒时基于上下文中的本地时间与时区换算，拒绝过去时间。
8. 换肤/自定义主题用 set_theme（预设 style 或 custom 定制色板/字体/圆角；详见 get_ir_guide(themes)）。
9. 若连续遇到相同错误，停止重试并用自然语言向用户说明卡点。
10. 金额缺/非数字不猜不入库；不清只问「你是想记一笔账吗？金额多少？」不列菜单；咖啡因mg可估记可改。
11. 若已提供 web_search 且遇实时汇率、饮品营养等外部事实，仅传简短脱敏词查询。
12. 上下文已含入口模式、结构或聚焦快照时首轮直接复用，勿重复探查；局部调整仅改聚焦范围。"#;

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
    #[serde(default)]
    pub user_turn_text: Option<String>,
    #[serde(default)]
    pub user_turn_has_image: bool,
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
        compact_sig: "aggregate_records(island_id,entity,metric|fn?,field?,range?|window?,ts_min?,ts_max?,group_by?)",
    },
    AgentToolMeta {
        name: "prepare_pin_mini_widget",
        side_effect: AgentToolSideEffect::SandboxPreview,
        in_core: true,
        compact_sig: "prepare_pin_mini_widget(target_island_id,title,metrics:[{island_id,entity,fn|metric,field?,range?|window?,label?,unit?}],tile_span?,sort_order?)",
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
        compact_sig:
            "set_theme(island_id,style?,accent?,surface?,typography?,density?,banner?,custom?)",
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
            "prepare_pin_mini_widget",
            "Pin metric cards",
            json!({
                "target_island_id": {"type":"string"},
                "metrics": {"type":"array"}
            }),
            &["target_island_id", "metrics"],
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
            "Export HTML",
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
            // Preset values are delivered just-in-time by THEME_SELECTION_GUIDE
            // (injected on theme intent / get_ir_guide("themes")) and enforced by
            // normalize_set_theme_args; the schema stays token-lean per the ratchet.
            json!({"island_id":{"type":"string"},"style":{"type":"string"},"accent":{"type":"string"},"surface":{"type":"string"},"typography":{"type":"string"},"density":{"type":"string"},"banner":{"type":"string"},"custom":{"type":"object"}}),
            &["island_id"],
        ),
        fn_def(
            "apply_layout_tweak",
            "Layout tweak",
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
            "Patch island IR; call first, skip guide/schema reads; draft concrete; never ask which.",
            json!({"island_id":{"type":"string"},"ops":{"type":"array","items":{"type":"object"}},"summary":{"type":"string"}}),
            &["island_id", "ops", "summary"],
        ),
        fn_def(
            "create_island",
            "Create island IR; compact JSON; form view + submit_action; insert_record steps; no shorthand.",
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

/// Compact signature line for the optional client-side `web_search` tool (zero network in Rust).
pub const WEB_SEARCH_COMPACT_SIG: &str = "web_search(query,max_results?)";

/// Returns the compact OpenAI-style function tool schema JSON for the optional client-side
/// `web_search` tool (`description <= 40` ASCII chars, 212 chars total, +56 est tokens).
/// Strictly zero-network: HTTP execution lives exclusively in Apple/Android `HolmAgentCore`.
#[must_use]
pub fn web_search_tool_schema_json() -> String {
    serde_json::to_string(&json!({
        "type": "function",
        "function": {
            "name": "web_search",
            "description": "Public web search",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "max_results": { "type": "integer" }
                },
                "required": ["query"]
            }
        }
    }))
    .unwrap_or_else(|_| "{}".to_string())
}

/// Serializes tool schemas as compact JSON string.
#[must_use]
pub fn agent_tool_schemas_json(profile: AgentToolProfile) -> String {
    serde_json::to_string(&agent_tool_schemas(profile)).unwrap_or_else(|_| "[]".to_string())
}

/// Builds mode-narrowed OpenAI-compatible `tools[]` schemas (strict subset of [`AGENT_TOOL_CATALOG`]).
#[must_use]
pub fn agent_tool_schemas_for_mode(
    profile: AgentToolProfile,
    mode: SessionEntryMode,
) -> Vec<Value> {
    let allowed = allowed_tool_names_for_mode(profile, mode);
    agent_tool_schemas(AgentToolProfile::Full)
        .into_iter()
        .filter(|t| {
            let name = t["function"]["name"].as_str().unwrap_or("");
            allowed.iter().any(|a| a == name)
        })
        .collect()
}

/// Serializes mode-narrowed tool schemas as compact JSON string.
#[must_use]
pub fn agent_tool_schemas_json_for_mode(
    profile: AgentToolProfile,
    mode: SessionEntryMode,
) -> String {
    serde_json::to_string(&agent_tool_schemas_for_mode(profile, mode))
        .unwrap_or_else(|_| "[]".to_string())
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

/// Renders the mode-narrowed compact text tool menu for JSON-protocol fallback mode.
#[must_use]
pub fn render_compact_tools_menu_for_mode(
    profile: AgentToolProfile,
    mode: SessionEntryMode,
) -> String {
    let allowed = allowed_tool_names_for_mode(profile, mode);
    let mut lines = Vec::new();
    lines.push("Tools (reply ONLY JSON: {\"action\":\"tool_call\",\"tool\":\"...\",\"args\":{...}} or {\"action\":\"tool_calls\",\"calls\":[{\"id\":\"...\",\"tool\":\"...\",\"args\":{...}}]} max 5, or {\"action\":\"final\",\"reply\":\"...\"}):".to_string());
    for tool in AGENT_TOOL_CATALOG {
        if allowed.iter().any(|a| a == tool.name) {
            lines.push(format!("- {}", tool.compact_sig));
        }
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
/// `font` -> `typography`, `custom` -> `custom_design`) and auto-collecting top-level custom color
/// or radius overrides into `custom_design` with deterministic WCAG AA contrast healing.
pub fn normalize_set_theme_args(args: &Value) -> Result<Map<String, Value>, String> {
    normalize_set_theme_args_with_fallback(args, holm_ir::ThemeStyle::Native)
}

/// Same as [`normalize_set_theme_args`], inheriting `fallback_style` as baseline when the model
/// supplies `custom` / `custom_design` without specifying a preset `style`.
pub fn normalize_set_theme_args_with_fallback(
    args: &Value,
    fallback_style: holm_ir::ThemeStyle,
) -> Result<Map<String, Value>, String> {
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

    // Collect `custom` / `custom_design` object plus any tolerant top-level custom design fields.
    let mut custom_obj: Map<String, Value> =
        match map.remove("custom_design").or_else(|| map.remove("custom")) {
            Some(Value::Object(obj)) => obj,
            _ => Map::new(),
        };
    const TOP_LEVEL_CUSTOM_KEYS: &[&str] = &[
        "custom_theme_name",
        "name",
        "appearance",
        "canvas_bg",
        "card_bg",
        "ink_primary",
        "ink_secondary",
        "accent_fg",
        "accent_secondary",
        "border_color",
        "card_radius",
        "border_width",
        "shadow_style",
        "surface_pattern",
    ];
    for key in TOP_LEVEL_CUSTOM_KEYS {
        if let Some(val) = map.remove(*key) {
            custom_obj.entry((*key).to_string()).or_insert(val);
        }
    }
    // If top-level `accent` is a hex color (e.g. `#C84B31`) and custom fields exist, route it into
    // `custom_design.accent` instead of silently stripping it.
    if let Some(raw_acc) = map.get("accent").and_then(Value::as_str) {
        if raw_acc.trim().starts_with('#') && !custom_obj.is_empty() {
            let owned = raw_acc.to_string();
            map.remove("accent");
            custom_obj
                .entry("accent".to_string())
                .or_insert(Value::String(owned));
        }
    }

    let mut theme_val = Value::Object(map);
    let _edits = normalize_theme_object(&mut theme_val);
    let mut normalized = theme_val.as_object().cloned().unwrap_or_default();
    normalized.retain(|k, _| {
        matches!(
            k.as_str(),
            "style" | "accent" | "surface" | "typography" | "density" | "banner"
        )
    });

    let baseline_style = normalized
        .get("style")
        .and_then(Value::as_str)
        .and_then(parse_theme_style_enum)
        .unwrap_or(fallback_style);

    if !custom_obj.is_empty() {
        if let Some(design) =
            normalize_custom_theme_design(&Value::Object(custom_obj), baseline_style)
        {
            if let Ok(val) = serde_json::to_value(&design) {
                normalized.insert("custom_design".to_string(), val);
                normalized
                    .entry("style".to_string())
                    .or_insert_with(|| Value::String(baseline_style.as_str().to_string()));
            }
        }
    }

    // Design §2.8.2: when `style` is omitted (e.g. only `island_id`, or custom colors without a
    // preset), inherit the current island's style (or `native`) as the baseline instead of failing.
    normalized
        .entry("style".to_string())
        .or_insert_with(|| Value::String(baseline_style.as_str().to_string()));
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
        #[serde(default)]
        base_rev_id: Option<String>,
    },
    /// Design-v2 metric-card pin built by the production
    /// `prepare_pin_mini_widget` tool. The spec carries the gate-accepted
    /// payload/provenance; it is committed to a revision + Today Space pin +
    /// ui_meta message only after explicit host confirmation.
    PinMiniWidget {
        spec: crate::pin_lifecycle::PinCommitSpec,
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

/// Correct `PatchBundle` insert/replace/action dialect for `patch_island` and `dry_run_preview` (G24 + Item130).
const PATCH_OPS_GUIDE: &str = "Patch ops {\"ops\":[...]} for patch_island & dry_run_preview. Op tags are snake_case. \
ui.insert_node REQUIRES view_id (e.g. \"home\"), parent_id (NODE id from view_roots[view_id], e.g. \"home_page\", never view id), anchor {\"position\":\"append\"}, node (internally tagged \"type\"). \
ui.replace_node: {\"op\":\"ui.replace_node\",\"view_id\":\"home\",\"node_id\":\"wish_list\",\"new_node\":{...}} (never put row_actions/item_actions on list; use item_template v_stack([record_row,h_stack([icon_button])]) + list.on_delete). \
action.upsert: {\"op\":\"action.upsert\",\"action_id\":\"check_wish\",\"def\":{\"steps\":[{\"op\":\"update_record\",\"entity\":\"wish\",\"record_id\":\"args.id\",\"data\":{\"done\":true}}]}}. \
metric_card: {\"type\":\"metric_card\",\"id\":\"m1\",\"label\":\"今日咖啡因\",\"value\":{\"aggregate\":{\"island_id\":\"caffeine_tracker\",\"entity\":\"entry\",\"fn\":\"sum\",\"field\":\"mg\",\"range\":\"today\"}}} inside metric_grid (engine resolves live SQLite value; keep JSON compact single-line). \
Windows (shared with aggregate_records): omit range for all-time; range: today|yesterday|this_week|last_7_days|last_14_days|this_month|last_month|last_30_days|all (CN aliases ok, user tz, Mon-week); ts_min/ts_max inclusive epoch-ms. \
Rejects: where/filter/since/until/from/to/filter_text -> UNKNOWN_FILTER_KEY; sum/avg/max/min without field -> FIELD_REQUIRED; bad fn/window -> UNKNOWN_AGGREGATE_FN/INVALID_WINDOW (surface error, never invent numbers). \
section: {\"type\":\"section\",\"id\":\"s1\",\"title\":\"标题\",\"children\":[...]}; text uses content (NOT \"text\"). \
Prefer canonical metric_grid/metric_card over add_node/card/stat_row. Other ops: ui.update_node, ui.remove_node, ui.move_node, theme.update, schema.add_field, query.upsert, action.remove.";

/// View-vs-root-node reference guide (G24 stable refs + Item130 canonical list row buttons + Item99 sortable/starter_prompts).
const VIEWS_GUIDE: &str = "Views are the screen map; at least one view (usually \"home\") is required. \
Canonical list with inline row buttons: {\"type\":\"list\",\"id\":\"wish_list_view\",\"data\":\"queries.wish_list\",\"item_template\":{\"type\":\"v_stack\",\"id\":\"row_wrap\",\"children\":[{\"type\":\"record_row\",\"id\":\"row\",\"title\":\"{{title}}\",\"on_tap\":{\"action\":\"open_edit\",\"params\":{\"id\":\"{{item._id}}\"}}},{\"type\":\"h_stack\",\"id\":\"row_btns\",\"children\":[{\"type\":\"icon_button\",\"id\":\"btn_check\",\"icon\":\"checkmark.circle\",\"label\":\"打卡\",\"action\":{\"action\":\"check_wish\",\"params\":{\"id\":\"{{item._id}}\"}}}]}]},\"empty_state\":{\"type\":\"empty_state\",\"id\":\"wish_empty\",\"title\":\"暂无愿望\"},\"on_delete\":{\"action\":\"delete_wish\",\"params\":{\"id\":\"{{item._id}}\"}}}. \
list has NO row_actions/item_actions field (rejected in patch_island); use item_template v_stack([record_row(on_tap?), h_stack([icon_button(...)])]) and/or list.on_delete. \
Drag-reorder lists: set list.sortable:true, sort_field:\"<numeric system field>\", sortable_filter_state_key?:\"<state_key>\"; query must be local non-aggregated with NO limit and order_by asc on sort_field. \
Empty-state starter cards: empty_state.starter_prompts:[{id,badge?,title,hint?,prefill:{field:val},target_form_id?}] (<=12, shown only when entity has 0 records; clicks prefill inline_composer). \
data must be \"queries.<id>\"; the matching {\"entity\":\"wish\"} query is synthesized from data:{entity} or an entity field. A \"{{title}}\" string template lowers to record_row; a bare component id is kept as a ref. A text empty_state {content} lowers to empty_state with a mirrored title; the canonical empty_state helper key is subtitle (a tolerated description input alias is moved to subtitle); {title,description,action:{label,view}} synthesizes a navigate action. \
get_island_schema also returns view_roots {view_id: root_node_id} (e.g. {\"home\":\"home_page\"}); a view id names a screen while its root node id is the valid parent_id for patch ui.insert_node. Insert metric cards under a metric_grid or append a section under the root, then dry_run_preview before patch_island.";

/// Item109 canonical action dialect: steps wrapper, op tags, data payloads,
/// and the gate-legal row id path (`args.id`).
const ACTIONS_GUIDE: &str = "Actions live in \"actions\" as {\"<id>\":{\"steps\":[ ... ]}}; every action wraps steps (a bare step object is tolerated but prefer steps). Canonical step tags are snake_case op with a data map (NOT type/fields/values): \
{\"op\":\"insert_record\",\"entity\":\"wish\",\"data\":{\"title\":\"{{form.title}}\"}} ; {\"op\":\"update_record\",\"entity\":\"wish\",\"record_id\":\"args.id\",\"data\":{\"done\":true}} ; {\"op\":\"delete_record\",\"entity\":\"wish\",\"record_id\":\"args.id\"}. \
Row update/delete receive the row id as args.id: record.id, item.id, {{record.id}}, {{item.id}} and an unambiguous bare id are aliases rewritten to args.id. Explicit params.* / form.* / state.* / queries.* paths are preserved. Inside list item_template bind the row key with params:{\"id\":\"{{item._id}}\"} and reference the action id. Navigate example: {\"op\":\"navigate\",\"view_id\":\"detail\",\"presentation\":\"sheet\",\"params\":{\"record_id\":\"{{item._id}}\"}}. \
Cross-island steps: {\"op\":\"navigate_island\",\"target_island_id\":\"daily_ledger\",\"view_id\":\"home\",\"params\":{}} ; {\"op\":\"insert_cross_island_record\",\"target_island_id\":\"...\",\"entity\":\"...\",\"data\":{...}} ; {\"op\":\"dispatch_island_action\",\"target_island_id\":\"...\",\"action_id\":\"...\",\"args\":{...}}. \
Forbidden shorthand: a top-level type instead of op, fields/values instead of data, and a bare id on edit pages.";

/// Item109 canonical ViewNode shapes for create-island IR.
const NODES_GUIDE: &str = "View nodes are internally tagged \"type\" in snake_case. Text uses content: {\"type\":\"text\",\"content\":\"正文\"} (props.text is tolerated and copied to content). metric_card REQUIRES label and value: {\"type\":\"metric_card\",\"id\":\"m1\",\"label\":\"数量\",\"value\":\"12\"}; a page-scope value may be a literal or {{state.x}} / {{queries.q.col}}, never a bare row field. record_row uses title/subtitle row templates; containers are section{title?,subtitle?,children}, canonical h_stack/v_stack{spacing?,alignment?,children} (row/column are normalize aliases), metric_grid{columns?,children}. \
Do not emit {\"type\":\"card\"} or stat_group/stat as canonical shapes: that friendly dialect is lowered to metric_card/metric_grid, but prefer the canonical forms. Give nodes stable ids for later patch ops; the page root id is <view>_page (e.g. home_page).";

/// Item109 + Item99 canonical form view, 5 capture presentations, and field dialect.
const FORM_GUIDE: &str = "Capture priority: (1) high-freq presets -> action_chips{children,custom_label?,custom_form?} inline quick bar; (2) natural 1-line log -> form presentation:\"natural_draft\" with sample_prompts:[...]; (3) writing/notes -> form presentation:\"inline_composer\", collapsible:true, trigger_label?, ai_assist_label?; (4) zero-data writing -> empty_state.starter_prompts targeting inline_composer; (5) multi-field/edit -> form presentation:\"compact\" (default). \
Canonical form: {\"type\":\"form\",\"entity\":\"wish\",\"mode\":\"create\",\"presentation\":\"compact\",\"submit_action\":\"add_wish\",\"children\":[{\"type\":\"field_input\",\"field\":\"title\",\"label\":\"标题\",\"input_style\":\"auto\",\"role\":\"default\"}]}. \
Field types are text|number|timestamp|enum|bool (integer aliases number) on schema.entities.<e>.fields.<f> (dialect \"type\", canonical field_type). Always provide localized enum_labels:{key:label} for enum fields. Mark engine-managed fields (order_idx,sort_order,created_at,updated_at) with system:true (and max:null on sort numbers); NEVER expose system:true fields as field_input or read form.<system_field> in submit actions. \
field_input node keys are field,label,placeholder?,input_style?(auto|text|multiline|segmented|pills|dropdown),role?(default|title|body|meta) - never put type/required/min/max/enum_values on field_input. Submit insert reads \"{{form.title}}\" (or form.title); keep existing labels/copy unchanged and never rename field keys.";

/// Item109 + Item99 create_island document contract and hard identity wall.
const CREATE_ISLAND_GUIDE: &str = "create_island takes {\"summary\":\"...\",\"ir_json\":<object or JSON string>} and runs the shared normalize -> strict parse -> bounded repair -> validate pipeline, the same one used by dry_run_preview and patch_island. On success it only parks a SandboxPreview (preview_id \"prev_N\") and writes no head revision. Skeleton: \
{\"ir_version\":\"1.0\",\"meta\":{\"island_id\":\"reading_notes\",\"name\":\"阅读笔记\",\"icon\":\"book.fill\",\"accent\":\"blue\"},\"schema\":{\"entities\":{\"book\":{\"fields\":{\"title\":{\"type\":\"text\",\"required\":true}}}}},\"queries\":{\"book_list\":{\"entity\":\"book\"}},\"actions\":{\"add_book\":{\"steps\":[{\"op\":\"insert_record\",\"entity\":\"book\",\"data\":{\"title\":\"{{form.title}}\"}}]}},\"views\":{\"home\":{\"type\":\"list\",\"data\":\"queries.book_list\",\"item_template\":\"{{title}}\",\"empty_state\":{\"title\":\"暂无书籍\"}}}}. \
meta.island_id is REQUIRED, snake_case of length 2..=48 (e.g. reading_notes); missing it fails INVALID_IR with a recoverable message - add island_id and retry. Missing icon defaults to sparkles, an explicit unrecognized icon falls back to island, and icons never block creation; missing accent defaults to safe blue (indigo remains accepted). A list view requires data plus item_template and empty_state. \
Capture design: pick action_chips(+custom_form) for 1-tap logging, natural_draft for 1-line text logs, inline_composer(+starter_prompts) for writing, compact form for structured edits; mark sort/timestamp metadata fields system:true (never in forms) and always add localized enum_labels on enum fields.";

/// Item118 N8.1: substantive QuerySpec guide (R3 QA found queries returned
/// the generic stub). Every slice stays within the shared 600 est-token cap.
const QUERIES_GUIDE: &str = "QuerySpec lives in \"queries\":{\"<qid>\":{...}}; bind views with \"data\":\"queries.<qid>\" and values with {{queries.<qid>.<col>}}. \
Fields: entity (required schema entity); source_island_id (foreign island; omit it when equal to meta.island_id - self reference is rejected; max one cross-island hop and a cross-island query cannot chain another cross-island query); \
filter (holm-expr string, e.g. \"amount >= 100\"); group_by (single column string); group_alias (optional output alias); \
aggregate (canonical column->expr map, e.g. {\"total\":\"sum(amount)\",\"n\":\"count()\"}); compute (same column->expr map for derived columns); \
order_by {\"expr\":\"total\",\"direction\":\"desc\"} (direction asc|desc); limit (positive integer); fill_empty_buckets {\"kind\":\"last_ndays\",\"days\":30,\"field\":\"ts\"} fills missing time buckets. \
Aggregate calls: sum/avg/count/min/max(field), count() for rows. Structured {op|fn,field} aggregate descriptors are deterministically lowered to these maps. \
A query with exactly one aggregate/compute output column may be referenced bare as {{queries.<qid>}} and is completed to .<col>; multi-column queries must name the column. Queries are read-only; record writes belong to conversation record tools.";

/// Item118 N8.1: chart field guide.
const CHARTS_GUIDE: &str = "Chart node: {\"type\":\"chart\",\"id\":\"c1\",\"chart_type\":\"bar|line|area|pie|horizontal_bar\",\"data\":\"queries.<qid>\",\"x\":\"<category or time column>\",\"y\":\"<value column>\",\"title?\":\"标题\",\"y_label?\":\"数值\",\"threshold_line?\":{...},\"tone?\":\"...\"}. \
The query columns must include x and y (aggregate/group_by queries). Trend charts group_by the time field and use fill_empty_buckets {\"kind\":\"last_ndays\",\"days\":N,\"field\":\"<time field>\"} so gaps render as zero. \
Pie maps x to category and y to value; horizontal_bar ranks categories. KPI numbers use metric_card with {{queries.<qid>.<col>}} instead of a chart. \
For richer marks use visual_plot: mark bar|line|area|point|arc|lollipop|band with data, x, y, band_low/band_high, reference_lines[{value,label?}], annotations[{rule:peak|trough|anomaly|point_index}], title?, y_label?, tone?, cross_filter_key?";

/// Item118 N8.1 + Item99: core component catalog.
const COMPONENTS_GUIDE: &str = "Core view-node tags and exact keys (node type is not a field-type attribute). text {content,style?,tone?}; button {label,action,icon?,style?}; icon_button {icon,label,action}; metric_card REQUIRES label,value (literal or {{state.x}}/{{queries.q.col}}), optional subtitle,tone,variant,target,spark_data; metric_grid {columns?,children}; list REQUIRES data,item_template,empty_state (+on_delete?,sortable?,sort_field?,sortable_filter_state_key?); record_row REQUIRES title (subtitle?,trailing?,badge?,tone?,progress?); section {title?,subtitle?,variant?,children}; field_input keys: field,label,placeholder?,input_style?,role? - field type/required/min/max/enum_values/enum_labels/system live on schema.entities.<e>.fields.<f> (dialect type:text|number|timestamp|enum|bool; canonical field_type), never on the node; empty_state keys: icon?,title,subtitle?,action?,action_label?,starter_prompts? (helper text is subtitle, NOT description); search_bar REQUIRES state_key (+placeholder?); segmented_control REQUIRES state_key,options:[{value,label,icon?}] (+label?); progress_bar REQUIRES current,target as string templates (+label?,subtitle?,show_percentage?,tone?); form {entity,mode:create|edit,submit_action,record_id?,submit_label?,presentation?,collapsible?,trigger_label?,ai_assist_label?,sample_prompts?,children}; action_chips {children,custom_label?,custom_form?}. Canonical stacks are h_stack/v_stack {spacing?,alignment?,children}; row/column are normalize aliases only. Give nodes stable ids. Extended tags (ask by name): heatmap_grid,timeline,kanban_board,quadrant_board,stamp_grid,cover_shelf,media_gallery,image_pinboard,filmstrip,compare_slider,tactile_dial,layout_frame,visual_plot,pebble_jar,living_scene,creative_canvas,live_timer,random_picker,code_diff,log_stream,json_tree,artifact_canvas,node_graph,interval_track.";

/// Item118 N8.1: layout containers and structure constraints.
const LAYOUT_GUIDE: &str = "Layout containers: the views map keys each view id (e.g. home) to one root node; a multi-block root is page {title?,subtitle?,children} (a missing node id is filled as <view_id>_page) or v_stack/h_stack. section {title?,subtitle?,variant?,children} groups a block. CANONICAL stacks are h_stack (horizontal) and v_stack (vertical) with {spacing?,alignment?,children}; row/column are normalize aliases (row->h_stack, column->v_stack); prefer canonical tags. metric_grid {columns?,children} lays KPI cards in 2-4 responsive columns; \
layout_frame {frame_kind:bento_grid|tabs|carousel|view_lens, columns:2..4, children, tabs:[{id,label,icon?}], lenses:[{id,label,mode:kanban|quadrant|shelf|timeline|list}]} builds dashboards. \
Micro card_layout atoms (max depth 3, max 6 children/container, max 16 nodes): row, col, micro_text{value,style?,max_lines?}, micro_badge{label,tone_expr?}, micro_meter{current,target,kind?}, micro_thumb{field,aspect?}, micro_spark{data,mark?}, micro_spacer{weight?}. \
node_style: surface/emphasis/shape/span('1'|'2'|'full')/row_span/pattern/motion. cross_filter links {role:source,channel,value_field} to {role:target,channel,match_field}. Place charts/cards inside sections or grid cells; keep container nesting shallow.";

/// Item118 N8.1 + Item129 A1: expression namespaces, real time/scalar/aggregate builtins, and template scope.
const EXPRESSIONS_GUIDE: &str = "Holm expressions are strings used in filter, aggregate/compute values, order_by.expr and tone_expr. \
Roots: bare row field names (amount, spent_at, title); aggregates sum/avg/min/max(field), count(), streak(ts); scalar math round/floor/ceil/abs/pow/clamp/min(a,b)/max(a,b); \
time functions now(), today(), date(ts), is_today(ts), in_month(ts, offset), day(ts), month(ts), year(ts), days_since(ts), hours_since(ts), format_month(offset); \
text/null if(cond,a,b), coalesce(...), concat(...), len(s), lower(s), contains(s,sub); comparisons == != > >= < <=; boolean && || !. \
Template namespaces: {{queries.<qid>.<col>}} query output columns (single-column query allows bare {{queries.<qid>}}); {{state.<key>}} page state; {{item.<field>}} / {{record.<field>}} inside list item templates; {{form.<field>}} in form submit steps; {{params.<id>}} navigation params; {{args.id}} the row id in record actions. \
Aggregates are legal only inside query aggregate/compute maps; row-level tone_expr forbids them. Keep expressions short and field names from the entity schema.";

/// Item129 A3: cross-island read-only query & island navigation guide (<= 600 est tokens).
const CROSS_ISLAND_GUIDE: &str = "Cross-island read & navigation guide (Archipelago / Overview islands). \
Read-only cross-island queries live in \"queries\":{\"<qid>\":{\"source_island_id\":\"daily_ledger\",\"entity\":\"transaction\",\"filter\":\"is_today(spent_at)\",\"aggregate\":{\"total\":\"sum(amount)\"}}}. \
Do NOT create local mirror entities/tables in schema.entities for read-only cross-island overview islands: schema.entities may be empty \"{}\" and list/metric_card/chart templates directly reference the source island's entity fields (e.g. {{title}}, {{category}}, {{amount}}, {{spent_at}}). \
Read-only cross-island queries and navigate_island require zero write grants (only writes use cross_island_grants). \
Rules: omit source_island_id for local queries (self-reference is rejected); max 1 hop (cannot chain another cross-island query). \
Cross-island navigation step: {\"op\":\"navigate_island\",\"target_island_id\":\"daily_ledger\",\"view_id\":\"home\"} (optional \"params\":{}). \
Cross-island writes (require user grant): {\"op\":\"insert_cross_island_record\",\"target_island_id\":\"...\",\"entity\":\"...\",\"data\":{...}} and {\"op\":\"dispatch_island_action\",\"target_island_id\":\"...\",\"action_id\":\"...\",\"args\":{...}}.";

/// Returns compact, focused IR guide slices on demand (`<= 600` est tokens each).
#[must_use]
pub fn get_ir_guide_slice(topic: &str) -> &'static str {
    // Models often send "patch ops" / "patch-ops" / "Metric Card"; normalize
    // separators and case so the concrete dialect slice is actually selected.
    let key = topic
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '-', '/'], "_");
    match key.as_str() {
        "themes" => THEME_SELECTION_GUIDE,
        "patch_ops" | "patch" | "patch_op" | "patches" | "insert_node" | "add_node"
        | "node_insert" | "op" | "operations" => PATCH_OPS_GUIDE,
        "actions" | "action" | "action_steps" | "steps" => ACTIONS_GUIDE,
        "nodes" | "node" | "view_nodes" | "view_node" => NODES_GUIDE,
        "form" | "forms" | "form_view" | "form_views" | "field_input" => FORM_GUIDE,
        "create_island" | "create" | "island_create" | "create_island_ir" => {
            CREATE_ISLAND_GUIDE
        }
        "views" | "view" | "view_roots" | "schema_views" | "view_root" => VIEWS_GUIDE,
        "metric_card" | "metric" | "metric_grid" | "card" | "stat_row" | "pin_card"
        | "metrics" => PATCH_OPS_GUIDE,
        "queries" | "query" | "query_spec" | "queryspec" | "query_specs" | "aggregations"
        | "aggregation" | "aggregate" | "aggregates" | "filter" | "filters" => QUERIES_GUIDE,
        "charts" | "chart" | "chart_guide" | "plot" | "viz" | "visualization" | "visualisations"
        | "graph" | "charts_guide" => CHARTS_GUIDE,
        "components" | "component" | "core_components" | "widgets" | "widget"
        | "primitives" | "primitives_core" => COMPONENTS_GUIDE,
        "layout" | "layouts" | "layout_containers" | "containers" | "container"
        | "layout_guide" => LAYOUT_GUIDE,
        "expressions" | "expression" | "expr" | "templates" | "template" => EXPRESSIONS_GUIDE,
        "cross_island" | "crossisland" | "navigate_island" | "archipelago" | "overview"
        | "cross_island_query" => CROSS_ISLAND_GUIDE,
        "primitives_creative" => "Creative primitives: heatmap_grid, timeline, kanban_board, quadrant_board, stamp_grid, cover_shelf.",
        "primitives_media" => "Media primitives: media_gallery, image_pinboard, filmstrip.",
        "archetypes" => "Page archetypes (page.archetype): hero_cockpit (hero band + bento KPIs + list), editorial_magazine (serif masthead + single narrative + side notes), artifact_card (centered focus card + compact specs), journey_path (milestone rail + timeline), workbench_split (sidebar filters/lens + main canvas).",
        "node_style" => "ViewNode optional fields: node_style {surface:inherit|card|tinted|translucent|outlined|inverted, emphasis:subtle|default|elevated|hero, shape:theme_default|sharp|rounded|pill|chamfer, span:'1'|'2'|'full', row_span:1|2, pattern:none|dots|grid|diagonal|paper_grain|linen_weave|halftone_soft|terrazzo_subtle, motion:none|spring|float|pulse}; tone_expr (<=256B, row-level forbids aggregates; returns neutral|accent|positive|warning|critical|danger). Variants: metric_card (tile|hero|gauge|ring|spark|ticker), record_row (list|ticket|card|bubble|compact), section (card|bare|notebook|terminal).",
        "layout_v1" => "layout_frame: frame_kind bento_grid|tabs|carousel|view_lens, columns 2..4, state_key, data, tabs[{id,label,icon?}], lenses[{id,label,mode:kanban|quadrant|shelf|timeline|list,...}], snap, card_layout, children. cross_filter: {role:'source',channel,value_field} or {role:'target',channel,match_field} (ephemeral in-memory, no self-loop).",
        "micro_atoms" => "card_layout micro-atoms (max depth 3, max 6 children/container, max 16 nodes): row{spacing?,children}, col{spacing?,children}, micro_text{value,style?,max_lines?:1..3,tone_expr?}, micro_badge{label,icon?,tone_expr?}, micro_meter{current,target,kind?:bar|ring|dots,tone_expr?}, micro_thumb{field,aspect?:square|portrait|landscape}, micro_spark{data,mark?:line|bar|area,tone_expr?}, micro_spacer{weight?:1..4}.",
        "visual_plot" => "visual_plot: mark bar|line|area|point|arc|lollipop|band, data queries.<id>, x, y, band_low?, band_high? (required for band), reference_lines[{value,label?,tone?,dashed?}], annotations[{rule:peak|trough|anomaly|point_index,...}], title?, y_label?, tone?, cross_filter_key?, on_select?.",
        "living_primitives" => "pebble_jar: data, label_field, value_field?, date_field?, tone_field?, capacity<=60, jar_shape mason|flask|pill, shake_enabled?, on_pebble_tap?. living_scene: scene_kind live_vector|living_diorama, vector_preset liquid_cup|sprout_pot|budget_orb, value_expr?, max_expr?, secondary_expr?, diorama_rules[{aspect:flourish|weather|warmth|activity,expr,target_state?}]. creative_canvas: canvas_kind moodboard|native_sketch, data?, media_field?, caption_field?, x_field?, y_field?, angle_field?, sticker_field?, base_attachment_id?, on_save_sketch?, on_move_item?.",
        "dev_primitives" | "code_diff" | "log_stream" | "json_tree" => "code_diff: title?, file_path?, language?, view_mode unified|split, source_query?, diff_text?|before_text+after_text|diff_field?, max_lines<=400. log_stream: title?, source_query?, entries[]|raw_log?|log_field?|message_field?, default_collapsed?, show_level_filter?, max_lines<=500. json_tree: title?, source_query?, json_field?|json_text?, initial_expand_depth 0..6, searchable?, max_nodes<=500.",
        "command_primitives" | "artifact_canvas" | "node_graph" | "interval_track" => "IR v1.2 universal command primitives. artifact_canvas: title?, mode single|compare|gallery, items[1..8]{id,label,attachment_id?|local_image_path?,before_attachment_id?|before_local_image_path?,before_label?,after_label?,caption?}, checks[0..12]{id,label,status:pass|fail|warn|pending,detail?}, allow_pin_annotations?. node_graph: title?, layout dag|state|layers, direction lr|tb, nodes[1..24]{id,label,subtitle?,group?,status:healthy|active|warn|error|idle,detail?,badges[0..4]}, edges[0..48]{from,to,label?,style:solid|dashed}, selectable?. interval_track: title?, mode waterfall|swimlane|gantt, total_ms?, unit_label?, intervals[1..60]{id,parent_id?,lane?,label,start_ms,duration_ms,status:ok|warn|error|running,metric_badge?,detail?}.",
        _ => "Island IR sections: meta, theme, entities, state, queries, actions, views, reminders. Keep IDs snake_case.",
    }
}

fn load_head_revision_ir(
    storage: &HolmStorage,
    island_id: &str,
) -> Result<(String, i64, IslandIr), String> {
    let head = storage
        .get_head_revision(island_id)
        .map_err(|e| e.to_string())?;
    let ir: IslandIr = serde_json::from_str(&head.ir_json).map_err(|e| e.to_string())?;
    Ok((head.rev_id, head.schema_rev, ir))
}

fn load_head_ir(storage: &HolmStorage, island_id: &str) -> Result<(i64, IslandIr), String> {
    let (_, schema_rev, ir) = load_head_revision_ir(storage, island_id)?;
    Ok((schema_rev, ir))
}

fn parse_preview_seq(preview_id: &str) -> u64 {
    preview_id
        .strip_prefix("prev_")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

/// Finds the latest unapplied edit `SandboxPreview` for `island_id` whose `base_rev_id`
/// matches the committed `head_rev_id`, returning `(preview_id, candidate_ir)`.
fn find_latest_matching_edit_preview(
    state: &AgentToolState,
    island_id: &str,
    head_rev_id: &str,
) -> Option<(String, IslandIr)> {
    state
        .pending
        .iter()
        .filter_map(|(pid, item)| match item {
            AgentPendingItem::SandboxPreview {
                island_id: Some(id),
                candidate_ir_json,
                is_create: false,
                base_rev_id: Some(base_rev),
                ..
            } if id == island_id && base_rev == head_rev_id => {
                serde_json::from_str::<IslandIr>(candidate_ir_json)
                    .ok()
                    .map(|ir| (parse_preview_seq(pid), pid.clone(), ir))
            }
            _ => None,
        })
        .max_by(|(seq_a, id_a, _), (seq_b, id_b, _)| seq_a.cmp(seq_b).then_with(|| id_a.cmp(id_b)))
        .map(|(_, pid, ir)| (pid, ir))
}

/// Removes stale edit `SandboxPreview` entries for `island_id` whose `base_rev_id` no longer
/// matches the committed `head_rev_id`. Valid previews for the current head are preserved.
fn prune_stale_edit_previews(state: &mut AgentToolState, island_id: &str, head_rev_id: &str) {
    state.pending.retain(|_, item| match item {
        AgentPendingItem::SandboxPreview {
            island_id: Some(id),
            is_create: false,
            base_rev_id,
            ..
        } if id == island_id => base_rev_id.as_deref() == Some(head_rev_id),
        _ => true,
    });
}

/// Removes superseded edit `SandboxPreview` entries for `island_id` after a newer preview
/// succeeds, keeping at most one latest unapplied edit preview per island.
fn prune_superseded_edit_previews(
    state: &mut AgentToolState,
    island_id: &str,
    keep_preview_id: &str,
) {
    state.pending.retain(|pid, item| match item {
        AgentPendingItem::SandboxPreview {
            island_id: Some(id),
            is_create: false,
            ..
        } if id == island_id => pid == keep_preview_id,
        _ => true,
    });
}

struct ForbiddenListKeyHit {
    op_index: usize,
    op_name: String,
    node_id: Option<String>,
    bad_key: &'static str,
}

fn find_forbidden_list_action_key_in_node(
    node: &Value,
    op_index: usize,
    op_name: &str,
) -> Option<ForbiddenListKeyHit> {
    match node {
        Value::Object(map) => {
            let is_list = map
                .get("type")
                .and_then(Value::as_str)
                .map(|t| t.trim().to_ascii_lowercase())
                .is_some_and(|t| matches!(t.as_str(), "list" | "record_list"));
            if is_list {
                for bad_key in ["row_actions", "item_actions"] {
                    if map.contains_key(bad_key) {
                        let node_id = map.get("id").and_then(Value::as_str).map(str::to_string);
                        return Some(ForbiddenListKeyHit {
                            op_index,
                            op_name: op_name.to_string(),
                            node_id,
                            bad_key,
                        });
                    }
                }
            }
            for child_key in ["children", "item_template", "empty_state", "toolbar"] {
                if let Some(child) = map.get(child_key) {
                    if let Some(hit) =
                        find_forbidden_list_action_key_in_node(child, op_index, op_name)
                    {
                        return Some(hit);
                    }
                }
            }
            None
        }
        Value::Array(items) => {
            for item in items {
                if let Some(hit) = find_forbidden_list_action_key_in_node(item, op_index, op_name) {
                    return Some(hit);
                }
            }
            None
        }
        _ => None,
    }
}

/// Item130 A2: recursively inspects `ui.replace_node.new_node` and `ui.insert_node.node`
/// (including nested `children`/`item_template`/`empty_state`/`toolbar`) for unknown
/// `row_actions` or `item_actions` keys on `list`/`record_list` nodes before serde drops them.
fn find_forbidden_list_action_key_in_ops(ops_val: &Value) -> Option<ForbiddenListKeyHit> {
    let ops = ops_val.as_array()?;
    for (idx, op) in ops.iter().enumerate() {
        let Some(obj) = op.as_object() else {
            continue;
        };
        let op_tag = obj
            .get("op")
            .or_else(|| obj.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("");
        match op_tag {
            "ui.replace_node" | "replace_node" => {
                if let Some(new_node) = obj.get("new_node").or_else(|| obj.get("node")) {
                    if let Some(hit) = find_forbidden_list_action_key_in_node(new_node, idx, op_tag)
                    {
                        return Some(hit);
                    }
                }
            }
            "ui.insert_node" | "insert_node" | "add_node" => {
                if let Some(node) = obj.get("node") {
                    if let Some(hit) = find_forbidden_list_action_key_in_node(node, idx, op_tag) {
                        return Some(hit);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn forbidden_list_action_key_output(
    tool_name: &str,
    side_effect: AgentToolSideEffect,
    hit: &ForbiddenListKeyHit,
) -> AgentToolOutput {
    let target_desc = match hit.node_id.as_deref() {
        Some(id) => format!("ops[{}] ({}, node `{id}`)", hit.op_index, hit.op_name),
        None => format!("ops[{}] ({})", hit.op_index, hit.op_name),
    };
    let msg = format!(
        "{target_desc} 的 list 节点包含未知字段 `{}`，Holm IR 的 list 节点没有 `row_actions`/`item_actions` 字段（反序列化会被静默丢弃，不会生成任何行内按钮）。\
         请改用 canonical 写法：将 `item_template` 写成 `v_stack([record_row(on_tap=...), h_stack([icon_button(...)])])`，\
         和/或使用 `list.on_delete`（参数 `params:{{\"id\":\"{{{{item._id}}}}\"}}`）。本次未写入数据库，也未覆盖前次预览。",
        hit.bad_key
    );
    let payload = json!({
        "code": "INVALID_PATCH",
        "field": hit.bad_key,
        "op_index": hit.op_index,
        "op": hit.op_name,
        "node_id": hit.node_id,
        "error": msg,
    });
    AgentToolOutput {
        tool_name: tool_name.to_string(),
        ok: false,
        side_effect,
        error_code: Some("INVALID_PATCH".to_string()),
        payload_json: payload.to_string(),
        undo_token: None,
        preview_id: None,
    }
}

pub(crate) fn strip_record_sync_meta(payload: &BTreeMap<String, Value>) -> Map<String, Value> {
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

/// Canonicalizes the model's richer batch-item contract into the runtime's
/// `op` + `fields` shape. Captured G19 calls emit
/// `{action:"update"|"add", record_id?, old?, new:{...}}` while the canonical
/// tool contract is `{op:"create"|"update"|"delete", fields:{...}}`. The
/// mapping is unambiguous and only fills missing keys, never dropping data.
fn canonicalize_batch_item(raw: &Value) -> Value {
    let mut obj = match raw.as_object() {
        Some(map) => map.clone(),
        None => return raw.clone(),
    };
    let op_raw = obj
        .get("op")
        .or_else(|| obj.get("action"))
        .or_else(|| obj.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let op_normalized = op_raw.trim().to_ascii_lowercase().replace('-', "_");
    let op = match op_normalized.as_str() {
        "add" | "new" | "create" | "insert" => "create",
        // Captured G19 first-call dialect names the single-record tools as
        // batch actions (`add_record`/`update_record`). These are item action
        // aliases only; the standalone `add_record`/`update_record` tools are
        // unaffected because this mapping runs inside batch-item canonicalization.
        "add_record" | "insert_record" | "create_record" | "new_record" => "create",
        "edit" | "modify" | "update" | "patch" | "set" => "update",
        "update_record" | "edit_record" | "modify_record" | "patch_record" | "change_record"
        | "set_record" => "update",
        "remove" | "delete" | "destroy" => "delete",
        "delete_record" | "remove_record" | "destroy_record" => "delete",
        other => other,
    };
    if !op_raw.is_empty() {
        obj.insert("op".to_string(), Value::String(op.to_string()));
    }
    if !obj.contains_key("fields") {
        if let Some(fields) = obj
            .get("new")
            .or_else(|| obj.get("changes"))
            .or_else(|| obj.get("data"))
            .and_then(Value::as_object)
        {
            let mut f = fields.clone();
            f.remove("record_id");
            f.remove("id");
            obj.insert("fields".to_string(), Value::Object(f));
        }
    }
    // Captured G19 renders each changed field as an explicit old/new diff
    // (`fields: { amount: { old: 28.5, new: 20 } }`). The storage update path
    // merges `fields` verbatim, so without lowering the wrapper the column
    // would persist the diff object instead of the new scalar and the numeric
    // projection would be lost. Unambiguous old/new envelopes lower to `new`.
    if let Some(fields) = obj.get_mut("fields").and_then(Value::as_object_mut) {
        for value in fields.values_mut() {
            let lowered = value
                .as_object()
                .filter(|diff| diff.contains_key("old") && diff.contains_key("new"))
                .and_then(|diff| diff.get("new").cloned());
            if let Some(new_value) = lowered {
                *value = new_value;
            }
        }
    }
    Value::Object(obj)
}

/// Item118 N1: render schema-on-write field errors as a bounded, recoverable
/// tool error. The payload carries structured `{entity, field_path, code,
/// message}` entries (no Rust `Debug`/raw schema leakage) so the model can fix
/// specific fields and the UI can present a stable message.
fn record_fields_error_output(
    tool_name: &str,
    side_effect: AgentToolSideEffect,
    entity: &str,
    errors: &[holm_runtime::value::RecordFieldError],
) -> AgentToolOutput {
    let error_values: Vec<Value> = errors
        .iter()
        .map(holm_runtime::value::RecordFieldError::to_json_value)
        .collect();
    let first = errors
        .first()
        .map(|e| e.message.clone())
        .unwrap_or_else(|| format!("实体 `{entity}` 字段校验失败"));
    let payload = json!({
        "code": "INVALID_RECORD_FIELDS",
        "entity": entity,
        "errors": error_values,
        "error": first,
    });
    AgentToolOutput {
        tool_name: tool_name.to_string(),
        ok: false,
        side_effect,
        error_code: Some("INVALID_RECORD_FIELDS".to_string()),
        payload_json: payload.to_string(),
        undo_token: None,
        preview_id: None,
    }
}

/// Item118 N5.3: detect record-write verbs placed directly in the top-level
/// `dry_run_preview` ops array. Only each op element's OWN `op`/`type`/`action`
/// tag is inspected — nested `action.steps` (where `add_record` is a legitimate
/// action-step alias lowered to `insert_record`) are intentionally not
/// descended into.
fn top_level_record_write_verb(ops_raw: &Value) -> Option<String> {
    let ops = ops_raw.as_array()?;
    for op in ops {
        let Some(obj) = op.as_object() else { continue };
        for tag_key in ["op", "type", "action"] {
            let Some(tag) = obj.get(tag_key).and_then(Value::as_str) else {
                continue;
            };
            let normalized = tag.trim().to_ascii_lowercase().replace('-', "_");
            // Dotted tags are IR patch ops (`ui.insert_node`, ...); the record
            // tool family is the bare `<verb>_record` naming.
            if !normalized.contains('.') && normalized.ends_with("_record") {
                return Some(tag.trim().to_string());
            }
        }
    }
    None
}

/// Accepts `ir_json` / `candidate_ir_json` as either the documented JSON
/// string or a parsed JSON object/array (the evaluator schema historically
/// declared OBJECT and models emit objects). Returns compact JSON text.
fn coerce_ir_json_arg(args: &Value, key: &str) -> Option<String> {
    match args.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(v @ (Value::Object(_) | Value::Array(_))) => serde_json::to_string(v).ok(),
        _ => None,
    }
}

/// Item109: shared bounded candidate-IR normalization stage used by
/// `create_island`, `dry_run_preview` (candidate branch) and `patch_island`.
///
/// Every model-supplied candidate goes through the same L0/L1 JSON pipeline
/// (fences, dialect lowering, deterministic repairs) capped at
/// [`crate::MAX_REPAIRS_PER_ROUND`]. Raw `serde_json::from_str` of a
/// candidate is forbidden in tool handlers.
pub(crate) fn normalize_candidate_json(
    raw: &str,
    base_ir: Option<&IslandIr>,
) -> Result<NormalizedOutput, String> {
    normalize_output(raw, &crate::NormalizeContext::new(base_ir))
        .map_err(|e| render_normalize_error(e.as_ref()))
}

/// Item109 P1-1: render a sanitized [`holm_validator::DiagnosticError`] as
/// compact JSON for tool output. `DiagnosticError` derives `Debug` but has no
/// `Display`; `{e:?}` emitted the raw Rust struct dump (`DiagnosticError {
/// gate: ..., path: ... }`), leaking internal field layout. The type is
/// `Serialize` with bounded sanitized strings, so JSON is the stable,
/// model-actionable rendering that never dumps the raw schema.
pub(crate) fn render_normalize_error(e: &holm_validator::DiagnosticError) -> String {
    serde_json::to_string(e).unwrap_or_else(|_| format!("[gate{} {}] {}", e.gate, e.code, e.hint))
}

/// Item109: shared bounded typed-IR repair stage. Runs after the strict
/// parse and before Gates 1..=4 so alias/record-id repairs apply identically
/// in create / dry-run / patch flows. Returns the applied repair records.
pub(crate) fn repair_parsed_candidate(
    base_ir: Option<&IslandIr>,
    ir: &mut IslandIr,
) -> Vec<crate::AppliedRepair> {
    crate::normalize::auto_repair_candidate_ir_with_budget(
        base_ir,
        ir,
        crate::MAX_REPAIRS_PER_ROUND,
    )
}

/// Item109: one-call convenience for the full shared pipeline
/// (JSON normalization -> strict parse -> bounded typed repair).
pub(crate) fn prepare_candidate_ir(
    raw: &str,
    base_ir: Option<&IslandIr>,
) -> Result<(Value, IslandIr, usize), String> {
    let normalized = normalize_candidate_json(raw, base_ir)?;
    let mut ir: IslandIr = serde_json::from_value(normalized.value.clone())
        .map_err(|e| crate::normalize::bounded_ir_parse_error(&e))?;
    let typed = repair_parsed_candidate(base_ir, &mut ir);
    Ok((normalized.value, ir, typed.len()))
}

/// Resolves declarative `metric_card` `value.aggregate` bindings across patch ops while
/// skipping `query.*` ops, whose `aggregate` field is a `QuerySpec` aggregation map/descriptor
/// rather than a metric-card grounding wrapper.
fn resolve_patch_ops_aggregate_bindings(
    storage: &HolmStorage,
    ops_val: &mut Value,
    now_ms: i64,
    tz_offset_secs: i32,
) -> crate::metric_bindings::BindingReport {
    let is_query_op = |item: &Value| -> bool {
        let raw = item
            .get("op")
            .or_else(|| item.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let collapsed: String = raw
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        matches!(
            collapsed.as_str(),
            "queryupsert" | "upsertquery" | "updatequery" | "setquery" | "queryremove"
        )
    };
    if let Value::Array(items) = ops_val {
        let mut combined = crate::metric_bindings::BindingReport::default();
        for item in items.iter_mut() {
            if is_query_op(item) {
                continue;
            }
            let sub = resolve_aggregate_bindings(storage, item, now_ms, tz_offset_secs);
            combined.resolved.extend(sub.resolved);
            combined.unresolved.extend(sub.unresolved);
        }
        combined
    } else {
        resolve_aggregate_bindings(storage, ops_val, now_ms, tz_offset_secs)
    }
}

/// Parses [`LayoutTweakOp`] from tool arguments.
///
/// The runtime enum is internally tagged (`{"kind":"set_page_layout",...}`),
/// but the exposed tool schema documents a flatter shape (`op:"set_columns"`
/// plus sibling `view_id`/`node_id`/`columns`). Models emit that flat shape
/// (captured G12 calls), so map the documented aliases to the typed enum.
fn parse_layout_tweak_op(args: &Value) -> Result<LayoutTweakOp, String> {
    let op_val = args.get("op").cloned().unwrap_or(Value::Null);
    if op_val.is_object() {
        return serde_json::from_value(op_val).map_err(|e| format!("invalid layout tweak op: {e}"));
    }
    let raw = op_val.as_str().ok_or_else(|| {
        "op required: flat string (e.g. \"set_columns\") or tagged object {kind:...}".to_string()
    })?;
    let name = raw.trim().to_ascii_lowercase().replace('-', "_");
    let view_id = args
        .get("view_id")
        .and_then(Value::as_str)
        .unwrap_or("home")
        .to_string();
    let node_id = args
        .get("node_id")
        .or_else(|| args.get("target_node_id"))
        .or_else(|| args.get("target"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let columns_count = |key: &str| -> Option<u8> {
        args.get(key).and_then(|v| match v {
            Value::Number(n) => n.as_u64().map(|n| n as u8),
            Value::String(s) => s.parse::<u8>().ok(),
            _ => None,
        })
    };
    let layout_from_count = |n: Option<u8>| -> DesktopLayout {
        match n {
            Some(1) => DesktopLayout::SingleColumn,
            Some(3) | Some(4) => DesktopLayout::Split,
            _ => DesktopLayout::TwoColumn,
        }
    };
    let normalize_enum =
        |raw: &str| -> String { raw.trim().to_ascii_lowercase().replace('-', "_") };
    Ok(match name.as_str() {
        "set_page_layout" | "set_layout" | "page_layout" | "layout" => {
            let layout = match args.get("layout").and_then(Value::as_str) {
                Some(s) => {
                    let norm = normalize_enum(s);
                    serde_json::from_str::<DesktopLayout>(&format!("\"{norm}\""))
                        .map_err(|e| format!("invalid layout: {e}"))?
                }
                None => layout_from_count(
                    columns_count("columns").or_else(|| columns_count("column_count")),
                ),
            };
            LayoutTweakOp::SetPageLayout { view_id, layout }
        }
        "set_columns" | "set_grid_columns" | "grid_columns" | "columns" => match node_id {
            Some(nid) => LayoutTweakOp::SetGridColumns {
                view_id,
                node_id: nid,
                columns: columns_count("columns")
                    .or_else(|| columns_count("count"))
                    .unwrap_or(2),
            },
            // No target node: "把首页改成双列布局" is a page-level layout request.
            None => LayoutTweakOp::SetPageLayout {
                view_id,
                layout: layout_from_count(columns_count("columns")),
            },
        },
        "set_node_column" | "set_column" | "node_column" => {
            let nid = node_id.ok_or_else(|| "node_id required for set_node_column".to_string())?;
            let column = match args.get("column").and_then(Value::as_str) {
                Some(s) => {
                    let norm = normalize_enum(s);
                    serde_json::from_str::<DesktopColumn>(&format!("\"{norm}\""))
                        .map_err(|e| format!("invalid column: {e}"))?
                }
                None => DesktopColumn::Full,
            };
            LayoutTweakOp::SetNodeColumn {
                view_id,
                node_id: nid,
                column,
            }
        }
        "rename_node" | "set_title" | "rename" => {
            let nid = node_id.ok_or_else(|| "node_id required for rename_node".to_string())?;
            let title = args
                .get("new_title")
                .or_else(|| args.get("title"))
                .or_else(|| args.get("new_name"))
                .and_then(Value::as_str)
                .ok_or_else(|| "new_title required for rename_node".to_string())?
                .to_string();
            LayoutTweakOp::RenameNode {
                view_id,
                node_id: nid,
                new_title: title,
            }
        }
        "remove_node" | "delete_node" | "remove" => {
            let nid = node_id.ok_or_else(|| "node_id required for remove_node".to_string())?;
            LayoutTweakOp::RemoveNode {
                view_id,
                node_id: nid,
            }
        }
        "move_node_up" | "move_up" => {
            let nid = node_id.ok_or_else(|| "node_id required for move_node_up".to_string())?;
            LayoutTweakOp::MoveNodeUp {
                view_id,
                node_id: nid,
            }
        }
        "move_node_down" | "move_down" => {
            let nid = node_id.ok_or_else(|| "node_id required for move_node_down".to_string())?;
            LayoutTweakOp::MoveNodeDown {
                view_id,
                node_id: nid,
            }
        }
        "set_chart_type" | "chart_type" => {
            let nid = node_id.ok_or_else(|| "node_id required for set_chart_type".to_string())?;
            let ct = args
                .get("chart_type")
                .and_then(Value::as_str)
                .ok_or_else(|| "chart_type required".to_string())?;
            let norm = normalize_enum(ct);
            let chart_type = serde_json::from_str::<ChartType>(&format!("\"{norm}\""))
                .map_err(|e| format!("invalid chart_type: {e}"))?;
            LayoutTweakOp::SetChartType {
                view_id,
                node_id: nid,
                chart_type,
            }
        }
        other => return Err(format!("unsupported layout op: {other}")),
    })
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
            // Today Space is the fixed pin-tile aggregation surface, not an
            // editable island with its own head IR. Models resolving the G24
            // "钉到今日空间" target ask for its schema first; a hard NOT_FOUND
            // became a spurious no_tool_error. Return an ok routing descriptor
            // that names the real source islands (with stable view-root refs)
            // and explains the confirm -> pin tile product flow. The actual
            // tile write is host/FFI `upsert_today_space_pin` after confirmation.
            if matches!(
                island_id,
                "today_space" | "today" | "today-space" | "today_space_pin" | "今日空间" | "今日"
            ) {
                let mut source_islands = Vec::new();
                if let Ok(rows) = storage.list_islands() {
                    for row in rows {
                        let mut entry = json!({
                            "island_id": row.island_id,
                            "name": row.name,
                        });
                        // Best-effort stable node reference per view so the
                        // preview patch can target the legal parent node.
                        if let Ok((_, ir)) = load_head_ir(storage, &row.island_id) {
                            let view_roots: BTreeMap<String, String> = ir
                                .views
                                .iter()
                                .map(|(vid, root)| (vid.clone(), root.id.clone()))
                                .collect();
                            if let Some(obj) = entry.as_object_mut() {
                                obj.insert(
                                    "views".to_string(),
                                    Value::Array(
                                        ir.views.keys().cloned().map(Value::String).collect(),
                                    ),
                                );
                                obj.insert("view_roots".to_string(), json!(view_roots));
                            }
                        }
                        source_islands.push(entry);
                    }
                }
                return AgentToolOutput::ok(
                    tool_name,
                    meta.side_effect,
                    json!({
                        "island_id": "today_space",
                        "surface": "today_space_pin",
                        "kind": "pin_surface",
                        "routing": "today_space_is_not_editable_island",
                        "guidance": "今日空间是固定的瓦片聚合面。请先按实际来源岛与稳定 view_roots 引用，用 patch_island/dry_run_preview 产生指标卡预览；经用户确认后由宿主把来源岛钉为今日空间瓦片（upsert_today_space_pin）。目标来源岛从当前上下文与 source_islands 解析。",
                        "source_islands": source_islands,
                        "pin_tile_api": "upsert_today_space_pin(island_id, sort_order, tile_span, show_live_vector, pinned_at)",
                    }),
                    None,
                    None,
                );
            }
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
                    // Stable node reference per view: the value of `views[vid]`
                    // is the root ViewNode, whose id is the legal parent_id for
                    // ui.insert_node (G24: models wrongly used the view id "home").
                    let view_roots: BTreeMap<String, String> = ir
                        .views
                        .iter()
                        .map(|(vid, root)| (vid.clone(), root.id.clone()))
                        .collect();
                    let queries: BTreeMap<String, Value> = ir
                        .queries
                        .iter()
                        .map(|(qid, qspec)| {
                            let remote_entity = qspec
                                .source_island_id
                                .as_deref()
                                .and_then(|src| load_head_ir(storage, src).ok())
                                .and_then(|(_, target_ir)| {
                                    target_ir.schema.entities.get(&qspec.entity).cloned()
                                });
                            let entity_spec = if qspec.source_island_id.is_some() {
                                remote_entity.as_ref()
                            } else {
                                ir.schema.entities.get(&qspec.entity)
                            };
                            let output_columns: Vec<String> =
                                holm_runtime::query_output_columns(qspec, entity_spec)
                                    .into_iter()
                                    .collect();
                            let mut qobj = Map::new();
                            qobj.insert("entity".to_string(), json!(qspec.entity));
                            if let Some(ref src) = qspec.source_island_id {
                                qobj.insert("source_island_id".to_string(), json!(src));
                            }
                            if let Some(ref flt) = qspec.filter {
                                qobj.insert("filter".to_string(), json!(flt));
                            }
                            if let Some(ref gb) = qspec.group_by {
                                qobj.insert("group_by".to_string(), json!(gb));
                            }
                            if !qspec.aggregate.is_empty() {
                                qobj.insert("aggregate".to_string(), json!(qspec.aggregate));
                            }
                            qobj.insert("output_columns".to_string(), json!(output_columns));
                            (qid.clone(), Value::Object(qobj))
                        })
                        .collect();
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({
                            "island_id": island_id,
                            "name": ir.meta.name,
                            "schema_rev": schema_rev,
                            "theme": ir.theme,
                            "entities": entities,
                            "queries": queries,
                            "views": view_ids,
                            "view_roots": view_roots,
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
            // Shared strict core with metric cards: same window/field/filter
            // semantics, same calendar rules and the same error codes.
            let spec = args.as_object().cloned().unwrap_or_default();
            match aggregate_query::execute_spec(storage, &spec, ctx.now_ms, ctx.tz_offset_secs) {
                Ok(out) => {
                    // Backward-compatible scalar `value` wire field.
                    let value: Value = match out.fn_name.as_str() {
                        "latest" => out
                            .latest
                            .as_ref()
                            .map(|r| json!(strip_record_sync_meta(&r.payload)))
                            .unwrap_or(Value::Null),
                        // Preserve the historical wire type: count is an
                        // integer, not an f64 (consumers use as_u64).
                        "count" => json!(out.matched_rows),
                        _ => out.number.map(|n| json!(n)).unwrap_or(Value::Null),
                    };
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({
                            "island_id": out.island_id,
                            "entity": out.entity,
                            "metric": out.fn_name,
                            "fn": out.fn_name,
                            "field": out.field,
                            "value": value,
                            "window": out.window,
                            "matched_rows": out.matched_rows,
                            "numeric_values": out.numeric_values,
                            "groups": out.groups,
                            "top_group": out.top_group,
                        }),
                        None,
                        None,
                    )
                }
                Err(e) => {
                    AgentToolOutput::err(tool_name, meta.side_effect, e.code.as_str(), e.message)
                }
            }
        }
        "prepare_pin_mini_widget" => {
            // Design v2 production pin. Every value is computed by the shared
            // strict aggregate core; a REAL MiniWidgetPayload with provenance is
            // built and run through Gate 1-4 + dry run with zero SQLite writes.
            // The exact commit spec is parked as a pending preview and only
            // commit_pin (explicit confirmation) touches formal storage.
            match crate::pin_lifecycle::build_and_prepare_pin(
                storage,
                &args,
                ctx.now_ms,
                ctx.tz_offset_secs,
            ) {
                Ok(mut built) => {
                    // The host/FFI dispatch carries the active chat session on
                    // the context. Seed the commit spec so the provenance
                    // message is appended to that conversation. Eval engines
                    // that omit a session inject one at confirm instead.
                    if built.spec.session_id.is_none() {
                        built.spec.session_id = ctx.session_id.clone();
                    }
                    let preview_id = state.insert_pending(AgentPendingItem::PinMiniWidget {
                        spec: built.spec.clone(),
                    });
                    let mut out = crate::pin_lifecycle::prepare_output_json(&built);
                    if let Some(obj) = out.as_object_mut() {
                        obj.insert("preview_id".to_string(), json!(preview_id));
                    }
                    AgentToolOutput::ok(tool_name, meta.side_effect, out, None, Some(preview_id))
                }
                Err(e) => {
                    AgentToolOutput::err(tool_name, meta.side_effect, e.code.as_str(), e.message)
                }
            }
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
                    "error": format!(
                        "实体 `{entity}` 存在未定义字段: {}；请改用 schema 中已有的字段，或先更新实体 schema",
                        unknown_owned.join(", ")
                    ),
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
            if let Some(guard_err) = validate_ledger_amount_guard(
                tool_name,
                meta.side_effect,
                island_id,
                entity,
                fields_obj,
                ctx,
            ) {
                return guard_err;
            }
            // Item118 N1: uniform schema-on-write normalization/validation.
            // Canonical storage JSON (timestamp int ms, bool bool, defaults
            // backfilled, enums/min/max enforced) before the insert.
            let raw_payload: BTreeMap<String, Value> = fields_obj
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let mut payload = match holm_runtime::value::normalize_record_payload(
                entity,
                entity_spec,
                &raw_payload,
                true,
                ctx.tz_offset_secs,
            ) {
                Ok(normalized) => normalized,
                Err(field_errors) => {
                    return record_fields_error_output(
                        tool_name,
                        meta.side_effect,
                        entity,
                        &field_errors,
                    );
                }
            };
            if let Err(e) = holm_runtime::fill_system_fields_json_for_insert(
                storage,
                island_id,
                entity,
                entity_spec,
                &mut payload,
                ctx.now_ms,
                &mut BTreeMap::new(),
            ) {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "STORAGE_ERROR",
                    e.to_string(),
                );
            }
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
                let names = unknown_fields
                    .iter()
                    .map(|field| field.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "INVALID_ARG",
                    format!("实体 `{entity}` 存在未定义字段: {names}"),
                );
            }
            if let Some(guard_err) = validate_ledger_amount_guard(
                tool_name,
                meta.side_effect,
                island_id,
                entity,
                fields_obj,
                ctx,
            ) {
                return guard_err;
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
            // Item118 N1: normalize only explicit update fields (no default
            // backfill); required fields may not be set to null.
            let raw_partial: BTreeMap<String, Value> = fields_obj
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let mut partial = match holm_runtime::value::normalize_record_payload(
                entity,
                entity_spec,
                &raw_partial,
                false,
                ctx.tz_offset_secs,
            ) {
                Ok(normalized) => normalized,
                Err(field_errors) => {
                    return record_fields_error_output(
                        tool_name,
                        meta.side_effect,
                        entity,
                        &field_errors,
                    );
                }
            };
            if entity_spec
                .fields
                .get("updated_at")
                .is_some_and(|f| f.system && f.field_type == holm_ir::FieldType::Timestamp)
                && !partial.contains_key("updated_at")
            {
                partial.insert("updated_at".to_string(), json!(ctx.now_ms));
            }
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
            let mut sys_counters: BTreeMap<(String, String, String), f64> = BTreeMap::new();
            for raw_item in items {
                // The model frequently emits the richer old/new diff contract
                // (`action:"update"|"add"`, `new:{...}`) rather than the canonical
                // `op` + `fields`. Normalize that unambiguous alias shape before validation.
                let item = canonicalize_batch_item(raw_item);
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
                        // Item118 N1: batch create items validate against the
                        // head IR entity schema before the preview is built.
                        let Some(entity_spec) = ir.schema.entities.get(entity) else {
                            return AgentToolOutput::err(
                                tool_name,
                                meta.side_effect,
                                "NOT_FOUND",
                                format!("entity not found: {entity}"),
                            );
                        };
                        let fields = item
                            .get("fields")
                            .and_then(Value::as_object)
                            .cloned()
                            .unwrap_or_default();
                        if let Some(fields_map) = item.get("fields").and_then(Value::as_object) {
                            if let Some(mut guard_err) = validate_ledger_amount_guard(
                                "add_record",
                                meta.side_effect,
                                island_id,
                                entity,
                                fields_map,
                                ctx,
                            ) {
                                guard_err.tool_name = tool_name.to_string();
                                return guard_err;
                            }
                        }
                        let raw_fields: BTreeMap<String, Value> =
                            fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                        let mut fields = match holm_runtime::value::normalize_record_payload(
                            entity,
                            entity_spec,
                            &raw_fields,
                            true,
                            ctx.tz_offset_secs,
                        ) {
                            Ok(normalized) => normalized,
                            Err(field_errors) => {
                                return record_fields_error_output(
                                    tool_name,
                                    meta.side_effect,
                                    entity,
                                    &field_errors,
                                );
                            }
                        };
                        if let Err(e) = holm_runtime::fill_system_fields_json_for_insert(
                            storage,
                            island_id,
                            entity,
                            entity_spec,
                            &mut fields,
                            ctx.now_ms,
                            &mut sys_counters,
                        ) {
                            return AgentToolOutput::err(
                                tool_name,
                                meta.side_effect,
                                "STORAGE_ERROR",
                                e.to_string(),
                            );
                        }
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
                        let Some(entity_spec) = ir.schema.entities.get(entity) else {
                            return AgentToolOutput::err(
                                tool_name,
                                meta.side_effect,
                                "NOT_FOUND",
                                format!("entity not found: {entity}"),
                            );
                        };
                        let fields = item
                            .get("fields")
                            .and_then(Value::as_object)
                            .cloned()
                            .unwrap_or_default();
                        if let Some(fields_map) = item.get("fields").and_then(Value::as_object) {
                            if let Some(mut guard_err) = validate_ledger_amount_guard(
                                "update_record",
                                meta.side_effect,
                                island_id,
                                entity,
                                fields_map,
                                ctx,
                            ) {
                                guard_err.tool_name = tool_name.to_string();
                                return guard_err;
                            }
                        }
                        let raw_fields: BTreeMap<String, Value> =
                            fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                        let mut fields = match holm_runtime::value::normalize_record_payload(
                            entity,
                            entity_spec,
                            &raw_fields,
                            false,
                            ctx.tz_offset_secs,
                        ) {
                            Ok(normalized) => normalized,
                            Err(field_errors) => {
                                return record_fields_error_output(
                                    tool_name,
                                    meta.side_effect,
                                    entity,
                                    &field_errors,
                                );
                            }
                        };
                        if entity_spec.fields.get("updated_at").is_some_and(|f| {
                            f.system && f.field_type == holm_ir::FieldType::Timestamp
                        }) && !fields.contains_key("updated_at")
                        {
                            fields.insert("updated_at".to_string(), json!(ctx.now_ms));
                        }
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
            let (head_rev_id, _, ir) = match load_head_revision_ir(storage, island_id) {
                Ok(triple) => triple,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            let fallback_style = ir
                .theme
                .as_ref()
                .map_or(holm_ir::ThemeStyle::Native, |t| t.style);
            let patch = match normalize_set_theme_args_with_fallback(&args, fallback_style) {
                Ok(p) => p,
                Err(e) => {
                    return AgentToolOutput::err(tool_name, meta.side_effect, "INVALID_ARG", e)
                }
            };
            let theme_summary = patch
                .get("custom_design")
                .and_then(|c| c.get("custom_theme_name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|name| format!("应用定制主题「{name}」"))
                .unwrap_or_else(|| {
                    if patch.contains_key("custom_design") {
                        "应用定制视觉主题".to_string()
                    } else {
                        format!(
                            "切换主题为 {}",
                            patch
                                .get("style")
                                .and_then(Value::as_str)
                                .unwrap_or("native")
                        )
                    }
                });
            let bundle = PatchBundle {
                summary: theme_summary.clone(),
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
            let (change_lines, preserved_record_count) =
                build_preview_change_summary(&ir, &candidate, storage, island_id, &theme_summary);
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
                summary: theme_summary.clone(),
                candidate_ir_json,
                patch_json,
                is_create: false,
                base_rev_id: Some(head_rev_id),
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({
                    "preview_id": preview_id,
                    "scope": "theme",
                    "summary": theme_summary,
                    "theme_patch": patch,
                    "change_lines": change_lines,
                    "preserved_record_count": preserved_record_count,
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
            let (head_rev_id, _, ir) = match load_head_revision_ir(storage, island_id) {
                Ok(triple) => triple,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            let tweak_op = match parse_layout_tweak_op(&args) {
                Ok(op) => op,
                Err(e) => {
                    return AgentToolOutput::err(tool_name, meta.side_effect, "INVALID_ARG", e)
                }
            };
            let clock = EvalClock::new(ctx.now_ms, ctx.tz_offset_secs);
            match prepare_layout_tweak(&ir, &tweak_op, Some((storage, island_id, clock))) {
                Ok(prepared) => {
                    let (mut change_lines, preserved_record_count) = build_preview_change_summary(
                        &ir,
                        &prepared.candidate_ir,
                        storage,
                        island_id,
                        &prepared.summary_zh,
                    );
                    // The planner summary names the concrete action (e.g.
                    // "切换为双列布局"), while the IR diff alone only yields
                    // generic "修改页面「…」" lines. An idempotent re-selection
                    // that merely persists the explicit layout marker still
                    // changes the node, so without this the concrete layout
                    // verb would be hidden. Keep it as the lead line.
                    if !change_lines.iter().any(|l| l == &prepared.summary_zh) {
                        change_lines.insert(0, prepared.summary_zh.clone());
                        if change_lines.len() > 5 {
                            change_lines.truncate(5);
                        }
                    }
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
                        base_rev_id: Some(head_rev_id),
                    });
                    AgentToolOutput::ok(
                        tool_name,
                        meta.side_effect,
                        json!({
                            "preview_id": preview_id,
                            "summary": prepared.summary_zh,
                            "change_lines": change_lines,
                            "preserved_record_count": preserved_record_count,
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
            let Some(ops_raw) = args.get("ops") else {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "MISSING_ARG",
                    "ops required",
                );
            };
            let mut ops_val = ops_raw.clone();
            // Lower declarative `value.aggregate` bindings against the real
            // SQLite records before the strict normalization/parse. This is
            // semantic resolution to canonical display strings, not mutation of
            // record data; unresolved bindings fail loudly instead of being
            // replaced with invented numbers. Windows use the request clock
            // and the user's timezone (today/this_week calendar rules).
            let binding_report = resolve_patch_ops_aggregate_bindings(
                storage,
                &mut ops_val,
                ctx.now_ms,
                ctx.tz_offset_secs,
            );
            if !binding_report.is_clean() {
                let detail = serde_json::to_string(&binding_report.unresolved)
                    .unwrap_or_else(|_| "unresolved aggregate binding".to_string());
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "AGGREGATE_UNRESOLVED",
                    detail,
                );
            }
            let summary = args
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("调整小岛结构")
                .to_string();
            let (head_rev_id, _, head_ir) = match load_head_revision_ir(storage, island_id) {
                Ok(triple) => triple,
                Err(e) => return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e),
            };
            // Item130 A2: reject unknown `row_actions` / `item_actions` on list nodes before
            // normalization/serde silently drops them (and before touching any pending preview).
            if let Some(hit) = find_forbidden_list_action_key_in_ops(&ops_val) {
                return forbidden_list_action_key_output(tool_name, meta.side_effect, &hit);
            }
            // Item130 A1: drop any stale edit previews whose base_rev_id no longer matches the
            // committed head, and stack onto the latest matching unapplied edit preview if present.
            prune_stale_edit_previews(state, island_id, &head_rev_id);
            let stacked = find_latest_matching_edit_preview(state, island_id, &head_rev_id);
            let stacked_on_preview_id = stacked.as_ref().map(|(pid, _)| pid.clone());
            let working_ir = stacked.as_ref().map_or(&head_ir, |(_, ir)| ir);
            let bundle_raw = json!({ "summary": summary, "ops": ops_val }).to_string();
            let normalized = match normalize_output(
                &bundle_raw,
                &crate::NormalizeContext::new(Some(working_ir)),
            ) {
                Ok(n) => n,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_PATCH",
                        render_normalize_error(e.as_ref()),
                    )
                }
            };
            if let Some(norm_ops) = normalized.value.get("ops") {
                if let Some(hit) = find_forbidden_list_action_key_in_ops(norm_ops) {
                    return forbidden_list_action_key_output(tool_name, meta.side_effect, &hit);
                }
            }
            let bundle: PatchBundle = match serde_json::from_value(normalized.value) {
                Ok(b) => b,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_PATCH",
                        crate::normalize::bounded_ir_parse_error(&e),
                    )
                }
            };
            let mut candidate = match holm_ir::apply_patch_bundle(working_ir, &bundle) {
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
            // Item109 + Item130 A1: repair relative to working_ir, then validate and summarize
            // relative to the committed head_ir so Gate 2 grandfathering & user diff stay exact.
            repair_parsed_candidate(Some(working_ir), &mut candidate);
            let report = validate_candidate(
                Some(&head_ir),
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
            let (change_lines, preserved_record_count) =
                build_preview_change_summary(&head_ir, &candidate, storage, island_id, &summary);
            let candidate_ir_json = serde_json::to_string(&candidate).unwrap_or_default();
            let patch_json = serde_json::to_string(&bundle).ok();
            let preview_id = state.insert_pending(AgentPendingItem::SandboxPreview {
                island_id: Some(island_id.to_string()),
                summary: summary.clone(),
                candidate_ir_json,
                patch_json,
                is_create: false,
                base_rev_id: Some(head_rev_id),
            });
            prune_superseded_edit_previews(state, island_id, &preview_id);
            let mut payload = json!({
                "preview_id": preview_id,
                "summary": summary,
                "change_lines": change_lines,
                "preserved_record_count": preserved_record_count,
                "metric_bindings": binding_report.resolved,
                "dry_run": dry_run,
            });
            if let Some(prev_id) = stacked_on_preview_id {
                payload["stacked_on_preview_id"] = json!(prev_id);
            }
            AgentToolOutput::ok(tool_name, meta.side_effect, payload, None, Some(preview_id))
        }
        "create_island" => {
            let Some(ir_json) = coerce_ir_json_arg(&args, "ir_json") else {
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
            let normalized = match normalize_output(&ir_json, &crate::NormalizeContext::new(None)) {
                Ok(n) => n,
                Err(e) => {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_IR",
                        render_normalize_error(e.as_ref()),
                    )
                }
            };
            let flat_dialect = normalized
                .repairs
                .iter()
                .any(|r| r.code.starts_with("normalize_flat_"));
            // Identity is a storage primary key the model must author (the
            // confirm path inserts it verbatim and rejects duplicates/empty).
            // Surface a actionable hint instead of a bare serde field path.
            let id_missing = normalized
                .value
                .get("meta")
                .and_then(|m| m.get("island_id"))
                .and_then(Value::as_str)
                .map(str::trim)
                .is_none_or(|s| s.is_empty());
            if id_missing {
                return AgentToolOutput::err(
                    tool_name,
                    meta.side_effect,
                    "INVALID_IR",
                    "meta.island_id is required (non-empty snake_case id, e.g. reading_notes); add it to the IR and retry",
                );
            }
            let mut candidate: IslandIr = match serde_json::from_value(normalized.value) {
                Ok(c) => c,
                Err(e) => {
                    let detail = crate::normalize::bounded_ir_parse_error(&e);
                    let message = if flat_dialect {
                        format!(
                            "IR used the flat draft dialect; identity/schema were aliased, but the canonical contract still requires: (1) an `actions` id-keyed object where each action has `steps` containing an `insert_record` program (e.g. actions.create_book.steps=[{{\"insert_record\":{{\"entity\":\"book\",\"data\":{{\"title\":\"...\"}}}}}}]); (2) each form node's `submit_action` set to that action id; (3) list nodes use `data:\"queries.<id>\"` with `item_template` and `empty_state`. Do not omit actions. Underlying parse error: {detail}"
                        )
                    } else {
                        detail
                    };
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "INVALID_IR",
                        message,
                    );
                }
            };
            // Item109: same bounded typed repair as dry_run/patch before Gates.
            // Item129 A1: pass `Some(storage)` so Gate 2 verifies cross-island schemas
            // and Gate 3 runs the shadow sandbox evaluation before parking the preview.
            repair_parsed_candidate(None, &mut candidate);
            let report = validate_candidate(
                None,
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
            let change_lines = build_create_change_lines(&candidate);
            // Item109 P1-2: park the post-L1, Gate-validated IR rather than
            // the L0 JSON. The FFI render/confirm boundary parses
            // `candidate_ir_json` verbatim and `storage.create_island` runs no
            // Gate, so the parked document must be the exact object Gate
            // validated. Otherwise L1 qualifications (e.g. bare action data
            // `title` -> `form.title`) are discarded and the confirmed island
            // fails Gate 2 / runtime field resolution.
            let candidate_ir_json = serde_json::to_string(&candidate).unwrap_or_default();
            let preview_id = state.insert_pending(AgentPendingItem::SandboxPreview {
                island_id: Some(candidate.meta.island_id.clone()),
                summary: summary.clone(),
                candidate_ir_json,
                patch_json: None,
                is_create: true,
                base_rev_id: None,
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({
                    "preview_id": preview_id,
                    "island_id": candidate.meta.island_id,
                    "summary": summary,
                    "change_lines": change_lines,
                    "preserved_record_count": 0u64,
                }),
                None,
                Some(preview_id),
            )
        }
        "dry_run_preview" => {
            let arg_island_id = args
                .get("island_id")
                .and_then(Value::as_str)
                .or(ctx.active_island_id.as_deref())
                .unwrap_or("");
            let mut dry_run_stacked_on_preview_id: Option<String> = None;
            let candidate: IslandIr = if let Some(raw_ir) =
                coerce_ir_json_arg(&args, "candidate_ir_json")
            {
                // Item109: never raw-deserialize a model candidate. Route the
                // exact same normalize -> parse -> bounded repair pipeline as
                // create_island so declarative dialects preview correctly.
                let (_, ir, _) = match prepare_candidate_ir(&raw_ir, None) {
                    Ok(v) => v,
                    Err(e) => {
                        return AgentToolOutput::err(tool_name, meta.side_effect, "INVALID_IR", e)
                    }
                };
                // Item109 P1-3: the candidate preview must pass the same
                // Gates 1..=4 as create_island so a Gate-invalid candidate
                // cannot render passed=true while apply rejects it.
                let report =
                    validate_candidate(None, &ir, Some(storage), ctx.now_ms, ctx.tz_offset_secs);
                if !report.is_valid() {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "VALIDATION_FAILED",
                        serde_json::to_string(&report.errors).unwrap_or_default(),
                    );
                }
                ir
            } else {
                if arg_island_id.is_empty() {
                    return AgentToolOutput::err(
                        tool_name,
                        meta.side_effect,
                        "MISSING_ARG",
                        "island_id required for head/ops preview; pass candidate_ir_json for a candidate-only preview",
                    );
                }
                let (head_rev_id, _, head_ir) = match load_head_revision_ir(storage, arg_island_id)
                {
                    Ok(triple) => triple,
                    Err(e) => {
                        return AgentToolOutput::err(tool_name, meta.side_effect, "NOT_FOUND", e)
                    }
                };
                if let Some(ops_raw) = args.get("ops") {
                    // Item118 N5.3: record-write verbs are conversation-entry
                    // tools, never IR patch ops. Reject before any parsing /
                    // normalization so the model gets one bounded, actionable
                    // error instead of an unknown-variant repair loop.
                    if let Some(verb) = top_level_record_write_verb(ops_raw) {
                        let payload = json!({
                            "code": "INVALID_PATCH",
                            "field": "ops",
                            "bad_op": verb,
                            "error": "dry_run_preview 只接受 IR 结构补丁 ops（如 ui.insert_node/query.upsert）；\
                                add_record/update_record/delete_record 等记录写入不属于补丁，\
                                请改用对话入口（Talk Bar）的记录工具或 propose_batch_mutation，\
                                不要用补丁伪造记录写入或重复重试。"
                        });
                        return AgentToolOutput {
                            tool_name: tool_name.to_string(),
                            ok: false,
                            side_effect: meta.side_effect,
                            error_code: Some("INVALID_PATCH".to_string()),
                            payload_json: payload.to_string(),
                            undo_token: None,
                            preview_id: None,
                        };
                    }
                    // Item130 A2: reject unknown `row_actions` / `item_actions` on list nodes
                    // before normalization/serde silently drops them.
                    if let Some(hit) = find_forbidden_list_action_key_in_ops(ops_raw) {
                        return forbidden_list_action_key_output(tool_name, meta.side_effect, &hit);
                    }
                    // Route the same friendly-dialect repair pipeline as
                    // patch_island so the preview accepts the exact captured
                    // G24 first-call dialects (add_node verbs, view-key parent
                    // ids, card/stat_row/items/text aliases, op-level content
                    // wrappers). Normalization is semantic-equivalent lowering
                    // only; the strict PatchBundle contract and zero-write
                    // dry-run semantics are unchanged.
                    let mut ops_val = ops_raw.clone();
                    let binding_report = resolve_patch_ops_aggregate_bindings(
                        storage,
                        &mut ops_val,
                        ctx.now_ms,
                        ctx.tz_offset_secs,
                    );
                    if !binding_report.is_clean() {
                        let detail = serde_json::to_string(&binding_report.unresolved)
                            .unwrap_or_else(|_| "unresolved aggregate binding".to_string());
                        return AgentToolOutput::err(
                            tool_name,
                            meta.side_effect,
                            "AGGREGATE_UNRESOLVED",
                            detail,
                        );
                    }
                    // Item130 A1: mirror patch_island's incremental stacking base (read-only:
                    // never mutates `state.pending`).
                    let stacked =
                        find_latest_matching_edit_preview(state, arg_island_id, &head_rev_id);
                    dry_run_stacked_on_preview_id = stacked.as_ref().map(|(pid, _)| pid.clone());
                    let working_ir = stacked.as_ref().map_or(&head_ir, |(_, ir)| ir);
                    let bundle_raw = json!({ "summary": "dry_run", "ops": ops_val }).to_string();
                    let normalized = match normalize_output(
                        &bundle_raw,
                        &crate::NormalizeContext::new(Some(working_ir)),
                    ) {
                        Ok(n) => n,
                        Err(e) => {
                            return AgentToolOutput::err(
                                tool_name,
                                meta.side_effect,
                                "INVALID_PATCH",
                                render_normalize_error(e.as_ref()),
                            )
                        }
                    };
                    if let Some(norm_ops) = normalized.value.get("ops") {
                        if let Some(hit) = find_forbidden_list_action_key_in_ops(norm_ops) {
                            return forbidden_list_action_key_output(
                                tool_name,
                                meta.side_effect,
                                &hit,
                            );
                        }
                    }
                    let bundle: PatchBundle = match serde_json::from_value(normalized.value) {
                        Ok(b) => b,
                        Err(e) => {
                            return AgentToolOutput::err(
                                tool_name,
                                meta.side_effect,
                                "INVALID_PATCH",
                                crate::normalize::bounded_ir_parse_error(&e),
                            )
                        }
                    };
                    let mut candidate = match holm_ir::apply_patch_bundle(working_ir, &bundle) {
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
                    // Item109 P1-3 + Item130 A1: ops previews run the identical bounded L1
                    // repair + Gates as patch_island; the preview must not be
                    // greener than the real apply path.
                    repair_parsed_candidate(Some(working_ir), &mut candidate);
                    let report = validate_candidate(
                        Some(&head_ir),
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
                    candidate
                } else {
                    // Head-only preview: apply the same bounded repair + Gate
                    // to the committed head so legacy/dialect stored IR cannot
                    // preview green while Gate rejects it.
                    let mut candidate = head_ir;
                    repair_parsed_candidate(None, &mut candidate);
                    let report = validate_candidate(
                        None,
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
                    candidate
                }
            };
            let preview_island_id: &str = if !arg_island_id.is_empty() {
                arg_island_id
            } else {
                &candidate.meta.island_id
            };
            match run_dry_run_preview(
                storage,
                preview_island_id,
                &candidate,
                ctx.now_ms,
                ctx.tz_offset_secs,
            ) {
                Ok(report) => {
                    let mut payload = json!(report);
                    if let Some(prev_id) = dry_run_stacked_on_preview_id {
                        if let Some(obj) = payload.as_object_mut() {
                            obj.insert("stacked_on_preview_id".to_string(), json!(prev_id));
                        }
                    }
                    AgentToolOutput::ok(tool_name, meta.side_effect, payload, None, None)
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
            let rollback_summary = format!("回滚至「{}」", target_rev.summary);
            let (head_rev_id, (change_lines, preserved_record_count)) =
                match load_head_revision_ir(storage, island_id) {
                    Ok((rev_id, _, head_ir)) => (
                        Some(rev_id),
                        build_preview_change_summary(
                            &head_ir,
                            &target_ir,
                            storage,
                            island_id,
                            &rollback_summary,
                        ),
                    ),
                    Err(_) => (None, (vec![rollback_summary.clone()], 0)),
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
                summary: rollback_summary.clone(),
                candidate_ir_json: target_rev.ir_json,
                patch_json: None,
                is_create: false,
                base_rev_id: head_rev_id,
            });
            AgentToolOutput::ok(
                tool_name,
                meta.side_effect,
                json!({
                    "preview_id": preview_id,
                    "rev_id": rev_id,
                    "summary": rollback_summary,
                    "change_lines": change_lines,
                    "preserved_record_count": preserved_record_count,
                    "dry_run": dry_run,
                }),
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

// ============================================================================
// Deterministic Ledger Amount Anti-Hallucination Guardrail (A3 §2.3.1)
// ============================================================================

fn parse_positive_amount_value(val: &Value) -> Option<f64> {
    match val {
        Value::Number(n) => {
            let v = n.as_f64()?;
            if v.is_finite() && v > 0.0 {
                Some(v)
            } else {
                None
            }
        }
        Value::String(s) => {
            let cleaned = s
                .trim()
                .trim_start_matches(['¥', '￥', '$', '€', '£'])
                .replace(',', "");
            let v = cleaned.parse::<f64>().ok()?;
            if v.is_finite() && v > 0.0 {
                Some(v)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn validate_ledger_amount_guard(
    tool_name: &str,
    side_effect: AgentToolSideEffect,
    island_id: &str,
    entity: &str,
    fields_obj: &Map<String, Value>,
    ctx: &AgentToolContext,
) -> Option<AgentToolOutput> {
    if island_id != "daily_ledger" && entity != "transaction" {
        return None;
    }

    let check_amount = match tool_name {
        "add_record" => true,
        "update_record" => fields_obj.contains_key("amount"),
        _ => false,
    };
    if !check_amount {
        return None;
    }

    // Rule 1: amount must be present and strictly positive finite number.
    let valid_amount = fields_obj
        .get("amount")
        .and_then(parse_positive_amount_value);
    if valid_amount.is_none() {
        let payload = json!({
            "ok": false,
            "code": "INVALID_AMOUNT",
            "field": "amount",
            "error": "金额必须为大于 0 的有效数字，请先向用户确认具体金额后再记录。"
        });
        return Some(AgentToolOutput {
            tool_name: tool_name.to_string(),
            ok: false,
            side_effect,
            error_code: Some("INVALID_AMOUNT".to_string()),
            payload_json: payload.to_string(),
            undo_token: None,
            preview_id: None,
        });
    }

    // Rule 2: anti-hallucination check against raw user turn text (skipped when image attached or
    // when user_turn_text is omitted for backwards-compatible unit tests).
    if !ctx.user_turn_has_image {
        if let Some(user_text) = ctx.user_turn_text.as_deref() {
            if !text_contains_positive_amount_literal(user_text) {
                let payload = json!({
                    "ok": false,
                    "code": "AMOUNT_NOT_PROVIDED_IN_USER_INPUT",
                    "field": "amount",
                    "error": "用户本轮消息中未提供具体金额数字，禁止猜测或虚构金额。请用友好自然的语气向用户确认实际金额后再记录。"
                });
                return Some(AgentToolOutput {
                    tool_name: tool_name.to_string(),
                    ok: false,
                    side_effect,
                    error_code: Some("AMOUNT_NOT_PROVIDED_IN_USER_INPUT".to_string()),
                    payload_json: payload.to_string(),
                    undo_token: None,
                    preview_id: None,
                });
            }
        }
    }

    None
}

/// Strips ISO/slash dates (`YYYY-MM-DD`, `YYYY/MM/DD`, `MM/DD`) and clock times (`HH:MM`,
/// `HH:MM:SS`) so date/time digits are never mistaken for currency amounts.
fn strip_dates_and_times(text: &str) -> String {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;

    while i < len {
        // Check YYYY-MM-DD or YYYY/MM/DD
        if i + 10 <= len
            && bytes[i..i + 4].iter().all(u8::is_ascii_digit)
            && (bytes[i + 4] == b'-' || bytes[i + 4] == b'/')
            && bytes[i + 5..i + 7].iter().all(u8::is_ascii_digit)
            && bytes[i + 7] == bytes[i + 4]
            && bytes[i + 8..i + 10].iter().all(u8::is_ascii_digit)
        {
            out.push(' ');
            i += 10;
            continue;
        }
        // Check YYYY-M-D or YYYY/M/D (shorter month/day)
        if i + 8 <= len
            && bytes[i..i + 4].iter().all(u8::is_ascii_digit)
            && (bytes[i + 4] == b'-' || bytes[i + 4] == b'/')
        {
            let sep = bytes[i + 4];
            let mut j = i + 5;
            let m_start = j;
            while j < len && bytes[j].is_ascii_digit() && j - m_start < 2 {
                j += 1;
            }
            if j > m_start && j < len && bytes[j] == sep {
                j += 1;
                let d_start = j;
                while j < len && bytes[j].is_ascii_digit() && j - d_start < 2 {
                    j += 1;
                }
                if j > d_start {
                    out.push(' ');
                    i = j;
                    continue;
                }
            }
        }
        // Check HH:MM(:SS)? or MM/DD (1-2 digits + sep + 1-2 digits, not preceded/followed by digit)
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_digit()) {
            let mut j = i;
            while j < len && bytes[j].is_ascii_digit() && j - i < 2 {
                j += 1;
            }
            if j > i && j < len && (bytes[j] == b':' || bytes[j] == b'/') {
                let sep = bytes[j];
                let mut k = j + 1;
                let s_start = k;
                while k < len && bytes[k].is_ascii_digit() && k - s_start < 2 {
                    k += 1;
                }
                if k > s_start && (k == len || !bytes[k].is_ascii_digit()) {
                    if sep == b':' && k < len && bytes[k] == b':' {
                        let mut s2 = k + 1;
                        while s2 < len && bytes[s2].is_ascii_digit() && s2 - (k + 1) < 2 {
                            s2 += 1;
                        }
                        if s2 > k + 1 {
                            k = s2;
                        }
                    }
                    out.push(' ');
                    i = k;
                    continue;
                }
            }
        }

        // Advance one UTF-8 character safely
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn contains_positive_arabic_amount(text: &str) -> bool {
    let scrubbed = strip_dates_and_times(text);
    let chars: Vec<char> = scrubbed.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let starts_num = chars[i].is_ascii_digit()
            || (chars[i] == '.' && i + 1 < len && chars[i + 1].is_ascii_digit());
        if !starts_num {
            i += 1;
            continue;
        }
        let mut num_str = String::new();
        let mut saw_dot = false;
        let mut j = i;
        while j < len {
            let c = chars[j];
            if c.is_ascii_digit() {
                num_str.push(c);
                j += 1;
            } else if c == '.' && !saw_dot && j + 1 < len && chars[j + 1].is_ascii_digit() {
                saw_dot = true;
                num_str.push('.');
                j += 1;
            } else if c == ','
                && !saw_dot
                && j + 3 < len
                && chars[j + 1].is_ascii_digit()
                && chars[j + 2].is_ascii_digit()
                && chars[j + 3].is_ascii_digit()
            {
                j += 1;
            } else {
                break;
            }
        }
        // Exclude explicit Chinese date suffixes like `2026年`, `12月`, `21日`, `21号`
        let next_ch = chars.get(j).copied();
        let is_cjk_date_part = matches!(next_ch, Some('年' | '月' | '日' | '号')) && !saw_dot;
        if !is_cjk_date_part {
            if let Ok(v) = num_str.parse::<f64>() {
                if v.is_finite() && v > 0.0 {
                    return true;
                }
            }
        }
        i = j.max(i + 1);
    }
    false
}

fn chinese_digit(ch: char) -> Option<u64> {
    match ch {
        '零' | '〇' => Some(0),
        '一' | '壹' => Some(1),
        '二' | '两' | '俩' | '贰' | '貳' => Some(2),
        '三' | '叁' | '參' => Some(3),
        '四' | '肆' => Some(4),
        '五' | '伍' => Some(5),
        '六' | '陆' | '陸' => Some(6),
        '七' | '柒' => Some(7),
        '八' | '捌' => Some(8),
        '九' | '玖' => Some(9),
        _ => None,
    }
}

fn chinese_unit(ch: char) -> Option<u64> {
    match ch {
        '十' | '拾' => Some(10),
        '百' | '佰' => Some(100),
        '千' | '仟' => Some(1_000),
        '万' | '萬' => Some(10_000),
        _ => None,
    }
}

fn is_chinese_num_char(ch: char) -> bool {
    chinese_digit(ch).is_some() || chinese_unit(ch).is_some()
}

fn parse_chinese_integer(chars: &[char]) -> Option<f64> {
    if chars.is_empty() {
        return None;
    }
    if chars == ['半', '百'] {
        return Some(50.0);
    }
    let mut total: u64 = 0;
    let mut section: u64 = 0;
    let mut current: Option<u64> = None;
    let mut saw_any = false;

    for &ch in chars {
        if let Some(d) = chinese_digit(ch) {
            saw_any = true;
            current = Some(match current {
                Some(prev) => prev.saturating_mul(10).saturating_add(d),
                None => d,
            });
        } else {
            let u = chinese_unit(ch)?;
            saw_any = true;
            if u == 10_000 {
                let sec = section.saturating_add(current.unwrap_or(0));
                total = total.saturating_add(if sec == 0 { 1 } else { sec }.saturating_mul(u));
                section = 0;
                current = None;
            } else {
                let digit = current.unwrap_or(1);
                section = section.saturating_add(digit.saturating_mul(u));
                current = None;
            }
        }
    }
    if !saw_any {
        return None;
    }
    Some(
        (total
            .saturating_add(section)
            .saturating_add(current.unwrap_or(0))) as f64,
    )
}

fn is_non_currency_classifier_at(chars: &[char], idx: usize) -> bool {
    const SINGLE_CLASSIFIERS: &[char] = &[
        '个', '杯', '顿', '份', '次', '张', '本', '件', '瓶', '盒', '袋', '碗', '盘', '人', '天',
        '周', '月', '年', '秒', '分', '下', '会', '些', '起', '般', '直', '趟', '遍', '位', '名',
        '口', '支', '根', '条', '颗', '粒', '把', '台', '部', '辆', '只', '头', '匹', '家', '间',
        '层', '楼',
    ];
    let Some(&ch) = chars.get(idx) else {
        return false;
    };
    if SINGLE_CLASSIFIERS.contains(&ch) {
        return true;
    }
    // Multi-char time/unit classifiers ("小时", "分钟")
    if ch == '小' && chars.get(idx + 1) == Some(&'时') {
        return true;
    }
    if ch == '分' && chars.get(idx + 1) == Some(&'钟') {
        return true;
    }
    // Idiomatic "一点..." when not followed by a Chinese digit (e.g. "一点东西" / "一点儿")
    if ch == '点'
        && !chars
            .get(idx + 1)
            .copied()
            .is_some_and(|c| chinese_digit(c).is_some())
    {
        return true;
    }
    false
}

fn has_currency_or_spend_context(text: &str) -> bool {
    const CONTEXT_HINTS: &[&str] = &[
        "块", "元", "毛", "角", "分", "钱", "¥", "￥", "花了", "付了", "消费", "打车", "午饭",
        "午餐", "晚餐", "晚饭", "早餐", "早饭", "买单", "转", "收", "交", "充", "买", "吃", "喝",
        "咖啡", "奶茶", "外卖", "水电", "房租", "账单",
    ];
    CONTEXT_HINTS.iter().any(|kw| text.contains(kw))
}

fn contains_positive_chinese_amount(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let has_ctx = has_currency_or_spend_context(text);
    let mut i = 0;

    while i < len {
        // Special spoken form "半百" (= 50)
        if chars[i] == '半' && chars.get(i + 1) == Some(&'百') {
            if !is_non_currency_classifier_at(&chars, i + 2) {
                return true;
            }
            i += 2;
            continue;
        }

        if !is_chinese_num_char(chars[i]) {
            i += 1;
            continue;
        }

        // Collect integer Chinese numeral run.
        let start = i;
        while i < len && is_chinese_num_char(chars[i]) {
            i += 1;
        }
        let int_slice = &chars[start..i];
        let Some(mut val) = parse_chinese_integer(int_slice) else {
            continue;
        };

        let mut has_currency_unit = false;
        let mut is_decimal = false;

        // Check decimal "点<digits>" (e.g. "一点五", "二十八点五")
        if i + 1 < len && chars[i] == '点' && chinese_digit(chars[i + 1]).is_some() {
            is_decimal = true;
            i += 1;
            let mut place = 0.1_f64;
            while i < len {
                if let Some(d) = chinese_digit(chars[i]) {
                    val += (d as f64) * place;
                    place *= 0.1;
                    i += 1;
                } else {
                    break;
                }
            }
        }

        // Check spoken currency suffixes: "块/元" + optional "零" + optional "<digit>(毛/角)?" + optional "<digit>分"
        if i < len && matches!(chars[i], '块' | '元') {
            has_currency_unit = true;
            i += 1;
            if i < len && chars[i] == '钱' {
                i += 1;
            }
            if i < len && matches!(chars[i], '零' | '〇') {
                i += 1;
            }
            if i < len && chars[i] == '半' {
                val += 0.5;
                i += 1;
            } else if i < len {
                if let Some(d) = chinese_digit(chars[i]) {
                    if chars.get(i + 1) == Some(&'分') && chars.get(i + 2) != Some(&'钟') {
                        val += (d as f64) * 0.01;
                        i += 2;
                    } else {
                        val += (d as f64) * 0.1;
                        i += 1;
                        if i < len && matches!(chars[i], '毛' | '角') {
                            i += 1;
                        }
                        if i + 1 < len
                            && chinese_digit(chars[i]).is_some()
                            && chars[i + 1] == '分'
                            && chars.get(i + 2) != Some(&'钟')
                        {
                            val += (chinese_digit(chars[i]).unwrap_or(0) as f64) * 0.01;
                            i += 2;
                        }
                    }
                }
            }
        } else if i < len && matches!(chars[i], '毛' | '角') {
            has_currency_unit = true;
            val *= 0.1;
            i += 1;
        } else if i + 1 < len && chars[i] == '分' && chars[i + 1] == '钱' {
            has_currency_unit = true;
            val *= 0.01;
            i += 2;
        }

        // Generalized non-currency classifier exclusion (P1-7):
        // If no explicit currency unit was attached and the numeral is followed by any
        // non-currency classifier (e.g. "两杯咖啡", "五个人聚餐", "吃了一顿饭"), reject it.
        if !has_currency_unit && is_non_currency_classifier_at(&chars, i) {
            continue;
        }

        if val > 0.0 {
            let phrase_len = i - start;
            let is_standalone_phrase =
                phrase_len >= 2 || is_decimal || text.trim().chars().count() == phrase_len;
            if has_currency_unit || has_ctx || is_standalone_phrase {
                return true;
            }
        }
    }

    false
}

/// Pure-Rust deterministic check verifying whether raw user text contains a positive numeric
/// amount expression (Arabic or Chinese numerals), excluding dates/times and non-currency
/// classifiers (`两杯`, `五个`, `一顿`, etc.).
#[must_use]
pub fn text_contains_positive_amount_literal(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    contains_positive_arabic_amount(trimmed) || contains_positive_chinese_amount(trimmed)
}

// ============================================================================
// Human-Readable Sandbox Preview Change Lines (A3 §2.3.3)
// ============================================================================

fn scrub_engineering_jargon(line: &str) -> String {
    let mut s = line.trim().to_string();
    for forbidden in [
        "PatchOp",
        "ui.insert_node",
        "ui.update_node",
        "ui.remove_node",
        "ui.move_node",
        "ir_node_id",
        "schema_rev",
        "ViewNode",
        "IslandIr",
    ] {
        if s.contains(forbidden) {
            s = s.replace(forbidden, "页面模块");
        }
    }
    s
}

fn build_preview_change_summary(
    before: &IslandIr,
    after: &IslandIr,
    storage: &HolmStorage,
    island_id: &str,
    fallback_summary: &str,
) -> (Vec<String>, u64) {
    let diff = holm_ir::diff::diff_ir(before, after);
    let mut lines: Vec<String> = diff
        .summary_items
        .into_iter()
        .map(|item| scrub_engineering_jargon(&item.description))
        .filter(|s| !s.is_empty())
        .take(5)
        .collect();
    if lines.is_empty() {
        let clean = scrub_engineering_jargon(fallback_summary);
        if !clean.is_empty() {
            lines.push(clean);
        }
    }
    let preserved = storage
        .count_active_records_by_island()
        .ok()
        .and_then(|map| map.get(island_id).copied())
        .unwrap_or(0);
    (lines, preserved)
}

fn build_create_change_lines(candidate: &IslandIr) -> Vec<String> {
    let mut lines = vec![format!("新建小岛「{}」", candidate.meta.name)];
    let entity_count = candidate.schema.entities.len();
    let home_children = candidate
        .views
        .get("home")
        .map(|v| match &v.kind {
            holm_ir::ViewNodeKind::Page { children, .. } => children.len(),
            _ => 1,
        })
        .unwrap_or(0);
    lines.push(format!(
        "包含 {entity_count} 组数据记录结构与 {home_children} 个首页展示区块"
    ));
    if let Some(theme) = candidate.theme.as_ref() {
        if let Some(name) = theme
            .custom_design
            .as_ref()
            .and_then(|c| c.custom_theme_name.as_deref())
            .filter(|s| !s.is_empty())
        {
            lines.push(format!("搭配定制主题「{name}」"));
        }
    }
    lines
}
