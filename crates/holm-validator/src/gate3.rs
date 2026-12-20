use std::collections::BTreeMap;

use holm_ir::{FieldType, IslandIr};
use holm_runtime::{
    build_resolved_arena_with_queries, evaluate_queries, json_to_holm, EvalClock, RuntimeError,
};
use holm_storage::{HolmStorage, RecordFilter};

use crate::diagnostic::{field_type_label, DiagnosticError};

/// Runs Gate 3: SQLite `Backup` page-level clone to `:memory:`, stored record schema compatibility check,
/// full query evaluation, and `ResolvedArena` dry-run with strict privacy redaction.
pub fn run_gate3(
    candidate_ir: &IslandIr,
    storage: &HolmStorage,
    now_ms: i64,
    tz_offset_secs: i32,
    errors: &mut Vec<DiagnosticError>,
) {
    let shadow = match storage.clone_to_memory() {
        Ok(s) => s,
        Err(err) => {
            errors.push(DiagnosticError::from_storage_error(
                3,
                "storage.backup",
                None,
                None,
                None,
                &err,
            ));
            return;
        }
    };

    let island_id = &candidate_ir.meta.island_id;
    let mut sample_record_id_by_entity: BTreeMap<String, String> = BTreeMap::new();

    // 1. Verify every active record in shadow DB against candidate schema without exposing record values.
    let filter = RecordFilter::default();
    for (entity_id, entity_spec) in &candidate_ir.schema.entities {
        let records = match shadow.list_records(island_id, entity_id, Some(&filter)) {
            Ok(recs) => recs,
            Err(err) => {
                errors.push(DiagnosticError::from_storage_error(
                    3,
                    format!("schema.entities.{entity_id}"),
                    Some(entity_id),
                    None,
                    None,
                    &err,
                ));
                continue;
            }
        };

        if let Some(first) = records.first() {
            sample_record_id_by_entity.insert(entity_id.clone(), first.record_id.clone());
        }

        let mut reported_field_errors = std::collections::BTreeSet::new();
        for rec in &records {
            for (field_name, field_spec) in &entity_spec.fields {
                if reported_field_errors.contains(field_name) {
                    continue;
                }
                let field_path = format!("schema.entities.{entity_id}.fields.{field_name}");
                match rec.payload.get(field_name) {
                    Some(val) if !val.is_null() => {
                        if let Err(err) =
                            json_to_holm(val, entity_id, field_name, Some(field_spec.field_type))
                        {
                            errors.push(DiagnosticError::from_runtime_error(
                                3,
                                &field_path,
                                Some(field_spec.field_type),
                                &err,
                            ));
                            reported_field_errors.insert(field_name.clone());
                        } else if field_spec.field_type == FieldType::Enum {
                            if let (Some(allowed), Some(s)) =
                                (&field_spec.enum_values, val.as_str())
                            {
                                if !allowed.iter().any(|v| v == s) {
                                    errors.push(DiagnosticError::sanitized(
                                        3,
                                        &field_path,
                                        "record_enum_value_conflict",
                                        "enum value in allowed enum_values",
                                        "unlisted_stored_enum_value",
                                        "Keep existing enum values compatible with stored records",
                                    ));
                                    reported_field_errors.insert(field_name.clone());
                                }
                            }
                        }
                    }
                    _ => {
                        if field_spec.required && field_spec.default.is_none() {
                            errors.push(DiagnosticError::sanitized(
                                3,
                                &field_path,
                                "required_field_missing_in_records",
                                format!(
                                    "non-null `{entity_id}.{field_name}` ({}) or default",
                                    field_type_label(field_spec.field_type)
                                ),
                                "missing_or_null",
                                "Provide a `default` or make the field optional so existing records hydrate safely",
                            ));
                            reported_field_errors.insert(field_name.clone());
                        }
                    }
                }
            }
        }
    }

    if !errors.is_empty() {
        return;
    }

    let clock = EvalClock::new(now_ms, tz_offset_secs);
    let empty_state = BTreeMap::new();
    let empty_params = BTreeMap::new();

    // 2. Dry-run all queries against shadow DB.
    let evaluated = match evaluate_queries(
        candidate_ir,
        &shadow,
        island_id,
        &empty_state,
        &empty_params,
        clock,
    ) {
        Ok(res) => res,
        Err(err) => {
            errors.push(DiagnosticError::from_runtime_error(
                3, "queries", None, &err,
            ));
            return;
        }
    };

    // 3. Dry-run ResolvedArena across all views on shadow DB.
    for (view_id, root_view) in &candidate_ir.views {
        let mut route_params = BTreeMap::new();
        // If this view contains an edit Form, supply a sample record_id if available.
        if let Some(sample_id) =
            find_sample_record_id_for_view(root_view, &sample_record_id_by_entity)
        {
            route_params.insert("record_id".to_string(), holm_ir::HolmValue::Text(sample_id));
        }

        match build_resolved_arena_with_queries(
            candidate_ir,
            &shadow,
            island_id,
            root_view,
            &evaluated,
            &empty_state,
            &route_params,
            clock,
            1,
            None,
        ) {
            Ok(arena) => {
                for (_render_id, ir_node_id, code, _msg) in arena.error_placeholders() {
                    errors.push(DiagnosticError::from_runtime_error(
                        3,
                        format!("views.{view_id}.{ir_node_id}"),
                        None,
                        &RuntimeError::ConstraintViolation {
                            entity: String::new(),
                            field: ir_node_id.to_string(),
                            code: "shadow_arena_node_error",
                            message: code.to_string(),
                        },
                    ));
                }
            }
            Err(err) => {
                errors.push(DiagnosticError::from_runtime_error(
                    3,
                    format!("views.{view_id}"),
                    None,
                    &err,
                ));
            }
        }
    }
}

fn find_sample_record_id_for_view(
    node: &holm_ir::ViewNode,
    samples: &BTreeMap<String, String>,
) -> Option<String> {
    if let holm_ir::ViewNodeKind::Form {
        entity,
        mode: holm_ir::FormMode::Edit,
        ..
    } = &node.kind
    {
        if let Some(id) = samples.get(entity) {
            return Some(id.clone());
        }
    }
    for (_, child) in node.all_child_nodes() {
        if let Some(found) = find_sample_record_id_for_view(child, samples) {
            return Some(found);
        }
    }
    None
}
