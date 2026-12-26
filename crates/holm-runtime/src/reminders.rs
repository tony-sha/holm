//! Pure-sync, zero-network local declarative reminder calculation, threshold deduplication,
//! and static Gate 2 validation helpers for Holm v0.3.0 (WS-C).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{
    DateTime, Datelike, Days, FixedOffset, LocalResult, NaiveDate, TimeZone, Timelike, Utc,
};
use holm_expr::{
    analyze_expr, eval_row, eval_template, parse_expr, parse_prefixed_expr, EvalClock, EvalLevel,
    Expr, ExprValue, RowEvalContext,
};
use holm_ir::{FieldType, HolmValue, IslandIr, ReminderRule, ReminderSpec, ThresholdOperator};
use holm_storage::{
    HolmStorage, IslandReminderPrefs, RecordFilter, ReminderFireLogEntry, GLOBAL_REMINDER_SCOPE_ID,
};
use serde::{Deserialize, Serialize};

use crate::error::RuntimeError;
use crate::query::{evaluate_queries, query_output_columns};
use crate::value::{holm_map_to_expr, hydrate_record, validate_clock};

/// Default local wall-clock hour for `RecordDateLeadTime` when omitted.
pub const DEFAULT_LEAD_TIME_HOUR: u8 = 9;
/// Default local wall-clock minute for `RecordDateLeadTime` when omitted.
pub const DEFAULT_LEAD_TIME_MINUTE: u8 = 0;
/// Maximum allowed lead days before a record timestamp.
pub const MAX_LEAD_DAYS: u8 = 90;
/// Default forward schedule horizon in days.
pub const DEFAULT_SCHEDULE_HORIZON_DAYS: u32 = 7;
/// Maximum forward schedule horizon in days.
pub const MAX_SCHEDULE_HORIZON_DAYS: u32 = 90;
/// iOS system pending local notification quota.
pub const IOS_PENDING_NOTIFICATION_QUOTA: usize = 64;
/// Deterministic OS notification identifier prefix owned by Holm.
pub const REMINDER_IDENTIFIER_PREFIX: &str = "holm.rem.";
/// Identifier prefix for local one-shot reminders scheduled by HolmAgentCore.
/// Stays under `holm.rem.` so existing platform `ReminderScheduler` reconciliation removes
/// cancelled/undone/orphaned notifications with zero changes.
pub const AGENT_REMINDER_IDENTIFIER_PREFIX: &str = "holm.rem.agent.";
/// Identifier prefix for local scheduled proactive Agent Routines (SQLite v8).
/// Stays under `holm.rem.` so platform `ReminderScheduler` reconciles and cancels deleted islands cleanly.
pub const ROUTINE_REMINDER_IDENTIFIER_PREFIX: &str = "holm.rem.routine.";

/// Milliseconds per minute.
const MS_PER_MINUTE: i64 = 60_000;
/// Milliseconds per day (UTC / fixed-offset).
const MS_PER_DAY: i64 = 86_400_000;
/// Minutes in a single day (`0..=1439`).
const MINUTES_PER_DAY: i32 = 1440;

/// A future local notification computed by [`compute_reminder_schedule`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledReminder {
    /// Stable OS notification identifier (`holm.rem.<dedup_key>`).
    pub identifier: String,
    /// Deterministic SHA-256 hex key over `island_id|reminder_id|window_bucket`.
    pub dedup_key: String,
    pub island_id: String,
    pub reminder_id: String,
    pub title: String,
    pub body: String,
    pub target_view_id: String,
    pub deep_link_url: String,
    /// Effective fire timestamp in UTC epoch milliseconds (after quiet-hours deferral).
    pub fire_at_ms: i64,
    /// Local logical window bucket used for deduplication across TZ recomputes.
    pub window_bucket: String,
    /// `true` if `fire_at_ms` was pushed forward to the end of quiet hours.
    pub deferred_by_quiet_hours: bool,
    /// Associated record ID for `RecordDateLeadTime` reminders.
    pub record_id: Option<String>,
}

/// A threshold alert triggered immediately after an island mutation by [`evaluate_threshold_reminders`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggeredReminder {
    /// Stable OS notification identifier (`holm.rem.<dedup_key>`).
    pub identifier: String,
    /// Deterministic SHA-256 hex key over `island_id|reminder_id|window_bucket`.
    pub dedup_key: String,
    pub island_id: String,
    pub reminder_id: String,
    pub title: String,
    pub body: String,
    pub target_view_id: String,
    pub deep_link_url: String,
    /// Timestamp when the threshold fired in UTC epoch milliseconds.
    pub fired_at_ms: i64,
    /// Effective delivery timestamp in UTC epoch milliseconds (deferred if inside quiet hours).
    pub deliver_at_ms: i64,
    pub window_bucket: String,
    pub metric_value: f64,
    pub threshold: f64,
    pub operator: ThresholdOperator,
    /// `true` when firing occurred during quiet hours and delivery was deferred to window end.
    pub deferred_by_quiet_hours: bool,
}

/// Static Gate 2 diagnostic payload returned by [`validate_reminders`].
///
/// Maps directly onto `holm_validator::DiagnosticError::sanitized(2, ...)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderValidationError {
    pub path: String,
    pub code: String,
    pub expected: String,
    pub actual: String,
    pub hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EffectivePrefs {
    enabled: bool,
    quiet_window: Option<(i32, i32)>,
}

/// Computes the deterministic SHA-256 hex deduplication key:
/// `sha256(island_id | reminder_id | window_bucket)`.
#[must_use]
pub fn compute_reminder_dedup_key(
    island_id: &str,
    reminder_id: &str,
    window_bucket: &str,
) -> String {
    let payload = format!("{island_id}|{reminder_id}|{window_bucket}");
    sha256_hex(payload.as_bytes())
}

/// Builds a stable Holm notification identifier from a deduplication key.
#[must_use]
pub fn reminder_identifier(dedup_key: &str) -> String {
    format!("{REMINDER_IDENTIFIER_PREFIX}{dedup_key}")
}

/// Builds the percent-encoded deep link `holm://island/<island_id>?view=<view_id>`.
#[must_use]
pub fn build_reminder_deep_link(island_id: &str, view_id: &str) -> String {
    let enc_island = percent_encode_component(island_id);
    let enc_view = percent_encode_component(view_id);
    format!("holm://island/{enc_island}?view={enc_view}")
}

