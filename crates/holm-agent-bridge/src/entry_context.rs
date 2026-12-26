//! First-class Agent session entry context builder (`SessionEntryMode` & `SessionEntryContext`).
//!
//! Provides deterministic, token-budgeted Turn-1 developer context envelopes and mode-scoped
//! tool allowlists across all 5 entry modes:
//! - `talk_bar` (active island `<= 350` tokens, Today Space `<= 300` tokens)
//! - `create_island` (`<= 250` tokens)
//! - `shape_island` (`<= 650` tokens)
//! - `shape_node` (`<= 1,100` tokens, powered by `prune_ir_for_node`)
//! - `record_focus` (`<= 450` tokens, strictly exposing ONLY the single focused redacted record)

use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{IslandIr, ViewNode, ViewNodeKind};
use holm_storage::{HolmStorage, ShaperMemory};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::agent_tools::{strip_record_sync_meta, AgentToolProfile, AGENT_TOOL_CATALOG};
use crate::context::{estimate_tokens, prune_ir_for_node, SHAPER_MEMORY_TOKEN_LIMIT};

/// Hard token caps for `SessionEntryContext::context_envelope` by entry mode.
pub const ENTRY_BUDGET_TALK_BAR_ISLAND: usize = 350;
pub const ENTRY_BUDGET_TALK_BAR_TODAY: usize = 300;
pub const ENTRY_BUDGET_CREATE_ISLAND: usize = 250;
pub const ENTRY_BUDGET_SHAPE_ISLAND: usize = 650;
pub const ENTRY_BUDGET_SHAPE_NODE: usize = 1_100;
pub const ENTRY_BUDGET_RECORD_FOCUS: usize = 450;

/// First-class entry mode distinguishing where the user initiated an Agent session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionEntryMode {
    TalkBar,
    CreateIsland,
    ShapeIsland,
    ShapeNode,
    RecordFocus,
}

impl SessionEntryMode {
    /// Canonical snake_case mode name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TalkBar => "talk_bar",
            Self::CreateIsland => "create_island",
            Self::ShapeIsland => "shape_island",
            Self::ShapeNode => "shape_node",
            Self::RecordFocus => "record_focus",
        }
    }
}

/// Request payload from the host layer to construct a Turn-1 [`SessionEntryContext`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEntryRequest {
    pub mode: SessionEntryMode,
    pub active_island_id: Option<String>,
    pub focused_node_id: Option<String>,
    pub focused_record_id: Option<String>,
    pub focused_entity: Option<String>,
    pub focused_display_label: Option<String>,
    pub include_memories: bool,
    pub locale: String,
    pub now_ms: i64,
    pub tz_offset_secs: i32,
}

/// Metadata for one enabled user preference memory actually packed into `context_envelope`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InjectedMemoryRef {
    pub memory_id: String,
    pub category: String,
    pub content: String,
}

/// Turn-1 structured context envelope + mode-narrowed tool list returned to the Agent loop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEntryContext {
    pub mode: SessionEntryMode,
    /// Structured, token-budgeted Turn-1 developer/system context block.
    pub context_envelope: String,
    /// Allowed tool names after mode-scoped narrowing (always a subset of `AGENT_TOOL_CATALOG`).
    pub allowed_tool_names: Vec<String>,
    /// Active memories actually packed into `context_envelope` (`<= 200` est tokens).
    pub injected_memories: Vec<InjectedMemoryRef>,
    /// Human-readable active island name (if any) for progress copy interpolation.
    pub active_island_name: Option<String>,
    /// Estimated tokens of `context_envelope` via `estimate_tokens`.
    pub estimated_tokens: u32,
}

const CREATE_ISLAND_TOOLS: &[&str] = &[
    "list_memories",
    "save_memory",
    "forget_memory",
    "list_islands",
    "get_island_schema",
    "get_ir_guide",
    "create_island",
    "dry_run_preview",
];

