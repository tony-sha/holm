//! Flat UniFFI bindings for local declarative reminders, preferences, and fire log deduplication.

use holm_ir::{IslandIr, ReminderRule, ThresholdOperator};
use holm_runtime::reminders::{
    compute_reminder_schedule, evaluate_threshold_reminders, ScheduledReminder, TriggeredReminder,
};
use holm_storage::{IslandReminderPrefs, ReminderFireLogEntry};

use crate::{HolmEngine, HolmFfiError};

/// Comparison operator exposed across UniFFI for local threshold reminders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiThresholdOperator {
    Gt,
    Gte,
    Lt,
    Lte,
}

impl From<ThresholdOperator> for FfiThresholdOperator {
    fn from(v: ThresholdOperator) -> Self {
        match v {
            ThresholdOperator::Gt => Self::Gt,
            ThresholdOperator::Gte => Self::Gte,
            ThresholdOperator::Lt => Self::Lt,
            ThresholdOperator::Lte => Self::Lte,
        }
    }
}

/// Flat scheduled reminder DTO returned by `compute_reminder_schedule`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiScheduledReminder {
    pub identifier: String,
    pub dedup_key: String,
    pub island_id: String,
    pub reminder_id: String,
    pub title: String,
    pub body: String,
    pub target_view_id: String,
    pub deep_link_url: String,
    pub fire_at_ms: i64,
    pub window_bucket: String,
    pub deferred_by_quiet_hours: bool,
    pub record_id: Option<String>,
}

impl From<ScheduledReminder> for FfiScheduledReminder {
    fn from(v: ScheduledReminder) -> Self {
        Self {
            identifier: v.identifier,
            dedup_key: v.dedup_key,
            island_id: v.island_id,
            reminder_id: v.reminder_id,
            title: v.title,
            body: v.body,
            target_view_id: v.target_view_id,
            deep_link_url: v.deep_link_url,
            fire_at_ms: v.fire_at_ms,
            window_bucket: v.window_bucket,
            deferred_by_quiet_hours: v.deferred_by_quiet_hours,
            record_id: v.record_id,
        }
    }
}

/// Flat threshold reminder DTO returned by `evaluate_threshold_reminders`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiTriggeredReminder {
    pub identifier: String,
    pub dedup_key: String,
    pub island_id: String,
    pub reminder_id: String,
    pub title: String,
    pub body: String,
    pub target_view_id: String,
    pub deep_link_url: String,
    pub fired_at_ms: i64,
    pub deliver_at_ms: i64,
    pub window_bucket: String,
    pub metric_value: f64,
    pub threshold: f64,
    pub operator: FfiThresholdOperator,
    pub deferred_by_quiet_hours: bool,
}

impl From<TriggeredReminder> for FfiTriggeredReminder {
    fn from(v: TriggeredReminder) -> Self {
        Self {
            identifier: v.identifier,
            dedup_key: v.dedup_key,
            island_id: v.island_id,
            reminder_id: v.reminder_id,
            title: v.title,
            body: v.body,
            target_view_id: v.target_view_id,
            deep_link_url: v.deep_link_url,
            fired_at_ms: v.fired_at_ms,
            deliver_at_ms: v.deliver_at_ms,
            window_bucket: v.window_bucket,
            metric_value: v.metric_value,
            threshold: v.threshold,
            operator: v.operator.into(),
            deferred_by_quiet_hours: v.deferred_by_quiet_hours,
        }
    }
}

/// Flat local reminder preferences for `__global__` or a single `island_id`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiIslandReminderPrefs {
    pub scope_id: String,
    pub enabled: bool,
    pub quiet_start_min: Option<i32>,
    pub quiet_end_min: Option<i32>,
    pub updated_at_ms: i64,
}

impl From<IslandReminderPrefs> for FfiIslandReminderPrefs {
    fn from(v: IslandReminderPrefs) -> Self {
        Self {
            scope_id: v.scope_id,
            enabled: v.enabled,
            quiet_start_min: v.quiet_start_min,
            quiet_end_min: v.quiet_end_min,
            updated_at_ms: v.updated_at,
        }
    }
}

/// Flat fire-log entry for deduplication inspection in native UI / diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiReminderFireLogEntry {
    pub dedup_key: String,
    pub island_id: String,
    pub reminder_id: String,
    pub fired_at_ms: i64,
    pub window_bucket: String,
}

impl From<ReminderFireLogEntry> for FfiReminderFireLogEntry {
    fn from(v: ReminderFireLogEntry) -> Self {
        Self {
            dedup_key: v.dedup_key,
            island_id: v.island_id,
            reminder_id: v.reminder_id,
            fired_at_ms: v.fired_at,
            window_bucket: v.window_bucket,
        }
    }
}

