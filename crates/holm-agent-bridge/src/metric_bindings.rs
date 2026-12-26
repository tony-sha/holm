//! Storage-backed resolution of declarative metric aggregate bindings.
//!
//! The captured G24 first-call dialect emits a metric node whose `value` is a
//! binding object instead of a rendered string:
//!
//! ```json
//! { "type": "stat", "label": "今日咖啡因",
//!   "value": { "aggregate": { "island_id": "caffeine_tracker",
//!     "entity": "entry", "fn": "sum", "field": "mg" } } }
//! ```
//!
//! The canonical [`holm_ir::MetricCard`] `value` is a display `String`, so the
//! binding must be lowered to a real number before strict parsing. This module
//! resolves every such binding against the **real local SQLite records** (the
//! same `list_records`/aggregate semantics as `aggregate_records`) so the
//! preview reflects actual source-island data rather than invented values.
//!
//! Scope is deliberately bounded to the documented `{aggregate: {...}}`
//! value-wrapper. A bare object carrying source fields is NOT rewritten, so a
//! structured data-source declaration cannot be mistaken for a scalar value.
//! Unresolvable bindings are reported, never replaced with a fabricated number.

use crate::aggregate_query::{self, AggregateOutcome};
use holm_storage::HolmStorage;
use serde::Serialize;
use serde_json::{Map, Value};

/// One binding that could not be resolved from the local store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnresolvedBinding {
    pub path: String,
    pub island_id: String,
    pub entity: String,
    pub metric: String,
    pub field: Option<String>,
    pub reason: String,
}

/// One binding resolved to a concrete display string (provenance for reports).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedBinding {
    pub path: String,
    pub island_id: String,
    pub entity: String,
    pub metric: String,
    pub field: Option<String>,
    pub value: String,
    /// Normalized window token actually applied (`all` when windowless).
    pub window: String,
    /// Effective inclusive epoch-ms lower bound after named+explicit merge.
    pub ts_min: Option<i64>,
    /// Effective inclusive epoch-ms upper bound.
    pub ts_max: Option<i64>,
    /// Rows matched by island/entity/window before field coercion.
    pub matched_rows: usize,
}

/// Outcome of walking an ops tree and lowering aggregate bindings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BindingReport {
    pub resolved: Vec<ResolvedBinding>,
    pub unresolved: Vec<UnresolvedBinding>,
}

impl BindingReport {
    pub fn is_clean(&self) -> bool {
        self.unresolved.is_empty()
    }
}