const SHAPE_ISLAND_TOOLS_FULL: &[&str] = &[
    "list_memories",
    "save_memory",
    "forget_memory",
    "list_islands",
    "get_island_schema",
    "query_records",
    "aggregate_records",
    "set_theme",
    "apply_layout_tweak",
    "get_ir_guide",
    "patch_island",
    "dry_run_preview",
    "list_revisions",
    "preview_rollback",
];

const SHAPE_ISLAND_TOOLS_CORE: &[&str] = &[
    "list_memories",
    "get_island_schema",
    "set_theme",
    "apply_layout_tweak",
    "get_ir_guide",
    "patch_island",
    "dry_run_preview",
    "list_revisions",
    "preview_rollback",
];

const SHAPE_NODE_TOOLS_FULL: &[&str] = &[
    "list_memories",
    "save_memory",
    "forget_memory",
    "get_island_schema",
    "query_records",
    "aggregate_records",
    "set_theme",
    "apply_layout_tweak",
    "get_ir_guide",
    "patch_island",
    "dry_run_preview",
    "list_revisions",
    "preview_rollback",
];

const SHAPE_NODE_TOOLS_CORE: &[&str] = &[
    "list_memories",
    "get_island_schema",
    "set_theme",
    "apply_layout_tweak",
    "get_ir_guide",
    "patch_island",
    "dry_run_preview",
    "list_revisions",
    "preview_rollback",
];

const RECORD_FOCUS_TOOLS: &[&str] = &[
    "list_memories",
    "create_todo",
    "schedule_reminder",
    "get_island_schema",
    "query_records",
    "add_record",
    "update_record",
    "delete_record",
    "propose_batch_mutation",
];

/// Returns the deterministic ordered list of allowed tool names for `(profile, mode)`.
/// Guaranteed to be a strict subset of [`AGENT_TOOL_CATALOG`].
#[must_use]
pub fn allowed_tool_names_for_mode(
    profile: AgentToolProfile,
    mode: SessionEntryMode,
) -> Vec<String> {
    match mode {
        SessionEntryMode::TalkBar => AGENT_TOOL_CATALOG
            .iter()
            .filter(|m| profile == AgentToolProfile::Full || m.in_core)
            .map(|m| m.name.to_string())
            .collect(),
        SessionEntryMode::CreateIsland => CREATE_ISLAND_TOOLS
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        SessionEntryMode::ShapeIsland => {
            let list = match profile {
                AgentToolProfile::Full => SHAPE_ISLAND_TOOLS_FULL,
                AgentToolProfile::Core => SHAPE_ISLAND_TOOLS_CORE,
            };
            list.iter().map(|s| (*s).to_string()).collect()
        }
        SessionEntryMode::ShapeNode => {
            let list = match profile {
                AgentToolProfile::Full => SHAPE_NODE_TOOLS_FULL,
                AgentToolProfile::Core => SHAPE_NODE_TOOLS_CORE,
            };
            list.iter().map(|s| (*s).to_string()).collect()
        }
        SessionEntryMode::RecordFocus => RECORD_FOCUS_TOOLS
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
    }
}

