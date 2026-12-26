//! Shared, strict aggregate-query semantics for metric cards and
//! `aggregate_records`.
//!
//! This is the single implementation of **date window**, **field** and
//! **filter-key** handling used by both:
//!
//! * [`crate::metric_bindings`] (declarative `{aggregate: {...}}` cards lowered
//!   during `patch_island` / `dry_run_preview`), and
//! * the `aggregate_records` agent tool ([`crate::agent_tools`]).
//!
//! The contract is intentionally strict so a time promise ("今日"/"本周") can
//! never silently count the wrong rows:
//!
//! * A spec with **no** window key means **all-time** (backward compatible with
//!   the captured live payload and windowless tests).
//! * `range`/`window` names a calendar window resolved with the **existing user
//!   timezone / Monday-week calendar rules** in [`crate::calendar`].
//! * `ts_min`/`ts_max` are inclusive epoch-millisecond bounds pushed into
//!   [`holm_storage::RecordFilter`] `ts_1_min`/`ts_1_max`, i.e. they filter the
//!   entity's bound `ts_1` index column. For caffeine `entry` that column is
//!   `taken_at`; for ledger `transaction` it is `spent_at` (the binding is made
//!   when the record is inserted), so the correct business timestamp is
//!   enforced without any entity-specific branch here.
//! * Any key outside [`SPEC_KEYS`] is a hard [`AggregateError`]
//!   (`UNKNOWN_FILTER_KEY`) — filters such as `where`/`filter`/`since`/`until`/
//!   `from`/`to` are never silently dropped.
//! * `sum`/`avg`/`max`/`min` require an explicit `field` (`FIELD_REQUIRED`); a
//!   missing field never collapses to a fabricated `0`. `count` does not need
//!   a field.
//! * An unknown aggregation function is `UNKNOWN_AGGREGATE_FN`.
//!
//! Empty sets are distinguished from zero: `sum` over a valid field with no
//! matching numeric values is legitimately `0`, while `avg`/`max`/`min` over
//! no numeric values yield [`AggregateOutcome::number`] `None` so callers can
//! decide (metric cards report an unresolved binding; the tool returns JSON
//! `null`), matching the historical wire behavior.

use crate::calendar::{self, TimeWindow, WindowKind};
use holm_storage::{HolmStorage, RecordFilter, StoredRecord};
use serde::Serialize;
use serde_json::{Map, Value};

/// Stable machine-readable error returned by the aggregate core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AggregateError {
    pub code: String,
    pub message: String,
}

impl AggregateError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn missing(key: &str) -> Self {
        Self::new(
            "MISSING_ARG",
            format!("{key} is required for aggregate query"),
        )
    }

    pub fn unknown_key(key: &str) -> Self {
        Self::new(
            "UNKNOWN_FILTER_KEY",
            format!(
                "unsupported aggregate/filter key {key:?}; allowed keys: {}. \
                 Date windows use range/window (today, yesterday, this_week, \
                 last_7_days, last_14_days, this_month, last_month, last_30_days, all) or explicit \
                 ts_min/ts_max epoch milliseconds",
                SPEC_KEYS.join(", ")
            ),
        )
    }
}

impl std::fmt::Display for AggregateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for AggregateError {}

/// One `group_by` bucket with its own aggregate result.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AggGroup {
    pub key: String,
    pub count: usize,
    pub numeric_values: usize,
    /// `None` for avg/max/min when the bucket has no numeric field values.
    pub value: Option<f64>,
}

