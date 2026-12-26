//! Pure-local, zero-network SQLite aggregation QA engine for Holm's Talk "Ask" mode.
//!
//! Responsibilities:
//! 1. Parse natural-language Chinese/English questions into a restricted [`LocalQaQuery`] AST.
//! 2. Compute deterministic aggregates (`Sum`, `Avg`, `Count`, `Max`, `Min`, `Latest`, `TopGroup`)
//!    over active local records inside `HolmStorage` with zero writes and zero network IO.
//! 3. Return human-readable bilingual [`LocalQaAnswer`] values with zero raw field names and no NaN.
//! 4. Build strictly sanitized [`LocalQaPolishPayload`] values for optional user-triggered AI
//!    polishing (stripping notes, record bodies, attachment IDs, and `_id`).

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, TimeZone};
use holm_ir::{EntitySpec, FieldType, HolmValue, IslandIr};
use holm_storage::{HolmStorage, RecordFilter};
use serde::{Deserialize, Serialize};

use crate::error::RuntimeError;
use crate::quick_capture::build_default_field_labels_bilingual;
use crate::value::json_to_holm;

/// Maximum records scanned per entity during a local QA query.
pub const MAX_QA_SCAN_RECORDS: usize = 5_000;

/// Maximum rows returned in `LocalQaAnswer::breakdown`.
pub const MAX_QA_BREAKDOWN_ITEMS: usize = 5;

/// Maximum length of a sanitized breakdown label or unit string.
const MAX_SAFE_LABEL_CHARS: usize = 24;

/// Maximum `LastNDays` window span enforced by §1.2.
pub const MAX_LAST_N_DAYS: u16 = 366;

/// Supported local aggregation metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QaMetric {
    Sum,
    Avg,
    Count,
    Max,
    Min,
    Latest,
    TopGroup,
}

impl QaMetric {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Avg => "avg",
            Self::Count => "count",
            Self::Max => "max",
            Self::Min => "min",
            Self::Latest => "latest",
            Self::TopGroup => "top_group",
        }
    }

    #[must_use]
    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::Sum => "合计",
            Self::Avg => "平均",
            Self::Count => "次数",
            Self::Max => "最高",
            Self::Min => "最低",
            Self::Latest => "最近",
            Self::TopGroup => "排行",
        }
    }

    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Sum => "Total",
            Self::Avg => "Average",
            Self::Count => "Count",
            Self::Max => "Highest",
            Self::Min => "Lowest",
            Self::Latest => "Latest",
            Self::TopGroup => "Top",
        }
    }
}

/// Supported local time windows (§1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QaTimeWindow {
    Today,
    Yesterday,
    LastNDays(u16),
    ThisWeek,
    ThisMonth,
    LastMonth,
    ThisYear,
    AllTime,
}

impl QaTimeWindow {
    #[must_use]
    pub fn label_zh(self) -> String {
        match self {
            Self::Today => "今天".to_string(),
            Self::Yesterday => "昨天".to_string(),
            Self::LastNDays(n) => format!("近 {n} 天"),
            Self::ThisWeek => "本周".to_string(),
            Self::ThisMonth => "本月".to_string(),
            Self::LastMonth => "上个月".to_string(),
            Self::ThisYear => "今年".to_string(),
            Self::AllTime => "全部时间".to_string(),
        }
    }

    #[must_use]
    pub fn label_en(self) -> String {
        match self {
            Self::Today => "Today".to_string(),
            Self::Yesterday => "Yesterday".to_string(),
            Self::LastNDays(n) => format!("Last {n} days"),
            Self::ThisWeek => "This week".to_string(),
            Self::ThisMonth => "This month".to_string(),
            Self::LastMonth => "Last month".to_string(),
            Self::ThisYear => "This year".to_string(),
            Self::AllTime => "All time".to_string(),
        }
    }
}

/// Restricted, deterministic local query AST.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalQaQuery {
    pub metric: QaMetric,
    pub time_window: QaTimeWindow,
    pub filter_terms: Vec<String>,
    pub target_entity: Option<String>,
    pub target_numeric_field: Option<String>,
    pub target_group_field: Option<String>,
}

/// One aggregated breakdown row returned inside [`LocalQaAnswer`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QaBreakdownItem {
    pub label: String,
    pub value: f64,
    pub count: u32,
}

/// Human-readable local QA answer with zero raw field names and zero NaN values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalQaAnswer {
    pub headline_zh: String,
    pub headline_en: String,
    pub primary_value: Option<f64>,
    pub unit: Option<String>,
    pub matched_count: u32,
    pub time_window_label: String,
    pub breakdown: Vec<QaBreakdownItem>,
    pub source_query_summary: String,
}

/// Strictly sanitized aggregate payload permitted to leave device when the user explicitly
/// clicks "润色回答" / "Polish Answer". Contains zero raw notes, record bodies, `_id`, or
/// 64-hex attachment IDs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalQaPolishPayload {
    pub metric_summary: String,
    pub time_window_label: String,
    pub matched_count: u32,
    pub primary_value: Option<f64>,
    pub unit: Option<String>,
    pub breakdown: Vec<QaBreakdownItem>,
    pub locale: String,
}

/// Converts a [`LocalQaAnswer`] into a strictly sanitized payload safe for optional LLM polishing.
#[must_use]
pub fn build_sanitized_polish_payload(
    answer: &LocalQaAnswer,
    locale: &str,
) -> LocalQaPolishPayload {
    let safe_primary = answer.primary_value.filter(|v| v.is_finite());
    let safe_unit = answer
        .unit
        .as_deref()
        .map(sanitize_public_label)
        .filter(|s| !s.is_empty());
    let safe_breakdown = answer
        .breakdown
        .iter()
        .take(MAX_QA_BREAKDOWN_ITEMS)
        .filter_map(|item| {
            let label = sanitize_public_label(&item.label);
            if label.is_empty() || !item.value.is_finite() {
                return None;
            }
            Some(QaBreakdownItem {
                label,
                value: item.value,
                count: item.count,
            })
        })
        .collect();
    LocalQaPolishPayload {
        metric_summary: sanitize_public_label(&answer.source_query_summary),
        time_window_label: sanitize_public_label(&answer.time_window_label),
        matched_count: answer.matched_count,
        primary_value: safe_primary,
        unit: safe_unit,
        breakdown: safe_breakdown,
        locale: if locale.starts_with("en") {
            "en".to_string()
        } else {
            "zh-Hans".to_string()
        },
    }
}