/// Computes all upcoming `RecurringSchedule` and `RecordDateLeadTime` reminders across all
/// enabled islands within `[now_ms, now_ms + horizon_days]`.
///
/// Respects global (`__global__`) and per-island enable flags, quiet-hour deferral, timezone
/// offset, and `reminder_fire_log` deduplication. Results are sorted chronologically by
/// `(fire_at_ms, identifier)` so iOS shells can safely truncate to the 64-notification quota.
pub fn compute_reminder_schedule(
    storage: &HolmStorage,
    now_ms: i64,
    tz_offset_secs: i32,
    horizon_days: u32,
) -> Result<Vec<ScheduledReminder>, RuntimeError> {
    let clock = EvalClock::new(now_ms, tz_offset_secs);
    validate_clock(clock)?;

    if horizon_days == 0 {
        return Ok(Vec::new());
    }

    let capped_horizon = horizon_days.min(MAX_SCHEDULE_HORIZON_DAYS);
    let offset = fixed_offset(tz_offset_secs)?;
    let local_now = utc_ms_to_local(now_ms, offset)?;
    let horizon_end_ms =
        now_ms.saturating_add(i64::from(capped_horizon).saturating_mul(MS_PER_DAY));

    let global_prefs = storage.get_island_reminder_prefs(GLOBAL_REMINDER_SCOPE_ID)?;
    if let Some(ref gp) = global_prefs {
        if !gp.enabled {
            return Ok(Vec::new());
        }
    }

    let islands = storage.list_islands()?;
    let mut scheduled = Vec::new();
    let mut seen_keys = BTreeSet::new();

    for island_row in islands {
        let island_prefs = storage.get_island_reminder_prefs(&island_row.island_id)?;
        let effective = resolve_effective_prefs(global_prefs.as_ref(), island_prefs.as_ref());
        if !effective.enabled {
            continue;
        }

        let head = storage.get_head_revision(&island_row.island_id)?;
        let Ok(ir) = serde_json::from_str::<IslandIr>(&head.ir_json) else {
            continue;
        };
        if ir.reminders.is_empty() {
            continue;
        }

        for spec in &ir.reminders {
            if !spec.enabled {
                continue;
            }
            match &spec.rule {
                ReminderRule::RecurringSchedule {
                    hour,
                    minute,
                    weekdays,
                } => {
                    schedule_recurring(
                        storage,
                        &island_row.island_id,
                        spec,
                        *hour,
                        *minute,
                        weekdays,
                        local_now.date_naive(),
                        offset,
                        now_ms,
                        horizon_end_ms,
                        capped_horizon,
                        effective.quiet_window,
                        &mut seen_keys,
                        &mut scheduled,
                    )?;
                }
                ReminderRule::RecordDateLeadTime {
                    entity,
                    date_field,
                    lead_days,
                    filter_expr,
                    hour,
                    minute,
                } => {
                    schedule_record_lead_time(
                        storage,
                        &ir,
                        &island_row.island_id,
                        spec,
                        entity,
                        date_field,
                        *lead_days,
                        filter_expr.as_deref(),
                        hour.unwrap_or(DEFAULT_LEAD_TIME_HOUR),
                        minute.unwrap_or(DEFAULT_LEAD_TIME_MINUTE),
                        offset,
                        clock,
                        now_ms,
                        horizon_end_ms,
                        effective.quiet_window,
                        &mut seen_keys,
                        &mut scheduled,
                    )?;
                }
                ReminderRule::LocalThreshold { .. } => {
                    // Evaluated synchronously after mutations via `evaluate_threshold_reminders`.
                }
            }
        }
    }

    // Merge local-only one-shot reminders from SQLite v7 (`holm.rem.agent.<id>`).
    let one_shots = storage.list_agent_one_shot_reminders(Some("scheduled"), None)?;
    for rem in one_shots {
        if rem.trigger_at_ms < now_ms || rem.trigger_at_ms > horizon_end_ms {
            continue;
        }
        let scope_id = rem
            .island_id
            .clone()
            .unwrap_or_else(|| GLOBAL_REMINDER_SCOPE_ID.to_string());
        let island_prefs = if rem.island_id.is_some() {
            storage.get_island_reminder_prefs(&scope_id)?
        } else {
            None
        };
        let effective = resolve_effective_prefs(global_prefs.as_ref(), island_prefs.as_ref());
        if !effective.enabled {
            continue;
        }
        let (fire_at_ms, deferred) =
            defer_for_quiet_hours(rem.trigger_at_ms, offset, effective.quiet_window);
        let deep_link_url = if rem.island_id.is_some() {
            build_reminder_deep_link(&scope_id, "home")
        } else {
            "holm://todos".to_string()
        };
        let identifier = format!("{AGENT_REMINDER_IDENTIFIER_PREFIX}{}", rem.reminder_id);
        let dedup_key = format!("agent_{}", rem.reminder_id);
        let target_view_id = if rem.island_id.is_some() {
            "home".to_string()
        } else {
            "todos".to_string()
        };
        let window_bucket = format!("once_{}", rem.trigger_at_ms);
        scheduled.push(ScheduledReminder {
            identifier,
            dedup_key,
            island_id: scope_id,
            reminder_id: rem.reminder_id,
            title: rem.title,
            body: String::new(),
            target_view_id,
            deep_link_url,
            fire_at_ms,
            window_bucket,
            deferred_by_quiet_hours: deferred,
            record_id: None,
        });
    }

    // Merge local-only enabled `schedule` agent routines from SQLite v8 (`holm.rem.routine.<id>`).
    let routines = storage.list_agent_routines(None, true)?;
    for routine in routines {
        if routine.trigger_kind != "schedule" {
            continue;
        }
        let Ok(trigger_val) = serde_json::from_str::<serde_json::Value>(&routine.trigger_json)
        else {
            continue;
        };
        let hour = trigger_val
            .get("hour")
            .and_then(|v| v.as_u64())
            .unwrap_or(9)
            .min(23) as u8;
        let minute = trigger_val
            .get("minute")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .min(59) as u8;
        let weekdays: Vec<u8> = trigger_val
            .get("weekdays")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_u64().and_then(|d| u8::try_from(d).ok()))
                    .filter(|d| (1..=7).contains(d))
                    .collect()
            })
            .unwrap_or_default();
        let scope_id = routine
            .island_id
            .clone()
            .unwrap_or_else(|| GLOBAL_REMINDER_SCOPE_ID.to_string());
        let island_prefs = if routine.island_id.is_some() {
            storage.get_island_reminder_prefs(&scope_id)?
        } else {
            None
        };
        let effective = resolve_effective_prefs(global_prefs.as_ref(), island_prefs.as_ref());
        if !effective.enabled {
            continue;
        }
        if routine.cooldown_bucket == "once" {
            let Some(due_at_ms) = trigger_val
                .get("due_at_ms")
                .and_then(serde_json::Value::as_i64)
                .filter(|&ms| ms > 0)
            else {
                // Never degrade a malformed one-shot routine into daily recurring notifications.
                continue;
            };
            let snooze_count = trigger_val
                .get("snooze_count")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let expected_key = if snooze_count == 0 {
                "once".to_string()
            } else {
                format!("once:s{snooze_count}")
            };
            if routine.last_fired_key.as_deref() == Some(expected_key.as_str()) {
                continue;
            }
            if due_at_ms < now_ms || due_at_ms > horizon_end_ms {
                continue;
            }
            let (fire_at_ms, deferred) =
                defer_for_quiet_hours(due_at_ms, offset, effective.quiet_window);
            let identifier = format!(
                "{ROUTINE_REMINDER_IDENTIFIER_PREFIX}{}.{}",
                routine.routine_id, expected_key
            );
            let dedup_key = format!("routine_{}_{}", routine.routine_id, expected_key);
            if !seen_keys.insert(dedup_key.clone()) {
                continue;
            }
            let record_id = trigger_val
                .get("record_id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            scheduled.push(ScheduledReminder {
                identifier,
                dedup_key,
                island_id: scope_id,
                reminder_id: routine.routine_id,
                title: routine.title,
                body: routine.prompt_text,
                target_view_id: "routines".to_string(),
                deep_link_url: "holm://routines".to_string(),
                fire_at_ms,
                window_bucket: expected_key,
                deferred_by_quiet_hours: deferred,
                record_id,
            });
            continue;
        }
        let synthetic_spec = ReminderSpec {
            id: routine.routine_id.clone(),
            title: routine.title.clone(),
            body: Some(routine.prompt_text.clone()).filter(|s| !s.is_empty()),
            target_view_id: Some("home".to_string()),
            enabled: true,
            rule: ReminderRule::RecurringSchedule {
                hour,
                minute,
                weekdays,
            },
        };
        let mut routine_batch = Vec::new();
        let weekdays_ref = match &synthetic_spec.rule {
            ReminderRule::RecurringSchedule { weekdays, .. } => weekdays,
            _ => unreachable!(),
        };
        schedule_recurring(
            storage,
            &scope_id,
            &synthetic_spec,
            hour,
            minute,
            weekdays_ref,
            local_now.date_naive(),
            offset,
            now_ms,
            horizon_end_ms,
            capped_horizon,
            effective.quiet_window,
            &mut seen_keys,
            &mut routine_batch,
        )?;
        for mut item in routine_batch {
            item.identifier = format!(
                "{ROUTINE_REMINDER_IDENTIFIER_PREFIX}{}.{}",
                routine.routine_id, item.window_bucket
            );
            item.dedup_key = format!("routine_{}_{}", routine.routine_id, item.window_bucket);
            if routine.island_id.is_none() {
                item.deep_link_url = "holm://routines".to_string();
                item.target_view_id = "routines".to_string();
            }
            scheduled.push(item);
        }
    }

    scheduled.sort_by(|a, b| {
        a.fire_at_ms
            .cmp(&b.fire_at_ms)
            .then_with(|| a.identifier.cmp(&b.identifier))
    });
    Ok(scheduled)
}