/// Builds a token-budgeted Turn-1 [`SessionEntryContext`] from local `HolmStorage` (zero network).
pub fn build_session_entry_context(
    storage: &HolmStorage,
    req: &SessionEntryRequest,
) -> Result<SessionEntryContext, String> {
    let allowed_tool_names = allowed_tool_names_for_mode(AgentToolProfile::Full, req.mode);
    let active_island_id = req
        .active_island_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let loaded_ir: Option<IslandIr> = match active_island_id {
        Some(island_id) => match storage.get_head_revision(island_id) {
            Ok(rev) => serde_json::from_str::<IslandIr>(&rev.ir_json).ok(),
            Err(_) => None,
        },
        None => None,
    };
    let active_island_name = loaded_ir.as_ref().map(|ir| ir.meta.name.clone());

    let enabled_memories: Vec<ShaperMemory> = if req.include_memories {
        storage.list_shaper_memories(false).unwrap_or_default()
    } else {
        Vec::new()
    };

    let (budget, mut body) = match req.mode {
        SessionEntryMode::TalkBar => match (active_island_id, loaded_ir.as_ref()) {
            (Some(_), Some(ir)) => (
                ENTRY_BUDGET_TALK_BAR_ISLAND,
                build_talk_bar_island_body(ir, req.now_ms, req.tz_offset_secs),
            ),
            _ => (
                ENTRY_BUDGET_TALK_BAR_TODAY,
                build_today_space_body(storage, req.now_ms, req.tz_offset_secs),
            ),
        },
        SessionEntryMode::CreateIsland => (
            ENTRY_BUDGET_CREATE_ISLAND,
            build_create_island_body(req.now_ms, req.tz_offset_secs),
        ),
        SessionEntryMode::ShapeIsland => {
            let body = match loaded_ir.as_ref() {
                Some(ir) => build_shape_island_body(ir, false),
                None => format!(
                    "[entry_mode=shape_island]\nisland_missing={}",
                    active_island_id.unwrap_or("none")
                ),
            };
            (ENTRY_BUDGET_SHAPE_ISLAND, body)
        }
        SessionEntryMode::ShapeNode => {
            let body = match (loaded_ir.as_ref(), req.focused_node_id.as_deref()) {
                (Some(ir), Some(node_id)) if !node_id.trim().is_empty() => {
                    build_shape_node_body(ir, node_id.trim(), req.focused_display_label.as_deref())
                }
                (Some(ir), _) => build_shape_island_body(ir, true),
                (None, _) => format!(
                    "[entry_mode=shape_node]\nisland_missing={}",
                    active_island_id.unwrap_or("none")
                ),
            };
            (ENTRY_BUDGET_SHAPE_NODE, body)
        }
        SessionEntryMode::RecordFocus => {
            let body = build_record_focus_body(storage, loaded_ir.as_ref(), req);
            (ENTRY_BUDGET_RECORD_FOCUS, body)
        }
    };

    // Reserve room for memories when enabled, while guaranteeing body never starves.
    let mem_budget_cap = if req.include_memories && !enabled_memories.is_empty() {
        SHAPER_MEMORY_TOKEN_LIMIT.min(budget / 3).max(40)
    } else {
        0
    };
    let body_budget = budget.saturating_sub(mem_budget_cap);
    if estimate_tokens(&body) > body_budget {
        body = truncate_to_token_budget(&body, body_budget);
    }

    let remaining_for_mem = budget
        .saturating_sub(estimate_tokens(&body))
        .min(SHAPER_MEMORY_TOKEN_LIMIT);
    let (mem_block, injected_memories) = if req.include_memories && remaining_for_mem >= 20 {
        pack_memories_with_refs(&enabled_memories, remaining_for_mem)
    } else {
        (String::new(), Vec::new())
    };

    let mut context_envelope = if mem_block.is_empty() {
        body
    } else {
        format!("{body}\n{mem_block}")
    };

    if estimate_tokens(&context_envelope) > budget {
        context_envelope = truncate_to_token_budget(&context_envelope, budget);
    }

    let estimated_tokens = estimate_tokens(&context_envelope) as u32;
    Ok(SessionEntryContext {
        mode: req.mode,
        context_envelope,
        allowed_tool_names,
        injected_memories,
        active_island_name,
        estimated_tokens,
    })
}

