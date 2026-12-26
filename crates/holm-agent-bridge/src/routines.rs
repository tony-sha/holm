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
    #[serde(default)]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weekdays: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_at_ms: Option<i64>,
    #[serde(default)]
    pub snooze_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_thesis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horizon_days: Option<u32>,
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
        user_turn_text: None,
        user_turn_has_image: false,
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

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Evaluates all enabled one-shot (`cooldown_bucket == "once"`) scheduled routines that are due
/// at `now_ms`. For `decision_checkin` routines, checks the underlying `decision_entry` record
/// read-only: if deleted or already `reviewed`, silently disables the routine; otherwise inserts
/// an idempotent inbox card (`offline_template`) and marks `last_fired_key`.
pub fn evaluate_due_routines(
    storage: &HolmStorage,
    now_ms: i64,
    _tz_offset_secs: i32,
    locale: &str,
) -> Result<Vec<AgentRoutineRunRow>, String> {
    let routines = storage
        .list_agent_routines(None, true)
        .map_err(|e| format!("failed to list routines: {e}"))?;
    let is_en = locale.trim().to_ascii_lowercase().starts_with("en");
    let mut fired = Vec::new();

    for routine in routines {
        if routine.trigger_kind != "schedule" || routine.cooldown_bucket != "once" {
            continue;
        }
        let Ok(spec) = serde_json::from_str::<RoutineScheduleSpec>(&routine.trigger_json) else {
            continue;
        };
        let Some(due_at_ms) = spec.due_at_ms.filter(|&ms| ms > 0) else {
            continue;
        };
        if now_ms < due_at_ms {
            continue;
        }
        let expected_key = if spec.snooze_count == 0 {
            "once".to_string()
        } else {
            format!("once:s{}", spec.snooze_count)
        };
        if routine.last_fired_key.as_deref() == Some(expected_key.as_str()) {
            continue;
        }

        let is_decision_checkin = spec.kind.as_deref() == Some("decision_checkin");
        let (title, summary_markdown, widget_json) = if is_decision_checkin {
            let island_id = routine.island_id.as_deref().unwrap_or("decision_journal");
            let entity = spec.entity.as_deref().unwrap_or("decision_entry");
            let mut decision_title = spec
                .decision_title
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| routine.title.clone());
            let mut original_thesis = spec.original_thesis.clone().unwrap_or_default();

            if let Some(record_id) = spec.record_id.as_deref().filter(|s| !s.trim().is_empty()) {
                match storage.get_record(island_id, entity, record_id) {
                    Ok(Some(rec)) if rec.deleted_at.is_none() => {
                        let status = rec
                            .payload
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if status == "reviewed" {
                            let _ = storage.set_agent_routine_enabled(
                                &routine.routine_id,
                                false,
                                now_ms,
                            );
                            continue;
                        }
                        if let Some(live_title) = rec
                            .payload
                            .get("title")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            decision_title = live_title.to_string();
                        }
                        if let Some(live_thesis) = rec
                            .payload
                            .get("initial_thesis")
                            .or_else(|| rec.payload.get("thesis"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            original_thesis = live_thesis.to_string();
                        }
                    }
                    Ok(_) => {
                        // Record was deleted or does not exist: quietly archive the routine.
                        let _ =
                            storage.set_agent_routine_enabled(&routine.routine_id, false, now_ms);
                        continue;
                    }
                    Err(e) => {
                        return Err(format!("failed to read decision record: {e}"));
                    }
                }
            }

            let clipped_title = truncate_chars(&decision_title, 80);
            let clipped_thesis = truncate_chars(&original_thesis, 320);
            let card_title = if is_en {
                format!("Check-in: {clipped_title}")
            } else {
                format!("回访选择：{clipped_title}")
            };
            let question = if is_en {
                "Looking back now, would you still make the same call?"
            } else {
                "现在回头看，你还会这样选吗？"
            };
            let summary = if clipped_thesis.is_empty() {
                question.to_string()
            } else {
                format!("{question}\n\n> {clipped_thesis}")
            };
            let widget = json!({
                "kind": "decision_checkin",
                "island_id": island_id,
                "entity": entity,
                "record_id": spec.record_id,
                "decision_title": clipped_title,
                "original_thesis": clipped_thesis,
                "decided_at_ms": spec.decided_at_ms,
                "horizon_days": spec.horizon_days.unwrap_or(14),
                "snooze_count": spec.snooze_count,
            })
            .to_string();
            validate_routine_widget_json_str(Some(&widget))?;
            (card_title, summary, Some(widget))
        } else {
            let summary = if routine.prompt_text.trim().is_empty() {
                if is_en {
                    "Your scheduled reminder is ready.".to_string()
                } else {
                    "你约定的提醒时间到了。".to_string()
                }
            } else {
                routine.prompt_text.clone()
            };
            (routine.title.clone(), summary, None)
        };

        let dedup_key = compute_routine_dedup_key(&routine.routine_id, &expected_key);
        let run_id = format!("rr_{}", ulid::Ulid::new());
        let inserted = storage
            .insert_agent_routine_run(&NewAgentRoutineRun {
                run_id: &run_id,
                routine_id: &routine.routine_id,
                island_id: routine.island_id.as_deref(),
                dedup_key: &dedup_key,
                status: "unread",
                title: &title,
                summary_markdown: &summary_markdown,
                widget_json: widget_json.as_deref(),
                engine_mode: "offline_template",
                created_at: now_ms,
            })
            .map_err(|e| format!("failed to persist due routine run: {e}"))?;
        if let Some(row) = inserted {
            let _ = storage
                .mark_agent_routine_fired(&routine.routine_id, &expected_key, now_ms)
                .map_err(|e| format!("failed to mark routine fired: {e}"))?;
            fired.push(row);
        }
    }

    Ok(fired)
}