/// Evaluates all enabled `LocalThreshold` reminders for `island_id` after a mutation.
///
/// Each triggered rule writes its `dedup_key` idempotently into `reminder_fire_log` so repeated
/// mutations within the same `cooldown_bucket` fire at most once. If the current time lies
/// inside quiet hours, `deliver_at_ms` is deferred to the end of the quiet window.
pub fn evaluate_threshold_reminders(
    storage: &HolmStorage,
    island_id: &str,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<Vec<TriggeredReminder>, RuntimeError> {
    let clock = EvalClock::new(now_ms, tz_offset_secs);
    validate_clock(clock)?;

    let global_prefs = storage.get_island_reminder_prefs(GLOBAL_REMINDER_SCOPE_ID)?;
    let island_prefs = storage.get_island_reminder_prefs(island_id)?;
    let effective = resolve_effective_prefs(global_prefs.as_ref(), island_prefs.as_ref());
    if !effective.enabled {
        return Ok(Vec::new());
    }

    let head = storage.get_head_revision(island_id)?;
    let ir: IslandIr =
        serde_json::from_str(&head.ir_json).map_err(|_| RuntimeError::InvalidClock {
            message: "invalid head IR JSON while evaluating threshold reminders".to_string(),
        })?;

    let threshold_specs: Vec<&ReminderSpec> = ir
        .reminders
        .iter()
        .filter(|spec| spec.enabled && matches!(spec.rule, ReminderRule::LocalThreshold { .. }))
        .collect();
    if threshold_specs.is_empty() {
        return Ok(Vec::new());
    }

    let offset = fixed_offset(tz_offset_secs)?;
    let local_now = utc_ms_to_local(now_ms, offset)?;
    let empty_state = BTreeMap::new();
    let empty_params = BTreeMap::new();
    let evaluated = evaluate_queries(&ir, storage, island_id, &empty_state, &empty_params, clock)?;

    let mut triggered = Vec::new();
    for spec in threshold_specs {
        let ReminderRule::LocalThreshold {
            query_id,
            metric_field,
            operator,
            threshold,
            cooldown_bucket,
        } = &spec.rule
        else {
            continue;
        };
        if !threshold.is_finite() {
            continue;
        }
        let Some(rows) = evaluated.rows(query_id) else {
            continue;
        };
        let Some(first_row) = rows.first() else {
            continue;
        };
        let Some(metric_value) = first_row.get(metric_field).and_then(holm_value_as_f64) else {
            continue;
        };
        if !compare_threshold(metric_value, *operator, *threshold) {
            continue;
        }

        let window_bucket = resolve_cooldown_bucket(cooldown_bucket, &local_now);
        let dedup_key = compute_reminder_dedup_key(island_id, &spec.id, &window_bucket);
        let entry = ReminderFireLogEntry {
            dedup_key: dedup_key.clone(),
            island_id: island_id.to_string(),
            reminder_id: spec.id.clone(),
            fired_at: now_ms,
            window_bucket: window_bucket.clone(),
        };
        let newly_recorded = storage.record_reminder_fire(&entry)?;
        if !newly_recorded {
            continue;
        }

        let (deliver_at_ms, deferred) =
            defer_for_quiet_hours(now_ms, offset, effective.quiet_window);
        let target_view_id = spec
            .target_view_id
            .clone()
            .unwrap_or_else(|| "home".to_string());
        let deep_link_url = build_reminder_deep_link(island_id, &target_view_id);

        triggered.push(TriggeredReminder {
            identifier: reminder_identifier(&dedup_key),
            dedup_key,
            island_id: island_id.to_string(),
            reminder_id: spec.id.clone(),
            title: spec.title.clone(),
            body: spec.body.clone().unwrap_or_default(),
            target_view_id,
            deep_link_url,
            fired_at_ms: now_ms,
            deliver_at_ms,
            window_bucket,
            metric_value,
            threshold: *threshold,
            operator: *operator,
            deferred_by_quiet_hours: deferred,
        });
    }

    Ok(triggered)
}

/// Pure static Gate 2 validation helper for `ir.reminders`.
///
/// Validates reminder IDs, titles, target view IDs, time bounds, weekday sets, lead-day ranges,
/// referenced entity/timestamp fields, optional row filter expressions, and threshold query/metric
/// output columns.
#[must_use]
pub fn validate_reminders(ir: &IslandIr) -> Vec<ReminderValidationError> {
    let mut errors = Vec::new();
    let mut seen_ids = BTreeSet::new();

    for (idx, spec) in ir.reminders.iter().enumerate() {
        let base_path = format!("reminders[{idx}]");
        let id = spec.id.trim();
        if id.is_empty() || id != spec.id || id.contains('|') || id.chars().any(char::is_whitespace)
        {
            errors.push(ReminderValidationError {
                path: format!("{base_path}.id"),
                code: "invalid_reminder_id".to_string(),
                expected: "non-empty id without whitespace or '|'".to_string(),
                actual: spec.id.clone(),
                hint: "Use a stable snake_case reminder id such as `daily_checkin`".to_string(),
            });
        } else if !seen_ids.insert(id.to_string()) {
            errors.push(ReminderValidationError {
                path: format!("{base_path}.id"),
                code: "duplicate_reminder_id".to_string(),
                expected: "unique reminder id within island".to_string(),
                actual: spec.id.clone(),
                hint: "Ensure every reminder in `reminders` has a unique `id`".to_string(),
            });
        }

        if spec.title.trim().is_empty() {
            errors.push(ReminderValidationError {
                path: format!("{base_path}.title"),
                code: "empty_reminder_title".to_string(),
                expected: "non-empty reminder title".to_string(),
                actual: "".to_string(),
                hint: "Provide a concise notification title for the reminder".to_string(),
            });
        }

        if let Some(view_id) = &spec.target_view_id {
            if !ir.views.contains_key(view_id) {
                errors.push(ReminderValidationError {
                    path: format!("{base_path}.target_view_id"),
                    code: "missing_reminder_target_view".to_string(),
                    expected: "existing view key in `views`".to_string(),
                    actual: view_id.clone(),
                    hint: "Point `target_view_id` to a declared view such as `home`".to_string(),
                });
            }
        }

        match &spec.rule {
            ReminderRule::RecurringSchedule {
                hour,
                minute,
                weekdays,
            } => {
                validate_hour_minute(&format!("{base_path}.rule"), *hour, *minute, &mut errors);
                let mut seen_days = BTreeSet::new();
                for (w_idx, day) in weekdays.iter().enumerate() {
                    if !(1..=7).contains(day) {
                        errors.push(ReminderValidationError {
                            path: format!("{base_path}.rule.weekdays[{w_idx}]"),
                            code: "invalid_reminder_weekday".to_string(),
                            expected: "ISO weekday in 1..=7 (1=Mon, 7=Sun)".to_string(),
                            actual: day.to_string(),
                            hint: "Use ISO weekdays 1..=7 or leave `weekdays` empty for daily"
                                .to_string(),
                        });
                    } else if !seen_days.insert(*day) {
                        errors.push(ReminderValidationError {
                            path: format!("{base_path}.rule.weekdays[{w_idx}]"),
                            code: "duplicate_reminder_weekday".to_string(),
                            expected: "unique ISO weekdays".to_string(),
                            actual: day.to_string(),
                            hint: "Remove duplicate entries from `weekdays`".to_string(),
                        });
                    }
                }
            }
            ReminderRule::RecordDateLeadTime {
                entity,
                date_field,
                lead_days,
                filter_expr,
                hour,
                minute,
            } => {
                if *lead_days > MAX_LEAD_DAYS {
                    errors.push(ReminderValidationError {
                        path: format!("{base_path}.rule.lead_days"),
                        code: "invalid_reminder_lead_days".to_string(),
                        expected: format!("0..={MAX_LEAD_DAYS}"),
                        actual: lead_days.to_string(),
                        hint: format!("Set `lead_days` between 0 and {MAX_LEAD_DAYS}"),
                    });
                }
                if let Some(h) = hour {
                    if *h > 23 {
                        errors.push(ReminderValidationError {
                            path: format!("{base_path}.rule.hour"),
                            code: "invalid_reminder_hour".to_string(),
                            expected: "0..=23".to_string(),
                            actual: h.to_string(),
                            hint: "Use a 24-hour clock hour from 0 to 23".to_string(),
                        });
                    }
                }
                if let Some(m) = minute {
                    if *m > 59 {
                        errors.push(ReminderValidationError {
                            path: format!("{base_path}.rule.minute"),
                            code: "invalid_reminder_minute".to_string(),
                            expected: "0..=59".to_string(),
                            actual: m.to_string(),
                            hint: "Use a minute value from 0 to 59".to_string(),
                        });
                    }
                }

                match ir.schema.entities.get(entity) {
                    None => {
                        errors.push(ReminderValidationError {
                            path: format!("{base_path}.rule.entity"),
                            code: "missing_reminder_entity".to_string(),
                            expected: "existing entity key in `schema.entities`".to_string(),
                            actual: entity.clone(),
                            hint: "Reference a declared entity in `schema.entities`".to_string(),
                        });
                    }
                    Some(entity_spec) => {
                        match entity_spec.fields.get(date_field) {
                            None => {
                                errors.push(ReminderValidationError {
                                    path: format!("{base_path}.rule.date_field"),
                                    code: "missing_reminder_date_field".to_string(),
                                    expected: format!("existing field on entity `{entity}`"),
                                    actual: date_field.clone(),
                                    hint: "Choose an existing timestamp field on the entity"
                                        .to_string(),
                                });
                            }
                            Some(field_spec) if field_spec.field_type != FieldType::Timestamp => {
                                errors.push(ReminderValidationError {
                                    path: format!("{base_path}.rule.date_field"),
                                    code: "invalid_reminder_date_field_type".to_string(),
                                    expected: "timestamp".to_string(),
                                    actual: format!("{:?}", field_spec.field_type).to_lowercase(),
                                    hint: "RecordDateLeadTime requires a `timestamp` field"
                                        .to_string(),
                                });
                            }
                            Some(_) => {}
                        }

                        if let Some(raw_filter) = filter_expr {
                            validate_reminder_filter_expr(
                                &format!("{base_path}.rule.filter_expr"),
                                raw_filter,
                                entity,
                                &entity_spec.fields.keys().cloned().collect(),
                                &mut errors,
                            );
                        }
                    }
                }
            }
            ReminderRule::LocalThreshold {
                query_id,
                metric_field,
                threshold,
                cooldown_bucket,
                ..
            } => {
                if !threshold.is_finite() {
                    errors.push(ReminderValidationError {
                        path: format!("{base_path}.rule.threshold"),
                        code: "invalid_reminder_threshold".to_string(),
                        expected: "finite number".to_string(),
                        actual: threshold.to_string(),
                        hint: "Use a finite numeric threshold value".to_string(),
                    });
                }

                let trimmed_bucket = cooldown_bucket.trim();
                if trimmed_bucket.is_empty() || trimmed_bucket.contains('|') {
                    errors.push(ReminderValidationError {
                        path: format!("{base_path}.rule.cooldown_bucket"),
                        code: "invalid_reminder_cooldown_bucket".to_string(),
                        expected: "non-empty bucket without '|'".to_string(),
                        actual: cooldown_bucket.clone(),
                        hint: "Use `hour`, `day`, `week`, `month`, `once`, or a custom key"
                            .to_string(),
                    });
                }

                match ir.queries.get(query_id) {
                    None => {
                        errors.push(ReminderValidationError {
                            path: format!("{base_path}.rule.query_id"),
                            code: "missing_reminder_query".to_string(),
                            expected: "existing query key in `queries`".to_string(),
                            actual: query_id.clone(),
                            hint: "Reference a declared query in `queries`".to_string(),
                        });
                    }
                    Some(qspec) => {
                        let entity_spec = ir.schema.entities.get(&qspec.entity);
                        let cols = query_output_columns(qspec, entity_spec);
                        if !cols.contains(metric_field) {
                            errors.push(ReminderValidationError {
                                path: format!("{base_path}.rule.metric_field"),
                                code: "missing_reminder_metric_field".to_string(),
                                expected: format!("output column of query `{query_id}`"),
                                actual: metric_field.clone(),
                                hint: "Reference a numeric column emitted by the target query"
                                    .to_string(),
                            });
                        }
                    }
                }
            }
        }
    }

    errors
}

/// Defers `utc_ms` to the end of `quiet_window` when the local wall-clock time falls inside it.
///
/// Returns `(effective_utc_ms, deferred)`.
#[must_use]
pub fn defer_for_quiet_hours(
    utc_ms: i64,
    offset: FixedOffset,
    quiet_window: Option<(i32, i32)>,
) -> (i64, bool) {
    let Some((start_min, end_min)) = quiet_window else {
        return (utc_ms, false);
    };
    if !(0..MINUTES_PER_DAY).contains(&start_min)
        || !(0..MINUTES_PER_DAY).contains(&end_min)
        || start_min == end_min
    {
        return (utc_ms, false);
    }

    let Ok(local_dt) = utc_ms_to_local(utc_ms, offset) else {
        return (utc_ms, false);
    };
    let current_min = (local_dt.hour() as i32) * 60 + (local_dt.minute() as i32);

    let (is_quiet, target_date) = if start_min < end_min {
        if current_min >= start_min && current_min < end_min {
            (true, Some(local_dt.date_naive()))
        } else {
            (false, None)
        }
    } else if current_min >= start_min {
        (true, local_dt.date_naive().checked_add_days(Days::new(1)))
    } else if current_min < end_min {
        (true, Some(local_dt.date_naive()))
    } else {
        (false, None)
    };

    if !is_quiet {
        return (utc_ms, false);
    }
    let Some(date) = target_date else {
        return (utc_ms, false);
    };
    let end_hour = (end_min / 60) as u8;
    let end_minute = (end_min % 60) as u8;
    match local_date_time_to_utc_ms(offset, date, end_hour, end_minute) {
        Some(deferred_ms) if deferred_ms > utc_ms => (deferred_ms, true),
        _ => (utc_ms, false),
    }
}

/// Resolves effective enabled state and quiet window by combining global and per-island prefs.
fn resolve_effective_prefs(
    global_prefs: Option<&IslandReminderPrefs>,
    island_prefs: Option<&IslandReminderPrefs>,
) -> EffectivePrefs {
    let global_enabled = global_prefs.is_none_or(|p| p.enabled);
    let island_enabled = island_prefs.is_none_or(|p| p.enabled);
    let enabled = global_enabled && island_enabled;

    let island_quiet = island_prefs.and_then(|p| match (p.quiet_start_min, p.quiet_end_min) {
        (Some(s), Some(e)) => Some((s, e)),
        _ => None,
    });
    let global_quiet = global_prefs.and_then(|p| match (p.quiet_start_min, p.quiet_end_min) {
        (Some(s), Some(e)) => Some((s, e)),
        _ => None,
    });

    EffectivePrefs {
        enabled,
        quiet_window: island_quiet.or(global_quiet),
    }
}

#[allow(clippy::too_many_arguments)]
fn schedule_recurring(
    storage: &HolmStorage,
    island_id: &str,
    spec: &ReminderSpec,
    hour: u8,
    minute: u8,
    weekdays: &[u8],
    start_date: NaiveDate,
    offset: FixedOffset,
    now_ms: i64,
    horizon_end_ms: i64,
    horizon_days: u32,
    quiet_window: Option<(i32, i32)>,
    seen_keys: &mut BTreeSet<String>,
    out: &mut Vec<ScheduledReminder>,
) -> Result<(), RuntimeError> {
    if hour > 23 || minute > 59 {
        return Ok(());
    }

    let target_view_id = spec
        .target_view_id
        .clone()
        .unwrap_or_else(|| "home".to_string());
    let deep_link_url = build_reminder_deep_link(island_id, &target_view_id);

    for day_offset in 0..=horizon_days {
        let Some(date) = start_date.checked_add_days(Days::new(u64::from(day_offset))) else {
            break;
        };
        if !weekdays.is_empty() {
            let iso_day = date.weekday().number_from_monday() as u8;
            if !weekdays.contains(&iso_day) {
                continue;
            }
        }

        let Some(base_fire_ms) = local_date_time_to_utc_ms(offset, date, hour, minute) else {
            continue;
        };
        if base_fire_ms <= now_ms {
            continue;
        }
        let (fire_at_ms, deferred) = defer_for_quiet_hours(base_fire_ms, offset, quiet_window);
        if fire_at_ms <= now_ms || fire_at_ms > horizon_end_ms {
            continue;
        }

        let window_bucket = format!(
            "recurring:{:04}-{:02}-{:02}T{:02}:{:02}",
            date.year(),
            date.month(),
            date.day(),
            hour,
            minute
        );
        let dedup_key = compute_reminder_dedup_key(island_id, &spec.id, &window_bucket);
        if !seen_keys.insert(dedup_key.clone()) || storage.has_reminder_fired(&dedup_key)? {
            continue;
        }

        out.push(ScheduledReminder {
            identifier: reminder_identifier(&dedup_key),
            dedup_key,
            island_id: island_id.to_string(),
            reminder_id: spec.id.clone(),
            title: spec.title.clone(),
            body: spec.body.clone().unwrap_or_default(),
            target_view_id: target_view_id.clone(),
            deep_link_url: deep_link_url.clone(),
            fire_at_ms,
            window_bucket,
            deferred_by_quiet_hours: deferred,
            record_id: None,
        });
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn schedule_record_lead_time(
    storage: &HolmStorage,
    ir: &IslandIr,
    island_id: &str,
    spec: &ReminderSpec,
    entity: &str,
    date_field: &str,
    lead_days: u8,
    filter_expr: Option<&str>,
    hour: u8,
    minute: u8,
    offset: FixedOffset,
    clock: EvalClock,
    now_ms: i64,
    horizon_end_ms: i64,
    quiet_window: Option<(i32, i32)>,
    seen_keys: &mut BTreeSet<String>,
    out: &mut Vec<ScheduledReminder>,
) -> Result<(), RuntimeError> {
    if hour > 23 || minute > 59 || lead_days > MAX_LEAD_DAYS {
        return Ok(());
    }
    let Some(entity_spec) = ir.schema.entities.get(entity) else {
        return Ok(());
    };
    let parsed_filter = match filter_expr {
        Some(raw) => parse_expr_or_prefixed(raw).ok(),
        None => None,
    };
    if filter_expr.is_some() && parsed_filter.is_none() {
        return Ok(());
    }

    let records = storage.list_records(island_id, entity, Some(&RecordFilter::default()))?;
    let target_view_id = spec
        .target_view_id
        .clone()
        .unwrap_or_else(|| "home".to_string());
    let deep_link_url = build_reminder_deep_link(island_id, &target_view_id);

    for rec in records {
        let Ok(row_holm) = hydrate_record(&rec, entity, entity_spec) else {
            continue;
        };
        let Ok(row_expr) = holm_map_to_expr(&row_holm) else {
            continue;
        };

        let ctx = RowEvalContext {
            clock,
            fields: row_expr,
            state: BTreeMap::new(),
            params: BTreeMap::new(),
            args: BTreeMap::new(),
            form: BTreeMap::new(),
            queries: BTreeMap::new(),
        };

        if let Some(ref expr) = parsed_filter {
            match eval_row(expr, &ctx) {
                Ok(ExprValue::Bool(true)) => {}
                _ => continue,
            }
        }

        let Some(event_ts_ms) = row_holm.get(date_field).and_then(|v| match v {
            HolmValue::TimestampMs(ms) | HolmValue::Int(ms) => Some(*ms),
            _ => None,
        }) else {
            continue;
        };
        let Ok(event_local) = utc_ms_to_local(event_ts_ms, offset) else {
            continue;
        };
        let Some(target_date) = event_local
            .date_naive()
            .checked_sub_days(Days::new(u64::from(lead_days)))
        else {
            continue;
        };
        let Some(base_fire_ms) = local_date_time_to_utc_ms(offset, target_date, hour, minute)
        else {
            continue;
        };
        let (fire_at_ms, deferred) = defer_for_quiet_hours(base_fire_ms, offset, quiet_window);
        if fire_at_ms <= now_ms || fire_at_ms > horizon_end_ms {
            continue;
        }

        let window_bucket = format!(
            "lead:{}:{:04}-{:02}-{:02}T{:02}:{:02}",
            rec.record_id,
            target_date.year(),
            target_date.month(),
            target_date.day(),
            hour,
            minute
        );
        let dedup_key = compute_reminder_dedup_key(island_id, &spec.id, &window_bucket);
        if !seen_keys.insert(dedup_key.clone()) || storage.has_reminder_fired(&dedup_key)? {
            continue;
        }

        let title = render_optional_template(&spec.title, &ctx);
        let body = spec
            .body
            .as_deref()
            .map(|b| render_optional_template(b, &ctx))
            .unwrap_or_default();

        out.push(ScheduledReminder {
            identifier: reminder_identifier(&dedup_key),
            dedup_key,
            island_id: island_id.to_string(),
            reminder_id: spec.id.clone(),
            title,
            body,
            target_view_id: target_view_id.clone(),
            deep_link_url: deep_link_url.clone(),
            fire_at_ms,
            window_bucket,
            deferred_by_quiet_hours: deferred,
            record_id: Some(rec.record_id),
        });
    }

    Ok(())
}

fn validate_hour_minute(
    path: &str,
    hour: u8,
    minute: u8,
    errors: &mut Vec<ReminderValidationError>,
) {
    if hour > 23 {
        errors.push(ReminderValidationError {
            path: format!("{path}.hour"),
            code: "invalid_reminder_hour".to_string(),
            expected: "0..=23".to_string(),
            actual: hour.to_string(),
            hint: "Use a 24-hour clock hour from 0 to 23".to_string(),
        });
    }
    if minute > 59 {
        errors.push(ReminderValidationError {
            path: format!("{path}.minute"),
            code: "invalid_reminder_minute".to_string(),
            expected: "0..=59".to_string(),
            actual: minute.to_string(),
            hint: "Use a minute value from 0 to 59".to_string(),
        });
    }
}

fn validate_reminder_filter_expr(
    path: &str,
    raw: &str,
    entity: &str,
    entity_fields: &BTreeSet<String>,
    errors: &mut Vec<ReminderValidationError>,
) {
    let ast = match parse_expr_or_prefixed(raw) {
        Ok(ast) => ast,
        Err(err) => {
            errors.push(ReminderValidationError {
                path: path.to_string(),
                code: "invalid_reminder_filter_expr".to_string(),
                expected: "valid row filter expression".to_string(),
                actual: "parse_error".to_string(),
                hint: format!("Fix reminder filter_expr syntax: {err}"),
            });
            return;
        }
    };
    let analysis = match analyze_expr(&ast, EvalLevel::Row) {
        Ok(analysis) => analysis,
        Err(err) => {
            errors.push(ReminderValidationError {
                path: path.to_string(),
                code: "invalid_reminder_filter_expr".to_string(),
                expected: "row-level boolean expression".to_string(),
                actual: "analysis_error".to_string(),
                hint: format!("Fix reminder filter_expr context: {err}"),
            });
            return;
        }
    };

    for field_name in analysis.field_names {
        if !entity_fields.contains(&field_name) {
            errors.push(ReminderValidationError {
                path: path.to_string(),
                code: "missing_reminder_filter_field".to_string(),
                expected: format!("existing field on entity `{entity}`"),
                actual: field_name,
                hint: "Reference an existing field on the target entity in `filter_expr`"
                    .to_string(),
            });
        }
    }
}

fn parse_expr_or_prefixed(input: &str) -> Result<Expr, holm_expr::ExprError> {
    match parse_prefixed_expr(input)? {
        Some(expr) => Ok(expr),
        None => parse_expr(input),
    }
}

fn render_optional_template(text: &str, ctx: &RowEvalContext) -> String {
    if !text.contains("{{") {
        return text.to_string();
    }
    eval_template(text, ctx).unwrap_or_else(|_| text.to_string())
}

fn resolve_cooldown_bucket(cooldown_bucket: &str, local_now: &DateTime<FixedOffset>) -> String {
    let trimmed = cooldown_bucket.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "hour" | "hourly" => format!(
            "threshold:{:04}-{:02}-{:02}T{:02}",
            local_now.year(),
            local_now.month(),
            local_now.day(),
            local_now.hour()
        ),
        "day" | "daily" => format!(
            "threshold:{:04}-{:02}-{:02}",
            local_now.year(),
            local_now.month(),
            local_now.day()
        ),
        "week" | "weekly" => {
            let iso = local_now.iso_week();
            format!("threshold:{:04}-W{:02}", iso.year(), iso.week())
        }
        "month" | "monthly" => {
            format!("threshold:{:04}-{:02}", local_now.year(), local_now.month())
        }
        "once" => "threshold:once".to_string(),
        other => format!("threshold:{other}"),
    }
}

fn compare_threshold(value: f64, operator: ThresholdOperator, threshold: f64) -> bool {
    match operator {
        ThresholdOperator::Gt => value > threshold,
        ThresholdOperator::Gte => value >= threshold,
        ThresholdOperator::Lt => value < threshold,
        ThresholdOperator::Lte => value <= threshold,
    }
}

fn holm_value_as_f64(val: &HolmValue) -> Option<f64> {
    match val {
        HolmValue::Int(i) => Some(*i as f64),
        HolmValue::Float(f) if f.is_finite() => Some(*f),
        _ => None,
    }
}

fn fixed_offset(tz_offset_secs: i32) -> Result<FixedOffset, RuntimeError> {
    FixedOffset::east_opt(tz_offset_secs).ok_or_else(|| RuntimeError::InvalidClock {
        message: format!("tz_offset_secs {tz_offset_secs} is out of range"),
    })
}

fn utc_ms_to_local(ms: i64, offset: FixedOffset) -> Result<DateTime<FixedOffset>, RuntimeError> {
    let utc: DateTime<Utc> =
        DateTime::from_timestamp_millis(ms).ok_or_else(|| RuntimeError::InvalidClock {
            message: format!("timestamp_ms {ms} is out of range"),
        })?;
    Ok(utc.with_timezone(&offset))
}

fn local_date_time_to_utc_ms(
    offset: FixedOffset,
    date: NaiveDate,
    hour: u8,
    minute: u8,
) -> Option<i64> {
    let naive = date.and_hms_opt(u32::from(hour), u32::from(minute), 0)?;
    match offset.from_local_datetime(&naive) {
        LocalResult::Single(dt) => Some(dt.timestamp_millis()),
        LocalResult::Ambiguous(first, _) => Some(first.timestamp_millis()),
        LocalResult::None => None,
    }
}

fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(&mut out, "%{byte:02X}");
            }
        }
    }
    out
}

