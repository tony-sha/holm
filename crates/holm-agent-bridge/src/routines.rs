//! Strictly read-only proactive Agent Routines engine (Design v2 §6.2 & §8.1).
//!
//! Security invariants:
//! - [`dispatch_readonly_routine_tool`] is hard-isolated from write/delete/batch tools via
//!   the compile-time allowlist [`ROUTINE_READONLY_TOOLS`] (6 read-only tools only).
//! - Threshold evaluation uses deterministic `cooldown_bucket` (`day`/`week`/`month`/`once`)
//!   and `dedup_key` idempotency so repeated writes never spam the inbox.
//! - Offline brief generation uses deterministic local templates with zero network calls.
//! - `widget_json` is strictly bounded to `<= 8_192 B` with zero base64 and zero 64-hex attachment IDs.

use holm_storage::{
    validate_routine_widget_json, AgentRoutineRow, AgentRoutineRunRow, HolmStorage,
    NewAgentRoutineRun, MAX_ROUTINE_WIDGET_JSON_BYTES,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::agent_tools::{AgentToolContext, AgentToolOutput, AgentToolSideEffect, AgentToolState};

/// Unified OS notification identifier prefix for scheduled proactive routines.
pub const ROUTINE_REMINDER_IDENTIFIER_PREFIX: &str = "holm.rem.routine.";

/// Hardcoded allowlist of read-only tools permitted inside proactive routines.
pub const ROUTINE_READONLY_TOOLS: &[&str] = &[
    "list_islands",
    "get_island_schema",
    "query_records",
    "aggregate_records",
    "get_recent_activity",
    "list_todos",
];

/// Re-exported hard limit on `agent_routine_runs.widget_json` serialized bytes.
pub const ROUTINE_WIDGET_JSON_MAX_BYTES: usize = MAX_ROUTINE_WIDGET_JSON_BYTES;

/// Supported cooldown deduplication buckets for proactive routines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutineCooldownBucket {
    Day,
    Week,
    Month,
    Once,
}

impl RoutineCooldownBucket {
    /// Parses a persisted cooldown bucket string strictly.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim() {
            "day" => Ok(Self::Day),
            "week" => Ok(Self::Week),
            "month" => Ok(Self::Month),
            "once" => Ok(Self::Once),
            other => Err(format!("invalid routine cooldown_bucket: '{other}'")),
        }
    }
}

/// Comparison operator for `threshold` proactive routines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutineThresholdOp {
    Gt,
    Gte,
    Lt,
    Lte,
    Eq,
}

impl RoutineThresholdOp {
    #[must_use]
    pub fn matches(self, actual: f64, threshold: f64) -> bool {
        if !actual.is_finite() || !threshold.is_finite() {
            return false;
        }
        match self {
            Self::Gt => actual > threshold,
            Self::Gte => actual >= threshold,
            Self::Lt => actual < threshold,
            Self::Lte => actual <= threshold,
            Self::Eq => (actual - threshold).abs() < 1e-6,
        }
    }

    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Gt => ">",
            Self::Gte => ">=",
            Self::Lt => "<",
            Self::Lte => "<=",
            Self::Eq => "==",
        }
    }
}

/// Declarative spec for `trigger_kind == "schedule"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineScheduleSpec {
    pub hour: u8,
    pub minute: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weekdays: Vec<u8>,
}

/// Declarative spec for `trigger_kind == "threshold"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoutineThresholdSpec {
    pub entity: String,
    /// `"sum" | "avg" | "count" | "min" | "max"`.
    #[serde(default = "default_metric")]
    pub metric: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default = "default_op")]
    pub op: RoutineThresholdOp,
    pub threshold: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

fn default_metric() -> String {
    "sum".to_string()
}

const fn default_op() -> RoutineThresholdOp {
    RoutineThresholdOp::Gt
}