/// Render a computed aggregate for a metric-card display string.
///
/// Integral results render without a trailing `.0` (`205`); fractional results
/// are rounded to at most six decimals with trailing zeros trimmed to remove
/// floating-point noise (e.g. `28.5 + 6 + 45` stays `79.5`) while preserving
/// genuine precision.
pub fn format_metric_number(v: f64) -> String {
    if !v.is_finite() {
        return "—".to_string();
    }
    // An empty `f64::sum` can be negative zero on some toolchains; never show
    // a legitimate zero total as "-0".
    if v == 0.0 {
        return "0".to_string();
    }
    if (v.round() - v).abs() < 1e-9 {
        format!("{:.0}", v)
    } else {
        let rendered = format!("{:.6}", v);
        let trimmed = rendered.trim_end_matches('0').trim_end_matches('.');
        if trimmed.is_empty() || trimmed == "-" {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    }
}

/// Resolve every aggregate binding inside `root` (typically the `ops` array)
/// in place. Resolved holder objects are replaced by their display strings.
///
/// `now_ms`/`tz_offset_secs` are the fixed request clock and the user's
/// timezone; they drive the same calendar windows as `aggregate_records`.
pub fn resolve_aggregate_bindings(
    storage: &HolmStorage,
    root: &mut Value,
    now_ms: i64,
    tz_offset_secs: i32,
) -> BindingReport {
    // First lower the compact captured `source` grounding dialect into the
    // explicit `{value:{aggregate:{...}}}` wrapper the walk below resolves.
    canonicalize_source_nodes(root);
    let mut report = BindingReport::default();
    walk(root, "$", storage, now_ms, tz_offset_secs, &mut report);
    report
}

/// Metric/stat node types whose bare `source` data declaration is a compact
/// grounding dialect captured from the live model (G24 rep3). Only these leaf
/// metric shapes are canonicalized; a `source` object on a chart/list/other
/// data node is left untouched so a structured data-source declaration is not
/// mistaken for a scalar metric.
const SOURCE_METRIC_TYPES: &[&str] = &["stat", "stat_card", "metric", "metric_card"];

/// Lower the captured compact `source` grounding dialect into the explicit
/// `{value:{aggregate:{...}}}` wrapper that [`walk`] resolves.
///
/// Captured G24 rep3 shape:
/// `{"type":"stat","title":"今日咖啡因","unit":"mg",
///   "source":{"island_id":"caffeine_tracker","entity":"entry",
///            "metric":"sum","field":"mg","range":"today"}}`
///
/// becomes:
/// `{"type":"stat","label":"今日咖啡因","unit":"mg",
///   "value":{"aggregate":{"island_id":"caffeine_tracker","entity":"entry",
///                         "fn":"sum","field":"mg","range":"today"}}}`
///
/// The subsequent [`walk`] resolves the wrapper through
/// [`crate::aggregate_query::execute_spec`] against SQLite and the
/// normalization layer lowers the leaf `stat` to `metric_card`. A node that
/// already carries a `value` is left alone (an explicit value wins). The
/// `range` key is preserved verbatim and is then *enforced* by the shared
/// calendar/window core (today/this_week/...); an unknown filter key or an
/// unsupported window is reported as an unresolved binding rather than
/// silently ignored.
fn canonicalize_source_nodes(node: &mut Value) {
    match node {
        Value::Object(obj) => {
            let is_grounded_metric = {
                let raw_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
                let collapsed: String = raw_type
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
                SOURCE_METRIC_TYPES.contains(&collapsed.as_str())
                    && obj
                        .get("source")
                        .and_then(Value::as_object)
                        .is_some_and(|source| {
                            source.get("island_id").is_some() && source.get("entity").is_some()
                        })
            };
            if is_grounded_metric {
                if let Some(source) = obj
                    .get("source")
                    .cloned()
                    .and_then(|v| v.as_object().cloned())
                {
                    // `title` is the compact heading alias for MetricCard.label;
                    // an explicit label always wins.
                    if !obj.contains_key("label") {
                        if let Some(title) = obj.remove("title") {
                            obj.insert("label".to_string(), title);
                        }
                    }
                    // Ground via an aggregate wrapper unless an explicit value
                    // (string or binding) is already present.
                    if !obj.contains_key("value") {
                        let mut spec = source;
                        if !spec.contains_key("fn") {
                            if let Some(metric) = spec.remove("metric") {
                                spec.insert("fn".to_string(), metric);
                            }
                        }
                        let mut wrapper = Map::new();
                        wrapper.insert("aggregate".to_string(), Value::Object(spec));
                        obj.insert("value".to_string(), Value::Object(wrapper));
                        obj.remove("source");
                    }
                }
            }
            for child in obj.values_mut() {
                canonicalize_source_nodes(child);
            }
        }
        Value::Array(items) => {
            for child in items.iter_mut() {
                canonicalize_source_nodes(child);
            }
        }
        _ => {}
    }
}

fn walk(
    node: &mut Value,
    path: &str,
    storage: &HolmStorage,
    now_ms: i64,
    tz_offset_secs: i32,
    report: &mut BindingReport,
) {
    if let Some(spec) = detect_binding_spec(node) {
        // Best-effort identity fields for the unresolved report even when the
        // core rejects the spec before/while executing.
        let island_id = spec
            .get("island_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let entity = spec
            .get("entity")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let metric = spec
            .get("fn")
            .or_else(|| spec.get("metric"))
            .and_then(Value::as_str)
            .unwrap_or("sum")
            .to_string();
        let field = spec
            .get("field")
            .or_else(|| spec.get("value_field"))
            .and_then(Value::as_str)
            .map(str::to_string);
        match aggregate_query::execute_spec(storage, &spec, now_ms, tz_offset_secs) {
            Ok(outcome) => match scalar_for_card(&outcome) {
                Ok(number) => {
                    let value = format_metric_number(number);
                    *node = Value::String(value.clone());
                    report.resolved.push(ResolvedBinding {
                        path: path.to_string(),
                        island_id: outcome.island_id.clone(),
                        entity: outcome.entity.clone(),
                        metric: outcome.fn_name.clone(),
                        field: outcome.field.clone(),
                        value,
                        window: outcome.window.token.clone(),
                        ts_min: outcome.window.ts_min,
                        ts_max: outcome.window.ts_max,
                        matched_rows: outcome.matched_rows,
                    });
                }
                Err(reason) => report.unresolved.push(UnresolvedBinding {
                    path: path.to_string(),
                    island_id,
                    entity,
                    metric,
                    field,
                    reason,
                }),
            },
            Err(err) => report.unresolved.push(UnresolvedBinding {
                path: path.to_string(),
                island_id,
                entity,
                metric,
                field,
                reason: err.to_string(),
            }),
        }
        // A binding holder is replaced (or left untouched on failure); never
        // descend into the spec object itself.
        return;
    }
    match node {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                walk(
                    child,
                    &format!("{path}.{key}"),
                    storage,
                    now_ms,
                    tz_offset_secs,
                    report,
                );
            }
        }
        Value::Array(items) => {
            for (idx, child) in items.iter_mut().enumerate() {
                walk(
                    child,
                    &format!("{path}[{idx}]"),
                    storage,
                    now_ms,
                    tz_offset_secs,
                    report,
                );
            }
        }
        _ => {}
    }
}