#[cfg(test)]
mod due_routine_tests {
    use super::*;
    use holm_storage::{IndexSlotBinding, UpsertAgentRoutine};
    use std::collections::BTreeMap;

    #[test]
    fn evaluate_due_routines_fires_once_supports_snooze_and_archives_reviewed() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let now_ms = 1_767_225_600_000i64;
        let due_ms = now_ms + 14 * 86_400_000;

        storage
            .create_island("decision_journal", "选择日志", "{}", "init", now_ms)
            .unwrap();
        let mut payload = BTreeMap::new();
        payload.insert("title".to_string(), json!("是否接下跨团队重构"));
        payload.insert("thesis".to_string(), json!("预计两周理顺核心链路"));
        payload.insert("status".to_string(), json!("open"));
        let rec = storage
            .insert_record(
                "decision_journal",
                "decision_entry",
                1,
                payload,
                &IndexSlotBinding::empty(),
                now_ms,
            )
            .unwrap();

        storage
            .upsert_agent_routine(&UpsertAgentRoutine {
                routine_id: "followup_dj_test",
                island_id: Some("decision_journal"),
                title: "回访选择：是否接下跨团队重构",
                prompt_text: "",
                trigger_kind: "schedule",
                trigger_json: &json!({
                    "hour": 20,
                    "minute": 0,
                    "kind": "decision_checkin",
                    "due_at_ms": due_ms,
                    "snooze_count": 0,
                    "entity": "decision_entry",
                    "record_id": rec.record_id,
                    "decision_title": "是否接下跨团队重构",
                    "original_thesis": "预计两周理顺核心链路",
                    "decided_at_ms": now_ms,
                    "horizon_days": 14
                })
                .to_string(),
                cooldown_bucket: "once",
                enabled: true,
                now_ms,
            })
            .unwrap();

        // Not due yet
        assert!(evaluate_due_routines(&storage, due_ms - 1_000, 0, "zh")
            .unwrap()
            .is_empty());

        // Fires once when due
        let first = evaluate_due_routines(&storage, due_ms + 1_000, 0, "zh").unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].dedup_key, "routine:followup_dj_test:once");
        assert!(first[0]
            .summary_markdown
            .contains("现在回头看，你还会这样选吗？"));
        assert!(first[0].widget_json.as_deref().unwrap().len() < 1024);

        // Idempotent on immediate re-evaluation
        assert!(evaluate_due_routines(&storage, due_ms + 2_000, 0, "zh")
            .unwrap()
            .is_empty());

        // Snooze +7 days -> fires again with `once:s1`
        let snooze_due = due_ms + 7 * 86_400_000;
        storage
            .upsert_agent_routine(&UpsertAgentRoutine {
                routine_id: "followup_dj_test",
                island_id: Some("decision_journal"),
                title: "回访选择：是否接下跨团队重构",
                prompt_text: "",
                trigger_kind: "schedule",
                trigger_json: &json!({
                    "hour": 20,
                    "minute": 0,
                    "kind": "decision_checkin",
                    "due_at_ms": snooze_due,
                    "snooze_count": 1,
                    "entity": "decision_entry",
                    "record_id": rec.record_id,
                    "decision_title": "是否接下跨团队重构",
                    "original_thesis": "预计两周理顺核心链路",
                    "decided_at_ms": now_ms,
                    "horizon_days": 14
                })
                .to_string(),
                cooldown_bucket: "once",
                enabled: true,
                now_ms: due_ms + 3_000,
            })
            .unwrap();
        let second = evaluate_due_routines(&storage, snooze_due + 1_000, 0, "en").unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].dedup_key, "routine:followup_dj_test:once:s1");
        assert!(second[0]
            .summary_markdown
            .contains("Looking back now, would you still make the same call?"));

        // Once record is marked `reviewed`, future snooze auto-archives the routine
        let mut patch = BTreeMap::new();
        patch.insert("status".to_string(), json!("reviewed"));
        storage
            .update_record(
                "decision_journal",
                "decision_entry",
                &rec.record_id,
                1,
                patch,
                &IndexSlotBinding::empty(),
                snooze_due + 2_000,
            )
            .unwrap();
        let snooze_due_2 = snooze_due + 7 * 86_400_000;
        storage
            .upsert_agent_routine(&UpsertAgentRoutine {
                routine_id: "followup_dj_test",
                island_id: Some("decision_journal"),
                title: "回访选择：是否接下跨团队重构",
                prompt_text: "",
                trigger_kind: "schedule",
                trigger_json: &json!({
                    "hour": 20,
                    "minute": 0,
                    "kind": "decision_checkin",
                    "due_at_ms": snooze_due_2,
                    "snooze_count": 2,
                    "entity": "decision_entry",
                    "record_id": rec.record_id
                })
                .to_string(),
                cooldown_bucket: "once",
                enabled: true,
                now_ms: snooze_due + 3_000,
            })
            .unwrap();
        assert!(
            evaluate_due_routines(&storage, snooze_due_2 + 1_000, 0, "zh")
                .unwrap()
                .is_empty()
        );
        let active = storage
            .list_agent_routines(Some("decision_journal"), true)
            .unwrap();
        assert!(
            active.is_empty(),
            "reviewed decision routine must be disabled"
        );
    }
}