/// Parses a natural-language question into a restricted [`LocalQaQuery`] guided by `ir`.
#[must_use]
pub fn parse_local_qa_query(raw_question: &str, ir: &IslandIr) -> LocalQaQuery {
    let trimmed = raw_question.trim();
    let lower = trimmed.to_lowercase();
    let (time_window, matched_window_phrase) = parse_time_window(trimmed, &lower);
    let mut metric = parse_metric(trimmed, &lower);
    let target_entity = pick_target_entity(trimmed, &lower, ir);

    let (target_numeric_field, target_group_field, enum_filters) = target_entity
        .as_deref()
        .and_then(|e| ir.schema.entities.get(e))
        .map(|spec| {
            let num_field = pick_numeric_field(trimmed, &lower, spec);
            let grp_field = pick_group_field(spec);
            let enums = match_enum_values(trimmed, &lower, spec);
            (num_field, grp_field, enums)
        })
        .unwrap_or((None, None, Vec::new()));

    if target_numeric_field.is_none()
        && matches!(
            metric,
            QaMetric::Sum | QaMetric::Avg | QaMetric::Max | QaMetric::Min
        )
    {
        metric = QaMetric::Count;
    }

    let filter_terms = extract_filter_terms(
        trimmed,
        matched_window_phrase.as_deref(),
        &enum_filters,
        target_entity
            .as_deref()
            .and_then(|e| ir.schema.entities.get(e)),
    );

    LocalQaQuery {
        metric,
        time_window,
        filter_terms,
        target_entity,
        target_numeric_field,
        target_group_field,
    }
}

/// Answers a local natural-language question strictly from SQLite without mutating any table.
pub fn answer_local_data_question(
    ir: &IslandIr,
    storage: &HolmStorage,
    island_id: &str,
    raw_question: &str,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<LocalQaAnswer, RuntimeError> {
    let trimmed = raw_question.trim();
    if trimmed.is_empty() || ir.schema.entities.is_empty() {
        return Ok(empty_answer(QaTimeWindow::AllTime, QaMetric::Count, &[]));
    }

    let mut query = parse_local_qa_query(trimmed, ir);
    let offset = FixedOffset::east_opt(tz_offset_secs)
        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC offset valid"));
    let (start_ms, end_ms) = time_window_bounds_ms(query.time_window, now_ms, offset);

    // If the question didn't clearly specify an entity and the island has multiple entities,
    // pick the first entity with matching records; otherwise fall back to the parsed target.
    let entity_candidates = candidate_entities_order(query.target_entity.as_deref(), ir);
    let mut chosen: Option<(String, Vec<MatchedRow>)> = None;

    for entity_name in &entity_candidates {
        let Some(spec) = ir.schema.entities.get(entity_name) else {
            continue;
        };
        let rows = scan_matching_rows(
            storage,
            island_id,
            entity_name,
            spec,
            start_ms,
            end_ms,
            &query.filter_terms,
        )?;
        if !rows.is_empty() {
            chosen = Some((entity_name.clone(), rows));
            break;
        }
        if chosen.is_none() {
            chosen = Some((entity_name.clone(), rows));
        }
    }

    let Some((entity_name, rows)) = chosen else {
        return Ok(empty_answer(
            query.time_window,
            query.metric,
            &query.filter_terms,
        ));
    };
    let Some(spec) = ir.schema.entities.get(&entity_name) else {
        return Ok(empty_answer(
            query.time_window,
            query.metric,
            &query.filter_terms,
        ));
    };

    if query.target_entity.as_deref() != Some(entity_name.as_str()) {
        query.target_numeric_field = pick_numeric_field(trimmed, &trimmed.to_lowercase(), spec);
        query.target_group_field = pick_group_field(spec);
        query.target_entity = Some(entity_name.clone());
        if query.target_numeric_field.is_none()
            && matches!(
                query.metric,
                QaMetric::Sum | QaMetric::Avg | QaMetric::Max | QaMetric::Min
            )
        {
            query.metric = QaMetric::Count;
        }
    }

    let matched_count = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    if rows.is_empty() {
        return Ok(empty_answer(
            query.time_window,
            query.metric,
            &query.filter_terms,
        ));
    }

    let num_field = query.target_numeric_field.as_deref();
    let unit = num_field.and_then(|f| infer_unit_label(f, trimmed));
    let (zh_labels, en_labels) = build_default_field_labels_bilingual(spec, &BTreeMap::new());
    let metric_field_zh = num_field
        .and_then(|f| zh_labels.get(f))
        .map(String::as_str)
        .unwrap_or("数值");
    let metric_field_en = num_field
        .and_then(|f| en_labels.get(f))
        .map(String::as_str)
        .unwrap_or("value");

    let numeric_values: Vec<(f64, i64)> = num_field
        .map(|field| {
            rows.iter()
                .filter_map(|r| extract_finite_number(r.fields.get(field)).map(|v| (v, r.ts_ms)))
                .collect()
        })
        .unwrap_or_default();

    let effective_metric = if numeric_values.is_empty()
        && matches!(
            query.metric,
            QaMetric::Sum | QaMetric::Avg | QaMetric::Max | QaMetric::Min
        ) {
        QaMetric::Count
    } else {
        query.metric
    };

    let breakdown = build_breakdown(
        &rows,
        query.target_group_field.as_deref(),
        num_field,
        effective_metric,
    );

    let (primary_value, out_unit, headline_zh, headline_en) = compute_headline(
        effective_metric,
        query.time_window,
        &query.filter_terms,
        matched_count,
        &numeric_values,
        unit.as_deref(),
        &breakdown,
        metric_field_zh,
        metric_field_en,
    );

    let filter_note = if query.filter_terms.is_empty() {
        String::new()
    } else {
        format!(" · {}", query.filter_terms.join("/"))
    };
    let source_query_summary = format!(
        "{} · {}{}",
        effective_metric.label_zh(),
        query.time_window.label_zh(),
        filter_note
    );

    Ok(LocalQaAnswer {
        headline_zh,
        headline_en,
        primary_value: primary_value.filter(|v| v.is_finite()),
        unit: out_unit,
        matched_count,
        time_window_label: query.time_window.label_zh(),
        breakdown,
        source_query_summary,
    })
}

struct MatchedRow {
    ts_ms: i64,
    fields: BTreeMap<String, HolmValue>,
}

fn scan_matching_rows(
    storage: &HolmStorage,
    island_id: &str,
    entity_name: &str,
    spec: &EntitySpec,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    filter_terms: &[String],
) -> Result<Vec<MatchedRow>, RuntimeError> {
    let filter = RecordFilter {
        include_deleted: false,
        limit: Some(MAX_QA_SCAN_RECORDS),
        ..RecordFilter::default()
    };
    let raw_rows = storage.list_records(island_id, entity_name, Some(&filter))?;
    let ts_field = pick_timestamp_field(spec);
    let mut matched = Vec::new();

    for row in raw_rows {
        let mut fields = BTreeMap::new();
        for (k, v) in &row.payload {
            let hint = spec.fields.get(k).map(|f| f.field_type);
            if let Ok(hv) = json_to_holm(v, entity_name, k, hint) {
                fields.insert(k.clone(), hv);
            }
        }
        let ts_ms = ts_field
            .as_deref()
            .and_then(|f| match fields.get(f) {
                Some(HolmValue::TimestampMs(ms)) => Some(*ms),
                Some(HolmValue::Int(ms)) if *ms > 100_000_000_000 => Some(*ms),
                _ => None,
            })
            .unwrap_or(row.created_at);

        if let Some(s) = start_ms {
            if ts_ms < s {
                continue;
            }
        }
        if let Some(e) = end_ms {
            if ts_ms > e {
                continue;
            }
        }
        if !matches_filter_terms(&fields, spec, filter_terms) {
            continue;
        }
        matched.push(MatchedRow { ts_ms, fields });
    }
    Ok(matched)
}

fn matches_filter_terms(
    fields: &BTreeMap<String, HolmValue>,
    spec: &EntitySpec,
    terms: &[String],
) -> bool {
    if terms.is_empty() {
        return true;
    }
    let mut haystack = String::new();
    for (k, v) in fields {
        if spec
            .fields
            .get(k)
            .is_some_and(|f| f.deprecated_at.is_some())
        {
            continue;
        }
        if is_media_or_id_field(k) {
            continue;
        }
        if let HolmValue::Text(s) = v {
            if !haystack.is_empty() {
                haystack.push(' ');
            }
            haystack.push_str(&s.to_lowercase());
        }
    }
    terms.iter().all(|term| {
        let t = term.to_lowercase();
        !t.is_empty() && haystack.contains(&t)
    })
}

fn build_breakdown(
    rows: &[MatchedRow],
    group_field: Option<&str>,
    num_field: Option<&str>,
    metric: QaMetric,
) -> Vec<QaBreakdownItem> {
    let Some(group_key) = group_field else {
        return Vec::new();
    };
    let mut buckets: BTreeMap<String, (f64, u32)> = BTreeMap::new();
    for row in rows {
        let raw_label = match row.fields.get(group_key) {
            Some(HolmValue::Text(s)) => s.trim(),
            _ => continue,
        };
        let label = sanitize_public_label(raw_label);
        if label.is_empty() {
            continue;
        }
        let val = num_field
            .and_then(|f| extract_finite_number(row.fields.get(f)))
            .unwrap_or(1.0);
        let entry = buckets.entry(label).or_insert((0.0, 0));
        entry.0 += val;
        entry.1 = entry.1.saturating_add(1);
    }
    let mut items: Vec<QaBreakdownItem> = buckets
        .into_iter()
        .map(|(label, (sum, count))| {
            let value = match metric {
                QaMetric::Avg if count > 0 => sum / f64::from(count),
                QaMetric::Count => f64::from(count),
                _ => sum,
            };
            QaBreakdownItem {
                label,
                value: round_clean(value),
                count,
            }
        })
        .filter(|item| item.value.is_finite())
        .collect();

    items.sort_by(|a, b| {
        b.value
            .partial_cmp(&a.value)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.label.cmp(&b.label))
    });
    items.truncate(MAX_QA_BREAKDOWN_ITEMS);
    items
}