/// Convert a shared-core outcome into the scalar number a metric card shows.
///
/// `sum`/`count` always yield a number (`sum` over an empty valid field is
/// legitimately `0`); `avg`/`max`/`min` with no numeric values are unresolved
/// rather than rendered as a fabricated zero; `latest` is a record, not a
/// scalar card value.
fn scalar_for_card(outcome: &AggregateOutcome) -> Result<f64, String> {
    match outcome.fn_name.as_str() {
        "latest" => Err("latest aggregate returns a record, not a scalar metric card".to_string()),
        _ => outcome.number.ok_or_else(|| {
            format!(
                "[EMPTY_AGGREGATE] {} over field {:?} matched {} row(s) but found no numeric \
                 values in window {} [ts_min={}, ts_max={}]",
                outcome.fn_name,
                outcome.field,
                outcome.matched_rows,
                outcome.window.token,
                outcome
                    .window
                    .ts_min
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| "unbounded".to_string()),
                outcome
                    .window
                    .ts_max
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| "unbounded".to_string()),
            )
        }),
    }
}

/// Return the aggregate spec map when `node` is an explicit binding holder of
/// the form `{"aggregate": {...spec...}}`.
fn detect_binding_spec(node: &Value) -> Option<Map<String, Value>> {
    let obj = node.as_object()?;
    if let Some(spec) = obj.get("aggregate").and_then(Value::as_object) {
        return Some(spec.clone());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formats_integers_and_trims_float_noise() {
        assert_eq!(format_metric_number(205.0), "205");
        assert_eq!(format_metric_number(79.5), "79.5");
        assert_eq!(format_metric_number(38.780_487_804_878_05), "38.780488");
        assert_eq!(format_metric_number(0.0), "0");
        assert_eq!(format_metric_number(-1.0), "-1");
    }

    #[test]
    fn detects_only_explicit_wrapper() {
        let wrapped =
            json!({"aggregate": {"island_id": "i", "entity": "e", "fn": "sum", "field": "v"}});
        assert!(detect_binding_spec(&wrapped).is_some());
        // A bare source-spec object is not rewritten (avoids touching a
        // structured data-source declaration).
        let bare = json!({"island_id": "i", "entity": "e", "metric": "count"});
        assert!(detect_binding_spec(&bare).is_none());
        // A plain metric card must not be mistaken for a spec.
        let card = json!({"type": "metric_card", "label": "x", "value": "205"});
        assert!(detect_binding_spec(&card).is_none());
    }

    #[test]
    fn canonicalizes_captured_stat_source_to_aggregate_wrapper() {
        let mut node = json!({
            "id": "stat_caffeine", "type": "stat", "title": "今日咖啡因", "unit": "mg",
            "source": {"island_id": "caffeine_tracker", "entity": "entry",
                       "metric": "sum", "field": "mg", "range": "today"}
        });
        canonicalize_source_nodes(&mut node);
        assert_eq!(node["type"], "stat");
        assert_eq!(node["label"], "今日咖啡因");
        assert!(node.get("title").is_none(), "title is promoted to label");
        assert!(node.get("source").is_none(), "source is lowered into value");
        let agg = &node["value"]["aggregate"];
        assert_eq!(agg["island_id"], "caffeine_tracker");
        assert_eq!(agg["entity"], "entry");
        assert_eq!(agg["fn"], "sum", "metric alias maps to fn");
        assert!(agg.get("metric").is_none());
        assert_eq!(agg["field"], "mg");
        assert_eq!(agg["range"], "today", "intent key preserved");
    }

    #[test]
    fn canonicalize_keeps_explicit_label_and_value_wins() {
        let mut node = json!({
            "type": "stat", "label": "显式标签", "title": "标题被忽略",
            "value": "12",
            "source": {"island_id": "i", "entity": "e", "metric": "count"}
        });
        canonicalize_source_nodes(&mut node);
        assert_eq!(node["label"], "显式标签");
        assert_eq!(node["title"], "标题被忽略");
        assert_eq!(
            node["value"], "12",
            "explicit value must not be overwritten"
        );
        // Source is retained when an explicit value is present.
        assert!(node["source"].is_object());
    }

    #[test]
    fn canonicalize_skips_source_on_non_metric_data_nodes() {
        // A chart/list data-source declaration must not be rewritten.
        let mut chart = json!({
            "type": "chart", "title": "趋势",
            "source": {"island_id": "i", "entity": "e", "metric": "sum"}
        });
        canonicalize_source_nodes(&mut chart);
        assert!(chart["source"].is_object());
        assert!(chart.get("value").is_none());
        assert_eq!(chart["title"], "趋势");

        // Missing island_id/entity is not a grounded source.
        let mut incomplete = json!({
            "type": "stat", "title": "x", "source": {"metric": "sum", "field": "mg"}
        });
        canonicalize_source_nodes(&mut incomplete);
        assert!(incomplete["source"].is_object());
        assert!(incomplete.get("value").is_none());
    }

    #[test]
    fn canonicalize_is_recursive_through_containers() {
        let mut root = json!({
            "type": "section", "children": [
                {"type": "stat_group", "children": [
                    {"type": "stat", "title": "A",
                     "source": {"island_id": "i", "entity": "e", "metric": "count"}}
                ]}
            ]
        });
        canonicalize_source_nodes(&mut root);
        let leaf = &root["children"][0]["children"][0];
        assert_eq!(leaf["label"], "A");
        assert_eq!(leaf["value"]["aggregate"]["fn"], "count");
    }
}