/// The validated, executed result of one aggregate query, including the
/// provenance a reviewer needs to verify which rows/window produced a number.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AggregateOutcome {
    pub island_id: String,
    pub entity: String,
    /// Canonical function name actually evaluated (`sum`, `avg`, ...).
    pub fn_name: String,
    pub field: Option<String>,
    /// Resolved inclusive window (with effective epoch-ms bounds).
    pub window: TimeWindow,
    /// Rows matched by island/entity + window filter (before field coercion).
    pub matched_rows: usize,
    /// Rows that carried a finite numeric value for `field`.
    pub numeric_values: usize,
    /// Scalar result for count/sum/avg/max/min. `None` only for avg/max/min
    /// with zero numeric values. `sum`/`count` are always `Some`.
    pub number: Option<f64>,
    /// The latest matched record (for `fn=latest`).
    #[serde(skip)]
    pub latest: Option<StoredRecord>,
    /// Grouped results when `group_by` was supplied, sorted by value desc.
    pub groups: Vec<AggGroup>,
    pub top_group: Option<AggGroup>,
}

/// Allowed keys in an aggregate spec / `aggregate_records` argument object.
///
/// Everything else is rejected rather than ignored. `fn`/`metric` and
/// `field`/`value_field` are aliases; `range`/`window` are aliases for the
/// named calendar window.
pub const SPEC_KEYS: &[&str] = &[
    "island_id",
    "entity",
    "fn",
    "metric",
    "field",
    "value_field",
    "range",
    "window",
    "ts_min",
    "ts_max",
    "group_by",
];

const NUMERIC_FNS: &[&str] = &["sum", "avg", "max", "min"];
const SUPPORTED_FNS: &[&str] = &["count", "sum", "avg", "max", "min", "latest"];

/// Execute an aggregate spec against real SQLite.
///
/// `spec` is the raw object (for metric bindings: the `{"aggregate": {...}}`
/// inner map; for the tool: the flat argument object). `now_ms`/`tz_offset_secs`
/// are the fixed request clock / user timezone from [`crate::context`].
pub fn execute_spec(
    storage: &HolmStorage,
    spec: &Map<String, Value>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<AggregateOutcome, AggregateError> {
    // 1) Strict key whitelist — never silently drop a filter.
    for key in spec.keys() {
        if !SPEC_KEYS.contains(&key.as_str()) {
            return Err(AggregateError::unknown_key(key));
        }
    }

    let island_id = required_str(spec, "island_id")?;
    let entity = required_str(spec, "entity")?;

    // 2) Function (fn wins over the `metric` alias); bindings default to sum.
    let fn_name = spec
        .get("fn")
        .or_else(|| spec.get("metric"))
        .and_then(Value::as_str)
        .unwrap_or("sum")
        .trim()
        .to_ascii_lowercase();
    if !SUPPORTED_FNS.contains(&fn_name.as_str()) {
        return Err(AggregateError::new(
            "UNKNOWN_AGGREGATE_FN",
            format!(
                "unsupported aggregate fn {fn_name:?}; supported: {}",
                SUPPORTED_FNS.join(", ")
            ),
        ));
    }

    let field = spec
        .get("field")
        .or_else(|| spec.get("value_field"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // Numeric reductions need an explicit field; sum without one must not be 0.
    if NUMERIC_FNS.contains(&fn_name.as_str()) && field.is_none() {
        return Err(AggregateError::new(
            "FIELD_REQUIRED",
            format!(
                "aggregate fn {fn_name:?} requires a non-empty \"field\" \
                 (the numeric payload key to reduce); omit field only for count"
            ),
        ));
    }

    let group_by = spec
        .get("group_by")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // 3) Resolve the date window from named token + explicit bounds.
    let window = resolve_spec_window(spec, now_ms, tz_offset_secs)?;

    // 4) Push the window into the timestamp index and read real rows.
    let filter = RecordFilter {
        ts_1_min: window.ts_min,
        ts_1_max: window.ts_max,
        ..RecordFilter::default()
    };
    let rows = storage
        .list_records(island_id, entity, Some(&filter))
        .map_err(|e| {
            AggregateError::new(
                "STORAGE_ERROR",
                format!("list_records({island_id}/{entity}) with window {window:?}: {e}"),
            )
        })?;

    let matched_rows = rows.len();

    // 5) Evaluate the scalar reduction.
    let number = reduce_scalar(&fn_name, field.as_deref(), &rows)?;
    let numeric_values = field
        .as_deref()
        .map(|f| {
            rows.iter()
                .filter(|r| numeric_field(r, f).is_some())
                .count()
        })
        .unwrap_or(0);

    let latest = if fn_name == "latest" {
        rows.first().cloned()
    } else {
        None
    };

    // 6) Optional grouping (same window/field semantics per bucket).
    let (groups, top_group) = match &group_by {
        Some(group_key) => build_groups(&rows, group_key, &fn_name, field.as_deref())?,
        None => (Vec::new(), None),
    };

    Ok(AggregateOutcome {
        island_id: island_id.to_string(),
        entity: entity.to_string(),
        fn_name,
        field,
        window,
        matched_rows,
        numeric_values,
        number,
        latest,
        groups: groups.clone(),
        top_group,
    })
}

fn required_str<'a>(spec: &'a Map<String, Value>, key: &str) -> Result<&'a str, AggregateError> {
    spec.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AggregateError::missing(key))
}