/// Flat summary of a declarative reminder declared inside an island's head IR.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiReminderSpecSummary {
    pub island_id: String,
    pub reminder_id: String,
    pub title: String,
    pub body: String,
    pub target_view_id: String,
    pub enabled: bool,
    /// `"recurring_schedule" | "record_date_lead_time" | "local_threshold"`
    pub rule_kind: String,
    /// Human-readable compact rule detail (e.g. `"09:00 · 1,2,3,4,5"`, `"-3d @ due_at"`, `"> 200 (day)"`).
    pub rule_detail: String,
}

fn summarize_rule(rule: &ReminderRule) -> (&'static str, String) {
    match rule {
        ReminderRule::RecurringSchedule {
            hour,
            minute,
            weekdays,
        } => {
            let detail = if weekdays.is_empty() {
                format!("{hour:02}:{minute:02} · daily")
            } else {
                let days = weekdays
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                format!("{hour:02}:{minute:02} · {days}")
            };
            ("recurring_schedule", detail)
        }
        ReminderRule::RecordDateLeadTime {
            date_field,
            lead_days,
            hour,
            minute,
            ..
        } => {
            let h = hour.unwrap_or(holm_runtime::reminders::DEFAULT_LEAD_TIME_HOUR);
            let m = minute.unwrap_or(holm_runtime::reminders::DEFAULT_LEAD_TIME_MINUTE);
            let detail = format!("-{lead_days}d · {date_field} @ {h:02}:{m:02}");
            ("record_date_lead_time", detail)
        }
        ReminderRule::LocalThreshold {
            metric_field,
            operator,
            threshold,
            cooldown_bucket,
            ..
        } => {
            let op = match operator {
                ThresholdOperator::Gt => ">",
                ThresholdOperator::Gte => ">=",
                ThresholdOperator::Lt => "<",
                ThresholdOperator::Lte => "<=",
            };
            let detail = format!("{metric_field} {op} {threshold} ({cooldown_bucket})");
            ("local_threshold", detail)
        }
    }
}