#[allow(clippy::too_many_arguments)]
fn compute_headline(
    metric: QaMetric,
    window: QaTimeWindow,
    filter_terms: &[String],
    matched_count: u32,
    numeric_values: &[(f64, i64)],
    unit: Option<&str>,
    breakdown: &[QaBreakdownItem],
    metric_field_zh: &str,
    metric_field_en: &str,
) -> (Option<f64>, Option<String>, String, String) {
    let win_zh = window.label_zh();
    let win_en = window.label_en();
    let topic_zh = if filter_terms.is_empty() {
        String::new()
    } else {
        format!("「{}」", filter_terms.join(" "))
    };
    let topic_en = if filter_terms.is_empty() {
        String::new()
    } else {
        format!(" for \"{}\"", filter_terms.join(" "))
    };
    let unit_str = unit.unwrap_or("");
    let unit_suffix_zh = if unit_str.is_empty() {
        String::new()
    } else {
        format!(" {unit_str}")
    };
    let unit_suffix_en = if unit_str.is_empty() {
        String::new()
    } else {
        format!(" {unit_str}")
    };

    match metric {
        QaMetric::Count => {
            let val = f64::from(matched_count);
            (
                Some(val),
                Some("次".to_string()),
                format!("{win_zh}{topic_zh}共有 {matched_count} 条记录"),
                format!("{matched_count} record(s){topic_en} · {win_en}"),
            )
        }
        QaMetric::Sum => {
            let sum: f64 = numeric_values.iter().map(|(v, _)| *v).sum();
            let clean = round_clean(sum);
            let num_s = format_clean_number(clean);
            (
                Some(clean),
                unit.map(ToOwned::to_owned),
                format!("{win_zh}{topic_zh}共 {matched_count} 笔，合计 {num_s}{unit_suffix_zh}"),
                format!(
                    "{win_en}{topic_en}: {num_s}{unit_suffix_en} total across {matched_count} record(s)"
                ),
            )
        }
        QaMetric::Avg => {
            let count = numeric_values.len();
            if count == 0 {
                return (
                    Some(f64::from(matched_count)),
                    Some("次".to_string()),
                    format!("{win_zh}{topic_zh}共有 {matched_count} 条记录"),
                    format!("{matched_count} record(s){topic_en} · {win_en}"),
                );
            }
            let sum: f64 = numeric_values.iter().map(|(v, _)| *v).sum();
            let clean = round_clean(sum / count as f64);
            let num_s = format_clean_number(clean);
            (
                Some(clean),
                unit.map(ToOwned::to_owned),
                format!(
                    "{win_zh}{topic_zh}{metric_field_zh}平均 {num_s}{unit_suffix_zh}（共 {count} 笔）"
                ),
                format!(
                    "{win_en}{topic_en}: average {metric_field_en} {num_s}{unit_suffix_en} ({count} record(s))"
                ),
            )
        }
        QaMetric::Max => {
            let max_val = numeric_values
                .iter()
                .map(|(v, _)| *v)
                .fold(f64::NEG_INFINITY, f64::max);
            let clean = round_clean(max_val);
            let num_s = format_clean_number(clean);
            (
                Some(clean),
                unit.map(ToOwned::to_owned),
                format!("{win_zh}{topic_zh}单次最高 {num_s}{unit_suffix_zh}"),
                format!(
                    "{win_en}{topic_en}: highest {metric_field_en} was {num_s}{unit_suffix_en}"
                ),
            )
        }
        QaMetric::Min => {
            let min_val = numeric_values
                .iter()
                .map(|(v, _)| *v)
                .fold(f64::INFINITY, f64::min);
            let clean = round_clean(min_val);
            let num_s = format_clean_number(clean);
            (
                Some(clean),
                unit.map(ToOwned::to_owned),
                format!("{win_zh}{topic_zh}单次最低 {num_s}{unit_suffix_zh}"),
                format!("{win_en}{topic_en}: lowest {metric_field_en} was {num_s}{unit_suffix_en}"),
            )
        }
        QaMetric::Latest => {
            if let Some((latest_val, _)) = numeric_values.iter().max_by_key(|(_, ts)| *ts) {
                let clean = round_clean(*latest_val);
                let num_s = format_clean_number(clean);
                (
                    Some(clean),
                    unit.map(ToOwned::to_owned),
                    format!(
                        "{win_zh}{topic_zh}最近一次为 {num_s}{unit_suffix_zh}（共 {matched_count} 条）"
                    ),
                    format!(
                        "{win_en}{topic_en}: latest was {num_s}{unit_suffix_en} ({matched_count} record(s))"
                    ),
                )
            } else {
                (
                    Some(f64::from(matched_count)),
                    Some("次".to_string()),
                    format!("{win_zh}{topic_zh}最近有 {matched_count} 条记录"),
                    format!("{win_en}{topic_en}: {matched_count} recent record(s)"),
                )
            }
        }
        QaMetric::TopGroup => {
            if let Some(top) = breakdown.first() {
                let num_s = format_clean_number(top.value);
                (
                    Some(top.value),
                    unit.map(ToOwned::to_owned),
                    format!(
                        "{win_zh}{topic_zh}最多的是「{}」：{num_s}{unit_suffix_zh}（{} 笔）",
                        top.label, top.count
                    ),
                    format!(
                        "{win_en}{topic_en}: top is \"{}\" with {num_s}{unit_suffix_en} ({} record(s))",
                        top.label, top.count
                    ),
                )
            } else {
                let val = f64::from(matched_count);
                (
                    Some(val),
                    Some("次".to_string()),
                    format!("{win_zh}{topic_zh}共有 {matched_count} 条记录"),
                    format!("{matched_count} record(s){topic_en} · {win_en}"),
                )
            }
        }
    }
}