fn format_local_datetime(now_ms: i64, tz_offset_secs: i32) -> String {
    let local_secs = (now_ms / 1000).saturating_add(i64::from(tz_offset_secs));
    let days = local_secs.div_euclid(86_400);
    let secs_of_day = local_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let (year, month, day) = civil_from_days(days);
    let tz_sign = if tz_offset_secs >= 0 { '+' } else { '-' };
    let tz_abs = tz_offset_secs.unsigned_abs();
    let tz_h = tz_abs / 3600;
    let tz_m = (tz_abs % 3600) / 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC{tz_sign}{tz_h:02}:{tz_m:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y_adj = if m <= 2 { y + 1 } else { y };
    (y_adj, m as u32, d as u32)
}

fn format_entity_compact(entity_name: &str, ir: &IslandIr) -> String {
    let Some(spec) = ir.schema.entities.get(entity_name) else {
        return entity_name.to_string();
    };
    let mut parts = Vec::new();
    for (fname, fspec) in &spec.fields {
        let ty = match fspec.field_type {
            holm_ir::FieldType::Text => "text",
            holm_ir::FieldType::Number => "num",
            holm_ir::FieldType::Bool => "bool",
            holm_ir::FieldType::Timestamp => "ts",
            holm_ir::FieldType::Enum => "enum",
        };
        let req_mark = if fspec.required { "*" } else { "" };
        if let Some(enum_values) = fspec.enum_values.as_deref() {
            if !enum_values.is_empty() {
                let vals: Vec<&str> = enum_values.iter().take(6).map(String::as_str).collect();
                parts.push(format!("{fname}{req_mark}:{ty}[{}]", vals.join("|")));
            } else {
                parts.push(format!("{fname}{req_mark}:{ty}"));
            }
        } else {
            parts.push(format!("{fname}{req_mark}:{ty}"));
        }
    }
    format!("{entity_name}({})", parts.join(", "))
}

fn format_top_level_view_skeleton(ir: &IslandIr) -> String {
    let Some(home) = ir.views.get("home") else {
        return String::new();
    };
    let mut items = Vec::new();
    if let ViewNodeKind::Page { children, .. } = &home.kind {
        for child in children.iter().take(8) {
            let lbl = child
                .display_label()
                .map(|l| format!("({l})"))
                .unwrap_or_default();
            items.push(format!("{}:{}{lbl}", child.id, child.kind.type_name()));
        }
    }
    items.join(", ")
}

/// Find the first entity/field whose lowercased name matches an exact or
/// substring rule. Deterministic and schema-driven; never reads user text.
fn find_schema_field(ir: &IslandIr, exact: &[&str], contains: &[&str]) -> Option<(String, String)> {
    for (entity_name, entity_spec) in &ir.schema.entities {
        for field_name in entity_spec.fields.keys() {
            let lower = field_name.to_lowercase();
            if exact.iter().any(|n| lower == *n)
                || contains.iter().any(|token| lower.contains(token))
            {
                return Some((entity_name.clone(), field_name.clone()));
            }
        }
    }
    None
}

/// Compact first-round routing clue for the talk-bar island envelope.
///
/// Mirrors `build_talk_direct_clue` in scripts/run-agent-eval.py (the real-model
/// eval renders the Python port). Kept near the top of the envelope so the
/// prefix-first token truncator cannot clip it.
fn build_talk_direct_clue(ir: &IslandIr) -> String {
    if let Some((_, amount_field)) = find_schema_field(
        ir,
        &["amount", "cost", "price", "fee", "money", "total", "spend"],
        &["amount", "cost", "price", "金额", "花费", "费用"],
    ) {
        let category = find_schema_field(
            ir,
            &["category", "cat", "group", "classification"],
            &["categor", "分类", "类别", "品类"],
        )
        .or_else(|| find_schema_field(ir, &["kind", "type"], &["类型"]));
        let group_part = category
            .map(|(_, f)| format!(",group_by={f}"))
            .unwrap_or_default();
        format!(
            "direct_first: 统计/花多少/排行首轮直接 aggregate_records\
             (fn=sum,field={amount_field}{group_part})；\
             本月 window=this_month、近两周 last_14_days、上月 last_month；\
             时间用命名窗口或毫秒，勿传秒、勿加 filter_text；\
             禁止先 list_islands/get_island_schema 热身；金额明确的记账首轮直接 add_record。"
        )
    } else if find_schema_field(ir, &["mg", "caffeine"], &["caffeine"]).is_some() {
        "direct_first: 咖啡总量/趋势首轮直接 aggregate_records\
         (fn=sum,field=mg,window=this_month|last_14_days|last_month)，\
         勿先 list_islands/get_island_schema；饮品与 mg 明确的记录首轮直接 add_record。"
            .to_string()
    } else {
        "direct_first: 按意图首轮直接调用目标工具（记账 add_record、统计 aggregate_records、\
         塑岛 patch_island/apply_layout_tweak/set_theme），\
         勿先 list_islands/get_island_schema/get_ir_guide 热身。"
            .to_string()
    }
}

fn build_today_space_direct_clue() -> &'static str {
    "direct_first: 跨岛统计/对比首轮直接 aggregate_records：\
     近两周 window=last_14_days、上月 last_month、本月 this_month；\
     field 取对应数值字段（咖啡因 mg、花销 amount），可 group_by 分类；\
     时间用命名窗口或毫秒，勿传秒、勿加 filter_text；勿先 get_island_schema 热身。"
}