/// Result of evaluating a threshold routine against live read-only storage.
#[derive(Debug, Clone, PartialEq)]
pub struct RoutineThresholdEvaluation {
    pub triggered: bool,
    pub skipped_by_cooldown: bool,
    pub actual_value: f64,
    pub threshold: f64,
    pub bucket_key: String,
    pub dedup_key: String,
}

/// Deterministic offline brief generated for a routine run inbox card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineOfflineBrief {
    pub title: String,
    pub summary_markdown: String,
    pub widget_json: Option<String>,
    pub engine_mode: String,
    pub dedup_key: String,
}

/// Hard-isolated read-only tool dispatcher for proactive routines.
/// Rejects every tool outside [`ROUTINE_READONLY_TOOLS`] at the entry boundary.
pub fn dispatch_readonly_routine_tool(
    storage: &HolmStorage,
    state: &mut AgentToolState,
    ctx: &AgentToolContext,
    tool_name: &str,
    args_json: &str,
) -> AgentToolOutput {
    if !ROUTINE_READONLY_TOOLS.contains(&tool_name) {
        return AgentToolOutput::err(
            tool_name,
            AgentToolSideEffect::Read,
            "routine_tool_forbidden",
            "proactive routines may only invoke hardcoded read-only tools",
        );
    }
    crate::agent_tools::dispatch_agent_tool(storage, state, ctx, tool_name, args_json)
}

/// Computes the deterministic local-time cooldown bucket key using pure integer civil calendar math.
#[must_use]
pub fn compute_cooldown_bucket_key(
    bucket: RoutineCooldownBucket,
    now_ms: i64,
    tz_offset_secs: i32,
) -> String {
    if bucket == RoutineCooldownBucket::Once {
        return "once".to_string();
    }
    let local_secs = now_ms
        .div_euclid(1000)
        .saturating_add(i64::from(tz_offset_secs));
    let days = local_secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    match bucket {
        RoutineCooldownBucket::Day => format!("{y:04}-{m:02}-{d:02}"),
        RoutineCooldownBucket::Month => format!("{y:04}-{m:02}"),
        RoutineCooldownBucket::Week => {
            // Monday-based week number anchored to days since Unix epoch (1970-01-01 was Thursday = 3).
            let dow = (days + 3).rem_euclid(7);
            let monday = days - dow;
            let (wy, wm, wd) = civil_from_days(monday);
            format!("w-{wy:04}-{wm:02}-{wd:02}")
        }
        RoutineCooldownBucket::Once => "once".to_string(),
    }
}

/// Howard Hinnant's branch-free Gregorian civil-from-days algorithm (UTC/local day index).
fn civil_from_days(z_in: i64) -> (i64, u32, u32) {
    let z = z_in + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y_adj = if m <= 2 { y + 1 } else { y };
    (y_adj, m as u32, d as u32)
}

/// Computes an idempotent deduplication key combining `routine_id` and `bucket_key`.
#[must_use]
pub fn compute_routine_dedup_key(routine_id: &str, bucket_key: &str) -> String {
    format!("routine:{}:{}", routine_id.trim(), bucket_key.trim())
}

/// Validates a serialized routine `widget_json` string (`<= 8_192 B`, zero base64, zero 64-hex IDs).
pub fn validate_routine_widget_json_str(widget_json: Option<&str>) -> Result<(), String> {
    validate_routine_widget_json(widget_json).map_err(|e| e.to_string())
}