fn empty_answer(window: QaTimeWindow, metric: QaMetric, filter_terms: &[String]) -> LocalQaAnswer {
    let win_zh = window.label_zh();
    let win_en = window.label_en();
    let (headline_zh, headline_en) = if filter_terms.is_empty() {
        (
            format!("{win_zh}还没有找到相关记录"),
            format!("No matching records found for {win_en}"),
        )
    } else {
        let joined = filter_terms.join(" ");
        (
            format!("{win_zh}还没有找到「{joined}」的相关记录"),
            format!("No matching records found for \"{joined}\" in {win_en}"),
        )
    };
    LocalQaAnswer {
        headline_zh,
        headline_en,
        primary_value: None,
        unit: None,
        matched_count: 0,
        time_window_label: win_zh.clone(),
        breakdown: Vec::new(),
        source_query_summary: format!("{} · {win_zh}", metric.label_zh()),
    }
}

fn parse_time_window(raw: &str, lower: &str) -> (QaTimeWindow, Option<String>) {
    if let Some((n, phrase)) = parse_last_n_days(raw, lower) {
        return (QaTimeWindow::LastNDays(n), Some(phrase));
    }
    const MAP: &[(&str, QaTimeWindow)] = &[
        ("上个月", QaTimeWindow::LastMonth),
        ("上月", QaTimeWindow::LastMonth),
        ("last month", QaTimeWindow::LastMonth),
        ("这个月", QaTimeWindow::ThisMonth),
        ("本月", QaTimeWindow::ThisMonth),
        ("这月", QaTimeWindow::ThisMonth),
        ("今月", QaTimeWindow::ThisMonth),
        ("this month", QaTimeWindow::ThisMonth),
        ("昨天", QaTimeWindow::Yesterday),
        ("昨日", QaTimeWindow::Yesterday),
        ("yesterday", QaTimeWindow::Yesterday),
        ("今天", QaTimeWindow::Today),
        ("今日", QaTimeWindow::Today),
        ("today", QaTimeWindow::Today),
        ("本周", QaTimeWindow::ThisWeek),
        ("这周", QaTimeWindow::ThisWeek),
        ("这星期", QaTimeWindow::ThisWeek),
        ("this week", QaTimeWindow::ThisWeek),
        ("上周", QaTimeWindow::LastNDays(7)),
        ("last week", QaTimeWindow::LastNDays(7)),
        ("今年", QaTimeWindow::ThisYear),
        ("本年", QaTimeWindow::ThisYear),
        ("this year", QaTimeWindow::ThisYear),
        ("全部时间", QaTimeWindow::AllTime),
        ("all time", QaTimeWindow::AllTime),
    ];
    for (kw, tw) in MAP {
        if kw.is_ascii() {
            if lower.contains(kw) {
                return (*tw, Some((*kw).to_string()));
            }
        } else if raw.contains(kw) {
            return (*tw, Some((*kw).to_string()));
        }
    }
    (QaTimeWindow::AllTime, None)
}

fn parse_last_n_days(raw: &str, lower: &str) -> Option<(u16, String)> {
    // Chinese patterns: 近7天 / 最近30天 / 过去7天 / 近一周
    for prefix in ["最近", "过去", "近", "这"] {
        if let Some(pos) = raw.find(prefix) {
            let after = &raw[pos + prefix.len()..];
            if let Some(rest) = after.strip_prefix("一周") {
                let _ = rest;
                return Some((7, format!("{prefix}一周")));
            }
            if let Some(rest) = after.strip_prefix("一个月") {
                let _ = rest;
                return Some((30, format!("{prefix}一个月")));
            }
            if let Some(day_pos) = after.find('天') {
                let num_part = after[..day_pos].trim();
                if let Some(n) = parse_pos_u16(num_part) {
                    return Some((n.clamp(1, MAX_LAST_N_DAYS), format!("{prefix}{num_part}天")));
                }
            }
        }
    }
    // English patterns: last N days / past N days
    for prefix in ["last ", "past "] {
        if let Some(pos) = lower.find(prefix) {
            let after = &lower[pos + prefix.len()..];
            if let Some(day_pos) = after.find("day") {
                let num_part = after[..day_pos].trim();
                if let Ok(n) = num_part.parse::<u16>() {
                    if n > 0 {
                        let end = if after[day_pos..].starts_with("days") {
                            day_pos + 4
                        } else {
                            day_pos + 3
                        };
                        return Some((
                            n.clamp(1, MAX_LAST_N_DAYS),
                            format!("{prefix}{}", &after[..end]),
                        ));
                    }
                }
            }
        }
    }
    None
}