/// Canonical primary view id: `home` when present, otherwise the first key.
fn primary_view_id(ir: &IslandIr) -> String {
    if ir.views.contains_key("home") {
        return "home".to_string();
    }
    ir.views
        .keys()
        .next()
        .cloned()
        .unwrap_or_else(|| "home".to_string())
}

/// Early deterministic route line for shape_island envelopes (G12 fast path).
fn build_shape_island_route_clue(ir: &IslandIr) -> String {
    let view_id = primary_view_id(ir);
    format!(
        "route_first: 标题/文案/新加标题→patch_island；\
         列数/双列/单列/分栏/布局→apply_layout_tweak(op=set_columns,view_id={view_id},columns=2)；\
         配色/主题/换肤→set_theme。首轮直接调用对应工具出预览，\
         禁止先 get_ir_guide/get_island_schema 热身（结构 id 见下，直接取用）。\
         记录读写归对话入口：增删改/打卡请用 Talk Bar 记录工具；本入口只改结构样式，\
         禁用 patch_island/dry_run_preview 伪造写入或反复重试。"
    )
}

fn build_talk_bar_island_body(ir: &IslandIr, now_ms: i64, tz_offset_secs: i32) -> String {
    let entities: Vec<String> = ir
        .schema
        .entities
        .keys()
        .map(|k| format_entity_compact(k, ir))
        .collect();
    let skeleton = format_top_level_view_skeleton(ir);
    let dt = format_local_datetime(now_ms, tz_offset_secs);
    let has_caffeine_mg = ir.schema.entities.values().any(|e| {
        e.fields.keys().any(|f| {
            let lf = f.to_lowercase();
            lf == "mg" || lf == "caffeine"
        })
    });
    let caffeine_hint = if has_caffeine_mg {
        "caffeine_estimate: mg 缺失时按可识别饮品估算并在回报注明「约Nmg估算可改」：美式/冰美式150、浓缩75、双份浓缩150、冷萃200、手冲140、拿铁/澳白/卡布奇诺100、抹茶60、红牛80；用户已给 mg 一律用原值。"
    } else {
        ""
    };
    let mut lines = vec![
        "[entry_mode=talk_bar]".to_string(),
        format!("local_time={dt}"),
        format!("island={} ({})", ir.meta.island_id, ir.meta.name),
        format!("entities: {}", entities.join("; ")),
        build_talk_direct_clue(ir),
    ];
    if !caffeine_hint.is_empty() {
        lines.push(caffeine_hint.to_string());
    }
    if !skeleton.is_empty() {
        lines.push(format!("home_nodes: {skeleton}"));
    }
    lines.join("\n")
}

