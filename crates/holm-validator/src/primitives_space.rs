//! WS-C Space & Showcase primitive static validation (`CoverShelf`, `KanbanBoard`, `QuadrantBoard`).
//!
//! Designed as a standalone module ready to be wired into `crates/holm-validator/src/lib.rs`
//! (`pub mod primitives_space;`) and called from `gate1.rs` / `gate2.rs`.

use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{FieldType, IslandIr, ViewNodeKind};

use crate::diagnostic::DiagnosticError;

/// Runs Gate 1 static shape validation for WS-C space/showcase primitives.
/// Safe to invoke on any `ViewNodeKind` (no-op for non-WS-C variants).
pub fn validate_space_primitive_gate1(
    path: &str,
    kind: &ViewNodeKind,
    errors: &mut Vec<DiagnosticError>,
) {
    match kind {
        ViewNodeKind::CoverShelf {
            title,
            columns,
            cover_field,
            ..
        } => {
            if title.trim().is_empty() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.title"),
                    "empty_cover_shelf_title",
                    "non-empty title template",
                    "blank",
                    "Provide a title template such as \"{{item.title}}\" for cover_shelf",
                ));
            }
            if let Some(cols) = columns {
                if !(2..=5).contains(cols) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.columns"),
                        "invalid_cover_shelf_columns",
                        "2..=5",
                        cols.to_string(),
                        "Set cover_shelf.columns between 2 and 5",
                    ));
                }
            }
            if let Some(cf) = cover_field {
                if cf.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.cover_field"),
                        "blank_cover_field",
                        "non-empty text field name",
                        "blank",
                        "Omit cover_shelf.cover_field or set it to a valid text field name",
                    ));
                }
            }
        }
        ViewNodeKind::KanbanBoard {
            group_field,
            title,
            on_move,
            ..
        } => {
            if group_field.trim().is_empty() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.group_field"),
                    "blank_kanban_group_field",
                    "non-empty enum field name",
                    "blank",
                    "Set kanban_board.group_field to an enum field on the entity",
                ));
            }
            if title.trim().is_empty() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.title"),
                    "empty_kanban_title",
                    "non-empty title template",
                    "blank",
                    "Provide a title template such as \"{{item.title}}\" for kanban_board",
                ));
            }
            if on_move.action.trim().is_empty() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.on_move.action"),
                    "blank_kanban_move_action",
                    "defined action id",
                    "blank",
                    "Bind kanban_board.on_move.action to an action that updates group_field",
                ));
            }
        }
        ViewNodeKind::QuadrantBoard {
            x_field,
            y_field,
            label,
            x_min,
            x_max,
            y_min,
            y_max,
            quadrant_labels,
            ..
        } => {
            if x_field.trim().is_empty() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.x_field"),
                    "blank_quadrant_x_field",
                    "non-empty numeric field name",
                    "blank",
                    "Set quadrant_board.x_field to a numeric field name",
                ));
            }
            if y_field.trim().is_empty() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.y_field"),
                    "blank_quadrant_y_field",
                    "non-empty numeric field name",
                    "blank",
                    "Set quadrant_board.y_field to a numeric field name",
                ));
            }
            if label.trim().is_empty() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.label"),
                    "empty_quadrant_label",
                    "non-empty label template",
                    "blank",
                    "Provide a label template such as \"{{item.title}}\" for quadrant_board",
                ));
            }
            check_axis_bounds(path, "x", *x_min, *x_max, errors);
            check_axis_bounds(path, "y", *y_min, *y_max, errors);
            if let Some(labels) = quadrant_labels {
                if labels.len() != 4 {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.quadrant_labels"),
                        "invalid_quadrant_labels_count",
                        "exactly 4 labels",
                        labels.len().to_string(),
                        "Provide exactly 4 non-empty strings in quadrant_board.quadrant_labels",
                    ));
                } else if labels.iter().any(|s| s.trim().is_empty()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.quadrant_labels"),
                        "blank_quadrant_label_entry",
                        "4 non-empty labels",
                        "contains blank label",
                        "Ensure all 4 quadrant_board.quadrant_labels entries are non-empty",
                    ));
                }
            }
        }
        _ => {}
    }
}