fn parse_pos_u16(s: &str) -> Option<u16> {
    if let Ok(n) = s.parse::<u16>() {
        return (n > 0).then_some(n);
    }
    match s {
        "一" => Some(1),
        "二" | "两" => Some(2),
        "三" => Some(3),
        "四" => Some(4),
        "五" => Some(5),
        "六" => Some(6),
        "七" => Some(7),
        "十" => Some(10),
        "十四" => Some(14),
        "三十" => Some(30),
        "九十" => Some(90),
        _ => None,
    }
}

fn parse_metric(raw: &str, lower: &str) -> QaMetric {
    if raw.contains("平均")
        || raw.contains("均值")
        || raw.contains("均价")
        || lower.contains("average")
        || contains_ascii_word(lower, "avg")
    {
        return QaMetric::Avg;
    }
    if raw.contains("最高")
        || raw.contains("最大")
        || raw.contains("最贵")
        || raw.contains("峰值")
        || contains_ascii_word(lower, "max")
        || lower.contains("highest")
        || lower.contains("largest")
    {
        return QaMetric::Max;
    }
    if raw.contains("最低")
        || raw.contains("最小")
        || raw.contains("最便宜")
        || contains_ascii_word(lower, "min")
        || lower.contains("lowest")
        || lower.contains("smallest")
    {
        return QaMetric::Min;
    }
    if raw.contains("排行")
        || raw.contains("排名")
        || raw.contains("最多的是")
        || raw.contains("哪类")
        || raw.contains("哪个分类")
        || raw.contains("占比")
        || raw.contains("分布")
        || lower.contains("breakdown")
        || contains_ascii_word(lower, "top")
    {
        return QaMetric::TopGroup;
    }
    if raw.contains("最近一次")
        || raw.contains("上次")
        || raw.contains("最新")
        || lower.contains("latest")
        || lower.contains("most recent")
    {
        return QaMetric::Latest;
    }
    if raw.contains("几次")
        || raw.contains("几笔")
        || raw.contains("几条")
        || raw.contains("几个")
        || raw.contains("多少次")
        || raw.contains("多少笔")
        || raw.contains("多少条")
        || raw.contains("多少个")
        || raw.contains("次数")
        || raw.contains("笔数")
        || raw.contains("数量")
        || lower.contains("how many")
        || contains_ascii_word(lower, "count")
    {
        return QaMetric::Count;
    }
    if raw.contains("多少")
        || raw.contains("总计")
        || raw.contains("总共")
        || raw.contains("一共")
        || raw.contains("合计")
        || raw.contains("汇总")
        || raw.contains("花了")
        || lower.contains("how much")
        || contains_ascii_word(lower, "sum")
        || contains_ascii_word(lower, "total")
    {
        return QaMetric::Sum;
    }
    QaMetric::Sum
}

fn time_window_bounds_ms(
    window: QaTimeWindow,
    now_ms: i64,
    offset: FixedOffset,
) -> (Option<i64>, Option<i64>) {
    let Some(now_dt) = DateTime::from_timestamp_millis(now_ms).map(|dt| dt.with_timezone(&offset))
    else {
        return (None, None);
    };
    let today = now_dt.date_naive();
    let day_start = |d: NaiveDate| -> Option<i64> {
        let naive = d.and_hms_opt(0, 0, 0)?;
        offset
            .from_local_datetime(&naive)
            .single()
            .map(|dt| dt.timestamp_millis())
    };
    let day_end = |d: NaiveDate| -> Option<i64> {
        let naive = d.and_hms_milli_opt(23, 59, 59, 999)?;
        offset
            .from_local_datetime(&naive)
            .single()
            .map(|dt| dt.timestamp_millis())
    };

    match window {
        QaTimeWindow::Today => (day_start(today), day_end(today)),
        QaTimeWindow::Yesterday => {
            let y = today - Duration::days(1);
            (day_start(y), day_end(y))
        }
        QaTimeWindow::LastNDays(n) => {
            let days = i64::from(n.clamp(1, MAX_LAST_N_DAYS).saturating_sub(1));
            let start_day = today - Duration::days(days);
            (day_start(start_day), day_end(today))
        }
        QaTimeWindow::ThisWeek => {
            let offset_days = i64::from(today.weekday().num_days_from_monday());
            let monday = today - Duration::days(offset_days);
            (day_start(monday), day_end(today))
        }
        QaTimeWindow::ThisMonth => {
            let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1);
            (first.and_then(day_start), day_end(today))
        }
        QaTimeWindow::LastMonth => {
            let (year, month) = if today.month() == 1 {
                (today.year() - 1, 12)
            } else {
                (today.year(), today.month() - 1)
            };
            let first = NaiveDate::from_ymd_opt(year, month, 1);
            let this_first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1);
            let last_day = this_first.map(|d| d - Duration::days(1));
            (first.and_then(day_start), last_day.and_then(day_end))
        }
        QaTimeWindow::ThisYear => {
            let first = NaiveDate::from_ymd_opt(today.year(), 1, 1);
            (first.and_then(day_start), day_end(today))
        }
        QaTimeWindow::AllTime => (None, None),
    }
}

fn pick_target_entity(raw: &str, lower: &str, ir: &IslandIr) -> Option<String> {
    if ir.schema.entities.is_empty() {
        return None;
    }
    if ir.schema.entities.len() == 1 {
        return ir.schema.entities.keys().next().cloned();
    }
    let mut best: Option<(i32, String)> = None;
    for (name, spec) in &ir.schema.entities {
        let mut score = 0i32;
        if let Some(label) = &spec.label {
            if !label.is_empty() && (raw.contains(label) || lower.contains(&label.to_lowercase())) {
                score += 5;
            }
        }
        if lower.contains(&name.to_lowercase()) {
            score += 3;
        }
        for field in spec.fields.values() {
            if let Some(vals) = &field.enum_values {
                for v in vals {
                    if !v.is_empty() && raw.contains(v) {
                        score += 4;
                    }
                }
            }
        }
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, name.clone()));
        }
    }
    best.map(|(_, name)| name)
}