/// Read a finite numeric field from a stored payload.
fn numeric_field(record: &StoredRecord, field: &str) -> Option<f64> {
    record
        .payload
        .get(field)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
}

/// Collapse negative zero (an empty `f64::sum` is `-0.0` on some toolchains)
/// to canonical positive zero so JSON/card output never carries `-0`.
fn canonical_zero(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// Reduce one field across rows. `sum` always returns `Some` (0 when empty);
/// `avg`/`max`/`min` return `None` when there are no numeric values.
fn reduce_scalar(
    fn_name: &str,
    field: Option<&str>,
    rows: &[StoredRecord],
) -> Result<Option<f64>, AggregateError> {
    match fn_name {
        "count" => Ok(Some(rows.len() as f64)),
        "latest" => Ok(None),
        "sum" => {
            let field = field.expect("field validated for numeric fn");
            let total: f64 = rows.iter().filter_map(|r| numeric_field(r, field)).sum();
            Ok(Some(canonical_zero(total)))
        }
        "avg" | "max" | "min" => {
            let field = field.expect("field validated for numeric fn");
            let nums: Vec<f64> = rows
                .iter()
                .filter_map(|r| numeric_field(r, field))
                .collect();
            if nums.is_empty() {
                return Ok(None);
            }
            let value = match fn_name {
                "avg" => nums.iter().sum::<f64>() / nums.len() as f64,
                "max" => nums.into_iter().reduce(f64::max).unwrap_or(f64::NAN),
                "min" => nums.into_iter().reduce(f64::min).unwrap_or(f64::NAN),
                _ => unreachable!(),
            };
            Ok(Some(canonical_zero(value)))
        }
        other => Err(AggregateError::new(
            "UNKNOWN_AGGREGATE_FN",
            format!("unsupported aggregate fn {other:?}"),
        )),
    }
}

/// Resolve the effective window from `range`/`window` plus explicit bounds.
fn resolve_spec_window(
    spec: &Map<String, Value>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<TimeWindow, AggregateError> {
    let named_token = spec
        .get("range")
        .or_else(|| spec.get("window"))
        .and_then(Value::as_str)
        .map(str::trim);

    // Reject a token that is present but not a supported window.
    let mut window = match named_token {
        Some(token) => calendar::resolve_named_window(token, now_ms, tz_offset_secs)
            .map_err(|msg| AggregateError::new("INVALID_WINDOW", msg))?,
        None => TimeWindow::all(),
    };

    // A present but unparseable bound is an explicit error — never silently
    // ignored (which would widen the window without the caller knowing).
    let ts_min = match spec.get("ts_min") {
        None => None,
        Some(v) => Some(as_epoch_ms(v).ok_or_else(|| {
            AggregateError::new(
                "INVALID_TS_BOUND",
                "ts_min must be epoch milliseconds (integer, integral float, or numeric string)",
            )
        })?),
    };
    let ts_max = match spec.get("ts_max") {
        None => None,
        Some(v) => Some(as_epoch_ms(v).ok_or_else(|| {
            AggregateError::new(
                "INVALID_TS_BOUND",
                "ts_max must be epoch milliseconds (integer, integral float, or numeric string)",
            )
        })?),
    };

    if let (Some(lo), Some(hi)) = (ts_min, ts_max) {
        if lo > hi {
            return Err(AggregateError::new(
                "INVALID_TS_BOUND",
                format!("ts_min ({lo}) must be <= ts_max ({hi})"),
            ));
        }
    }

    // Intersect the named window with explicit bounds.
    if ts_min.is_some() || ts_max.is_some() {
        window.ts_min = match (window.ts_min, ts_min) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        window.ts_max = match (window.ts_max, ts_max) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        // An explicit bound marks the effective window as custom for provenance
        // unless a named window was the sole source.
        if named_token.is_none() {
            window.kind = WindowKind::Custom;
            window.token = WindowKind::Custom.token().to_string();
        } else {
            // Keep the named token but record that bounds were intersected.
            window.token = format!("{}+bounds", window.kind.token());
        }
    }

    Ok(window)
}

/// Parse an epoch-millisecond bound from a JSON number or numeric string.
fn as_epoch_ms(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_u64().map(|u| u as i64))
            .or_else(|| {
                n.as_f64()
                    .filter(|f| f.is_finite() && f.fract() == 0.0)
                    .map(|f| f as i64)
            }),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// Build `group_by` buckets over the (already window-filtered) rows.
fn build_groups(
    rows: &[StoredRecord],
    group_key: &str,
    fn_name: &str,
    field: Option<&str>,
) -> Result<(Vec<AggGroup>, Option<AggGroup>), AggregateError> {
    use std::collections::BTreeMap;
    let mut buckets: BTreeMap<String, Vec<&StoredRecord>> = BTreeMap::new();
    for row in rows {
        let key = group_value(row, group_key);
        buckets.entry(key).or_default().push(row);
    }

    let mut groups: Vec<AggGroup> = buckets
        .into_iter()
        .map(|(key, items)| {
            let count = items.len();
            let nums: Vec<f64> = field
                .map(|f| items.iter().filter_map(|r| numeric_field(r, f)).collect())
                .unwrap_or_default();
            let numeric_values = nums.len();
            let value = match fn_name {
                "count" => Some(count as f64),
                "sum" => Some(nums.iter().sum()),
                "avg" if !nums.is_empty() => Some(nums.iter().sum::<f64>() / nums.len() as f64),
                "max" => nums.into_iter().reduce(f64::max),
                "min" => nums.into_iter().reduce(f64::min),
                // latest grouping has no scalar per bucket; callers use top_group
                // only for numeric reductions.
                _ => None,
            };
            AggGroup {
                key,
                count,
                numeric_values,
                value,
            }
        })
        .collect();

    // Python reference sorts groups by value descending; missing values last.
    groups.sort_by(|a, b| {
        b.value
            .unwrap_or(f64::NEG_INFINITY)
            .partial_cmp(&a.value.unwrap_or(f64::NEG_INFINITY))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let top_group = groups
        .iter()
        .find(|g| g.value.is_some())
        .cloned()
        .or_else(|| groups.first().cloned());
    Ok((groups, top_group))
}

/// Coerce a `group_by` field to a stable bucket label (mirrors the Python
/// evaluator's `str(value)` / `"未分类"` fallback).
fn group_value(record: &StoredRecord, key: &str) -> String {
    match record.payload.get(key) {
        None | Some(Value::Null) => "未分类".to_string(),
        Some(Value::String(s)) if s.trim().is_empty() => "未分类".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(other) => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn whitelist_rejects_unknown_filter_keys() {
        let storage = HolmStorage::open_in_memory().unwrap();
        for bad in [
            "where", "filter", "since", "until", "from", "to", "group", "limit",
        ] {
            let spec = Map::from_iter([
                ("island_id".into(), json!("i")),
                ("entity".into(), json!("e")),
                ("metric".into(), json!("count")),
                (bad.into(), json!("x")),
            ]);
            let err = execute_spec(&storage, &spec, 1_766_200_000_000, 28_800).unwrap_err();
            assert_eq!(err.code, "UNKNOWN_FILTER_KEY", "key {bad}");
        }
    }

    #[test]
    fn sum_without_field_is_field_required_not_zero() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let spec = Map::from_iter([
            ("island_id".into(), json!("i")),
            ("entity".into(), json!("e")),
            ("fn".into(), json!("sum")),
        ]);
        let err = execute_spec(&storage, &spec, 1_766_200_000_000, 28_800).unwrap_err();
        assert_eq!(err.code, "FIELD_REQUIRED");
    }

    #[test]
    fn unknown_fn_is_error() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let spec = Map::from_iter([
            ("island_id".into(), json!("i")),
            ("entity".into(), json!("e")),
            ("fn".into(), json!("percentile")),
            ("field".into(), json!("v")),
        ]);
        let err = execute_spec(&storage, &spec, 1_766_200_000_000, 28_800).unwrap_err();
        assert_eq!(err.code, "UNKNOWN_AGGREGATE_FN");
    }

    #[test]
    fn unsupported_window_token_is_error() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let spec = Map::from_iter([
            ("island_id".into(), json!("i")),
            ("entity".into(), json!("e")),
            ("metric".into(), json!("count")),
            ("range".into(), json!("biannual")),
        ]);
        let err = execute_spec(&storage, &spec, 1_766_200_000_000, 28_800).unwrap_err();
        assert_eq!(err.code, "INVALID_WINDOW");
    }

    #[test]
    fn reversed_bounds_are_error() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let spec = Map::from_iter([
            ("island_id".into(), json!("i")),
            ("entity".into(), json!("e")),
            ("metric".into(), json!("count")),
            ("ts_min".into(), json!(200)),
            ("ts_max".into(), json!(100)),
        ]);
        let err = execute_spec(&storage, &spec, 1_766_200_000_000, 28_800).unwrap_err();
        assert_eq!(err.code, "INVALID_TS_BOUND");
    }

    #[test]
    fn windowless_spec_is_all_time_unbounded() {
        let w = resolve_spec_window(&Map::new(), 1_766_200_000_000, 28_800).unwrap();
        assert!(w.is_unbounded());
        assert_eq!(w.kind, WindowKind::All);
    }

    #[test]
    fn named_today_resolves_cn_bounds_and_intersects_bounds() {
        let mut spec = Map::new();
        spec.insert("range".into(), json!("today"));
        let w = resolve_spec_window(&spec, 1_766_200_000_000, 28_800).unwrap();
        assert_eq!(w.ts_min, Some(1_766_160_000_000));
        assert_eq!(w.ts_max, Some(1_766_246_399_999));

        spec.insert("ts_min".into(), json!(1_766_200_000_000_i64));
        let w2 = resolve_spec_window(&spec, 1_766_200_000_000, 28_800).unwrap();
        assert_eq!(w2.ts_min, Some(1_766_200_000_000)); // intersection max
        assert_eq!(w2.ts_max, Some(1_766_246_399_999));
    }

    #[test]
    fn epoch_bound_parsing_accepts_numbers_and_strings() {
        assert_eq!(
            as_epoch_ms(&json!(1_766_200_000_000_i64)),
            Some(1_766_200_000_000)
        );
        assert_eq!(
            as_epoch_ms(&json!("1766200000000")),
            Some(1_766_200_000_000)
        );
        assert_eq!(as_epoch_ms(&json!(1.0)), Some(1));
        assert_eq!(as_epoch_ms(&json!("not-a-time")), None);
    }
}