/// Runs Gate 2 semantic reference checks for WS-C space/showcase primitives:
/// - `CoverShelf.cover_field` exists in query columns and is `FieldType::Text` when schema-bound.
/// - `KanbanBoard.group_field` exists in query columns and is `FieldType::Enum` with values.
/// - `QuadrantBoard.x_field` / `y_field` exist in query columns and are `FieldType::Number`.
pub fn validate_space_primitive_gate2(
    path: &str,
    kind: &ViewNodeKind,
    ir: &IslandIr,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    match kind {
        ViewNodeKind::CoverShelf {
            data, cover_field, ..
        } => {
            let Some(qid) = parse_query_ref(data) else {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.data"),
                    "invalid_query_data_ref",
                    "queries.<query_id>",
                    data.clone(),
                    "Bind cover_shelf.data to `queries.<query_id>`",
                ));
                return;
            };
            if let Some(cols) = query_cols.get(qid) {
                if let Some(cf) = cover_field
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if !cols.contains(cf) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.cover_field"),
                            "unknown_query_column",
                            format!("column of queries.{qid}"),
                            cf.to_string(),
                            "Ensure cover_shelf.cover_field exists on the query output",
                        ));
                    } else if let Some(ft) = resolve_entity_field_type(ir, qid, cf) {
                        if ft != FieldType::Text {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.cover_field"),
                                "cover_field_must_be_text",
                                "text (64-hex attachment id)",
                                field_type_name(ft).to_string(),
                                "Use a text field storing a 64-char lowercase hex attachment ID",
                            ));
                        }
                    }
                }
            }
        }
        ViewNodeKind::KanbanBoard {
            data,
            group_field,
            on_move,
            ..
        } => {
            let Some(qid) = parse_query_ref(data) else {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.data"),
                    "invalid_query_data_ref",
                    "queries.<query_id>",
                    data.clone(),
                    "Bind kanban_board.data to `queries.<query_id>`",
                ));
                return;
            };
            if let Some(cols) = query_cols.get(qid) {
                if !group_field.trim().is_empty() && !cols.contains(group_field) {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{path}.group_field"),
                        "unknown_query_column",
                        format!("enum column of queries.{qid}"),
                        group_field.clone(),
                        "Ensure kanban_board.group_field exists on the query output",
                    ));
                }
            }
            if let Some(query) = ir.queries.get(qid) {
                if query.source_island_id.is_none() {
                    if let Some(field_spec) = ir
                        .schema
                        .entities
                        .get(&query.entity)
                        .and_then(|e| e.fields.get(group_field))
                    {
                        if field_spec.field_type != FieldType::Enum {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.group_field"),
                                "kanban_group_field_must_be_enum",
                                "enum",
                                field_type_name(field_spec.field_type).to_string(),
                                "kanban_board.group_field must reference an enum field",
                            ));
                        } else if field_spec.enum_values.as_ref().is_none_or(Vec::is_empty) {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.group_field"),
                                "kanban_group_enum_empty",
                                "non-empty enum_values",
                                "empty",
                                "Define at least one enum value for kanban_board.group_field",
                            ));
                        }
                    }
                }
            }
            if !on_move.action.trim().is_empty() && !ir.actions.contains_key(&on_move.action) {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.on_move.action"),
                    "unknown_action",
                    "defined action id",
                    on_move.action.clone(),
                    "Define the referenced move action in `actions`",
                ));
            }
        }
        ViewNodeKind::QuadrantBoard {
            data,
            x_field,
            y_field,
            ..
        } => {
            let Some(qid) = parse_query_ref(data) else {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.data"),
                    "invalid_query_data_ref",
                    "queries.<query_id>",
                    data.clone(),
                    "Bind quadrant_board.data to `queries.<query_id>`",
                ));
                return;
            };
            if let Some(cols) = query_cols.get(qid) {
                for (axis_name, field) in [("x_field", x_field), ("y_field", y_field)] {
                    if !field.trim().is_empty() && !cols.contains(field) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.{axis_name}"),
                            "unknown_query_column",
                            format!("numeric column of queries.{qid}"),
                            field.clone(),
                            format!("Ensure quadrant_board.{axis_name} exists on queries.{qid}"),
                        ));
                    } else if let Some(ft) = resolve_entity_field_type(ir, qid, field) {
                        if ft != FieldType::Number {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.{axis_name}"),
                                "quadrant_axis_must_be_number",
                                "number",
                                field_type_name(ft).to_string(),
                                format!("Set quadrant_board.{axis_name} to a numeric field"),
                            ));
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn check_axis_bounds(
    path: &str,
    axis: &str,
    min_val: Option<f64>,
    max_val: Option<f64>,
    errors: &mut Vec<DiagnosticError>,
) {
    if let Some(lo) = min_val {
        if !lo.is_finite() {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.{axis}_min"),
                "non_finite_axis_bound",
                "finite number",
                lo.to_string(),
                format!("Set quadrant_board.{axis}_min to a finite number"),
            ));
        }
    }
    if let Some(hi) = max_val {
        if !hi.is_finite() {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.{axis}_max"),
                "non_finite_axis_bound",
                "finite number",
                hi.to_string(),
                format!("Set quadrant_board.{axis}_max to a finite number"),
            ));
        }
    }
    if let (Some(lo), Some(hi)) = (min_val, max_val) {
        if lo.is_finite() && hi.is_finite() && lo >= hi {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.{axis}_max"),
                "invalid_quadrant_axis_range",
                format!("{axis}_min < {axis}_max"),
                format!("{lo} >= {hi}"),
                format!("Ensure quadrant_board.{axis}_min is strictly less than {axis}_max"),
            ));
        }
    }
}

fn parse_query_ref(data: &str) -> Option<&str> {
    let qid = data.trim().strip_prefix("queries.")?;
    if qid.is_empty() || qid.contains('.') {
        None
    } else {
        Some(qid)
    }
}

fn resolve_entity_field_type(ir: &IslandIr, query_id: &str, field: &str) -> Option<FieldType> {
    let query = ir.queries.get(query_id)?;
    if query.source_island_id.is_some() {
        return None;
    }
    ir.schema
        .entities
        .get(&query.entity)?
        .fields
        .get(field)
        .map(|f| f.field_type)
}

const fn field_type_name(ft: FieldType) -> &'static str {
    match ft {
        FieldType::Text => "text",
        FieldType::Number => "number",
        FieldType::Timestamp => "timestamp",
        FieldType::Enum => "enum",
        FieldType::Bool => "bool",
    }
}