fn candidate_entities_order(preferred: Option<&str>, ir: &IslandIr) -> Vec<String> {
    let mut out = Vec::with_capacity(ir.schema.entities.len());
    if let Some(p) = preferred {
        if ir.schema.entities.contains_key(p) {
            out.push(p.to_string());
        }
    }
    for name in ir.schema.entities.keys() {
        if !out.iter().any(|existing| existing == name) {
            out.push(name.clone());
        }
    }
    out
}

fn pick_numeric_field(raw: &str, lower: &str, spec: &EntitySpec) -> Option<String> {
    let mut candidates: Vec<(&str, i32)> = Vec::new();
    for (name, field) in &spec.fields {
        if field.deprecated_at.is_some() || field.field_type != FieldType::Number {
            continue;
        }
        let nl = name.to_lowercase();
        let mut score = 10i32;
        if matches!(
            nl.as_str(),
            "amount" | "price" | "cost" | "fee" | "mg" | "caffeine_mg" | "duration_min" | "minutes"
        ) {
            score += 20;
        } else if matches!(nl.as_str(), "distance_km" | "pages" | "calories" | "ml") {
            score += 15;
        } else if matches!(nl.as_str(), "rating" | "stars" | "mood_score") {
            score -= 2;
        }

        if (raw.contains("花")
            || raw.contains("钱")
            || raw.contains("金额")
            || raw.contains("消费"))
            && matches!(nl.as_str(), "amount" | "price" | "cost" | "fee" | "total")
        {
            score += 40;
        }
        if (lower.contains("mg") || raw.contains("咖啡因"))
            && matches!(nl.as_str(), "mg" | "caffeine_mg")
        {
            score += 40;
        }
        if (raw.contains("时长") || raw.contains("多久") || raw.contains("分钟"))
            && matches!(
                nl.as_str(),
                "duration_min" | "duration_minutes" | "minutes" | "duration"
            )
        {
            score += 40;
        }
        if (raw.contains("距离") || raw.contains("公里"))
            && matches!(nl.as_str(), "distance_km" | "km")
        {
            score += 40;
        }
        if (raw.contains("页") || lower.contains("page")) && matches!(nl.as_str(), "pages" | "page")
        {
            score += 40;
        }
        candidates.push((name.as_str(), score));
    }
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    candidates.first().map(|(n, _)| (*n).to_string())
}

fn pick_timestamp_field(spec: &EntitySpec) -> Option<String> {
    let preferred = [
        "spent_at",
        "paid_at",
        "taken_at",
        "checked_at",
        "checkin_at",
        "logged_at",
        "recorded_at",
        "occurred_at",
        "date",
    ];
    for p in preferred {
        if spec
            .fields
            .get(p)
            .is_some_and(|f| f.deprecated_at.is_none() && f.field_type == FieldType::Timestamp)
        {
            return Some(p.to_string());
        }
    }
    spec.fields
        .iter()
        .find(|(_, f)| f.deprecated_at.is_none() && f.field_type == FieldType::Timestamp)
        .map(|(k, _)| k.clone())
}

fn pick_group_field(spec: &EntitySpec) -> Option<String> {
    let preferred = [
        "category", "kind", "type", "habit", "drink", "tag", "status", "title", "name",
    ];
    for p in preferred {
        if let Some(f) = spec.fields.get(p) {
            if f.deprecated_at.is_none()
                && matches!(f.field_type, FieldType::Enum | FieldType::Text)
            {
                return Some(p.to_string());
            }
        }
    }
    spec.fields
        .iter()
        .find(|(k, f)| {
            f.deprecated_at.is_none()
                && !is_sensitive_or_freeform_field(k)
                && f.field_type == FieldType::Enum
        })
        .map(|(k, _)| k.clone())
}

fn match_enum_values(raw: &str, lower: &str, spec: &EntitySpec) -> Vec<String> {
    let mut found = Vec::new();
    for field in spec.fields.values() {
        if field.deprecated_at.is_some() {
            continue;
        }
        if let Some(vals) = &field.enum_values {
            for val in vals {
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let hit = if trimmed.is_ascii() {
                    contains_ascii_word(lower, &trimmed.to_lowercase())
                } else {
                    raw.contains(trimmed)
                };
                if hit && !found.iter().any(|x| x == trimmed) {
                    found.push(trimmed.to_string());
                }
            }
        }
    }
    found
}

fn extract_filter_terms(
    raw: &str,
    matched_window_phrase: Option<&str>,
    enum_filters: &[String],
    spec: Option<&EntitySpec>,
) -> Vec<String> {
    if !enum_filters.is_empty() {
        return enum_filters.to_vec();
    }

    let mut cleaned = raw.to_string();
    if let Some(phrase) = matched_window_phrase {
        cleaned = cleaned.replace(phrase, " ");
    }
    const STRIP_PHRASES: &[&str] = &[
        "最近一次",
        "消费了多少",
        "花了多少",
        "平均多少",
        "最高多少",
        "最低多少",
        "一共多少",
        "总共多少",
        "总计多少",
        "汇总一下",
        "统计一下",
        "帮我查一下",
        "帮我算一下",
        "查一下",
        "算一下",
        "有多少",
        "是多少",
        "多少次",
        "多少笔",
        "多少条",
        "多少个",
        "多少",
        "几次",
        "几笔",
        "几条",
        "几个",
        "多久",
        "平均",
        "均值",
        "最高",
        "最低",
        "最大",
        "最小",
        "总计",
        "总共",
        "一共",
        "合计",
        "汇总",
        "统计",
        "排行",
        "排名",
        "占比",
        "分布",
        "最多的是",
        "花了",
        "花钱",
        "消费",
        "记录",
        "上次",
        "请问",
        "一下",
        "how many",
        "how much",
        "how long",
        "what is",
        "what was",
        "did i",
        "show me",
        "average",
        "total",
        "count",
        "stats",
        "statistics",
        "breakdown",
        "summary",
        "latest",
        "spent",
        "spend",
        "paid",
        "times",
        "records",
    ];
    for p in STRIP_PHRASES {
        if p.is_ascii() {
            cleaned = remove_ascii_phrase_ci(&cleaned, p);
        } else {
            cleaned = cleaned.replace(p, " ");
        }
    }

    // Remove punctuation and standalone digits (e.g. "咖啡 28" in locked Ask mode -> ["咖啡"]).
    let mut terms = Vec::new();
    for part in cleaned.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '?' | '？'
                    | '!'
                    | '！'
                    | '。'
                    | '，'
                    | ','
                    | '、'
                    | '：'
                    | ':'
                    | '；'
                    | ';'
                    | '"'
                    | '\''
                    | '“'
                    | '”'
                    | '（'
                    | '）'
                    | '('
                    | ')'
            )
    }) {
        let s = part
            .trim_matches(|c: char| {
                matches!(c, '的' | '了' | '吗' | '呢' | '啊' | '在' | '有' | '是')
            })
            .trim();
        if s.is_empty() {
            continue;
        }
        if s.chars().all(|c| c.is_ascii_digit() || c == '.') {
            continue;
        }
        let sl = s.to_lowercase();
        if matches!(
            sl.as_str(),
            "a" | "an"
                | "the"
                | "my"
                | "i"
                | "in"
                | "on"
                | "at"
                | "for"
                | "of"
                | "to"
                | "sum"
                | "avg"
                | "max"
                | "min"
                | "top"
        ) {
            continue;
        }
        // Skip bare entity names so "咖啡记录" doesn't filter by "记录".
        if let Some(sp) = spec {
            if sp.label.as_deref().is_some_and(|l| l == s) {
                continue;
            }
        }
        if !terms.iter().any(|t: &String| t == s) {
            terms.push(s.to_string());
        }
    }
    terms.truncate(4);
    terms
}