#[uniffi::export]
impl HolmEngine {
    /// Computes upcoming recurring and date lead-time reminders across all enabled islands.
    pub fn compute_reminder_schedule(
        &self,
        now_ms: i64,
        tz_offset_secs: i32,
        horizon_days: u32,
    ) -> Result<Vec<FfiScheduledReminder>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let items = compute_reminder_schedule(&storage, now_ms, tz_offset_secs, horizon_days)?;
        Ok(items.into_iter().map(Into::into).collect())
    }

    /// Evaluates enabled threshold reminders for `island_id` and records newly fired keys.
    pub fn evaluate_threshold_reminders(
        &self,
        island_id: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<Vec<FfiTriggeredReminder>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let items = evaluate_threshold_reminders(&storage, &island_id, now_ms, tz_offset_secs)?;
        Ok(items.into_iter().map(Into::into).collect())
    }

    /// Reads local reminder preferences for `scope_id` (`__global__` or an `island_id`).
    /// Returns default `{ enabled: true, quiet_start_min: None, quiet_end_min: None }` if unset.
    pub fn get_reminder_prefs(
        &self,
        scope_id: String,
    ) -> Result<FfiIslandReminderPrefs, HolmFfiError> {
        let storage = self.lock_storage()?;
        let prefs = storage.get_island_reminder_prefs(&scope_id)?;
        Ok(match prefs {
            Some(p) => p.into(),
            None => FfiIslandReminderPrefs {
                scope_id,
                enabled: true,
                quiet_start_min: None,
                quiet_end_min: None,
                updated_at_ms: 0,
            },
        })
    }

    /// Creates or updates local reminder preferences for `scope_id` (`__global__` or an `island_id`).
    pub fn set_reminder_prefs(
        &self,
        scope_id: String,
        enabled: bool,
        quiet_start_min: Option<i32>,
        quiet_end_min: Option<i32>,
        now_ms: i64,
    ) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        storage.upsert_island_reminder_prefs(&IslandReminderPrefs {
            scope_id,
            enabled,
            quiet_start_min,
            quiet_end_min,
            updated_at: now_ms,
        })?;
        Ok(())
    }

    /// Records a delivered reminder idempotently into `reminder_fire_log`.
    /// Returns `true` when newly inserted, or `false` if already present.
    pub fn record_reminder_fired(
        &self,
        dedup_key: String,
        island_id: String,
        reminder_id: String,
        fired_at_ms: i64,
        window_bucket: String,
    ) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        let inserted = storage.record_reminder_fire(&ReminderFireLogEntry {
            dedup_key,
            island_id,
            reminder_id,
            fired_at: fired_at_ms,
            window_bucket,
        })?;
        Ok(inserted)
    }

    /// Lists recent fire-log entries for `island_id` (newest first).
    pub fn list_reminder_fire_log(
        &self,
        island_id: String,
        limit: u32,
    ) -> Result<Vec<FfiReminderFireLogEntry>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let rows = storage.list_reminder_fire_log(&island_id, limit as usize)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Lists declarative reminders configured on an island's current head revision.
    pub fn list_island_reminders(
        &self,
        island_id: String,
    ) -> Result<Vec<FfiReminderSpecSummary>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON for '{island_id}': {e}"),
            })?;
        let summaries = ir
            .reminders
            .into_iter()
            .map(|spec| {
                let (rule_kind, rule_detail) = summarize_rule(&spec.rule);
                FfiReminderSpecSummary {
                    island_id: island_id.clone(),
                    reminder_id: spec.id,
                    title: spec.title,
                    body: spec.body.unwrap_or_default(),
                    target_view_id: spec.target_view_id.unwrap_or_else(|| "home".to_string()),
                    enabled: spec.enabled,
                    rule_kind: rule_kind.to_string(),
                    rule_detail,
                }
            })
            .collect();
        Ok(summaries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_storage::GLOBAL_REMINDER_SCOPE_ID;

    #[test]
    fn ffi_reminders_roundtrip_prefs_schedule_and_fire_log() {
        let engine = HolmEngine::open_in_memory().expect("open engine");
        let seed_json = serde_json::json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "reading",
                "name": "Reading",
                "icon": "book",
                "accent": "amber",
                "capabilities": []
            },
            "schema": {
                "entities": {
                    "logs": {
                        "fields": {
                            "minutes": { "field_type": "number", "required": true }
                        }
                    }
                }
            },
            "state": {},
            "queries": {
                "total_minutes": {
                    "entity": "logs",
                    "aggregate": {
                        "sum_min": "sum(minutes)"
                    }
                }
            },
            "views": {
                "home": { "id": "home", "type": "page", "title": "Reading", "children": [] }
            },
            "actions": {},
            "reminders": [
                {
                    "id": "nightly_read",
                    "title": "Read 20 min",
                    "body": "Keep your streak",
                    "enabled": true,
                    "rule": { "kind": "recurring_schedule", "hour": 21, "minute": 0, "weekdays": [] }
                }
            ]
        })
        .to_string();

        engine
            .install_seed_if_empty(seed_json)
            .expect("install seed");

        let summaries = engine
            .list_island_reminders("reading".to_string())
            .expect("list reminders");
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].rule_kind, "recurring_schedule");
        assert_eq!(summaries[0].rule_detail, "21:00 · daily");

        let defaults = engine
            .get_reminder_prefs(GLOBAL_REMINDER_SCOPE_ID.to_string())
            .expect("get default prefs");
        assert!(defaults.enabled);
        assert!(defaults.quiet_start_min.is_none());

        // 2026-12-21T02:00:00Z = 10:00+08:00
        let now_ms = 1_797_818_400_000_i64;
        let sched = engine
            .compute_reminder_schedule(now_ms, 8 * 3600, 2)
            .expect("compute schedule");
        assert_eq!(sched.len(), 2);

        let inserted = engine
            .record_reminder_fired(
                sched[0].dedup_key.clone(),
                "reading".to_string(),
                "nightly_read".to_string(),
                now_ms,
                sched[0].window_bucket.clone(),
            )
            .expect("record fired");
        assert!(inserted);

        let dup = engine
            .record_reminder_fired(
                sched[0].dedup_key.clone(),
                "reading".to_string(),
                "nightly_read".to_string(),
                now_ms,
                sched[0].window_bucket.clone(),
            )
            .expect("record dup");
        assert!(!dup);

        let log = engine
            .list_reminder_fire_log("reading".to_string(), 10)
            .expect("list fire log");
        assert_eq!(log.len(), 1);

        engine
            .set_reminder_prefs(
                GLOBAL_REMINDER_SCOPE_ID.to_string(),
                false,
                Some(22 * 60),
                Some(7 * 60),
                now_ms,
            )
            .expect("disable globally");
        let after = engine
            .compute_reminder_schedule(now_ms, 8 * 3600, 1)
            .expect("recompute disabled");
        assert!(after.is_empty());

        let thresholds = engine
            .evaluate_threshold_reminders("reading".to_string(), now_ms, 8 * 3600)
            .expect("evaluate thresholds");
        assert!(thresholds.is_empty());
    }
}