fn default_readonly_ctx(
    island_id: Option<&str>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> AgentToolContext {
    AgentToolContext {
        active_island_id: island_id.map(str::to_string),
        focused_node_id: None,
        focused_record_id: None,
        attached_image_ref: None,
        attachments_root: None,
        allowed_export_roots: Vec::new(),
        session_id: None,
        now_ms,
        tz_offset_secs,
        locale: "zh".to_string(),
        run_mutation_count: 0,
        platform_uses_file_picker: false,
    }
}

fn extract_aggregate_value(data: &Value, metric: &str) -> Option<f64> {
    if let Some(v) = data.get("value").and_then(Value::as_f64) {
        return Some(v);
    }
    if let Some(v) = data.get(metric).and_then(Value::as_f64) {
        return Some(v);
    }
    if let Some(v) = data.get("result").and_then(Value::as_f64) {
        return Some(v);
    }
    if let Some(v) = data.get("count").and_then(Value::as_f64) {
        return Some(v);
    }
    None
}

/// Evaluates a single `threshold` routine strictly via [`dispatch_readonly_routine_tool`].
pub fn evaluate_threshold_routine(
    storage: &HolmStorage,
    routine: &AgentRoutineRow,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<RoutineThresholdEvaluation, String> {
    if routine.trigger_kind != "threshold" {
        return Err(format!(
            "routine '{}' is not a threshold routine",
            routine.routine_id
        ));
    }
    let spec: RoutineThresholdSpec = serde_json::from_str(&routine.trigger_json)
        .map_err(|e| format!("invalid threshold trigger_json: {e}"))?;
    let bucket = RoutineCooldownBucket::parse(&routine.cooldown_bucket)?;
    let bucket_key = compute_cooldown_bucket_key(bucket, now_ms, tz_offset_secs);
    let dedup_key = compute_routine_dedup_key(&routine.routine_id, &bucket_key);

    let island_id = routine
        .island_id
        .as_deref()
        .ok_or_else(|| "threshold routine requires an island_id".to_string())?;
    let mut state = AgentToolState::new();
    let ctx = default_readonly_ctx(Some(island_id), now_ms, tz_offset_secs);
    let mut args = json!({
        "island_id": island_id,
        "entity": spec.entity,
        "metric": spec.metric,
    });
    if let Some(ref field) = spec.field {
        args["field"] = Value::String(field.clone());
    }
    let out = dispatch_readonly_routine_tool(
        storage,
        &mut state,
        &ctx,
        "aggregate_records",
        &args.to_string(),
    );
    if !out.ok {
        return Err(format!(
            "readonly aggregate_records failed: {}",
            out.payload_json
        ));
    }
    let actual_value = serde_json::from_str::<Value>(&out.payload_json)
        .ok()
        .and_then(|val| extract_aggregate_value(&val, &spec.metric))
        .unwrap_or(0.0);

    let condition_met = spec.op.matches(actual_value, spec.threshold);
    let skipped_by_cooldown =
        condition_met && routine.last_fired_key.as_deref() == Some(bucket_key.as_str());

    Ok(RoutineThresholdEvaluation {
        triggered: condition_met && !skipped_by_cooldown,
        skipped_by_cooldown,
        actual_value,
        threshold: spec.threshold,
        bucket_key,
        dedup_key,
    })
}

/// Generates a deterministic offline template brief using ONLY [`dispatch_readonly_routine_tool`].
pub fn generate_offline_routine_brief(
    storage: &HolmStorage,
    routine: &AgentRoutineRow,
    eval: Option<&RoutineThresholdEvaluation>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<RoutineOfflineBrief, String> {
    let bucket = RoutineCooldownBucket::parse(&routine.cooldown_bucket)?;
    let bucket_key = compute_cooldown_bucket_key(bucket, now_ms, tz_offset_secs);
    let dedup_key = eval
        .map(|e| e.dedup_key.clone())
        .unwrap_or_else(|| compute_routine_dedup_key(&routine.routine_id, &bucket_key));

    let mut state = AgentToolState::new();
    let ctx = default_readonly_ctx(routine.island_id.as_deref(), now_ms, tz_offset_secs);

    let mut activity_args = json!({ "days": 7, "limit": 5 });
    if let Some(ref iid) = routine.island_id {
        activity_args["island_id"] = Value::String(iid.clone());
    }
    let activity = dispatch_readonly_routine_tool(
        storage,
        &mut state,
        &ctx,
        "get_recent_activity",
        &activity_args.to_string(),
    );
    let todos = dispatch_readonly_routine_tool(
        storage,
        &mut state,
        &ctx,
        "list_todos",
        &json!({ "status": "open", "limit": 5 }).to_string(),
    );

    let mut summary = String::new();
    let widget_json = if let Some(ev) = eval {
        let spec: Option<RoutineThresholdSpec> = serde_json::from_str(&routine.trigger_json).ok();
        let unit = spec.as_ref().and_then(|s| s.unit.as_deref()).unwrap_or("");
        let op_sym = spec.as_ref().map(|s| s.op.symbol()).unwrap_or(">");
        summary.push_str(&format!(
            "当前值 **{:.1}{unit}**（阈值 {op_sym} {:.1}{unit}）。",
            ev.actual_value, ev.threshold
        ));
        let widget = json!({
            "kind": "metric_card",
            "title": routine.title,
            "value": format!("{:.1}{unit}", ev.actual_value),
            "threshold": ev.threshold,
            "tone": "warning",
        })
        .to_string();
        validate_routine_widget_json_str(Some(&widget))?;
        Some(widget)
    } else {
        summary.push_str(&format!("周期简报（{bucket_key}）。"));
        None
    };

    if activity.ok {
        if let Ok(v) = serde_json::from_str::<Value>(&activity.payload_json) {
            let n = v.get("items").and_then(Value::as_array).map_or(0, Vec::len);
            summary.push_str(&format!("\n- 近期动态：{n} 条记录"));
        }
    }
    if todos.ok {
        if let Ok(v) = serde_json::from_str::<Value>(&todos.payload_json) {
            let n = v
                .get("todos")
                .or_else(|| v.get("items"))
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            summary.push_str(&format!("\n- 待办概览：{n} 项未完成"));
        }
    }

    Ok(RoutineOfflineBrief {
        title: routine.title.clone(),
        summary_markdown: summary,
        widget_json,
        engine_mode: "offline_template".to_string(),
        dedup_key,
    })
}

/// Evaluates all enabled `threshold` routines attached to `island_id`, inserts newly triggered
/// briefs idempotently into `agent_routine_runs`, and updates `last_fired_key`.
pub fn run_threshold_routines_for_island(
    storage: &HolmStorage,
    island_id: &str,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<Vec<AgentRoutineRunRow>, String> {
    let routines = storage
        .list_agent_routines(Some(island_id), true)
        .map_err(|e| format!("failed to list routines: {e}"))?;
    let mut fired = Vec::new();
    for routine in routines {
        if routine.trigger_kind != "threshold" {
            continue;
        }
        let eval = evaluate_threshold_routine(storage, &routine, now_ms, tz_offset_secs)?;
        if !eval.triggered {
            continue;
        }
        let brief =
            generate_offline_routine_brief(storage, &routine, Some(&eval), now_ms, tz_offset_secs)?;
        validate_routine_widget_json_str(brief.widget_json.as_deref())?;
        let run_id = format!("rr_{}", ulid::Ulid::new());
        let inserted = storage
            .insert_agent_routine_run(&NewAgentRoutineRun {
                run_id: &run_id,
                routine_id: &routine.routine_id,
                island_id: routine.island_id.as_deref(),
                dedup_key: &brief.dedup_key,
                status: "unread",
                title: &brief.title,
                summary_markdown: &brief.summary_markdown,
                widget_json: brief.widget_json.as_deref(),
                engine_mode: &brief.engine_mode,
                created_at: now_ms,
            })
            .map_err(|e| format!("failed to persist routine run: {e}"))?;
        if let Some(row) = inserted {
            let _ = storage
                .mark_agent_routine_fired(&routine.routine_id, &eval.bucket_key, now_ms)
                .map_err(|e| format!("failed to mark routine fired: {e}"))?;
            fired.push(row);
        }
    }
    Ok(fired)
}