fn remove_ascii_phrase_ci(input: &str, phrase: &str) -> String {
    let lower = input.to_lowercase();
    let p_lower = phrase.to_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find(&p_lower) {
        let pos = cursor + rel;
        let end = pos + p_lower.len();
        out.push_str(&input[cursor..pos]);
        out.push(' ');
        cursor = end;
    }
    out.push_str(&input[cursor..]);
    out
}

fn infer_unit_label(field_name: &str, raw_question: &str) -> Option<String> {
    let fl = field_name.to_lowercase();
    match fl.as_str() {
        "amount" | "price" | "cost" | "fee" | "total" => {
            if raw_question.contains('$') || raw_question.to_lowercase().contains("usd") {
                Some("USD".to_string())
            } else {
                Some("元".to_string())
            }
        }
        "mg" | "caffeine_mg" => Some("mg".to_string()),
        "ml" | "volume_ml" | "size_ml" => Some("ml".to_string()),
        "duration_min" | "duration_minutes" | "minutes" | "duration" => Some("分钟".to_string()),
        "duration_h" | "hours" => Some("小时".to_string()),
        "distance_km" | "km" => Some("公里".to_string()),
        "pages" | "page" => Some("页".to_string()),
        "calories" | "kcal" => Some("kcal".to_string()),
        "weight_kg" | "kg" => Some("kg".to_string()),
        "rating" | "stars" => Some("分".to_string()),
        _ => None,
    }
}

fn is_media_or_id_field(key: &str) -> bool {
    let kl = key.to_lowercase();
    matches!(
        kl.as_str(),
        "_id"
            | "id"
            | "record_id"
            | "island_id"
            | "attachment_id"
            | "photo"
            | "image"
            | "cover"
            | "media"
            | "avatar"
    ) || kl.ends_with("_id")
}

fn is_sensitive_or_freeform_field(key: &str) -> bool {
    let kl = key.to_lowercase();
    is_media_or_id_field(&kl)
        || matches!(
            kl.as_str(),
            "note" | "notes" | "memo" | "remark" | "body" | "content" | "description" | "comment"
        )
}

/// Strips any 64-hex attachment IDs, `_id` tokens, or overly long free-form strings.
fn sanitize_public_label(raw: &str) -> String {
    let cleaned = raw.trim().replace(['\n', '\r'], " ");
    if cleaned.is_empty() {
        return String::new();
    }
    if contains_64_hex_token(&cleaned) || cleaned.contains("_id") {
        return String::new();
    }
    cleaned.chars().take(MAX_SAFE_LABEL_CHARS).collect()
}

