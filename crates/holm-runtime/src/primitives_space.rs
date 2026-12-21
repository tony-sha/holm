//! WS-C Space & Showcase primitive evaluation helpers (`CoverShelf`, `KanbanBoard`, `QuadrantBoard`).
//!
//! Designed as a standalone, zero-network module ready to be wired into
//! `crates/holm-runtime/src/lib.rs` (`pub mod primitives_space;`) and called from
//! `crates/holm-runtime/src/arena.rs`.
//!
//! Strict flatness guarantee: none of the output structs contain nested `Vec<Vec<T>>` or
//! `Map<K, Vec<T>>`, matching the UniFFI 0.29 Kotlin binding contract.

use std::collections::{BTreeMap, BTreeSet};

use holm_expr::{eval_template, RowEvalContext};
use holm_ir::{HolmValue, IslandIr, QuerySpec, Tone};

use crate::arena::{
    eval_row_display_tmpl, CoverItem, KanbanColumnMeta, KanbanItem, QuadrantPoint,
    ResolvedActionBinding,
};

/// Minimum and maximum allowed columns for `CoverShelf`.
pub const COVER_SHELF_MIN_COLUMNS: u8 = 2;
pub const COVER_SHELF_MAX_COLUMNS: u8 = 5;
pub const COVER_SHELF_DEFAULT_COLUMNS: u8 = 3;

/// Default Chinese / English quadrant labels ordered `[TopRight, TopLeft, BottomLeft, BottomRight]`
/// (standard Cartesian Q1, Q2, Q3, Q4).
pub const DEFAULT_QUADRANT_LABELS_ZH: [&str; 4] =
    ["高能·愉悦", "高能·紧绷", "低能·平静", "低能·低落"];
pub const DEFAULT_QUADRANT_LABELS_EN: [&str; 4] = ["Q1 High+", "Q2 High-", "Q3 Low-", "Q4 Low+"];

/// Resolved output bundle for `CoverShelf`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedCoverShelf {
    pub columns: u8,
    pub tone: Option<Tone>,
    pub is_empty: bool,
    pub items: Vec<CoverItem>,
}

/// Resolved output bundle for `KanbanBoard` (strictly flat: columns + items).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedKanbanBoard {
    pub group_field: String,
    pub tone: Option<Tone>,
    pub columns: Vec<KanbanColumnMeta>,
    pub items: Vec<KanbanItem>,
    pub on_move: ResolvedActionBinding,
}

/// Resolved output bundle for `QuadrantBoard`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedQuadrantBoard {
    pub label: String,
    pub quadrant_labels: Vec<String>,
    pub tone: Option<Tone>,
    pub points: Vec<QuadrantPoint>,
}

/// Parameters for evaluating a `CoverShelf` node from query rows.
pub struct CoverShelfEvalInput<'a> {
    pub rows: &'a [BTreeMap<String, HolmValue>],
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub cover_field: Option<&'a str>,
    pub badge: Option<&'a str>,
    pub progress: Option<&'a str>,
    pub columns: Option<u8>,
    pub tone: Option<Tone>,
}

/// Parameters for evaluating a `KanbanBoard` node from query rows.
pub struct KanbanBoardEvalInput<'a> {
    pub ir: &'a IslandIr,
    pub query_id: Option<&'a str>,
    pub rows: &'a [BTreeMap<String, HolmValue>],
    pub group_field: &'a str,
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub trailing: Option<&'a str>,
    pub tone: Option<Tone>,
    pub on_move: ResolvedActionBinding,
}

/// Parameters for evaluating a `QuadrantBoard` node from query rows.
pub struct QuadrantBoardEvalInput<'a> {
    pub rows: &'a [BTreeMap<String, HolmValue>],
    pub x_field: &'a str,
    pub y_field: &'a str,
    pub label: &'a str,
    pub x_min: Option<f64>,
    pub x_max: Option<f64>,
    pub y_min: Option<f64>,
    pub y_max: Option<f64>,
    pub quadrant_labels: Option<&'a [String]>,
    pub tone: Option<Tone>,
}

/// Returns a deterministic 64-bit FNV-1a digest for cover palette / layout recipes.
/// Identical across Rust, Swift, Kotlin, and offline HTML so a record keeps the same cover art
/// everywhere without storing generated images on disk.
#[must_use]
pub fn deterministic_cover_hash(seed: &str) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = FNV_OFFSET;
    for byte in seed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Builds a deterministic cover seed from title, optional subtitle, and optional accent token.