/// Pure-Rust FIPS 180-4 SHA-256 returning lowercase hex (avoids adding external deps to `holm-runtime`).
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.as_chunks::<64>().0 {
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

// Keep unused constant assertion clean for callers checking unit conversion parity.
const _: i64 = MS_PER_MINUTE * 60 * 24 - MS_PER_DAY;

#[cfg(test)]
mod tests {
    use super::*;
    use holm_ir::{
        EntitySpec, FieldSpec, IslandMeta, QuerySpec, SchemaSpec, ViewNode, ViewNodeKind,
    };
    use holm_storage::IndexSlotBinding;
    use serde_json::json;

    const TZ_PLUS_8: i32 = 8 * 3600;
    const TZ_PLUS_9: i32 = 9 * 3600;

    fn utc_ms(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0)
            .single()
            .expect("valid UTC time")
            .timestamp_millis()
    }

    fn sample_island_ir(island_id: &str, reminders: Vec<ReminderSpec>) -> IslandIr {
        let mut fields = BTreeMap::new();
        fields.insert(
            "name".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "amount".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: false,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "due_at".to_string(),
            FieldSpec {
                field_type: FieldType::Timestamp,
                required: false,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "active".to_string(),
            FieldSpec {
                field_type: FieldType::Bool,
                required: false,
                default: Some(HolmValue::Bool(true)),
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );

        let mut entities = BTreeMap::new();
        entities.insert(
            "items".to_string(),
            EntitySpec {
                label: Some("Items".to_string()),
                fields,
            },
        );

        let mut aggregate = BTreeMap::new();
        aggregate.insert("total".to_string(), "sum(amount)".to_string());

        let mut queries = BTreeMap::new();
        queries.insert(
            "total_amount".to_string(),
            QuerySpec {
                source_island_id: None,
                fallback_empty_label: None,
                entity: "items".to_string(),
                filter: None,
                group_by: None,
                group_alias: None,
                fill_empty_buckets: None,
                aggregate,
                compute: BTreeMap::new(),
                order_by: None,
                limit: None,
            },
        );

        let mut views = BTreeMap::new();
        views.insert(
            "home".to_string(),
            ViewNode {
                id: "home".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "Home".to_string(),
                    subtitle: None,
                    desktop_layout: None,
                    toolbar: Vec::new(),
                    children: Vec::new(),
                    archetype: None,
                    layout_explicit: false,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            },
        );
        views.insert(
            "detail".to_string(),
            ViewNode {
                id: "detail".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "Detail".to_string(),
                    subtitle: None,
                    desktop_layout: None,
                    toolbar: Vec::new(),
                    children: Vec::new(),
                    archetype: None,
                    layout_explicit: false,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            },
        );

        IslandIr {
            ir_version: "0.5".to_string(),
            meta: IslandMeta {
                island_id: island_id.to_string(),
                name: format!("Island {island_id}"),
                description: None,
                icon: "bell".to_string(),
                accent: "blue".to_string(),
                capabilities: Vec::new(),
                cover_attachment_id: None,
            },
            schema: SchemaSpec { entities },
            state: BTreeMap::new(),
            queries,
            views,
            actions: BTreeMap::new(),
            integrations: None,
            theme: None,
            reminders,
        }
    }

    fn install_ir(storage: &HolmStorage, ir: &IslandIr, now_ms: i64) {
        let json_str = serde_json::to_string(ir).expect("serialize IR");
        storage
            .create_island(&ir.meta.island_id, &ir.meta.name, &json_str, "init", now_ms)
            .expect("create island");
    }

    #[test]
    fn sha256_hex_matches_known_vector_and_dedup_key_is_deterministic() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let k1 = compute_reminder_dedup_key("subs", "renew", "recurring:2026-12-21T09:00");
        let k2 = compute_reminder_dedup_key("subs", "renew", "recurring:2026-12-21T09:00");
        let k3 = compute_reminder_dedup_key("subs", "renew", "recurring:2026-12-22T09:00");
        assert_eq!(k1, k2);
        assert_ne!(k1, k3);
        assert_eq!(k1.len(), 64);
    }

    #[test]
    fn recurring_schedule_filters_weekdays_skips_past_and_respects_dedup() {
        // 2026-12-21 is a Monday. 10:00+08:00 == 02:00 UTC.
        let now_ms = utc_ms(2026, 12, 21, 2, 0);
        let storage = HolmStorage::open_in_memory().expect("open memory storage");
        let ir = sample_island_ir(
            "habits",
            vec![
                ReminderSpec {
                    id: "morning".to_string(),
                    title: "Morning".to_string(),
                    body: Some("Check in".to_string()),
                    target_view_id: Some("detail".to_string()),
                    enabled: true,
                    rule: ReminderRule::RecurringSchedule {
                        hour: 9,
                        minute: 0,
                        weekdays: Vec::new(),
                    },
                },
                ReminderSpec {
                    id: "mon_wed_evening".to_string(),
                    title: "Evening".to_string(),
                    body: None,
                    target_view_id: None,
                    enabled: true,
                    rule: ReminderRule::RecurringSchedule {
                        hour: 21,
                        minute: 30,
                        weekdays: vec![1, 3], // Mon, Wed
                    },
                },
                ReminderSpec {
                    id: "disabled_rule".to_string(),
                    title: "Hidden".to_string(),
                    body: None,
                    target_view_id: None,
                    enabled: false,
                    rule: ReminderRule::RecurringSchedule {
                        hour: 12,
                        minute: 0,
                        weekdays: Vec::new(),
                    },
                },
            ],
        );
        install_ir(&storage, &ir, now_ms);

        let items =
            compute_reminder_schedule(&storage, now_ms, TZ_PLUS_8, 3).expect("compute schedule");
        let ids: Vec<(&str, &str)> = items
            .iter()
            .map(|r| (r.reminder_id.as_str(), r.window_bucket.as_str()))
            .collect();

        // Today's 09:00 already passed; horizon 3 covers Mon..Thu (days 0..=3).
        assert_eq!(
            ids,
            vec![
                ("mon_wed_evening", "recurring:2026-12-21T21:30"),
                ("morning", "recurring:2026-12-22T09:00"),
                ("morning", "recurring:2026-12-23T09:00"),
                ("mon_wed_evening", "recurring:2026-12-23T21:30"),
                ("morning", "recurring:2026-12-24T09:00"),
            ]
        );
        assert_eq!(items[0].deep_link_url, "holm://island/habits?view=home");
        assert_eq!(items[1].deep_link_url, "holm://island/habits?view=detail");

        // Recording the first dedup key removes it from future schedule computation.
        let first_key = items[0].dedup_key.clone();
        storage
            .record_reminder_fire(&ReminderFireLogEntry {
                dedup_key: first_key,
                island_id: "habits".to_string(),
                reminder_id: "mon_wed_evening".to_string(),
                fired_at: now_ms,
                window_bucket: items[0].window_bucket.clone(),
            })
            .expect("record fire");
        let after =
            compute_reminder_schedule(&storage, now_ms, TZ_PLUS_8, 3).expect("recompute schedule");
        assert_eq!(after.len(), 4);
        assert!(!after
            .iter()
            .any(|r| r.window_bucket == "recurring:2026-12-21T21:30"));
    }

    #[test]
    fn record_date_lead_time_applies_filter_template_and_ignores_deleted_records() {
        let now_ms = utc_ms(2026, 12, 21, 0, 0); // 08:00+08:00
        let storage = HolmStorage::open_in_memory().expect("open memory storage");
        let ir = sample_island_ir(
            "subs",
            vec![ReminderSpec {
                id: "renewal".to_string(),
                title: "Renew {{name}}".to_string(),
                body: Some("Due in 3 days".to_string()),
                target_view_id: None,
                enabled: true,
                rule: ReminderRule::RecordDateLeadTime {
                    entity: "items".to_string(),
                    date_field: "due_at".to_string(),
                    lead_days: 3,
                    filter_expr: Some("active == true".to_string()),
                    hour: Some(9),
                    minute: Some(15),
                },
            }],
        );
        install_ir(&storage, &ir, now_ms);

        // Due 2026-12-25 12:00+08:00 -> lead 3d -> 2026-12-22 09:15+08:00
        let due_ms = utc_ms(2026, 12, 25, 4, 0);
        let mut active_payload = BTreeMap::new();
        active_payload.insert("name".to_string(), json!("Cloud Sync"));
        active_payload.insert("due_at".to_string(), json!(due_ms));
        active_payload.insert("active".to_string(), json!(true));
        storage
            .insert_record(
                "subs",
                "items",
                1,
                active_payload,
                &IndexSlotBinding::empty(),
                now_ms,
            )
            .expect("insert active");

        let mut inactive_payload = BTreeMap::new();
        inactive_payload.insert("name".to_string(), json!("Cancelled App"));
        inactive_payload.insert("due_at".to_string(), json!(due_ms));
        inactive_payload.insert("active".to_string(), json!(false));
        storage
            .insert_record(
                "subs",
                "items",
                1,
                inactive_payload,
                &IndexSlotBinding::empty(),
                now_ms,
            )
            .expect("insert inactive");

        let mut deleted_payload = BTreeMap::new();
        deleted_payload.insert("name".to_string(), json!("Removed Plan"));
        deleted_payload.insert("due_at".to_string(), json!(due_ms));
        deleted_payload.insert("active".to_string(), json!(true));
        let deleted_rec = storage
            .insert_record(
                "subs",
                "items",
                1,
                deleted_payload,
                &IndexSlotBinding::empty(),
                now_ms,
            )
            .expect("insert deleted");
        storage
            .soft_delete_record("subs", "items", &deleted_rec.record_id, now_ms)
            .expect("delete record");

        let scheduled =
            compute_reminder_schedule(&storage, now_ms, TZ_PLUS_8, 7).expect("compute schedule");
        assert_eq!(scheduled.len(), 1);
        assert_eq!(scheduled[0].title, "Renew Cloud Sync");
        assert_eq!(scheduled[0].fire_at_ms, utc_ms(2026, 12, 22, 1, 15));
        assert!(scheduled[0].record_id.is_some());
    }

    #[test]
    fn threshold_reminders_trigger_once_per_bucket_and_defer_in_quiet_hours() {
        let now_day = utc_ms(2026, 12, 21, 6, 0); // 14:00+08:00 (outside quiet hours)
        let storage = HolmStorage::open_in_memory().expect("open memory storage");
        let ir = sample_island_ir(
            "budget",
            vec![ReminderSpec {
                id: "cap_alert".to_string(),
                title: "Over Budget".to_string(),
                body: Some("Exceeded 800".to_string()),
                target_view_id: None,
                enabled: true,
                rule: ReminderRule::LocalThreshold {
                    query_id: "total_amount".to_string(),
                    metric_field: "total".to_string(),
                    operator: ThresholdOperator::Gte,
                    threshold: 800.0,
                    cooldown_bucket: "day".to_string(),
                },
            }],
        );
        install_ir(&storage, &ir, now_day);

        // Below threshold -> no trigger.
        let mut p1 = BTreeMap::new();
        p1.insert("name".to_string(), json!("Lunch"));
        p1.insert("amount".to_string(), json!(500));
        storage
            .insert_record(
                "budget",
                "items",
                1,
                p1,
                &IndexSlotBinding::empty(),
                now_day,
            )
            .expect("insert 1");
        assert!(
            evaluate_threshold_reminders(&storage, "budget", now_day, TZ_PLUS_8)
                .unwrap()
                .is_empty()
        );

        // Cross threshold -> triggers once.
        let mut p2 = BTreeMap::new();
        p2.insert("name".to_string(), json!("Flight"));
        p2.insert("amount".to_string(), json!(350));
        storage
            .insert_record(
                "budget",
                "items",
                1,
                p2,
                &IndexSlotBinding::empty(),
                now_day,
            )
            .expect("insert 2");
        let fired_1 = evaluate_threshold_reminders(&storage, "budget", now_day, TZ_PLUS_8)
            .expect("eval threshold 1");
        assert_eq!(fired_1.len(), 1);
        assert_eq!(fired_1[0].metric_value, 850.0);
        assert!(!fired_1[0].deferred_by_quiet_hours);
        assert_eq!(fired_1[0].window_bucket, "threshold:2026-12-21");

        // Second mutation on the same day -> deduplicated.
        let fired_2 = evaluate_threshold_reminders(&storage, "budget", now_day + 60_000, TZ_PLUS_8)
            .expect("eval threshold 2");
        assert!(fired_2.is_empty());

        // Next day inside overnight quiet hours (23:30+08:00 == 15:30 UTC) -> deferred to 07:00+08:00 next morning.
        storage
            .upsert_island_reminder_prefs(&IslandReminderPrefs {
                scope_id: GLOBAL_REMINDER_SCOPE_ID.to_string(),
                enabled: true,
                quiet_start_min: Some(22 * 60),
                quiet_end_min: Some(7 * 60),
                updated_at: now_day,
            })
            .expect("set quiet hours");
        let next_night = utc_ms(2026, 12, 22, 15, 30); // 2026-12-22 23:30+08:00
        let fired_3 = evaluate_threshold_reminders(&storage, "budget", next_night, TZ_PLUS_8)
            .expect("eval threshold 3");
        assert_eq!(fired_3.len(), 1);
        assert!(fired_3[0].deferred_by_quiet_hours);
        assert_eq!(fired_3[0].deliver_at_ms, utc_ms(2026, 12, 22, 23, 0)); // 2026-12-23 07:00+08:00
    }

    #[test]
    fn global_island_switches_and_quiet_hours_override_work() {
        let now_ms = utc_ms(2026, 12, 21, 0, 0); // 08:00+08:00
        let storage = HolmStorage::open_in_memory().expect("open memory storage");
        let a = sample_island_ir(
            "a",
            vec![ReminderSpec {
                id: "r_a".to_string(),
                title: "A".to_string(),
                body: None,
                target_view_id: None,
                enabled: true,
                rule: ReminderRule::RecurringSchedule {
                    hour: 22,
                    minute: 30,
                    weekdays: Vec::new(),
                },
            }],
        );
        let b = sample_island_ir(
            "b",
            vec![ReminderSpec {
                id: "r_b".to_string(),
                title: "B".to_string(),
                body: None,
                target_view_id: None,
                enabled: true,
                rule: ReminderRule::RecurringSchedule {
                    hour: 10,
                    minute: 0,
                    weekdays: Vec::new(),
                },
            }],
        );
        install_ir(&storage, &a, now_ms);
        install_ir(&storage, &b, now_ms);

        // Global quiet hours 22:00..07:00 -> island A deferred; island B disabled.
        storage
            .upsert_island_reminder_prefs(&IslandReminderPrefs {
                scope_id: GLOBAL_REMINDER_SCOPE_ID.to_string(),
                enabled: true,
                quiet_start_min: Some(22 * 60),
                quiet_end_min: Some(7 * 60),
                updated_at: now_ms,
            })
            .unwrap();
        storage
            .upsert_island_reminder_prefs(&IslandReminderPrefs {
                scope_id: "b".to_string(),
                enabled: false,
                quiet_start_min: None,
                quiet_end_min: None,
                updated_at: now_ms,
            })
            .unwrap();

        let sched = compute_reminder_schedule(&storage, now_ms, TZ_PLUS_8, 1).unwrap();
        assert_eq!(sched.len(), 1);
        assert_eq!(sched[0].island_id, "a");
        assert!(sched[0].deferred_by_quiet_hours);
        assert_eq!(sched[0].fire_at_ms, utc_ms(2026, 12, 21, 23, 0)); // 2026-12-22 07:00+08:00

        // Global switch OFF suppresses all islands.
        storage
            .upsert_island_reminder_prefs(&IslandReminderPrefs {
                scope_id: GLOBAL_REMINDER_SCOPE_ID.to_string(),
                enabled: false,
                quiet_start_min: None,
                quiet_end_min: None,
                updated_at: now_ms,
            })
            .unwrap();
        assert!(compute_reminder_schedule(&storage, now_ms, TZ_PLUS_8, 1)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn timezone_switch_recomputes_fire_time_and_prevents_same_day_double_fire() {
        let now_ms = utc_ms(2026, 12, 21, 0, 0); // 08:00+08:00, 09:00+09:00
        let storage = HolmStorage::open_in_memory().expect("open memory storage");
        let ir = sample_island_ir(
            "travel",
            vec![ReminderSpec {
                id: "checkin".to_string(),
                title: "Check in".to_string(),
                body: None,
                target_view_id: None,
                enabled: true,
                rule: ReminderRule::RecurringSchedule {
                    hour: 12,
                    minute: 0,
                    weekdays: Vec::new(),
                },
            }],
        );
        install_ir(&storage, &ir, now_ms);

        let plus8 =
            compute_reminder_schedule(&storage, now_ms, TZ_PLUS_8, 1).expect("plus8 schedule");
        let plus9 =
            compute_reminder_schedule(&storage, now_ms, TZ_PLUS_9, 1).expect("plus9 schedule");
        assert_eq!(plus8.len(), 1);
        assert_eq!(plus9.len(), 1);
        assert_eq!(plus8[0].fire_at_ms - plus9[0].fire_at_ms, 3_600_000);
        // Same logical wall-clock bucket prevents same-day double fire after TZ switch.
        assert_eq!(plus8[0].dedup_key, plus9[0].dedup_key);

        storage
            .record_reminder_fire(&ReminderFireLogEntry {
                dedup_key: plus8[0].dedup_key.clone(),
                island_id: "travel".to_string(),
                reminder_id: "checkin".to_string(),
                fired_at: now_ms,
                window_bucket: plus8[0].window_bucket.clone(),
            })
            .unwrap();
        assert!(compute_reminder_schedule(&storage, now_ms, TZ_PLUS_9, 1)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn delete_island_removes_scheduled_reminders_and_v4_rows() {
        let now_ms = utc_ms(2026, 12, 21, 0, 0);
        let storage = HolmStorage::open_in_memory().expect("open memory storage");
        let ir = sample_island_ir(
            "temp_island",
            vec![ReminderSpec {
                id: "r1".to_string(),
                title: "Ping".to_string(),
                body: None,
                target_view_id: None,
                enabled: true,
                rule: ReminderRule::RecurringSchedule {
                    hour: 10,
                    minute: 0,
                    weekdays: Vec::new(),
                },
            }],
        );
        install_ir(&storage, &ir, now_ms);
        storage
            .upsert_island_reminder_prefs(&IslandReminderPrefs {
                scope_id: "temp_island".to_string(),
                enabled: true,
                quiet_start_min: Some(22 * 60),
                quiet_end_min: Some(7 * 60),
                updated_at: now_ms,
            })
            .unwrap();

        assert_eq!(
            compute_reminder_schedule(&storage, now_ms, TZ_PLUS_8, 2)
                .unwrap()
                .len(),
            2
        );

        storage
            .delete_island("temp_island", now_ms + 1_000)
            .unwrap();
        assert!(compute_reminder_schedule(&storage, now_ms, TZ_PLUS_8, 2)
            .unwrap()
            .is_empty());
        assert!(storage
            .get_island_reminder_prefs("temp_island")
            .unwrap()
            .is_none());
    }

    #[test]
    fn validate_reminders_accepts_valid_and_rejects_invalid_rules() {
        let valid_ir = sample_island_ir(
            "valid",
            vec![
                ReminderSpec {
                    id: "daily".to_string(),
                    title: "Daily".to_string(),
                    body: None,
                    target_view_id: Some("home".to_string()),
                    enabled: true,
                    rule: ReminderRule::RecurringSchedule {
                        hour: 21,
                        minute: 0,
                        weekdays: vec![1, 5],
                    },
                },
                ReminderSpec {
                    id: "due".to_string(),
                    title: "Due".to_string(),
                    body: None,
                    target_view_id: Some("detail".to_string()),
                    enabled: true,
                    rule: ReminderRule::RecordDateLeadTime {
                        entity: "items".to_string(),
                        date_field: "due_at".to_string(),
                        lead_days: 3,
                        filter_expr: Some("active == true".to_string()),
                        hour: Some(9),
                        minute: Some(30),
                    },
                },
                ReminderSpec {
                    id: "limit".to_string(),
                    title: "Limit".to_string(),
                    body: None,
                    target_view_id: None,
                    enabled: true,
                    rule: ReminderRule::LocalThreshold {
                        query_id: "total_amount".to_string(),
                        metric_field: "total".to_string(),
                        operator: ThresholdOperator::Gt,
                        threshold: 100.0,
                        cooldown_bucket: "day".to_string(),
                    },
                },
            ],
        );
        assert!(validate_reminders(&valid_ir).is_empty());

        let invalid_ir = sample_island_ir(
            "invalid",
            vec![
                ReminderSpec {
                    id: "bad|id".to_string(),
                    title: " ".to_string(),
                    body: None,
                    target_view_id: Some("missing_view".to_string()),
                    enabled: true,
                    rule: ReminderRule::RecurringSchedule {
                        hour: 24,
                        minute: 60,
                        weekdays: vec![0, 5, 5],
                    },
                },
                ReminderSpec {
                    id: "dup".to_string(),
                    title: "Lead".to_string(),
                    body: None,
                    target_view_id: None,
                    enabled: true,
                    rule: ReminderRule::RecordDateLeadTime {
                        entity: "items".to_string(),
                        date_field: "name".to_string(), // Text, not Timestamp
                        lead_days: 91,
                        filter_expr: Some("no_such_field == true".to_string()),
                        hour: Some(25),
                        minute: None,
                    },
                },
                ReminderSpec {
                    id: "dup".to_string(),
                    title: "Threshold".to_string(),
                    body: None,
                    target_view_id: None,
                    enabled: true,
                    rule: ReminderRule::LocalThreshold {
                        query_id: "total_amount".to_string(),
                        metric_field: "nonexistent".to_string(),
                        operator: ThresholdOperator::Gte,
                        threshold: f64::NAN,
                        cooldown_bucket: "bad|bucket".to_string(),
                    },
                },
            ],
        );

        let codes: BTreeSet<String> = validate_reminders(&invalid_ir)
            .into_iter()
            .map(|e| e.code)
            .collect();
        for expected in [
            "invalid_reminder_id",
            "empty_reminder_title",
            "missing_reminder_target_view",
            "invalid_reminder_hour",
            "invalid_reminder_minute",
            "invalid_reminder_weekday",
            "duplicate_reminder_weekday",
            "invalid_reminder_lead_days",
            "invalid_reminder_date_field_type",
            "missing_reminder_filter_field",
            "duplicate_reminder_id",
            "missing_reminder_metric_field",
            "invalid_reminder_threshold",
            "invalid_reminder_cooldown_bucket",
        ] {
            assert!(
                codes.contains(expected),
                "expected validation code `{expected}` in {codes:?}"
            );
        }
    }

    #[test]
    fn once_schedule_routine_fires_only_once_at_due_at_ms_and_supports_snooze() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let now_ms = 1_767_225_600_000i64; // 2026-01-01T00:00:00Z
        let due_at_ms = now_ms + 2 * 86_400_000; // +2 days

        // Valid one-shot decision check-in routine
        storage
            .upsert_agent_routine(&holm_storage::UpsertAgentRoutine {
                routine_id: "followup_dj_abc123",
                island_id: Some("decision_journal"),
                title: "回访选择：跨团队重构",
                prompt_text: "现在回头看，你还会这样选吗？",
                trigger_kind: "schedule",
                trigger_json: &serde_json::json!({
                    "hour": 20,
                    "minute": 0,
                    "kind": "decision_checkin",
                    "due_at_ms": due_at_ms,
                    "snooze_count": 0,
                    "record_id": "rec_01"
                })
                .to_string(),
                cooldown_bucket: "once",
                enabled: true,
                now_ms,
            })
            .unwrap();

        // Malformed once routine missing due_at_ms must NOT degrade into daily recurring notifications
        storage
            .upsert_agent_routine(&holm_storage::UpsertAgentRoutine {
                routine_id: "bad_once_no_due",
                island_id: Some("decision_journal"),
                title: "无时间一次性任务",
                prompt_text: "",
                trigger_kind: "schedule",
                trigger_json: r#"{"hour": 20, "minute": 0}"#,
                cooldown_bucket: "once",
                enabled: true,
                now_ms,
            })
            .unwrap();

        let items = compute_reminder_schedule(&storage, now_ms, 8 * 3600, 7).unwrap();
        assert_eq!(
            items.len(),
            1,
            "expected exactly one one-shot notification: {items:?}"
        );
        assert_eq!(
            items[0].identifier,
            "holm.rem.routine.followup_dj_abc123.once"
        );
        assert_eq!(items[0].deep_link_url, "holm://routines");
        assert_eq!(items[0].record_id.as_deref(), Some("rec_01"));

        // Marking `once` as fired suppresses it until snoozed to `once:s1`
        storage
            .mark_agent_routine_fired("followup_dj_abc123", "once", due_at_ms)
            .unwrap();
        let after_fire = compute_reminder_schedule(&storage, now_ms, 8 * 3600, 7).unwrap();
        assert!(after_fire.is_empty());

        // Snoozing increments snooze_count to 1 and schedules `once:s1`
        let snoozed_due = now_ms + 5 * 86_400_000;
        storage
            .upsert_agent_routine(&holm_storage::UpsertAgentRoutine {
                routine_id: "followup_dj_abc123",
                island_id: Some("decision_journal"),
                title: "回访选择：跨团队重构",
                prompt_text: "现在回头看，你还会这样选吗？",
                trigger_kind: "schedule",
                trigger_json: &serde_json::json!({
                    "hour": 20,
                    "minute": 0,
                    "kind": "decision_checkin",
                    "due_at_ms": snoozed_due,
                    "snooze_count": 1,
                    "record_id": "rec_01"
                })
                .to_string(),
                cooldown_bucket: "once",
                enabled: true,
                now_ms: now_ms + 1000,
            })
            .unwrap();
        let after_snooze = compute_reminder_schedule(&storage, now_ms, 8 * 3600, 7).unwrap();
        assert_eq!(after_snooze.len(), 1);
        assert_eq!(
            after_snooze[0].identifier,
            "holm.rem.routine.followup_dj_abc123.once:s1"
        );
    }
}