fn contains_64_hex_token(s: &str) -> bool {
    let mut run = 0usize;
    for ch in s.chars() {
        if ch.is_ascii_hexdigit() {
            run += 1;
            if run >= 64 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn extract_finite_number(val: Option<&HolmValue>) -> Option<f64> {
    match val? {
        HolmValue::Float(v) if v.is_finite() => Some(*v),
        HolmValue::Int(i) => Some(*i as f64),
        _ => None,
    }
}

fn round_clean(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 100.0).round() / 100.0
}

fn format_clean_number(v: f64) -> String {
    let clean = round_clean(v);
    if (clean - clean.round()).abs() < 1e-6 {
        format!("{:.0}", clean)
    } else if ((clean * 10.0) - (clean * 10.0).round()).abs() < 1e-6 {
        format!("{:.1}", clean)
    } else {
        format!("{:.2}", clean)
    }
}

fn contains_ascii_word(haystack: &str, word: &str) -> bool {
    let h = haystack.as_bytes();
    let w = word.as_bytes();
    if w.is_empty() || w.len() > h.len() {
        return false;
    }
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(word) {
        let pos = start + rel;
        let end = pos + w.len();
        let left_ok = pos == 0 || !h[pos - 1].is_ascii_alphanumeric();
        let right_ok = end == h.len() || !h[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_ir::{FieldSpec, IslandMeta, SchemaSpec, ViewNode, ViewNodeKind};

    const TZ_UTC8: i32 = 8 * 3600;
    // 2026-12-21 12:00:00 UTC+8
    const NOW_MS: i64 = 1_797_825_600_000;

    fn sample_expense_ir() -> IslandIr {
        let mut fields = BTreeMap::new();
        fields.insert(
            "title".to_string(),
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
                required: true,
                default: None,
                min: Some(0.0),
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "category".to_string(),
            FieldSpec {
                field_type: FieldType::Enum,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: Some(vec![
                    "餐饮".to_string(),
                    "交通".to_string(),
                    "购物".to_string(),
                ]),
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "note".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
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
            "spent_at".to_string(),
            FieldSpec {
                field_type: FieldType::Timestamp,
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
        let mut entities = BTreeMap::new();
        entities.insert(
            "expense".to_string(),
            EntitySpec {
                label: Some("消费记录".to_string()),
                fields,
            },
        );
        let mut views = BTreeMap::new();
        views.insert(
            "home".to_string(),
            ViewNode {
                id: "home".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "日常记账".to_string(),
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
            ir_version: holm_ir::IR_VERSION_V0_5.to_string(),
            meta: IslandMeta {
                island_id: "ledger_qa_test".to_string(),
                name: "日常记账".to_string(),
                description: None,
                icon: "creditcard.fill".to_string(),
                accent: "amber".to_string(),
                capabilities: vec!["local_storage".to_string()],
                cover_attachment_id: None,
            },
            schema: SchemaSpec { entities },
            state: BTreeMap::new(),
            queries: BTreeMap::new(),
            views,
            actions: BTreeMap::new(),
            integrations: None,
            theme: None,
            reminders: Vec::new(),
        }
    }

    fn insert_expense(
        storage: &HolmStorage,
        island_id: &str,
        title: &str,
        amount: f64,
        category: &str,
        note: &str,
        spent_at: i64,
    ) -> String {
        let mut payload = BTreeMap::new();
        payload.insert("title".to_string(), serde_json::json!(title));
        payload.insert("amount".to_string(), serde_json::json!(amount));
        payload.insert("category".to_string(), serde_json::json!(category));
        payload.insert("note".to_string(), serde_json::json!(note));
        payload.insert("spent_at".to_string(), serde_json::json!(spent_at));
        storage
            .insert_record(
                island_id,
                "expense",
                1,
                payload,
                &holm_storage::IndexSlotBinding::default(),
                spent_at,
            )
            .unwrap()
            .record_id
    }

    #[test]
    fn tc_v050_03_and_05_local_aggregation_and_sanitized_polish_payload() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let ir = sample_expense_ir();
        let ir_json = serde_json::to_string(&ir).unwrap();
        storage
            .install_deterministic_seed(&ir.meta.island_id, &ir.meta.name, &ir_json, "seed", NOW_MS)
            .unwrap();

        let secret_note = "秘密备注：和张三聊公司财报";
        let fake_att = "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2";
        let rec_id_1 = insert_expense(
            &storage,
            &ir.meta.island_id,
            "牛肉面",
            38.0,
            "餐饮",
            &format!("{secret_note} {fake_att}"),
            NOW_MS - 3_600_000,
        );
        insert_expense(
            &storage,
            &ir.meta.island_id,
            "地铁",
            6.0,
            "交通",
            "早高峰",
            NOW_MS - 7_200_000,
        );
        insert_expense(
            &storage,
            &ir.meta.island_id,
            "咖啡",
            28.0,
            "餐饮",
            "拿铁",
            NOW_MS - 86_400_000,
        );
        // Last month record (excluded from ThisMonth)
        insert_expense(
            &storage,
            &ir.meta.island_id,
            "上月火锅",
            200.0,
            "餐饮",
            "聚餐",
            NOW_MS - 40 * 86_400_000,
        );

        let before_count = storage
            .list_records(&ir.meta.island_id, "expense", None)
            .unwrap()
            .len();
        let ans = answer_local_data_question(
            &ir,
            &storage,
            &ir.meta.island_id,
            "这个月餐饮花了多少？",
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        let after_count = storage
            .list_records(&ir.meta.island_id, "expense", None)
            .unwrap()
            .len();
        assert_eq!(before_count, after_count);
        assert_eq!(ans.matched_count, 2);
        assert_eq!(ans.primary_value, Some(66.0));
        assert_eq!(ans.unit.as_deref(), Some("元"));
        assert!(ans.headline_zh.contains("66"));
        assert!(!ans.headline_zh.contains("spent_at"));
        assert!(!ans.headline_zh.contains("_id"));

        // TC-V050-05: polish payload strips raw notes, `_id`, and 64-hex attachment IDs.
        let payload = build_sanitized_polish_payload(&ans, "zh-Hans");
        let payload_json = serde_json::to_string(&payload).unwrap();
        assert!(!payload_json.contains(secret_note));
        assert!(!payload_json.contains(fake_att));
        assert!(!payload_json.contains(&rec_id_1));
        assert!(!payload_json.contains("_id"));
        assert!(payload_json.contains("66"));
    }

    #[test]
    fn tc_v050_06_empty_db_returns_friendly_zero_without_nan() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let ir = sample_expense_ir();
        let ir_json = serde_json::to_string(&ir).unwrap();
        storage
            .install_deterministic_seed(&ir.meta.island_id, &ir.meta.name, &ir_json, "seed", NOW_MS)
            .unwrap();

        let ans = answer_local_data_question(
            &ir,
            &storage,
            &ir.meta.island_id,
            "上个月游泳几次？",
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(ans.matched_count, 0);
        assert_eq!(ans.primary_value, None);
        assert!(!ans.headline_zh.contains("NaN"));
        assert!(!ans.headline_en.contains("NaN"));
        assert!(ans.headline_zh.contains("上个月"));
        assert!(ans.headline_zh.contains("游泳"));
    }

    #[test]
    fn metrics_and_time_windows_cover_all_variants() {
        let ir = sample_expense_ir();
        let storage = HolmStorage::open_in_memory().unwrap();
        let ir_json = serde_json::to_string(&ir).unwrap();
        storage
            .install_deterministic_seed(&ir.meta.island_id, &ir.meta.name, &ir_json, "seed", NOW_MS)
            .unwrap();
        insert_expense(
            &storage,
            &ir.meta.island_id,
            "早餐",
            15.0,
            "餐饮",
            "",
            NOW_MS,
        );
        insert_expense(
            &storage,
            &ir.meta.island_id,
            "午餐",
            45.0,
            "餐饮",
            "",
            NOW_MS - 86_400_000,
        );
        insert_expense(
            &storage,
            &ir.meta.island_id,
            "打车",
            60.0,
            "交通",
            "",
            NOW_MS - 2 * 86_400_000,
        );

        let avg = answer_local_data_question(
            &ir,
            &storage,
            &ir.meta.island_id,
            "近3天平均消费多少",
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(avg.primary_value, Some(40.0));

        let max = answer_local_data_question(
            &ir,
            &storage,
            &ir.meta.island_id,
            "最高消费是多少",
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(max.primary_value, Some(60.0));

        let min = answer_local_data_question(
            &ir,
            &storage,
            &ir.meta.island_id,
            "最低消费是多少",
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(min.primary_value, Some(15.0));

        let cnt = answer_local_data_question(
            &ir,
            &storage,
            &ir.meta.island_id,
            "今天几笔",
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(cnt.matched_count, 1);

        let top = answer_local_data_question(
            &ir,
            &storage,
            &ir.meta.island_id,
            "消费排行",
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(top.breakdown.len(), 2);
        assert_eq!(top.breakdown[0].label, "餐饮");
        assert_eq!(top.breakdown[0].value, 60.0);

        let latest = answer_local_data_question(
            &ir,
            &storage,
            &ir.meta.island_id,
            "最近一次消费",
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(latest.primary_value, Some(15.0));

        // Clamp LastNDays to <= 366
        let q = parse_local_qa_query("last 999 days total", &ir);
        assert_eq!(q.time_window, QaTimeWindow::LastNDays(366));
    }
}