#[must_use]
pub fn build_cover_seed(title: &str, subtitle: Option<&str>, accent: Option<&str>) -> String {
    let sub = subtitle.unwrap_or_default().trim();
    let acc = accent.unwrap_or_default().trim();
    if acc.is_empty() {
        format!("{}:{}", title.trim(), sub)
    } else {
        format!("{}:{}:{}", title.trim(), sub, acc)
    }
}

/// Returns `true` iff `value` is a strictly valid 64-char lowercase hex SHA-256 attachment ID.
/// Rejects `holm-media://` prefixes, URLs, uppercase hex, path separators, and arbitrary text.
#[must_use]
pub fn is_valid_attachment_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Clamps `CoverShelf` columns to `2..=5` with a default of `3`.
#[must_use]
pub const fn clamp_cover_shelf_columns(columns: Option<u8>) -> u8 {
    match columns {
        Some(c) if c < COVER_SHELF_MIN_COLUMNS => COVER_SHELF_MIN_COLUMNS,
        Some(c) if c > COVER_SHELF_MAX_COLUMNS => COVER_SHELF_MAX_COLUMNS,
        Some(c) => c,
        None => COVER_SHELF_DEFAULT_COLUMNS,
    }
}

/// Sanitizes a floating-point value to a finite number (replacing `NaN` / `±Inf` with `fallback`).
#[must_use]
pub fn sanitize_finite(value: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

/// Normalizes `value` into `[0.0, 1.0]` within `[lo, hi]`.
/// When the range is degenerate (`hi <= lo` or non-finite), returns `0.5` (centered safely).
#[must_use]
pub fn normalize_axis_value(value: f64, lo: f64, hi: f64) -> f64 {
    if !value.is_finite() || !lo.is_finite() || !hi.is_finite() || (hi - lo).abs() < f64::EPSILON {
        0.5
    } else {
        ((value - lo) / (hi - lo)).clamp(0.0, 1.0)
    }
}

/// Extracts the ordered enum column keys declared in the entity schema for `group_field`.
/// Empty when the query is missing, cross-island, or the field is not an enum with values.
#[must_use]
pub fn schema_enum_columns_for_query(
    ir: &IslandIr,
    query_id: Option<&str>,
    group_field: &str,
) -> Vec<String> {
    let Some(qid) = query_id else {
        return Vec::new();
    };
    let Some(query): Option<&QuerySpec> = ir.queries.get(qid) else {
        return Vec::new();
    };
    if query.source_island_id.is_some() {
        return Vec::new();
    }
    ir.schema
        .entities
        .get(&query.entity)
        .and_then(|e| e.fields.get(group_field))
        .and_then(|f| f.enum_values.as_ref())
        .map(|vals| {
            let mut seen = BTreeSet::new();
            vals.iter()
                .filter(|v| !v.trim().is_empty() && seen.insert(v.as_str()))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// Builds a `CoverShelf` node bundle from evaluated query rows.
#[must_use]
pub fn evaluate_cover_shelf<F>(
    input: &CoverShelfEvalInput<'_>,
    base_ctx: &RowEvalContext,
    accent: Option<&str>,
    mut resolve_tap: F,
) -> ResolvedCoverShelf
where
    F: FnMut(&RowEvalContext, &BTreeMap<String, HolmValue>) -> Option<ResolvedActionBinding>,
{
    let mut items = Vec::with_capacity(input.rows.len());
    for (idx, row) in input.rows.iter().enumerate() {
        let mut item_ctx = base_ctx.clone();
        if let Ok(fields) = crate::value::holm_map_to_expr(row) {
            item_ctx.fields = fields;
        }
        let record_id = derive_space_row_key(row, idx);
        let title_is_template_or_field =
            input.title.contains("{{") || row.contains_key(input.title.trim());
        let res_title = if title_is_template_or_field {
            eval_row_display_tmpl(input.title, &item_ctx)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| resolve_primary_row_title(row, input.title))
        } else {
            resolve_primary_row_title(row, input.title)
        };
        let res_sub = input
            .subtitle
            .filter(|t| !is_missing_bare_field_key(t, row))
            .and_then(|t| eval_row_display_tmpl(t, &item_ctx).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let res_badge = input
            .badge
            .filter(|t| !is_missing_bare_field_key(t, row))
            .and_then(|t| eval_row_display_tmpl(t, &item_ctx).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let res_progress = input
            .progress
            .and_then(|p| eval_progress_ratio(p, &item_ctx));
        let cover_attachment_id = input
            .cover_field
            .and_then(|f| row.get(f))
            .and_then(holm_value_to_attachment_id);
        let cover_seed = build_cover_seed(&res_title, res_sub.as_deref(), accent);
        let on_tap = resolve_tap(&item_ctx, row);

        items.push(CoverItem {
            record_id,
            title: res_title,
            subtitle: res_sub,
            cover_attachment_id,
            cover_seed,
            badge: res_badge,
            progress: res_progress,
            on_tap,
        });
    }

    ResolvedCoverShelf {
        columns: clamp_cover_shelf_columns(input.columns),
        tone: input.tone,
        is_empty: items.is_empty(),
        items,
    }
}

/// Builds a strictly flat `KanbanBoard` preserving schema enum column order (including empty
/// swimlanes!) followed by any unexpected row values so zero records are ever silently dropped.
#[must_use]
pub fn evaluate_kanban_board<F>(
    input: &KanbanBoardEvalInput<'_>,
    base_ctx: &RowEvalContext,
    mut resolve_tap: F,
) -> ResolvedKanbanBoard
where
    F: FnMut(&RowEvalContext, &BTreeMap<String, HolmValue>) -> Option<ResolvedActionBinding>,
{
    let declared_cols = schema_enum_columns_for_query(input.ir, input.query_id, input.group_field);
    let mut column_order: Vec<String> = declared_cols;
    let mut col_counts: BTreeMap<String, u32> = BTreeMap::new();
    for key in &column_order {
        col_counts.insert(key.clone(), 0);
    }

    let mut items = Vec::with_capacity(input.rows.len());
    for (idx, row) in input.rows.iter().enumerate() {
        let mut item_ctx = base_ctx.clone();
        if let Ok(fields) = crate::value::holm_map_to_expr(row) {
            item_ctx.fields = fields;
        }
        let column_key = row
            .get(input.group_field)
            .map(holm_value_to_display)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "default".to_string());
        if !col_counts.contains_key(&column_key) {
            column_order.push(column_key.clone());
            col_counts.insert(column_key.clone(), 0);
        }
        if let Some(cnt) = col_counts.get_mut(&column_key) {
            *cnt = cnt.saturating_add(1);
        }

        let record_id = derive_space_row_key(row, idx);
        let title_is_template_or_field =
            input.title.contains("{{") || row.contains_key(input.title.trim());
        let res_title = if title_is_template_or_field {
            eval_row_display_tmpl(input.title, &item_ctx)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| resolve_primary_row_title(row, input.title))
        } else {
            resolve_primary_row_title(row, input.title)
        };
        let res_sub = match input.subtitle {
            Some(t) if !is_missing_bare_field_key(t, row) => eval_row_display_tmpl(t, &item_ctx)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            Some(_) => resolve_default_row_subtitle(row),
            None => resolve_default_row_subtitle(row),
        };
        let res_trailing = input
            .trailing
            .filter(|t| !is_missing_bare_field_key(t, row))
            .and_then(|t| eval_row_display_tmpl(t, &item_ctx).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let on_tap = resolve_tap(&item_ctx, row);

        items.push(KanbanItem {
            column_key,
            record_id,
            title: res_title,
            subtitle: res_sub,
            trailing: res_trailing,
            on_tap,
        });
    }

    let columns = column_order
        .into_iter()
        .map(|key| {
            let count = col_counts.get(&key).copied().unwrap_or(0);
            KanbanColumnMeta {
                label: key.clone(),
                key,
                count,
            }
        })
        .collect();

    ResolvedKanbanBoard {
        group_field: input.group_field.to_string(),
        tone: input.tone,
        columns,
        items,
        on_move: input.on_move.clone(),
    }
}

/// Builds a `QuadrantBoard` with finite-safe normalization into `[0.0, 1.0]`.
/// Supports fixed bounds (e.g. `0..100`) or automatic data-range normalization.
#[must_use]
pub fn evaluate_quadrant_board<F>(
    input: &QuadrantBoardEvalInput<'_>,
    base_ctx: &RowEvalContext,
    mut resolve_tap: F,
) -> ResolvedQuadrantBoard
where
    F: FnMut(&RowEvalContext, &BTreeMap<String, HolmValue>) -> Option<ResolvedActionBinding>,
{
    let mut raw_points = Vec::with_capacity(input.rows.len());
    for (idx, row) in input.rows.iter().enumerate() {
        let Some(rx) = row.get(input.x_field).and_then(holm_value_to_finite_f64) else {
            continue;
        };
        let Some(ry) = row.get(input.y_field).and_then(holm_value_to_finite_f64) else {
            continue;
        };
        let mut item_ctx = base_ctx.clone();
        if let Ok(fields) = crate::value::holm_map_to_expr(row) {
            item_ctx.fields = fields;
        }
        let record_id = derive_space_row_key(row, idx);
        let fallback_pt = format!("#{}", idx + 1);
        let label_is_template_or_field =
            input.label.contains("{{") || row.contains_key(input.label.trim());
        let pt_label = if label_is_template_or_field {
            eval_row_display_tmpl(input.label, &item_ctx)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| resolve_primary_row_title(row, &fallback_pt))
        } else {
            resolve_primary_row_title(row, &fallback_pt)
        };
        let on_tap = resolve_tap(&item_ctx, row);
        raw_points.push((record_id, pt_label, rx, ry, on_tap));
    }

    let auto_x_lo = raw_points.iter().map(|p| p.2).fold(f64::INFINITY, f64::min);
    let auto_x_hi = raw_points
        .iter()
        .map(|p| p.2)
        .fold(f64::NEG_INFINITY, f64::max);
    let auto_y_lo = raw_points.iter().map(|p| p.3).fold(f64::INFINITY, f64::min);
    let auto_y_hi = raw_points
        .iter()
        .map(|p| p.3)
        .fold(f64::NEG_INFINITY, f64::max);

    let x_lo = input.x_min.filter(|v| v.is_finite()).unwrap_or(auto_x_lo);
    let x_hi = input.x_max.filter(|v| v.is_finite()).unwrap_or(auto_x_hi);
    let y_lo = input.y_min.filter(|v| v.is_finite()).unwrap_or(auto_y_lo);
    let y_hi = input.y_max.filter(|v| v.is_finite()).unwrap_or(auto_y_hi);

    let points = raw_points
        .into_iter()
        .map(|(record_id, pt_label, rx, ry, on_tap)| QuadrantPoint {
            record_id,
            label: pt_label,
            x_norm: normalize_axis_value(rx, x_lo, x_hi),
            y_norm: normalize_axis_value(ry, y_lo, y_hi),
            raw_x: sanitize_finite(rx, 0.0),
            raw_y: sanitize_finite(ry, 0.0),
            on_tap,
        })
        .collect();

    let trimmed_label = input.label.trim();
    let label_is_point_template =
        trimmed_label.contains("{{") || input.rows.iter().any(|r| r.contains_key(trimmed_label));
    let board_label = if label_is_point_template {
        String::new()
    } else {
        eval_template(input.label, base_ctx)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| input.label.to_string())
    };

    let quadrant_labels = input
        .quadrant_labels
        .filter(|v| v.len() == 4 && v.iter().all(|s| !s.trim().is_empty()))
        .map(<[String]>::to_vec)
        .unwrap_or_else(|| {
            DEFAULT_QUADRANT_LABELS_ZH
                .iter()
                .map(|s| (*s).to_string())
                .collect()
        });

    ResolvedQuadrantBoard {
        label: board_label,
        quadrant_labels,
        tone: input.tone,
        points,
    }
}

/// Builds a resolved action binding payload for moving a Kanban card to a target column.
#[must_use]
pub fn build_kanban_move_params(
    base_params: &BTreeMap<String, HolmValue>,
    record_id: &str,
    target_group: &str,
) -> BTreeMap<String, HolmValue> {
    build_kanban_move_params_for_field(base_params, record_id, None, target_group)
}

/// Builds a resolved action binding payload for moving a Kanban card to a target column,
/// always overwriting `group_field` (e.g. `"status"`), `target_group`, and `to_group`.
#[must_use]
pub fn build_kanban_move_params_for_field(
    base_params: &BTreeMap<String, HolmValue>,
    record_id: &str,
    group_field: Option<&str>,
    target_group: &str,
) -> BTreeMap<String, HolmValue> {
    let mut params = base_params.clone();
    params.insert(
        "record_id".to_string(),
        HolmValue::Text(record_id.to_string()),
    );
    if let Some(field) = group_field.map(str::trim).filter(|s| !s.is_empty()) {
        params.insert(field.to_string(), HolmValue::Text(target_group.to_string()));
    }
    params.insert(
        "target_group".to_string(),
        HolmValue::Text(target_group.to_string()),
    );
    params.insert(
        "to_group".to_string(),
        HolmValue::Text(target_group.to_string()),
    );
    params
}

/// Resolves a row's primary human-readable title when a primitive's template field holds a
/// static chart/section heading (e.g. `"项目泳道"` or `"影响力 × 投入成本"`) rather than a
/// `{{field}}` template or exact field key.
pub fn resolve_primary_row_title(row: &BTreeMap<String, HolmValue>, fallback: &str) -> String {
    for key in ["title", "name", "topic", "label"] {
        if let Some(HolmValue::Text(s)) = row.get(key) {
            let trimmed = s.trim();
            if !trimmed.is_empty() && !is_valid_attachment_id(trimmed) {
                return trimmed.to_string();
            }
        }
    }
    for (key, val) in row {
        if matches!(
            key.as_str(),
            "id" | "record_id" | "_id" | "created_at" | "updated_at"
        ) {
            continue;
        }
        if let HolmValue::Text(s) = val {
            let trimmed = s.trim();
            if !trimmed.is_empty() && !is_valid_attachment_id(trimmed) {
                return trimmed.to_string();
            }
        }
    }
    fallback.to_string()
}

/// Returns `true` when `raw` looks like a bare entity field identifier (e.g. `"notes"`,
/// `"status"`, `"custom_field"`) that is absent from `row`, so optional UI slots omit it
/// rather than rendering literal key names.
pub fn is_missing_bare_field_key(raw: &str, row: &BTreeMap<String, HolmValue>) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("{{") || trimmed.starts_with("expr(") {
        return false;
    }
    if row.contains_key(trimmed) {
        return false;
    }
    let looks_like_ident = trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    looks_like_ident
        && (trimmed.contains('_')
            || matches!(
                trimmed,
                "title"
                    | "name"
                    | "note"
                    | "notes"
                    | "memo"
                    | "status"
                    | "state"
                    | "kind"
                    | "type"
                    | "category"
                    | "badge"
                    | "subtitle"
                    | "trailing"
                    | "progress"
                    | "rating"
                    | "tags"
                    | "summary"
                    | "description"
                    | "artist"
                    | "album"
                    | "book"
            ))
}

fn resolve_default_row_subtitle(row: &BTreeMap<String, HolmValue>) -> Option<String> {
    for key in ["notes", "note", "kind", "category"] {
        if let Some(HolmValue::Text(s)) = row.get(key) {
            let trimmed = s.trim();
            if !trimmed.is_empty() && !is_valid_attachment_id(trimmed) {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn derive_space_row_key(row: &BTreeMap<String, HolmValue>, idx: usize) -> String {
    for key in ["_id", "record_id", "id"] {
        if let Some(HolmValue::Text(id)) = row.get(key) {
            if !id.is_empty() {
                return id.clone();
            }
        }
    }
    format!("row_{idx}")
}

fn holm_value_to_finite_f64(val: &HolmValue) -> Option<f64> {
    match val {
        HolmValue::Float(f) if f.is_finite() => Some(*f),
        HolmValue::Int(i) => Some(*i as f64),
        HolmValue::Text(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

fn holm_value_to_display(val: &HolmValue) -> String {
    match val {
        HolmValue::Null => String::new(),
        HolmValue::Text(s) => s.clone(),
        other => other.to_string(),
    }
}

fn holm_value_to_attachment_id(val: &HolmValue) -> Option<String> {
    match val {
        HolmValue::Text(s) => {
            let trimmed = s.trim();
            if is_valid_attachment_id(trimmed) {
                Some(trimmed.to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

fn eval_progress_ratio(expr_str: &str, ctx: &RowEvalContext) -> Option<f64> {
    let cleaned = expr_str
        .trim()
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .map(str::trim)
        .unwrap_or_else(|| expr_str.trim());
    if cleaned.is_empty() {
        return None;
    }
    let expr = holm_expr::parse_expr(cleaned).ok()?;
    let val = holm_expr::eval_row(&expr, ctx).ok()?;
    let num = match val {
        holm_expr::ExprValue::Float(f) => f,
        holm_expr::ExprValue::Int(i) => i as f64,
        holm_expr::ExprValue::Text(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    if !num.is_finite() {
        return None;
    }
    Some(num.clamp(0.0, 1.0))
}
