use std::collections::BTreeMap;

use holm_ir::{EntitySpec, FieldSpec, FieldType, HolmValue, IslandIr};
use holm_runtime::{
    build_resolved_arena_with_queries, evaluate_queries, holm_to_storage_json, json_to_holm,
    EvalClock,
};
use holm_storage::{HolmStorage, IndexSlotBinding, RecordFilter};
use serde_json::Value;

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
        } else if let Ok(synthetic) = shadow.insert_record(
            island_id,
            entity_id,
            1,
            synthesize_shadow_record(entity_spec, now_ms),
            &IndexSlotBinding::empty(),
            now_ms,
        ) {
            sample_record_id_by_entity.insert(entity_id.clone(), synthetic.record_id);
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
        let mut view_state = empty_state.clone();
        // If this view contains any edit Form, bind its sample record_id into route_params
        // and any referenced `params.<k>` / `state.<k>` binding keys so Shadow Arena validates
        // the real edit hydration path instead of failing on an empty table.
        bind_edit_form_shadow_samples(
            root_view,
            &sample_record_id_by_entity,
            &mut route_params,
            &mut view_state,
        );

        match build_resolved_arena_with_queries(
            candidate_ir,
            &shadow,
            island_id,
            root_view,
            &evaluated,
            &view_state,
            &route_params,
            clock,
            1,
            None,
        ) {
            Ok(arena) => {
                for (_render_id, ir_node_id, placeholder_code, _msg) in arena.error_placeholders() {
                    let (expected, hint) = describe_shadow_arena_error(placeholder_code);
                    errors.push(DiagnosticError::sanitized(
                        3,
                        format!("views.{view_id}.{ir_node_id}"),
                        "shadow_arena_node_error",
                        expected,
                        placeholder_code,
                        hint,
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

fn synthesize_shadow_record(entity_spec: &EntitySpec, now_ms: i64) -> BTreeMap<String, Value> {
    let mut payload = BTreeMap::new();
    for (field_name, field_spec) in &entity_spec.fields {
        let holm_val = match &field_spec.default {
            Some(default_val) if is_shadow_default_compatible(default_val, field_spec) => {
                default_val.clone()
            }
            _ => default_synthetic_value(field_name, field_spec, now_ms),
        };
        if let Ok(json_val) = holm_to_storage_json(&holm_val) {
            payload.insert(field_name.clone(), json_val);
        }
    }
    payload
}

fn is_shadow_default_compatible(val: &HolmValue, field_spec: &FieldSpec) -> bool {
    match (field_spec.field_type, val) {
        (FieldType::Text, HolmValue::Text(_)) => true,
        (FieldType::Enum, HolmValue::Text(s)) => field_spec
            .enum_values
            .as_ref()
            .is_none_or(|vals| vals.iter().any(|v| v == s)),
        (FieldType::Number, HolmValue::Int(_)) => true,
        (FieldType::Number, HolmValue::Float(f)) => f.is_finite(),
        (FieldType::Bool, HolmValue::Bool(_)) => true,
        (FieldType::Timestamp, HolmValue::TimestampMs(_) | HolmValue::Int(_)) => true,
        _ => false,
    }
}

fn default_synthetic_value(field_name: &str, field_spec: &FieldSpec, now_ms: i64) -> HolmValue {
    match field_spec.field_type {
        FieldType::Text => HolmValue::Text(format!("sample_{field_name}")),
        FieldType::Number => {
            let n = field_spec
                .min
                .map(|m| if m <= 0.0 { 1.0 } else { m })
                .unwrap_or(1.0);
            let clamped = field_spec.max.map(|mx| n.min(mx)).unwrap_or(n);
            HolmValue::Float(clamped)
        }
        FieldType::Bool => HolmValue::Bool(false),
        FieldType::Enum => field_spec
            .enum_values
            .as_ref()
            .and_then(|vals| vals.first())
            .map(|first| HolmValue::Text(first.clone()))
            .unwrap_or_else(|| HolmValue::Text("default".to_string())),
        FieldType::Timestamp => HolmValue::TimestampMs(now_ms),
    }
}

fn bind_edit_form_shadow_samples(
    node: &holm_ir::ViewNode,
    samples: &BTreeMap<String, String>,
    route_params: &mut BTreeMap<String, holm_ir::HolmValue>,
    view_state: &mut BTreeMap<String, holm_ir::HolmValue>,
) {
    if let holm_ir::ViewNodeKind::Form {
        entity,
        mode: holm_ir::FormMode::Edit,
        record_id,
        ..
    } = &node.kind
    {
        if let Some(sample_id) = samples.get(entity) {
            route_params
                .entry("record_id".to_string())
                .or_insert_with(|| holm_ir::HolmValue::Text(sample_id.clone()));
            if let Some(tmpl) = record_id.as_deref() {
                if let Ok(analysis) = holm_expr::analyze_template(tmpl, holm_expr::EvalLevel::Row) {
                    for pk in analysis.param_keys {
                        route_params.insert(pk, holm_ir::HolmValue::Text(sample_id.clone()));
                    }
                    for sk in analysis.state_keys {
                        view_state.insert(sk, holm_ir::HolmValue::Text(sample_id.clone()));
                    }
                }
                if let Some((ns, key)) = extract_simple_binding_path(tmpl) {
                    match ns {
                        "params" | "route" | "args" => {
                            route_params.insert(
                                key.to_string(),
                                holm_ir::HolmValue::Text(sample_id.clone()),
                            );
                        }
                        "state" => {
                            view_state.insert(
                                key.to_string(),
                                holm_ir::HolmValue::Text(sample_id.clone()),
                            );
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    for (_, child) in node.all_child_nodes() {
        bind_edit_form_shadow_samples(child, samples, route_params, view_state);
    }
}

fn extract_simple_binding_path(tmpl: &str) -> Option<(&str, &str)> {
    let trimmed = tmpl.trim();
    let inner = trimmed
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .map(str::trim)
        .unwrap_or(trimmed);
    let (ns, key) = inner.split_once('.')?;
    let key = key.trim();
    if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Some((ns.trim(), key))
    } else {
        None
    }
}

/// Maps static `ErrorPlaceholder` codes from `holm-runtime::arena` to sanitized structural
/// diagnostics (never inspects the placeholder message text or any stored record value).
fn describe_shadow_arena_error(placeholder_code: &str) -> (&'static str, &'static str) {
    match placeholder_code {
        "form_record_id_eval_error" => (
            "valid record_id binding expression for edit form",
            "For edit forms, bind `record_id` to a valid expression (e.g. route param or `item._id`) or switch `mode` to `\"create\"`",
        ),
        "form_record_not_found" => (
            "existing record matching edit form record_id",
            "Ensure edit form `record_id` targets an existing record or provide a valid sample route param",
        ),
        "form_record_hydrate_error" => (
            "stored record fields compatible with form schema",
            "Align form entity field types and defaults with existing stored records",
        ),
        "form_unknown_entity" => (
            "declared entity in schema.entities",
            "Reference an existing `schema.entities.<id>` on the form node",
        ),
        "form_label_eval_error" | "field_input_eval_error" => (
            "valid template expression on form/field_input label",
            "Check `{{...}}` template keys on the form `submit_label` or field_input `label`/`placeholder`",
        ),
        "chart_invalid_data_ref" | "list_invalid_data_ref" => (
            "data ref in the form `queries.<query_id>`",
            "Set `data` to `\"queries.<query_id>\"` referencing a declared query",
        ),
        "chart_missing_query" | "list_missing_query" => (
            "declared query_id in queries",
            "Declare the referenced query under `queries` or update `data` to an existing query",
        ),
        "chart_missing_axis_field" => (
            "chart `x` and numeric `y` columns present in query output",
            "Ensure the chart `x` column exists and `y` column is a numeric field/aggregate in the referenced query",
        ),
        "chart_non_finite_value" => (
            "finite numeric chart values",
            "Guard chart `y` aggregation against NaN or Infinity (e.g. division by zero)",
        ),
        "progress_bar_invalid_value" => (
            "numeric `current` and positive `target` (> 0)",
            "Ensure `current` resolves to a number and `target` resolves to a number strictly greater than 0",
        ),
        "segmented_control_no_options" => (
            "2..=6 options on segmented_control",
            "Provide between 2 and 6 `{value, label}` options on the segmented control",
        ),
        "list_row_conversion_error" => (
            "list row fields matching entity schema types",
            "Ensure query output rows convert cleanly to entity field types",
        ),
        "page_eval_error"
        | "section_eval_error"
        | "metric_card_eval_error"
        | "chart_eval_error"
        | "record_row_eval_error"
        | "record_row_progress_error"
        | "empty_state_eval_error"
        | "text_eval_error"
        | "chip_eval_error"
        | "chip_active_eval_error"
        | "button_eval_error"
        | "button_disabled_eval_error"
        | "icon_button_eval_error"
        | "icon_button_disabled_eval_error"
        | "search_bar_eval_error"
        | "progress_bar_eval_error"
        | "segmented_control_eval_error" => (
            "valid template/expression keys in node props",
            "Verify every `{{...}}` template key and expression references declared `queries.*`, `state.*`, `form.*`, or `item.*` (row id is `item._id`)",
        ),
        "record_row_action_error"
        | "empty_state_action_error"
        | "chip_action_error"
        | "button_action_error"
        | "icon_button_action_error" => (
            "valid action binding and parameter expressions",
            "Verify `on_tap.action` exists in `actions` and all `on_tap.params` expressions resolve cleanly",
        ),
        _ => (
            "clean ResolvedArena dry-run with zero error placeholders",
            "Fix the node binding or expression referenced by `path` so the shadow arena renders without placeholders",
        ),
    }
}
