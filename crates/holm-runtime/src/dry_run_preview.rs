//! Read-only dry-run render verification engine (`dry_run_preview`) for HolmAgentCore.
//!
//! Purely synchronous, zero-network, zero SQLite writes. Runs `build_resolved_arena` across
//! every view of a candidate IR against real stored records and reports structural/data mismatches
//! without exposing raw user record bodies.

use std::collections::{BTreeMap, BTreeSet};

use holm_expr::EvalClock;
use holm_ir::{FieldType, IslandIr};
use holm_storage::{HolmStorage, RecordFilter};
use serde::{Deserialize, Serialize};

use crate::arena::{build_resolved_arena, FlatNodeKind, FlatResolvedNode};
use crate::error::RuntimeError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewHitSummary {
    pub view_id: String,
    pub node_count: usize,
    pub matched_rows: usize,
    pub entity_total_rows: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumFilterMismatch {
    pub query_id: String,
    pub entity: String,
    pub field: String,
    pub filter_value: String,
    pub actual_values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DryRunPreviewReport {
    pub passed: bool,
    pub view_hits: Vec<ViewHitSummary>,
    pub empty_data_warnings: Vec<String>,
    pub enum_filter_mismatches: Vec<EnumFilterMismatch>,
    pub unresolved_bindings: Vec<String>,
}

fn check_node_bindings(node: &FlatResolvedNode, unresolved: &mut Vec<String>) {
    match &node.kind {
        FlatNodeKind::ErrorPlaceholder { code, message, .. } => {
            unresolved.push(format!("{}: {code} ({message})", node.ir_node_id));
        }
        FlatNodeKind::Text { content, .. } if content.contains("{{") && content.contains("}}") => {
            unresolved.push(format!("{}: unresolved template in text", node.ir_node_id));
        }
        FlatNodeKind::MetricCard { value, label, .. }
            if (value.contains("{{") && value.contains("}}"))
                || (label.contains("{{") && label.contains("}}")) =>
        {
            unresolved.push(format!(
                "{}: unresolved template in metric card",
                node.ir_node_id
            ));
        }
        _ => {}
    }
}

fn count_rendered_rows(nodes: &[FlatResolvedNode]) -> usize {
    let mut rows = 0usize;
    for node in nodes {
        match &node.kind {
            FlatNodeKind::List { is_empty, .. } => {
                if !*is_empty {
                    rows += node.children_indices.len();
                }
            }
            FlatNodeKind::Chart { points, .. } => rows += points.len(),
            FlatNodeKind::HeatmapGrid { cells, .. } => rows += cells.len(),
            FlatNodeKind::Timeline { entries, .. } => rows += entries.len(),
            FlatNodeKind::KanbanBoard { items, .. } => rows += items.len(),
            FlatNodeKind::MediaGallery { items, .. } => rows += items.len(),
            _ => {}
        }
    }
    rows
}

fn scan_enum_filter_mismatches(
    ir: &IslandIr,
    storage: &HolmStorage,
    island_id: &str,
    entity_totals: &BTreeMap<String, usize>,
) -> Result<Vec<EnumFilterMismatch>, RuntimeError> {
    let mut mismatches = Vec::new();
    let mut actual_enum_values_cache: BTreeMap<(String, String), BTreeSet<String>> =
        BTreeMap::new();

    for (query_id, query_spec) in &ir.queries {
        let Some(ref filter_expr) = query_spec.filter else {
            continue;
        };
        let Some(entity_spec) = ir.schema.entities.get(&query_spec.entity) else {
            continue;
        };
        if entity_totals.get(&query_spec.entity).copied().unwrap_or(0) == 0 {
            continue;
        }
        for (field_name, field_spec) in &entity_spec.fields {
            if !matches!(field_spec.field_type, FieldType::Enum) {
                continue;
            }
            // Extract simple `field == "literal"` comparisons from the filter expression string.
            let needles = extract_eq_string_literals(filter_expr, field_name);
            if needles.is_empty() {
                continue;
            }
            let key = (query_spec.entity.clone(), field_name.clone());
            let actual_vals = match actual_enum_values_cache.get(&key) {
                Some(set) => set,
                None => {
                    let mut set = BTreeSet::new();
                    let recs = storage.list_records(
                        island_id,
                        &query_spec.entity,
                        Some(&RecordFilter {
                            include_deleted: false,
                            limit: Some(200),
                            ..Default::default()
                        }),
                    )?;
                    for rec in recs {
                        if let Some(serde_json::Value::String(s)) = rec.payload.get(field_name) {
                            set.insert(s.clone());
                        }
                    }
                    actual_enum_values_cache.insert(key.clone(), set);
                    actual_enum_values_cache.get(&key).expect("just inserted")
                }
            };
            if actual_vals.is_empty() {
                continue;
            }
            for needle in needles {
                if !actual_vals.contains(&needle) {
                    mismatches.push(EnumFilterMismatch {
                        query_id: query_id.clone(),
                        entity: query_spec.entity.clone(),
                        field: field_name.clone(),
                        filter_value: needle,
                        actual_values: actual_vals.iter().cloned().collect(),
                    });
                }
            }
        }
    }
    Ok(mismatches)
}

fn extract_eq_string_literals(expr: &str, field_name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut search = 0;
    while let Some(rel) = expr[search..].find(field_name) {
        let abs = search + rel;
        let before_ok = abs == 0
            || !expr.as_bytes()[abs - 1].is_ascii_alphanumeric()
                && expr.as_bytes()[abs - 1] != b'_';
        let after = &expr[abs + field_name.len()..];
        let after_trimmed = after.trim_start();
        if before_ok && after_trimmed.starts_with("==") {
            let rhs = after_trimmed[2..].trim_start();
            if let Some(quote) = rhs.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let rest = &rhs[quote.len_utf8()..];
                if let Some(end) = rest.find(quote) {
                    out.push(rest[..end].to_string());
                }
            }
        }
        search = abs + field_name.len();
    }
    out
}

/// Evaluates every view of `candidate_ir` against real stored records (strictly read-only)
/// and returns a privacy-safe [`DryRunPreviewReport`].
pub fn run_dry_run_preview(
    storage: &HolmStorage,
    island_id: &str,
    candidate_ir: &IslandIr,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<DryRunPreviewReport, RuntimeError> {
    let mut entity_totals = BTreeMap::new();
    let mut total_island_rows = 0usize;
    for entity_name in candidate_ir.schema.entities.keys() {
        let count = storage
            .list_records(
                island_id,
                entity_name,
                Some(&RecordFilter {
                    include_deleted: false,
                    limit: None,
                    ..Default::default()
                }),
            )?
            .len();
        entity_totals.insert(entity_name.clone(), count);
        total_island_rows += count;
    }

    let enum_filter_mismatches =
        scan_enum_filter_mismatches(candidate_ir, storage, island_id, &entity_totals)?;

    let clock = EvalClock::new(now_ms, tz_offset_secs);
    let empty_state = BTreeMap::new();
    let empty_params = BTreeMap::new();
    let mut view_hits = Vec::new();
    let mut empty_data_warnings = Vec::new();
    let mut unresolved_bindings = Vec::new();

    for view_id in candidate_ir.views.keys() {
        match build_resolved_arena(
            candidate_ir,
            storage,
            island_id,
            view_id,
            &empty_state,
            &empty_params,
            clock,
            1,
            None,
        ) {
            Ok(arena) => {
                for node in &arena.nodes {
                    check_node_bindings(node, &mut unresolved_bindings);
                }
                let matched_rows = count_rendered_rows(&arena.nodes);
                let has_data_widget = arena.nodes.iter().any(|n| {
                    matches!(
                        n.kind,
                        FlatNodeKind::List { .. }
                            | FlatNodeKind::Chart { .. }
                            | FlatNodeKind::HeatmapGrid { .. }
                            | FlatNodeKind::Timeline { .. }
                            | FlatNodeKind::KanbanBoard { .. }
                            | FlatNodeKind::MediaGallery { .. }
                    )
                });
                if has_data_widget && matched_rows == 0 && total_island_rows > 0 {
                    empty_data_warnings.push(format!(
                        "view '{view_id}' rendered 0 rows while island has {total_island_rows} active records"
                    ));
                }
                view_hits.push(ViewHitSummary {
                    view_id: view_id.clone(),
                    node_count: arena.nodes.len(),
                    matched_rows,
                    entity_total_rows: total_island_rows,
                });
            }
            Err(err) => {
                unresolved_bindings.push(format!("view '{view_id}' failed to render: {err}"));
            }
        }
    }

    let passed = unresolved_bindings.is_empty()
        && enum_filter_mismatches.is_empty()
        && empty_data_warnings.is_empty();

    Ok(DryRunPreviewReport {
        passed,
        view_hits,
        empty_data_warnings,
        enum_filter_mismatches,
        unresolved_bindings,
    })
}