fn build_today_space_body(storage: &HolmStorage, now_ms: i64, tz_offset_secs: i32) -> String {
    let dt = format_local_datetime(now_ms, tz_offset_secs);
    let counts = storage.count_active_records_by_island().unwrap_or_default();
    let islands = storage.list_islands().unwrap_or_default();
    let mut lines = vec![
        "[entry_mode=talk_bar, scope=today_space]".to_string(),
        format!("local_time={dt}"),
        "islands_catalog (0 raw records):".to_string(),
        build_today_space_direct_clue().to_string(),
    ];
    for row in islands.iter().take(16) {
        let count = counts.get(&row.island_id).copied().unwrap_or(0);
        let entities_str = storage
            .get_head_revision(&row.island_id)
            .ok()
            .and_then(|rev| serde_json::from_str::<IslandIr>(&rev.ir_json).ok())
            .map(|ir| {
                ir.schema
                    .entities
                    .iter()
                    .map(|(ename, espec)| {
                        let fnames: Vec<&str> =
                            espec.fields.keys().take(6).map(String::as_str).collect();
                        format!("{ename}({})", fnames.join(","))
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default();
        lines.push(format!(
            "- {}「{}」 records={} entities=[{}]",
            row.island_id, row.name, count, entities_str
        ));
    }
    lines.join("\n")
}

fn build_create_island_body(now_ms: i64, tz_offset_secs: i32) -> String {
    let dt = format_local_datetime(now_ms, tz_offset_secs);
    format!(
        "[entry_mode=create_island]\nlocal_time={dt}\n原则：首屏简洁、勿堆空图表；提供覆盖必填字段的 Form(create)、空状态与默认视图，经 create_island 出沙箱预览。首轮直接调用 create_island，勿先 get_ir_guide/get_island_schema/dry_run_preview 探查；ir_json 用紧凑单行 JSON 字符串一次输出完整 IR 防截断。结构须规范：schema.entities、actions、views 均为 id 键对象，勿用顶层 entities/forms 数组；form.submit_action 指向 actions 中含 insert_record 的动作。"
    )
}

fn outline_view_node(node: &ViewNode, depth: usize, out: &mut Vec<String>, max_lines: usize) {
    if out.len() >= max_lines || depth > 4 {
        return;
    }
    let indent = " ".repeat(depth);
    let label = node
        .display_label()
        .map(|s| format!("\"{s}\""))
        .unwrap_or_default();
    out.push(format!(
        "{indent}{}:{}{label}",
        node.id,
        node.kind.type_name()
    ));

    match &node.kind {
        ViewNodeKind::Page {
            toolbar, children, ..
        } => {
            for c in toolbar.iter().chain(children.iter()) {
                outline_view_node(c, depth + 1, out, max_lines);
            }
        }
        ViewNodeKind::Section { children, .. }
        | ViewNodeKind::VStack { children, .. }
        | ViewNodeKind::HStack { children, .. }
        | ViewNodeKind::MetricGrid { children, .. }
        | ViewNodeKind::LayoutFrame { children, .. } => {
            for c in children {
                outline_view_node(c, depth + 1, out, max_lines);
            }
        }
        ViewNodeKind::Form { children, .. } => {
            for c in children {
                // Keep top-level view outlines within ENTRY_BUDGET_SHAPE_ISLAND by skipping
                // leaf `field_input` children nested inside page/inline forms (entity fields
                // are already listed in the compact `entities:` header above).
                if depth >= 2 && matches!(c.kind, ViewNodeKind::FieldInput { .. }) {
                    continue;
                }
                outline_view_node(c, depth + 1, out, max_lines);
            }
        }
        ViewNodeKind::ActionChips {
            children,
            custom_form,
            ..
        } => {
            for c in children {
                outline_view_node(c, depth + 1, out, max_lines);
            }
            if let Some(form) = custom_form.as_deref() {
                outline_view_node(form, depth + 1, out, max_lines);
            }
        }
        ViewNodeKind::List { item_template, .. } => {
            outline_view_node(item_template, depth + 1, out, max_lines);
        }
        _ => {}
    }
}

fn build_shape_island_body(ir: &IslandIr, fallback_from_missing_node: bool) -> String {
    let header = if fallback_from_missing_node {
        "[entry_mode=shape_node, fallback_from_missing_node=true]"
    } else {
        "[entry_mode=shape_island]"
    };
    let theme_summary = match ir.theme.as_ref() {
        Some(t) => {
            let custom_tag = t
                .custom_design
                .as_ref()
                .and_then(|c| c.custom_theme_name.as_deref())
                .map(|n| format!(" custom={n}"))
                .unwrap_or_default();
            format!(
                "style={} accent={:?} surface={:?} typography={:?}{custom_tag}",
                t.style.as_str(),
                t.accent,
                t.surface,
                t.typography
            )
        }
        None => "style=native".to_string(),
    };
    let entities: Vec<String> = ir
        .schema
        .entities
        .keys()
        .map(|k| format_entity_compact(k, ir))
        .collect();
    let mut outline = Vec::new();
    // The primary view (usually `home`) is what shape/layout edits target.
    // Render it first so prefix-first truncation cannot clip its nodes; other
    // views follow in stable id order.
    let primary = primary_view_id(ir);
    let mut view_ids: Vec<&str> = ir.views.keys().map(String::as_str).collect();
    view_ids.sort_by_key(|id| (*id != primary.as_str(), *id));
    for view_id in view_ids {
        let root = &ir.views[view_id];
        outline.push(format!("view:{view_id}"));
        outline_view_node(root, 1, &mut outline, 96);
    }
    let queries: Vec<&str> = ir.queries.keys().map(String::as_str).collect();
    let actions: Vec<&str> = ir.actions.keys().map(String::as_str).collect();

    format!(
        "{header}\n{route_clue}\nisland={} ({})\ntheme: {theme_summary}\nentities: {}\nqueries: [{}]\nactions: [{}]\nviews:\n{}\n提示：直接 patch_island/set_theme/apply_layout_tweak 出预览。",
        ir.meta.island_id,
        ir.meta.name,
        entities.join("; "),
        queries.join(", "),
        actions.join(", "),
        outline.join("\n"),
        route_clue = build_shape_island_route_clue(ir),
    )
}

fn build_shape_node_body(ir: &IslandIr, node_id: &str, display_label: Option<&str>) -> String {
    let Ok(mut pruned) = prune_ir_for_node(ir, node_id) else {
        return build_shape_island_body(ir, true);
    };

    let build_json = |p: &crate::context::PrunedIrContext| -> String {
        let ancestors: Vec<Value> = p
            .ancestor_path
            .iter()
            .map(|a| json!({ "id": a.id, "type": a.node_type, "label": a.label }))
            .collect();
        let val = json!({
            "island_id": p.meta.island_id,
            "island_name": p.meta.name,
            "target_view_id": p.target_view_id,
            "selected_ir_node_id": p.selected_ir_node_id,
            "ancestor_path": ancestors,
            "target_subtree": p.target_subtree,
            "queries": p.queries,
            "actions": p.actions,
            "state": p.state,
            "schema": p.schema,
        });
        serde_json::to_string(&val).unwrap_or_default()
    };

    let mut payload_json = build_json(&pruned);
    // Deterministic budget guard: if serialized pruned context exceeds 900 tokens (leaving room for
    // 200 tokens of memories within 1,100), fold schema to only referenced entities.
    if estimate_tokens(&payload_json) > 900 {
        let mut referenced_entities: BTreeSet<String> = BTreeSet::new();
        for q in pruned.queries.values() {
            referenced_entities.insert(q.entity.clone());
        }
        if let Ok(sub_str) = serde_json::to_string(&pruned.target_subtree) {
            for ename in pruned.schema.entities.keys() {
                if sub_str.contains(ename) {
                    referenced_entities.insert(ename.clone());
                }
            }
        }
        if !referenced_entities.is_empty() {
            pruned
                .schema
                .entities
                .retain(|k, _| referenced_entities.contains(k));
            payload_json = build_json(&pruned);
        }
    }

    let label_note = display_label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|l| format!(" focused_label=\"{l}\""))
        .unwrap_or_default();

    format!(
        "[entry_mode=shape_node]{label_note}\n优先局部 patch_island / apply_layout_tweak 仅修改聚焦节点，勿打乱无关区块；用户未给具体新文案时按上下文主动拟稿并直接出预览，不要反问索要文案。上下文已含聚焦节点与 schema，直接 patch_island，无需先 get_ir_guide/get_island_schema 探查。记录路由：若用户意在新增/修改/删除/打卡数据记录而非改结构，本入口只调整结构与样式，须引导改用 Talk Bar/对话入口的记录工具；禁止用 patch_island/dry_run_preview 伪造记录写入或重复重试。\npruned_context={payload_json}"
    )
}

fn build_record_focus_body(
    storage: &HolmStorage,
    loaded_ir: Option<&IslandIr>,
    req: &SessionEntryRequest,
) -> String {
    let dt = format_local_datetime(req.now_ms, req.tz_offset_secs);
    let Some(ir) = loaded_ir else {
        return format!(
            "[entry_mode=record_focus]\nlocal_time={dt}\nisland_missing={}",
            req.active_island_id.as_deref().unwrap_or("none")
        );
    };
    let Some(record_id) = req
        .focused_record_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return format!(
            "[entry_mode=record_focus]\nlocal_time={dt}\nisland={} ({})\nrecord_missing=true",
            ir.meta.island_id, ir.meta.name
        );
    };

    let explicit_entity = req
        .focused_entity
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // Strictly read ONLY the single targeted record across the active island's entities.
    let mut matched: Option<(String, BTreeMap<String, Value>)> = None;
    if let Some(ent) = explicit_entity {
        if let Ok(Some(rec)) = storage.get_record(&ir.meta.island_id, ent, record_id) {
            matched = Some((ent.to_string(), rec.payload));
        }
    }
    if matched.is_none() {
        for entity_name in ir.schema.entities.keys() {
            if let Ok(Some(rec)) = storage.get_record(&ir.meta.island_id, entity_name, record_id) {
                matched = Some((entity_name.clone(), rec.payload));
                break;
            }
        }
    }

    match matched {
        Some((entity, payload)) => {
            let redacted = strip_record_sync_meta(&payload);
            let fields_json = serde_json::to_string(&redacted).unwrap_or_else(|_| "{}".to_string());
            let schema_line = format_entity_compact(&entity, ir);
            format!(
                "[entry_mode=record_focus]\nlocal_time={dt}\nisland={} ({})\nentity={entity}\nrecord_id={record_id}\nschema={schema_line}\nfocused_record={fields_json}\n提示：仅聚焦这一条记录；直接用 update_record / delete_record / propose_batch_mutation（拆单）处理，严禁泄露其他记录。「补/追加」文本须把旧值与新片段拼接后整体提交以保留旧值，只有「改成/改为」才整段替换；用户已明确给出拆分金额时按其数字生成批量提案，合计与原额不同只在确认摘要中提示，不得追问阻断。",
                ir.meta.island_id, ir.meta.name
            )
        }
        None => format!(
            "[entry_mode=record_focus]\nlocal_time={dt}\nisland={} ({})\nrecord_id={record_id}\nrecord_not_found=true",
            ir.meta.island_id, ir.meta.name
        ),
    }
}

fn pack_memories_with_refs(
    memories: &[ShaperMemory],
    token_budget: usize,
) -> (String, Vec<InjectedMemoryRef>) {
    if memories.is_empty() || token_budget < 20 {
        return (String::new(), Vec::new());
    }
    let header = "用户偏好习惯（自然遵循，勿向用户复述）：";
    let mut lines = vec![header.to_string()];
    let mut refs = Vec::new();

    for mem in memories {
        if !mem.enabled {
            continue;
        }
        let content = mem.content.trim();
        if content.is_empty() {
            continue;
        }
        let line = format!("- [{}] {}", mem.category.as_str(), content);
        let mut candidate_lines = lines.clone();
        candidate_lines.push(line.clone());
        let candidate_text = candidate_lines.join("\n");
        if estimate_tokens(&candidate_text) > token_budget {
            break;
        }
        lines.push(line);
        refs.push(InjectedMemoryRef {
            memory_id: mem.memory_id.clone(),
            category: mem.category.as_str().to_string(),
            content: content.to_string(),
        });
    }

    if refs.is_empty() {
        (String::new(), Vec::new())
    } else {
        (lines.join("\n"), refs)
    }
}

fn truncate_to_token_budget(text: &str, max_tokens: usize) -> String {
    if estimate_tokens(text) <= max_tokens {
        return text.to_string();
    }
    let suffix = "…";
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push_str(suffix);
        if estimate_tokens(&candidate) <= max_tokens {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..lo].iter().collect();
    if lo < chars.len() {
        out.push_str(suffix);
    }
    out
}
