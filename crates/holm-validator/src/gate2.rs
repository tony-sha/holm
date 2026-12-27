use std::collections::{BTreeMap, BTreeSet};

use holm_expr::{
    analyze_expr, analyze_template, parse_expr, parse_prefixed_expr, EvalLevel, Expr, ExprAnalysis,
    ExprError,
};
use holm_ir::{
    ActionBinding, ActionDef, ActionStep, BucketFillSpec, EntitySpec, FieldSpec, FieldType,
    FormMode, HolmValue, IslandIr, QuerySpec, SortDirection, ViewNode, ViewNodeKind,
};
use holm_runtime::{
    query_output_columns, topological_query_order, validate_reminders, RuntimeError,
};
use holm_storage::HolmStorage;

use crate::diagnostic::DiagnosticError;

enum RemoteQuerySchema<'a> {
    /// Local query (no `source_island_id`).
    Local,
    /// Cross-island query validated without live `HolmStorage` (backward-compatible mode:
    /// syntax & function existence still checked, remote entity fields unknown).
    UnavailableNoStorage,
    /// Cross-island target island does not exist in storage or head IR failed to parse.
    MissingIsland { available_islands: Vec<String> },
    /// Cross-island target island exists, but `qspec.entity` is missing from its schema.
    MissingEntity { available_entities: Vec<String> },
    /// Resolved remote target `EntitySpec`.
    Resolved(&'a EntitySpec),
}

/// Options governing historical/sync backward compatibility in Gate 2.
#[derive(Debug, Clone, Copy, Default)]
pub struct Gate2Options {
    /// When `true` (used by `validate_rollback` and `validate_synced_revision` for historical
    /// pre-Item129 revisions), an existing `FormMode::Edit` missing `record_id` does not trigger
    /// `edit_form_missing_record_id`. Always `false` for `validate_candidate` (which instead
    /// grandfathers unchanged legacy edit forms already present in `base_ir`).
    pub allow_legacy_edit_form_without_record_id: bool,
}

/// Runs Gate 2: static expression analysis, two-level context rules, reference integrity,
/// cross-query DAG cycle detection, caller-vs-action arg matching, and schema backward compatibility.
pub fn run_gate2(
    base_ir: Option<&IslandIr>,
    candidate_ir: &IslandIr,
    storage: Option<&HolmStorage>,
    errors: &mut Vec<DiagnosticError>,
) {
    run_gate2_with_options(
        base_ir,
        candidate_ir,
        storage,
        Gate2Options::default(),
        errors,
    );
}

/// Runs Gate 2 with explicit historical compatibility options.
pub fn run_gate2_with_options(
    base_ir: Option<&IslandIr>,
    candidate_ir: &IslandIr,
    storage: Option<&HolmStorage>,
    options: Gate2Options,
    errors: &mut Vec<DiagnosticError>,
) {
    // 0. Load remote head IRs for any cross-island queries when storage is available.
    //    Only schema metadata is inspected; zero record values are ever read.
    let mut remote_irs: BTreeMap<String, Option<IslandIr>> = BTreeMap::new();
    let mut known_island_ids: Option<Vec<String>> = None;
    if let Some(st) = storage {
        for qspec in candidate_ir.queries.values() {
            if let Some(ref source_id) = qspec.source_island_id {
                let trimmed = source_id.trim();
                if !trimmed.is_empty()
                    && trimmed != candidate_ir.meta.island_id
                    && !remote_irs.contains_key(trimmed)
                {
                    let loaded = st
                        .get_head_revision(trimmed)
                        .ok()
                        .and_then(|head| serde_json::from_str::<IslandIr>(&head.ir_json).ok());
                    if loaded.is_none() && known_island_ids.is_none() {
                        known_island_ids = Some(
                            st.list_islands()
                                .unwrap_or_default()
                                .into_iter()
                                .map(|i| i.island_id)
                                .filter(|id| id != &candidate_ir.meta.island_id)
                                .take(20)
                                .collect(),
                        );
                    }
                    remote_irs.insert(trimmed.to_string(), loaded);
                }
            }
        }
    }

    // 1. Precompute query output columns for cross-query, view, and action checks.
    let mut query_cols: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut remote_schemas: BTreeMap<String, RemoteQuerySchema<'_>> = BTreeMap::new();
    for (qid, qspec) in &candidate_ir.queries {
        let (entity_spec, remote_schema) = match qspec.source_island_id.as_deref() {
            None => (
                candidate_ir.schema.entities.get(&qspec.entity),
                RemoteQuerySchema::Local,
            ),
            Some(source_id) => {
                let trimmed = source_id.trim();
                if storage.is_none() || trimmed.is_empty() || trimmed == candidate_ir.meta.island_id
                {
                    (
                        candidate_ir.schema.entities.get(&qspec.entity),
                        RemoteQuerySchema::UnavailableNoStorage,
                    )
                } else {
                    match remote_irs.get(trimmed).and_then(|opt| opt.as_ref()) {
                        None => (
                            None,
                            RemoteQuerySchema::MissingIsland {
                                available_islands: known_island_ids.clone().unwrap_or_default(),
                            },
                        ),
                        Some(target_ir) => match target_ir.schema.entities.get(&qspec.entity) {
                            Some(es) => (Some(es), RemoteQuerySchema::Resolved(es)),
                            None => (
                                None,
                                RemoteQuerySchema::MissingEntity {
                                    available_entities: target_ir
                                        .schema
                                        .entities
                                        .keys()
                                        .cloned()
                                        .collect(),
                                },
                            ),
                        },
                    }
                }
            }
        };
        query_cols.insert(qid.clone(), query_output_columns(qspec, entity_spec));
        remote_schemas.insert(qid.clone(), remote_schema);
    }

    // 2. Validate every query's expressions, field/state/query refs, and compute DAG.
    for (qid, qspec) in &candidate_ir.queries {
        let remote_schema = remote_schemas.get(qid).unwrap_or(&RemoteQuerySchema::Local);
        validate_query_gate2(qid, qspec, candidate_ir, remote_schema, &query_cols, errors);
    }

    // 3. Cross-query DAG cycle check & expression fallback check (never swallow RuntimeError::Expr).
    if let Err(err) = topological_query_order(&candidate_ir.queries) {
        match &err {
            RuntimeError::QueryCycle { .. } => {
                errors.push(DiagnosticError::from_runtime_error(
                    2, "queries", None, &err,
                ));
            }
            RuntimeError::Expr { .. } => {
                let already_reported = errors
                    .iter()
                    .any(|e| e.gate == 2 && e.path.starts_with("queries."));
                if !already_reported {
                    errors.push(DiagnosticError::from_runtime_error(
                        2, "queries", None, &err,
                    ));
                }
            }
            _ => {
                errors.push(DiagnosticError::from_runtime_error(
                    2, "queries", None, &err,
                ));
            }
        }
    }

    // 4. Collect all FieldInput IDs & Form entity mappings, and collect Navigate route params per target view.
    let mut field_input_ids = BTreeSet::new();
    for root in candidate_ir.views.values() {
        collect_field_input_ids(root, &mut field_input_ids);
    }

    let mut action_required_args: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut action_form_keys: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut view_provided_params: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (aid, adef) in &candidate_ir.actions {
        let mut req_args = BTreeSet::new();
        let mut form_keys = BTreeSet::new();
        validate_action_gate2(
            aid,
            adef,
            candidate_ir,
            &query_cols,
            &field_input_ids,
            &mut req_args,
            &mut form_keys,
            &mut view_provided_params,
            errors,
        );
        action_required_args.insert(aid.clone(), req_args);
        action_form_keys.insert(aid.clone(), form_keys);
    }

    // 5. Validate all views, bindings, args matching, edit form record_id contract, and route params.
    let mut grandfathered_edit_forms: BTreeSet<(String, String)> = BTreeSet::new();
    if let Some(base) = base_ir {
        for (view_id, root) in &base.views {
            collect_legacy_edit_forms_missing_record_id(
                view_id,
                root,
                &mut grandfathered_edit_forms,
            );
        }
    }

    for (view_id, root) in &candidate_ir.views {
        let mut view_used_params = BTreeSet::new();
        validate_view_node_gate2(
            view_id,
            root,
            candidate_ir,
            &query_cols,
            &action_required_args,
            &action_form_keys,
            None,
            None,
            &mut view_used_params,
            errors,
        );
        validate_edit_form_record_ids_gate2(
            view_id,
            root,
            options.allow_legacy_edit_form_without_record_id,
            &grandfathered_edit_forms,
            errors,
        );
        validate_system_fields_in_forms_gate2(view_id, root, candidate_ir, base_ir, errors);
        crate::primitives_v10::validate_cross_filter_view_gate2(view_id, root, errors);

        if view_id != "home" && !view_used_params.is_empty() {
            let provided = view_provided_params.get(view_id);
            for param_key in view_used_params {
                let is_provided = provided.is_some_and(|set| set.contains(&param_key));
                if !is_provided {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("views.{view_id}"),
                        "missing_route_param",
                        format!("Navigate providing params.{param_key}"),
                        format!("unprovided params.{param_key}"),
                        "Ensure an ActionStep::Navigate targeting this view passes all required params",
                    ));
                }
            }
        }
    }

    // 6. Schema backward compatibility: schema.add_field(required: true) on existing entity requires `default`.
    if let Some(base) = base_ir {
        for (entity_id, cand_entity) in &candidate_ir.schema.entities {
            let Some(base_entity) = base.schema.entities.get(entity_id) else {
                continue;
            };
            for (field_name, cand_field) in &cand_entity.fields {
                let is_new_field = !base_entity.fields.contains_key(field_name);
                let became_required = base_entity
                    .fields
                    .get(field_name)
                    .is_some_and(|f| !f.required && cand_field.required);
                if (is_new_field || became_required)
                    && cand_field.required
                    && cand_field.default.is_none()
                {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("schema.entities.{entity_id}.fields.{field_name}"),
                        "required_field_missing_default",
                        "default value for new required field on existing entity",
                        "required: true without default",
                        "Provide a `default` when adding a required field to an existing entity",
                    ));
                }
            }
        }
    }

    // 7. Declarative local reminders validation (WS-C).
    for err in validate_reminders(candidate_ir) {
        errors.push(DiagnosticError::sanitized(
            2,
            err.path,
            err.code,
            err.expected,
            err.actual,
            err.hint,
        ));
    }
}

fn validate_query_gate2(
    qid: &str,
    spec: &QuerySpec,
    ir: &IslandIr,
    remote_schema: &RemoteQuerySchema<'_>,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    let base_path = format!("queries.{qid}");
    let is_cross_island = spec.source_island_id.is_some();

    let resolved_entity_spec: Option<&EntitySpec> = if let Some(ref source_id) =
        spec.source_island_id
    {
        if source_id.trim().is_empty() {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{base_path}.source_island_id"),
                "cross_island_invalid_target",
                "non-empty target island id",
                "empty",
                "Provide a valid target `source_island_id` for cross-island queries",
            ));
            return;
        }
        if source_id == &ir.meta.island_id {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{base_path}.source_island_id"),
                "cross_island_self_reference",
                "different island id",
                source_id.clone(),
                "Cross-island queries cannot reference the current island itself",
            ));
            return;
        }
        match remote_schema {
            RemoteQuerySchema::Resolved(es) => Some(*es),
            RemoteQuerySchema::MissingIsland { available_islands } => {
                let hint = if available_islands.is_empty() {
                    "Target `source_island_id` does not exist in storage. Use `list_islands` to inspect available islands.".to_string()
                } else {
                    format!(
                        "Target `source_island_id` does not exist. Available islands: {}",
                        available_islands.join(", ")
                    )
                };
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{base_path}.source_island_id"),
                    "cross_island_unknown_source",
                    "existing target island id",
                    source_id.clone(),
                    hint,
                ));
                None
            }
            RemoteQuerySchema::MissingEntity { available_entities } => {
                let hint = if available_entities.is_empty() {
                    format!("Target island `{source_id}` has no schema entities to query.")
                } else {
                    format!(
                        "Entity `{}` does not exist in target island `{source_id}`. Available entities: {}",
                        spec.entity,
                        available_entities.join(", ")
                    )
                };
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{base_path}.entity"),
                    "cross_island_unknown_entity",
                    format!("entity declared in `{source_id}`"),
                    spec.entity.clone(),
                    hint,
                ));
                None
            }
            RemoteQuerySchema::UnavailableNoStorage | RemoteQuerySchema::Local => None,
        }
    } else {
        let Some(entity_spec) = ir.schema.entities.get(&spec.entity) else {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{base_path}.entity"),
                "unknown_entity",
                "defined schema entity",
                spec.entity.clone(),
                "Bind the query to an entity declared in `schema.entities`",
            ));
            return;
        };
        Some(entity_spec)
    };

    let entity_cols: Option<BTreeSet<String>> = resolved_entity_spec.map(|es| {
        let mut cols: BTreeSet<String> = es.fields.keys().cloned().collect();
        cols.insert("_id".to_string());
        cols.insert("_created_at".to_string());
        cols.insert("_updated_at".to_string());
        cols
    });

    let check_chaining =
        |path: &str, analysis: &ExprAnalysis, errors: &mut Vec<DiagnosticError>| {
            if !is_cross_island {
                return;
            }
            for (dep, _col) in &analysis.queries {
                if ir
                    .queries
                    .get(dep)
                    .is_some_and(|q| q.source_island_id.is_some())
                {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        path.to_string(),
                        "cross_island_depth_exceeded",
                        "local query or direct cross-island query",
                        dep.clone(),
                        "Cross-island queries cannot chain on another cross-island query",
                    ));
                }
            }
        };

    if let Some(ref filter) = spec.filter {
        let path = format!("{base_path}.filter");
        if let Some(analysis) = check_expr_str(&path, filter, EvalLevel::Row, errors) {
            check_chaining(&path, &analysis, errors);
            if let Some(ref cols) = entity_cols {
                check_analysis_refs(
                    &path,
                    &analysis,
                    ir,
                    query_cols,
                    Some(cols),
                    false,
                    false,
                    errors,
                );
            } else {
                check_analysis_refs_allow_any_field(&path, &analysis, ir, query_cols, errors);
            }
        }
    }

    if let Some(ref group_by) = spec.group_by {
        let path = format!("{base_path}.group_by");
        if let Some(analysis) = check_expr_str(&path, group_by, EvalLevel::Row, errors) {
            check_chaining(&path, &analysis, errors);
            if let Some(ref cols) = entity_cols {
                check_analysis_refs(
                    &path,
                    &analysis,
                    ir,
                    query_cols,
                    Some(cols),
                    false,
                    false,
                    errors,
                );
            } else {
                check_analysis_refs_allow_any_field(&path, &analysis, ir, query_cols, errors);
            }
        }
    }

    if let Some(ref fill_spec) = spec.fill_empty_buckets {
        match fill_spec {
            BucketFillSpec::LastNDays { days, field } => {
                if *days == 0 {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{base_path}.fill_empty_buckets.days"),
                        "invalid_bucket_days",
                        "days > 0",
                        "0",
                        "Set `fill_empty_buckets.days` to a positive integer",
                    ));
                }
                if spec.group_by.is_none() {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{base_path}.fill_empty_buckets"),
                        "fill_buckets_requires_group_by",
                        "group_by clause",
                        "missing group_by",
                        "`fill_empty_buckets` requires a `group_by` expression",
                    ));
                }
                if let (Some(f), Some(entity_spec)) = (field, resolved_entity_spec) {
                    match entity_spec.fields.get(f) {
                        None => errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{base_path}.fill_empty_buckets.field"),
                            "unknown_field",
                            format!("field in `{}`", spec.entity),
                            f.clone(),
                            "Reference an existing timestamp field in `fill_empty_buckets.field`",
                        )),
                        Some(fs) if fs.field_type != FieldType::Timestamp => {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{base_path}.fill_empty_buckets.field"),
                                "invalid_bucket_field_type",
                                "timestamp",
                                crate::diagnostic::field_type_label(fs.field_type),
                                "`fill_empty_buckets.field` must be a `timestamp` field",
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    for (col, agg_raw) in &spec.aggregate {
        let path = format!("{base_path}.aggregate.{col}");
        if let Some(analysis) = check_expr_str(&path, agg_raw, EvalLevel::Group, errors) {
            check_chaining(&path, &analysis, errors);
            if let Some(ref cols) = entity_cols {
                check_analysis_refs(
                    &path,
                    &analysis,
                    ir,
                    query_cols,
                    Some(cols),
                    false,
                    false,
                    errors,
                );
            } else {
                check_analysis_refs_allow_any_field(&path, &analysis, ir, query_cols, errors);
            }
        }
    }

    let output_cols = &query_cols[qid];
    for (col, comp_raw) in &spec.compute {
        let path = format!("{base_path}.compute.{col}");
        let Ok(ast) = parse_expr_or_prefixed(comp_raw) else {
            if let Err(e) = parse_expr_or_prefixed(comp_raw) {
                errors.push(DiagnosticError::from_expr_error(2, &path, &e));
            }
            continue;
        };
        match analyze_expr(&ast, EvalLevel::Group) {
            Ok(analysis) if analysis.uses_aggregates => {
                check_chaining(&path, &analysis, errors);
                if let Some(ref cols) = entity_cols {
                    check_analysis_refs(
                        &path,
                        &analysis,
                        ir,
                        query_cols,
                        Some(cols),
                        false,
                        false,
                        errors,
                    );
                } else {
                    check_analysis_refs_allow_any_field(&path, &analysis, ir, query_cols, errors);
                }
            }
            Ok(analysis) => {
                check_chaining(&path, &analysis, errors);
                if entity_cols.is_some() {
                    check_analysis_refs(
                        &path,
                        &analysis,
                        ir,
                        query_cols,
                        Some(output_cols),
                        false,
                        false,
                        errors,
                    );
                } else {
                    check_analysis_refs_allow_any_field(&path, &analysis, ir, query_cols, errors);
                }
            }
            Err(ExprError::RowFieldOutsideAggregate { .. }) => {
                if let Some(analysis) = check_expr_str(&path, comp_raw, EvalLevel::Row, errors) {
                    check_chaining(&path, &analysis, errors);
                    if entity_cols.is_some() {
                        check_analysis_refs(
                            &path,
                            &analysis,
                            ir,
                            query_cols,
                            Some(output_cols),
                            false,
                            false,
                            errors,
                        );
                    } else {
                        check_analysis_refs_allow_any_field(
                            &path, &analysis, ir, query_cols, errors,
                        );
                    }
                }
            }
            Err(e) => {
                errors.push(DiagnosticError::from_expr_error(2, &path, &e));
            }
        }
    }

    if let Some(ref order) = spec.order_by {
        let path = format!("{base_path}.order_by");
        if let Some(analysis) = check_expr_str(&path, &order.expr, EvalLevel::Row, errors) {
            check_chaining(&path, &analysis, errors);
            if entity_cols.is_some() {
                check_analysis_refs(
                    &path,
                    &analysis,
                    ir,
                    query_cols,
                    Some(output_cols),
                    false,
                    false,
                    errors,
                );
            } else {
                check_analysis_refs_allow_any_field(&path, &analysis, ir, query_cols, errors);
            }
        }
    }
}

/// Checks query/state/arg/form references for cross-island expressions when the remote
/// entity schema is unavailable (e.g. `storage == None`), without emitting false
/// `unbound_field_ref` errors for bare remote entity fields.
fn check_analysis_refs_allow_any_field(
    path: &str,
    analysis: &ExprAnalysis,
    ir: &IslandIr,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    let empty = BTreeSet::new();
    let mut synthetic_allowed = empty;
    for fname in &analysis.field_names {
        synthetic_allowed.insert(fname.clone());
    }
    check_analysis_refs(
        path,
        analysis,
        ir,
        query_cols,
        Some(&synthetic_allowed),
        false,
        false,
        errors,
    );
}

#[allow(clippy::too_many_arguments)]
fn validate_action_gate2(
    aid: &str,
    adef: &ActionDef,
    ir: &IslandIr,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    field_input_ids: &BTreeSet<String>,
    req_args: &mut BTreeSet<String>,
    form_keys: &mut BTreeSet<String>,
    view_provided_params: &mut BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    validate_action_steps_gate2(
        &format!("actions.{aid}.steps"),
        &adef.steps,
        ir,
        query_cols,
        field_input_ids,
        req_args,
        form_keys,
        view_provided_params,
        errors,
    );
}

#[allow(clippy::too_many_arguments)]
fn validate_action_steps_gate2(
    base_path: &str,
    steps: &[ActionStep],
    ir: &IslandIr,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    field_input_ids: &BTreeSet<String>,
    req_args: &mut BTreeSet<String>,
    form_keys: &mut BTreeSet<String>,
    view_provided_params: &mut BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    for (idx, step) in steps.iter().enumerate() {
        let step_path = format!("{base_path}[{idx}]");
        match step {
            ActionStep::Validate {
                condition,
                field_id,
                ..
            } => {
                if let Some(fid) = field_id {
                    if !field_input_ids.contains(fid) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{step_path}.field_id"),
                            "unknown_field_input_id",
                            "existing FieldInput node_id",
                            fid.clone(),
                            "Set `validate.field_id` to an existing `field_input` node id",
                        ));
                    }
                }
                if let Some(analysis) = check_expr_str(
                    &format!("{step_path}.condition"),
                    condition,
                    EvalLevel::Row,
                    errors,
                ) {
                    req_args.extend(analysis.arg_keys.iter().cloned());
                    form_keys.extend(analysis.form_keys.iter().cloned());
                    check_analysis_refs(
                        &format!("{step_path}.condition"),
                        &analysis,
                        ir,
                        query_cols,
                        None,
                        true,
                        true,
                        errors,
                    );
                }
            }
            ActionStep::SetState { key, value } => {
                if !ir.state.contains_key(key) {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.key"),
                        "unknown_state_key",
                        "declared key in `state`",
                        key.clone(),
                        "Declare the target key in `state` before calling `set_state`",
                    ));
                }
                if let Some(analysis) =
                    check_expr_str(&format!("{step_path}.value"), value, EvalLevel::Row, errors)
                {
                    req_args.extend(analysis.arg_keys.iter().cloned());
                    form_keys.extend(analysis.form_keys.iter().cloned());
                    check_analysis_refs(
                        &format!("{step_path}.value"),
                        &analysis,
                        ir,
                        query_cols,
                        None,
                        true,
                        true,
                        errors,
                    );
                }
            }
            ActionStep::Branch {
                when,
                then,
                else_steps,
            } => {
                if let Some(analysis) =
                    check_expr_str(&format!("{step_path}.when"), when, EvalLevel::Row, errors)
                {
                    req_args.extend(analysis.arg_keys.iter().cloned());
                    form_keys.extend(analysis.form_keys.iter().cloned());
                    check_analysis_refs(
                        &format!("{step_path}.when"),
                        &analysis,
                        ir,
                        query_cols,
                        None,
                        true,
                        true,
                        errors,
                    );
                }
                validate_action_steps_gate2(
                    &format!("{step_path}.then"),
                    then,
                    ir,
                    query_cols,
                    field_input_ids,
                    req_args,
                    form_keys,
                    view_provided_params,
                    errors,
                );
                validate_action_steps_gate2(
                    &format!("{step_path}.else_steps"),
                    else_steps,
                    ir,
                    query_cols,
                    field_input_ids,
                    req_args,
                    form_keys,
                    view_provided_params,
                    errors,
                );
            }
            ActionStep::InsertRecord { entity, data } => {
                let Some(entity_spec) = ir.schema.entities.get(entity) else {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.entity"),
                        "unknown_entity",
                        "defined schema entity",
                        entity.clone(),
                        "Reference an entity defined in `schema.entities`",
                    ));
                    continue;
                };
                for (field_name, expr_str) in data {
                    if !entity_spec.fields.contains_key(field_name) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{step_path}.data.{field_name}"),
                            "unknown_field",
                            format!("field of entity `{entity}`"),
                            field_name.clone(),
                            "Only assign fields defined in the entity schema",
                        ));
                    }
                    if let Some(analysis) = check_expr_str(
                        &format!("{step_path}.data.{field_name}"),
                        expr_str,
                        EvalLevel::Row,
                        errors,
                    ) {
                        req_args.extend(analysis.arg_keys.iter().cloned());
                        form_keys.extend(analysis.form_keys.iter().cloned());
                        check_analysis_refs(
                            &format!("{step_path}.data.{field_name}"),
                            &analysis,
                            ir,
                            query_cols,
                            None,
                            true,
                            true,
                            errors,
                        );
                    }
                }
                for (field_name, field_spec) in &entity_spec.fields {
                    if field_spec.required
                        && field_spec.default.is_none()
                        && !field_spec.system
                        && !data.contains_key(field_name)
                    {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{step_path}.data"),
                            "insert_missing_required_field",
                            format!("required field `{field_name}`"),
                            "missing",
                            "Provide all required fields without defaults in `insert_record.data`",
                        ));
                    }
                }
            }
            ActionStep::UpdateRecord {
                entity,
                record_id,
                data,
            } => {
                let Some(entity_spec) = ir.schema.entities.get(entity) else {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.entity"),
                        "unknown_entity",
                        "defined schema entity",
                        entity.clone(),
                        "Reference an entity defined in `schema.entities`",
                    ));
                    continue;
                };
                if let Some(analysis) = check_expr_str(
                    &format!("{step_path}.record_id"),
                    record_id,
                    EvalLevel::Row,
                    errors,
                ) {
                    req_args.extend(analysis.arg_keys.iter().cloned());
                    form_keys.extend(analysis.form_keys.iter().cloned());
                    check_analysis_refs(
                        &format!("{step_path}.record_id"),
                        &analysis,
                        ir,
                        query_cols,
                        None,
                        true,
                        true,
                        errors,
                    );
                }
                for (field_name, expr_str) in data {
                    if !entity_spec.fields.contains_key(field_name) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{step_path}.data.{field_name}"),
                            "unknown_field",
                            format!("field of entity `{entity}`"),
                            field_name.clone(),
                            "Only update fields defined in the entity schema",
                        ));
                    }
                    if let Some(analysis) = check_expr_str(
                        &format!("{step_path}.data.{field_name}"),
                        expr_str,
                        EvalLevel::Row,
                        errors,
                    ) {
                        req_args.extend(analysis.arg_keys.iter().cloned());
                        form_keys.extend(analysis.form_keys.iter().cloned());
                        check_analysis_refs(
                            &format!("{step_path}.data.{field_name}"),
                            &analysis,
                            ir,
                            query_cols,
                            None,
                            true,
                            true,
                            errors,
                        );
                    }
                }
            }
            ActionStep::DeleteRecord { entity, record_id } => {
                if !ir.schema.entities.contains_key(entity) {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.entity"),
                        "unknown_entity",
                        "defined schema entity",
                        entity.clone(),
                        "Reference an entity defined in `schema.entities`",
                    ));
                }
                if let Some(analysis) = check_expr_str(
                    &format!("{step_path}.record_id"),
                    record_id,
                    EvalLevel::Row,
                    errors,
                ) {
                    req_args.extend(analysis.arg_keys.iter().cloned());
                    form_keys.extend(analysis.form_keys.iter().cloned());
                    check_analysis_refs(
                        &format!("{step_path}.record_id"),
                        &analysis,
                        ir,
                        query_cols,
                        None,
                        true,
                        true,
                        errors,
                    );
                }
            }
            ActionStep::Navigate {
                view_id, params, ..
            } => {
                if !ir.views.contains_key(view_id) {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.view_id"),
                        "unknown_view",
                        "defined view id",
                        view_id.clone(),
                        "Navigate to a view defined in `views`",
                    ));
                }
                let entry = view_provided_params.entry(view_id.clone()).or_default();
                for (k, expr_str) in params {
                    entry.insert(k.clone());
                    if let Some(analysis) = check_expr_str(
                        &format!("{step_path}.params.{k}"),
                        expr_str,
                        EvalLevel::Row,
                        errors,
                    ) {
                        req_args.extend(analysis.arg_keys.iter().cloned());
                        form_keys.extend(analysis.form_keys.iter().cloned());
                        check_analysis_refs(
                            &format!("{step_path}.params.{k}"),
                            &analysis,
                            ir,
                            query_cols,
                            None,
                            true,
                            true,
                            errors,
                        );
                    }
                }
            }
            ActionStep::Toast { message, .. } => {
                if let Some(analysis) = check_template_str(
                    &format!("{step_path}.message"),
                    message,
                    EvalLevel::Row,
                    errors,
                ) {
                    req_args.extend(analysis.arg_keys.iter().cloned());
                    form_keys.extend(analysis.form_keys.iter().cloned());
                    check_analysis_refs(
                        &format!("{step_path}.message"),
                        &analysis,
                        ir,
                        query_cols,
                        None,
                        true,
                        true,
                        errors,
                    );
                }
            }
            ActionStep::Dismiss | ActionStep::Haptic { .. } => {}
            ActionStep::NavigateIsland {
                target_island_id,
                params,
                ..
            } => {
                if target_island_id.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.target_island_id"),
                        "cross_island_invalid_target",
                        "non-empty target island id",
                        "empty",
                        "Set `target_island_id` to another island's id",
                    ));
                } else if target_island_id == &ir.meta.island_id {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.target_island_id"),
                        "cross_island_self_reference",
                        "different island id",
                        target_island_id.clone(),
                        "Use `navigate` instead of `navigate_island` for the current island",
                    ));
                }
                for (k, expr_str) in params {
                    if let Some(analysis) = check_expr_str(
                        &format!("{step_path}.params.{k}"),
                        expr_str,
                        EvalLevel::Row,
                        errors,
                    ) {
                        req_args.extend(analysis.arg_keys.iter().cloned());
                        form_keys.extend(analysis.form_keys.iter().cloned());
                        check_analysis_refs(
                            &format!("{step_path}.params.{k}"),
                            &analysis,
                            ir,
                            query_cols,
                            None,
                            true,
                            true,
                            errors,
                        );
                    }
                }
            }
            ActionStep::DispatchIslandAction {
                target_island_id,
                action_id,
                args,
            } => {
                if target_island_id.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.target_island_id"),
                        "cross_island_invalid_target",
                        "non-empty target island id",
                        "empty",
                        "Set `target_island_id` to another island's id",
                    ));
                } else if target_island_id == &ir.meta.island_id {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.target_island_id"),
                        "cross_island_self_reference",
                        "different island id",
                        target_island_id.clone(),
                        "Cross-island action dispatch cannot target the current island",
                    ));
                }
                if action_id.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.action_id"),
                        "cross_island_missing_action",
                        "non-empty target action id",
                        "empty",
                        "Specify the target action id on the target island",
                    ));
                }
                for (k, expr_str) in args {
                    if let Some(analysis) = check_expr_str(
                        &format!("{step_path}.args.{k}"),
                        expr_str,
                        EvalLevel::Row,
                        errors,
                    ) {
                        req_args.extend(analysis.arg_keys.iter().cloned());
                        form_keys.extend(analysis.form_keys.iter().cloned());
                        check_analysis_refs(
                            &format!("{step_path}.args.{k}"),
                            &analysis,
                            ir,
                            query_cols,
                            None,
                            true,
                            true,
                            errors,
                        );
                    }
                }
            }
            ActionStep::InsertCrossIslandRecord {
                target_island_id,
                entity,
                data,
            } => {
                if target_island_id.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.target_island_id"),
                        "cross_island_invalid_target",
                        "non-empty target island id",
                        "empty",
                        "Set `target_island_id` to another island's id",
                    ));
                } else if target_island_id == &ir.meta.island_id {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.target_island_id"),
                        "cross_island_self_reference",
                        "different island id",
                        target_island_id.clone(),
                        "Use `insert_record` instead of `insert_cross_island_record` for the current island",
                    ));
                }
                if entity.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{step_path}.entity"),
                        "cross_island_missing_entity",
                        "non-empty target entity id",
                        "empty",
                        "Specify the target entity id on the target island",
                    ));
                }
                for (field_name, expr_str) in data {
                    if let Some(analysis) = check_expr_str(
                        &format!("{step_path}.data.{field_name}"),
                        expr_str,
                        EvalLevel::Row,
                        errors,
                    ) {
                        req_args.extend(analysis.arg_keys.iter().cloned());
                        form_keys.extend(analysis.form_keys.iter().cloned());
                        check_analysis_refs(
                            &format!("{step_path}.data.{field_name}"),
                            &analysis,
                            ir,
                            query_cols,
                            None,
                            true,
                            true,
                            errors,
                        );
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_view_node_gate2(
    view_id: &str,
    node: &ViewNode,
    ir: &IslandIr,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    action_required_args: &BTreeMap<String, BTreeSet<String>>,
    action_form_keys: &BTreeMap<String, BTreeSet<String>>,
    list_item_cols: Option<&BTreeSet<String>>,
    form_entity: Option<&str>,
    view_used_params: &mut BTreeSet<String>,
    errors: &mut Vec<DiagnosticError>,
) {
    let path = format!("views.{view_id}.{}", node.id);

    crate::primitives_v10::validate_v10_node_fields_gate2(
        &path,
        ir,
        node,
        list_item_cols.is_some(),
        query_cols,
        errors,
    );

    match &node.kind {
        ViewNodeKind::Page {
            title,
            subtitle,
            toolbar,
            children,
            ..
        } => {
            check_view_template(
                &format!("{path}.title"),
                title,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            if let Some(sub) = subtitle {
                check_view_template(
                    &format!("{path}.subtitle"),
                    sub,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            for child in toolbar.iter().chain(children.iter()) {
                validate_view_node_gate2(
                    view_id,
                    child,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    form_entity,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::Section {
            title,
            subtitle,
            children,
            ..
        } => {
            if let Some(t) = title {
                check_view_template(
                    &format!("{path}.title"),
                    t,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(sub) = subtitle {
                check_view_template(
                    &format!("{path}.subtitle"),
                    sub,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            for child in children {
                validate_view_node_gate2(
                    view_id,
                    child,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    form_entity,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::VStack { children, .. }
        | ViewNodeKind::HStack { children, .. }
        | ViewNodeKind::MetricGrid { children, .. } => {
            for child in children {
                validate_view_node_gate2(
                    view_id,
                    child,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    form_entity,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::ActionChips {
            children,
            custom_label,
            custom_form,
        } => {
            if let Some(lbl) = custom_label {
                check_view_template(
                    &format!("{path}.custom_label"),
                    lbl,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            for child in children {
                validate_view_node_gate2(
                    view_id,
                    child,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    form_entity,
                    view_used_params,
                    errors,
                );
            }
            if let Some(cf) = custom_form.as_deref() {
                if !matches!(
                    cf.kind,
                    ViewNodeKind::Form {
                        mode: FormMode::Create,
                        ..
                    }
                ) {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{path}.custom_form"),
                        "invalid_action_chips_custom_form",
                        "Form with mode=create",
                        cf.kind.type_name(),
                        "`ActionChips.custom_form` must be a `form` node with `mode: \"create\"`",
                    ));
                }
                validate_view_node_gate2(
                    view_id,
                    cf,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    form_entity,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::MetricCard {
            label,
            value,
            subtitle,
            ..
        } => {
            check_view_template(
                &format!("{path}.label"),
                label,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            check_view_template(
                &format!("{path}.value"),
                value,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            if let Some(sub) = subtitle {
                check_view_template(
                    &format!("{path}.subtitle"),
                    sub,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::Chart {
            data,
            x,
            y,
            title,
            y_label,
            ..
        } => {
            if let Some(t) = title {
                check_view_template(
                    &format!("{path}.title"),
                    t,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(yl) = y_label {
                check_view_template(
                    &format!("{path}.y_label"),
                    yl,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            match parse_query_data_ref(data) {
                None => errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.data"),
                    "invalid_query_data_ref",
                    "queries.<query_id>",
                    data.clone(),
                    "Bind chart data to `queries.<query_id>`",
                )),
                Some(qid) => match query_cols.get(qid) {
                    None => errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{path}.data"),
                        "unknown_query",
                        "defined query id",
                        qid.to_string(),
                        "Reference a query defined in `queries`",
                    )),
                    Some(cols) => {
                        let avail: Vec<&str> = cols.iter().map(String::as_str).take(20).collect();
                        let avail_note = if avail.is_empty() {
                            String::new()
                        } else {
                            format!(" Available columns: {}", avail.join(", "))
                        };
                        if !cols.contains(x) {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.x"),
                                "unknown_query_column",
                                format!("column of queries.{qid}"),
                                x.clone(),
                                format!(
                                    "Ensure chart `x` matches `group_alias` or an output column of `queries.{qid}`.{avail_note}"
                                ),
                            ));
                        }
                        if !cols.contains(y) {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.y"),
                                "unknown_query_column",
                                format!("numeric column of queries.{qid}"),
                                y.clone(),
                                format!(
                                    "Ensure chart `y` matches an output column of `queries.{qid}`.{avail_note}"
                                ),
                            ));
                        }
                    }
                },
            }
        }
        ViewNodeKind::List {
            data,
            item_template,
            empty_state,
            on_delete,
            sortable,
            sort_field,
            sortable_filter_state_key,
            ..
        } => {
            let parsed_qid = parse_query_data_ref(data);
            let item_cols = match parsed_qid {
                None => {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{path}.data"),
                        "invalid_query_data_ref",
                        "queries.<query_id>",
                        data.clone(),
                        "Bind list data to `queries.<query_id>`",
                    ));
                    None
                }
                Some(qid) => match query_cols.get(qid) {
                    None => {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.data"),
                            "unknown_query",
                            "defined query id",
                            qid.to_string(),
                            "Reference a query defined in `queries`",
                        ));
                        None
                    }
                    Some(cols) => Some(cols),
                },
            };

            if *sortable {
                if let Some(qid) = parsed_qid {
                    if let Some(qspec) = ir.queries.get(qid) {
                        if qspec.source_island_id.is_some()
                            || qspec.group_by.is_some()
                            || !qspec.aggregate.is_empty()
                        {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.sortable"),
                                "invalid_list_sortable",
                                "local non-aggregated entity query",
                                format!("queries.{qid}"),
                                "Sortable lists must bind to a local, non-aggregated entity query",
                            ));
                        }
                        if qspec.limit.is_some() {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.sortable"),
                                "sortable_list_forbids_limit",
                                "query without limit",
                                format!("queries.{qid}.limit"),
                                "Remove `limit` from the query backing a `sortable: true` list",
                            ));
                        }
                        let sf = sort_field
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        match sf {
                            None => errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.sort_field"),
                                "invalid_list_sortable",
                                "numeric field name on target entity",
                                "missing sort_field",
                                "Provide `sort_field` referencing a numeric field when `sortable: true`",
                            )),
                            Some(sf_name) => {
                                let valid_num_field = ir
                                    .schema
                                    .entities
                                    .get(&qspec.entity)
                                    .and_then(|es| es.fields.get(sf_name))
                                    .is_some_and(|fs| fs.field_type == FieldType::Number);
                                if !valid_num_field {
                                    errors.push(DiagnosticError::sanitized(
                                        2,
                                        format!("{path}.sort_field"),
                                        "invalid_list_sortable",
                                        format!("number field on entity `{}`", qspec.entity),
                                        sf_name.to_string(),
                                        "Bind `sort_field` to a `number` field on the list entity",
                                    ));
                                }
                                let order_ok = qspec.order_by.as_ref().is_some_and(|ord| {
                                    ord.expr.trim() == sf_name
                                        && ord.direction == SortDirection::Asc
                                });
                                if !order_ok {
                                    errors.push(DiagnosticError::sanitized(
                                        2,
                                        format!("{path}.sortable"),
                                        "sortable_list_requires_asc_order_by",
                                        format!("order_by `{sf_name}` asc"),
                                        format!("queries.{qid}.order_by"),
                                        "Set `order_by` to `{ expr: sort_field, direction: \"asc\" }` on queries backing a sortable list",
                                    ));
                                }
                            }
                        }
                    }
                }
                if let Some(sk) = sortable_filter_state_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if !ir.state.contains_key(sk) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.sortable_filter_state_key"),
                            "unknown_state_key",
                            "key declared in `state`",
                            sk.to_string(),
                            "Bind `sortable_filter_state_key` to a key declared in `state`",
                        ));
                    }
                }
            }

            validate_view_node_gate2(
                view_id,
                item_template,
                ir,
                query_cols,
                action_required_args,
                action_form_keys,
                item_cols,
                form_entity,
                view_used_params,
                errors,
            );
            validate_view_node_gate2(
                view_id,
                empty_state,
                ir,
                query_cols,
                action_required_args,
                action_form_keys,
                list_item_cols,
                form_entity,
                view_used_params,
                errors,
            );
            if let Some(binding) = on_delete {
                validate_action_binding_gate2(
                    &format!("{path}.on_delete"),
                    binding,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::RecordRow {
            title,
            subtitle,
            trailing,
            badge,
            progress,
            on_tap,
            ..
        } => {
            check_view_template(
                &format!("{path}.title"),
                title,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            if let Some(sub) = subtitle {
                check_view_template(
                    &format!("{path}.subtitle"),
                    sub,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(tr) = trailing {
                check_view_template(
                    &format!("{path}.trailing"),
                    tr,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(b) = badge {
                check_view_template(
                    &format!("{path}.badge"),
                    b,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(p) = progress {
                check_view_template(
                    &format!("{path}.progress"),
                    p,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(binding) = on_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_tap"),
                    binding,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::EmptyState {
            title,
            subtitle,
            action,
            action_label,
            starter_prompts,
            ..
        } => {
            check_view_template(
                &format!("{path}.title"),
                title,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            if let Some(sub) = subtitle {
                check_view_template(
                    &format!("{path}.subtitle"),
                    sub,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(lbl) = action_label {
                check_view_template(
                    &format!("{path}.action_label"),
                    lbl,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(binding) = action {
                validate_action_binding_gate2(
                    &format!("{path}.action"),
                    binding,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(prompts) = starter_prompts {
                for (idx, item) in prompts.iter().enumerate() {
                    let Some(fid) = item
                        .target_form_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let target_form = ir.views.get(view_id).and_then(|root| root.find_node(fid));
                    let Some(ViewNodeKind::Form { entity, .. }) = target_form.map(|n| &n.kind)
                    else {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.starter_prompts[{idx}].target_form_id"),
                            "invalid_prompt_starter_prefill",
                            "id of a Form node in the same view",
                            fid.to_string(),
                            "Set `target_form_id` to an existing `form` node ID on the same view",
                        ));
                        continue;
                    };
                    if let Some(es) = ir.schema.entities.get(entity) {
                        for (field_name, val) in &item.prefill {
                            let Some(fspec) = es.fields.get(field_name) else {
                                errors.push(DiagnosticError::sanitized(
                                    2,
                                    format!("{path}.starter_prompts[{idx}].prefill.{field_name}"),
                                    "invalid_prompt_starter_prefill",
                                    format!("field of entity `{entity}`"),
                                    field_name.clone(),
                                    "Only prefill fields defined on the target form's entity",
                                ));
                                continue;
                            };
                            if fspec.system {
                                errors.push(DiagnosticError::sanitized(
                                    2,
                                    format!("{path}.starter_prompts[{idx}].prefill.{field_name}"),
                                    "invalid_prompt_starter_prefill",
                                    "non-system field",
                                    field_name.clone(),
                                    "PromptStarter `prefill` cannot set `system: true` fields",
                                ));
                                continue;
                            }
                            if !prefill_value_compatible(val, fspec) {
                                errors.push(DiagnosticError::sanitized(
                                    2,
                                    format!("{path}.starter_prompts[{idx}].prefill.{field_name}"),
                                    "invalid_prompt_starter_prefill",
                                    format!("valid {:?} value", fspec.field_type),
                                    val.type_name(),
                                    "Ensure `starter_prompts.prefill` values match field type and enum_values",
                                ));
                            }
                        }
                    }
                }
            }
        }
        ViewNodeKind::Text { content, .. } => {
            check_view_template(
                &format!("{path}.content"),
                content,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
        }
        ViewNodeKind::ChipItem {
            label,
            active,
            action,
            ..
        } => {
            check_view_template(
                &format!("{path}.label"),
                label,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            if let Some(act_expr) = active {
                if let Some(analysis) =
                    check_expr_str(&format!("{path}.active"), act_expr, EvalLevel::Row, errors)
                {
                    view_used_params.extend(analysis.param_keys.iter().cloned());
                    check_analysis_refs(
                        &format!("{path}.active"),
                        &analysis,
                        ir,
                        query_cols,
                        list_item_cols,
                        false,
                        false,
                        errors,
                    );
                }
            }
            validate_action_binding_gate2(
                &format!("{path}.action"),
                action,
                ir,
                query_cols,
                action_required_args,
                list_item_cols,
                view_used_params,
                errors,
            );
        }
        ViewNodeKind::Button {
            label,
            disabled,
            action,
            ..
        } => {
            check_view_template(
                &format!("{path}.label"),
                label,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            if let Some(dis_expr) = disabled {
                if let Some(analysis) = check_expr_str(
                    &format!("{path}.disabled"),
                    dis_expr,
                    EvalLevel::Row,
                    errors,
                ) {
                    view_used_params.extend(analysis.param_keys.iter().cloned());
                    check_analysis_refs(
                        &format!("{path}.disabled"),
                        &analysis,
                        ir,
                        query_cols,
                        list_item_cols,
                        false,
                        false,
                        errors,
                    );
                }
            }
            validate_action_binding_gate2(
                &format!("{path}.action"),
                action,
                ir,
                query_cols,
                action_required_args,
                list_item_cols,
                view_used_params,
                errors,
            );
        }
        ViewNodeKind::IconButton {
            label,
            disabled,
            action,
            ..
        } => {
            check_view_template(
                &format!("{path}.label"),
                label,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            if let Some(dis_expr) = disabled {
                if let Some(analysis) = check_expr_str(
                    &format!("{path}.disabled"),
                    dis_expr,
                    EvalLevel::Row,
                    errors,
                ) {
                    view_used_params.extend(analysis.param_keys.iter().cloned());
                    check_analysis_refs(
                        &format!("{path}.disabled"),
                        &analysis,
                        ir,
                        query_cols,
                        list_item_cols,
                        false,
                        false,
                        errors,
                    );
                }
            }
            validate_action_binding_gate2(
                &format!("{path}.action"),
                action,
                ir,
                query_cols,
                action_required_args,
                list_item_cols,
                view_used_params,
                errors,
            );
        }
        ViewNodeKind::SearchBar {
            state_key,
            placeholder,
        } => {
            match ir.state.get(state_key) {
                None => errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.state_key"),
                    "unknown_state_key",
                    "declared text key in `state`",
                    state_key.clone(),
                    "Declare the SearchBar `state_key` in `state`",
                )),
                Some(spec) if spec.field_type != FieldType::Text => {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{path}.state_key"),
                        "invalid_search_state_type",
                        "text",
                        crate::diagnostic::field_type_label(spec.field_type),
                        "SearchBar must bind to a `text` state field",
                    ));
                }
                _ => {}
            }
            if let Some(ph) = placeholder {
                check_view_template(
                    &format!("{path}.placeholder"),
                    ph,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::ProgressBar {
            label,
            current,
            target,
            subtitle,
            ..
        } => {
            if let Some(l) = label {
                check_view_template(
                    &format!("{path}.label"),
                    l,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(sub) = subtitle {
                check_view_template(
                    &format!("{path}.subtitle"),
                    sub,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            check_progress_numeric_spec(
                &format!("{path}.current"),
                current,
                false,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            check_progress_numeric_spec(
                &format!("{path}.target"),
                target,
                true,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
        }
        ViewNodeKind::SegmentedControl {
            state_key,
            label,
            options,
        } => {
            match ir.state.get(state_key) {
                None => errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.state_key"),
                    "unknown_state_key",
                    "declared text/enum key in `state`",
                    state_key.clone(),
                    "Declare the SegmentedControl `state_key` in `state`",
                )),
                Some(spec) if !matches!(spec.field_type, FieldType::Text | FieldType::Enum) => {
                    errors.push(DiagnosticError::sanitized(
                        2,
                        format!("{path}.state_key"),
                        "invalid_segmented_state_type",
                        "text or enum",
                        crate::diagnostic::field_type_label(spec.field_type),
                        "SegmentedControl must bind to a `text` or `enum` state field",
                    ));
                }
                Some(spec) => {
                    if let Some(default) = spec.default.as_str() {
                        if !options.iter().any(|o| o.value == default) {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.state_key"),
                                "segmented_default_not_in_options",
                                "state default equal to one option `value`",
                                "default not listed in options",
                                "Set the state `default` to one of the SegmentedControl option values",
                            ));
                        }
                    }
                }
            }
            if let Some(l) = label {
                check_view_template(
                    &format!("{path}.label"),
                    l,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            for (idx, opt) in options.iter().enumerate() {
                check_view_template(
                    &format!("{path}.options[{idx}].label"),
                    &opt.label,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::Form {
            entity,
            mode,
            record_id,
            submit_action,
            submit_label,
            trigger_label,
            ai_assist_label,
            children,
            ..
        } => {
            let entity_spec = ir.schema.entities.get(entity);
            if entity_spec.is_none() {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.entity"),
                    "unknown_entity",
                    "defined schema entity",
                    entity.clone(),
                    "Bind Form to an entity defined in `schema.entities`",
                ));
            }
            if let Some(rid) = record_id {
                check_view_template(
                    &format!("{path}.record_id"),
                    rid,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(lbl) = submit_label {
                check_view_template(
                    &format!("{path}.submit_label"),
                    lbl,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(lbl) = trigger_label {
                check_view_template(
                    &format!("{path}.trigger_label"),
                    lbl,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(lbl) = ai_assist_label {
                check_view_template(
                    &format!("{path}.ai_assist_label"),
                    lbl,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }

            if !ir.actions.contains_key(submit_action) {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.submit_action"),
                    "unknown_action",
                    "defined action id",
                    submit_action.clone(),
                    "Reference an action defined in `actions`",
                ));
            } else {
                if let Some(req) = action_required_args.get(submit_action) {
                    let unbound_count = req
                        .iter()
                        .filter(|arg| {
                            !(*mode == holm_ir::FormMode::Edit && arg.as_str() == "record_id")
                        })
                        .count();
                    if unbound_count > 0 {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.submit_action"),
                            "action_args_mismatch",
                            "submit_action with no unbound args.*",
                            format!("requires {unbound_count} args"),
                            "Form submit actions read `form.*`, not `args.*`",
                        ));
                    }
                }
                if let (Some(es), Some(fkeys)) = (entity_spec, action_form_keys.get(submit_action))
                {
                    for fk in fkeys {
                        if *mode == holm_ir::FormMode::Edit && fk == "_id" {
                            continue;
                        }
                        if !es.fields.contains_key(fk) {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.submit_action"),
                                "unknown_form_field_in_action",
                                format!("field of entity `{entity}`"),
                                format!("form.{fk}"),
                                "Ensure `form.*` references in `submit_action` match entity fields",
                            ));
                        }
                    }
                }
            }

            for child in children {
                validate_view_node_gate2(
                    view_id,
                    child,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    Some(entity.as_str()),
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::FieldInput {
            field,
            label,
            placeholder,
            ..
        } => {
            check_view_template(
                &format!("{path}.label"),
                label,
                ir,
                query_cols,
                list_item_cols,
                view_used_params,
                errors,
            );
            if let Some(ph) = placeholder {
                check_view_template(
                    &format!("{path}.placeholder"),
                    ph,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            match form_entity {
                None => errors.push(DiagnosticError::sanitized(
                    2,
                    &path,
                    "field_input_outside_form",
                    "FieldInput inside Form",
                    "outside Form",
                    "Place `field_input` inside a `form` container",
                )),
                Some(entity) => {
                    if let Some(es) = ir.schema.entities.get(entity) {
                        if !es.fields.contains_key(field) {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.field"),
                                "unknown_field",
                                format!("field of entity `{entity}`"),
                                field.clone(),
                                "Bind `field_input.field` to a field defined in the parent Form's entity",
                            ));
                        }
                    }
                }
            }
        }
        ViewNodeKind::HeatmapGrid {
            data,
            date_field,
            value_field,
            on_day_tap,
            ..
        } => {
            let item_cols =
                check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_time::validate_heatmap_columns_gate2(
                &path,
                date_field,
                value_field.as_deref(),
                item_cols,
                errors,
            );
            if let Some(b) = on_day_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_day_tap"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::LiveTimer { on_complete, .. } => {
            if let Some(b) = on_complete {
                validate_action_binding_gate2(
                    &format!("{path}.on_complete"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::Timeline {
            data,
            date_field,
            media_field,
            on_tap,
            empty_state,
            ..
        } => {
            let item_cols =
                check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_time::validate_timeline_columns_gate2(
                &path,
                date_field,
                media_field.as_deref(),
                item_cols,
                errors,
            );
            if let Some(b) = on_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_tap"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
            if let Some(empty) = empty_state {
                validate_view_node_gate2(
                    view_id,
                    empty,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    form_entity,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::CoverShelf {
            data,
            on_tap,
            empty_state,
            ..
        } => {
            let item_cols =
                check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_space::validate_space_primitive_gate2(
                &path, &node.kind, ir, query_cols, errors,
            );
            if let Some(b) = on_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_tap"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
            if let Some(empty) = empty_state {
                validate_view_node_gate2(
                    view_id,
                    empty,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    form_entity,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::KanbanBoard {
            data,
            on_move,
            on_tap,
            ..
        } => {
            let item_cols =
                check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_space::validate_space_primitive_gate2(
                &path, &node.kind, ir, query_cols, errors,
            );
            validate_action_binding_gate2(
                &format!("{path}.on_move"),
                on_move,
                ir,
                query_cols,
                action_required_args,
                item_cols.or(list_item_cols),
                view_used_params,
                errors,
            );
            if let Some(b) = on_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_tap"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::QuadrantBoard { data, on_tap, .. } => {
            let item_cols =
                check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_space::validate_space_primitive_gate2(
                &path, &node.kind, ir, query_cols, errors,
            );
            if let Some(b) = on_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_tap"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::StampGrid { data, on_stamp, .. } => {
            check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_gamify::validate_gamify_node_fields_gate2(
                &path, ir, &node.kind, query_cols, errors,
            );
            if let Some(b) = on_stamp {
                validate_action_binding_gate2(
                    &format!("{path}.on_stamp"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::RandomPicker { data, on_pick, .. } => {
            if let Some(d) = data {
                check_data_query_ref_gate2(&format!("{path}.data"), d, query_cols, errors);
            }
            crate::primitives_gamify::validate_gamify_node_fields_gate2(
                &path, ir, &node.kind, query_cols, errors,
            );
            if let Some(b) = on_pick {
                validate_action_binding_gate2(
                    &format!("{path}.on_pick"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::MediaGallery {
            data,
            on_tap,
            on_add,
            empty_state,
            ..
        } => {
            let item_cols =
                check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_gamify::validate_gamify_node_fields_gate2(
                &path, ir, &node.kind, query_cols, errors,
            );
            if let Some(b) = on_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_tap"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
            if let Some(b) = on_add {
                validate_action_binding_gate2(
                    &format!("{path}.on_add"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(empty) = empty_state {
                validate_view_node_gate2(
                    view_id,
                    empty,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    form_entity,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::ImagePinboard {
            data,
            on_pin_tap,
            on_pin_add,
            ..
        } => {
            let item_cols =
                check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_media_v5::validate_media_v5_node_fields_gate2(
                &path, ir, &node.kind, query_cols, errors,
            );
            if let Some(b) = on_pin_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_pin_tap"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
            if let Some(b) = on_pin_add {
                validate_action_binding_gate2(
                    &format!("{path}.on_pin_add"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::Filmstrip { data, on_tap, .. } => {
            let item_cols =
                check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_media_v5::validate_media_v5_node_fields_gate2(
                &path, ir, &node.kind, query_cols, errors,
            );
            if let Some(b) = on_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_tap"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::CompareSlider {
            data: Some(data), ..
        } => {
            let _ = check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            crate::primitives_media_v5::validate_media_v5_node_fields_gate2(
                &path, ir, &node.kind, query_cols, errors,
            );
        }
        ViewNodeKind::CompareSlider { data: None, .. } => {}
        ViewNodeKind::TactileDial {
            field,
            state_key,
            on_change,
            ..
        } => {
            crate::primitives_tactile::validate_tactile_dial_binding_gate2(
                &path,
                ir,
                form_entity,
                field.as_deref(),
                state_key.as_deref(),
                errors,
            );
            if let Some(b) = on_change {
                validate_action_binding_gate2(
                    &format!("{path}.on_change"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::LayoutFrame { children, .. } => {
            for child in children {
                validate_view_node_gate2(
                    view_id,
                    child,
                    ir,
                    query_cols,
                    action_required_args,
                    action_form_keys,
                    list_item_cols,
                    form_entity,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::VisualPlot { on_select, .. } => {
            if let Some(b) = on_select {
                validate_action_binding_gate2(
                    &format!("{path}.on_select"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::PebbleJar {
            data,
            on_pebble_tap,
            ..
        } => {
            let item_cols =
                check_data_query_ref_gate2(&format!("{path}.data"), data, query_cols, errors);
            if let Some(b) = on_pebble_tap {
                validate_action_binding_gate2(
                    &format!("{path}.on_pebble_tap"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::LivingScene { .. } => {}
        ViewNodeKind::CreativeCanvas {
            data,
            on_save_sketch,
            on_move_item,
            ..
        } => {
            let item_cols = data.as_deref().and_then(|d| {
                check_data_query_ref_gate2(&format!("{path}.data"), d, query_cols, errors)
            });
            if let Some(b) = on_save_sketch {
                validate_action_binding_gate2(
                    &format!("{path}.on_save_sketch"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
            if let Some(b) = on_move_item {
                validate_action_binding_gate2(
                    &format!("{path}.on_move_item"),
                    b,
                    ir,
                    query_cols,
                    action_required_args,
                    item_cols.or(list_item_cols),
                    view_used_params,
                    errors,
                );
            }
        }
        ViewNodeKind::CodeDiff {
            title,
            file_path,
            diff_text,
            before_text,
            after_text,
            ..
        } => {
            crate::primitives_dev::validate_dev_primitive_fields_gate2(
                &path, ir, &node.kind, query_cols, errors,
            );
            for (prop, tmpl) in [("title", title), ("file_path", file_path)] {
                if let Some(t) = tmpl {
                    check_view_template(
                        &format!("{path}.{prop}"),
                        t,
                        ir,
                        query_cols,
                        list_item_cols,
                        view_used_params,
                        errors,
                    );
                }
            }
            for (prop, tmpl) in [
                ("diff_text", diff_text),
                ("before_text", before_text),
                ("after_text", after_text),
            ] {
                if let Some(t) = tmpl {
                    let trimmed = t.trim();
                    if trimmed.starts_with("{{") && trimmed.ends_with("}}") {
                        check_view_template(
                            &format!("{path}.{prop}"),
                            trimmed,
                            ir,
                            query_cols,
                            list_item_cols,
                            view_used_params,
                            errors,
                        );
                    }
                }
            }
        }
        ViewNodeKind::LogStream { title, raw_log, .. } => {
            crate::primitives_dev::validate_dev_primitive_fields_gate2(
                &path, ir, &node.kind, query_cols, errors,
            );
            if let Some(t) = title {
                check_view_template(
                    &format!("{path}.title"),
                    t,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(t) = raw_log {
                let trimmed = t.trim();
                if trimmed.starts_with("{{") && trimmed.ends_with("}}") {
                    check_view_template(
                        &format!("{path}.raw_log"),
                        trimmed,
                        ir,
                        query_cols,
                        list_item_cols,
                        view_used_params,
                        errors,
                    );
                }
            }
        }
        ViewNodeKind::JsonTree {
            title, json_text, ..
        } => {
            crate::primitives_dev::validate_dev_primitive_fields_gate2(
                &path, ir, &node.kind, query_cols, errors,
            );
            if let Some(t) = title {
                check_view_template(
                    &format!("{path}.title"),
                    t,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
            if let Some(t) = json_text {
                let trimmed = t.trim();
                if trimmed.starts_with("{{") && trimmed.ends_with("}}") {
                    check_view_template(
                        &format!("{path}.json_text"),
                        trimmed,
                        ir,
                        query_cols,
                        list_item_cols,
                        view_used_params,
                        errors,
                    );
                }
            }
        }
        ViewNodeKind::ArtifactCanvas { title, .. }
        | ViewNodeKind::NodeGraph { title, .. }
        | ViewNodeKind::IntervalTrack { title, .. } => {
            if let Some(t) = title {
                check_view_template(
                    &format!("{path}.title"),
                    t,
                    ir,
                    query_cols,
                    list_item_cols,
                    view_used_params,
                    errors,
                );
            }
        }
    }
}

fn check_data_query_ref_gate2<'a>(
    path: &str,
    data: &str,
    query_cols: &'a BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) -> Option<&'a BTreeSet<String>> {
    let trimmed = data.trim();
    let Some(qid) = trimmed.strip_prefix("queries.") else {
        errors.push(DiagnosticError::sanitized(
            2,
            path,
            "invalid_data_ref",
            "queries.<query_id>",
            trimmed,
            "Bind `data` to `queries.<query_id>`",
        ));
        return None;
    };
    if let Some(cols) = query_cols.get(qid) {
        Some(cols)
    } else {
        errors.push(DiagnosticError::sanitized(
            2,
            path,
            "unknown_query",
            "defined query id",
            qid,
            "Define the referenced query inside `queries`",
        ));
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_action_binding_gate2(
    path: &str,
    binding: &ActionBinding,
    ir: &IslandIr,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    action_required_args: &BTreeMap<String, BTreeSet<String>>,
    list_item_cols: Option<&BTreeSet<String>>,
    view_used_params: &mut BTreeSet<String>,
    errors: &mut Vec<DiagnosticError>,
) {
    if !ir.actions.contains_key(&binding.action) {
        errors.push(DiagnosticError::sanitized(
            2,
            format!("{path}.action"),
            "unknown_action",
            "defined action id",
            binding.action.clone(),
            "Bind to an action defined in `actions`",
        ));
        return;
    }

    for (param_name, raw_expr) in &binding.params {
        let param_path = format!("{path}.params.{param_name}");
        let trimmed = raw_expr.trim();
        if trimmed.contains("{{") || trimmed.starts_with("expr(") {
            if let Some(analysis) =
                check_template_str(&param_path, raw_expr, EvalLevel::Row, errors)
            {
                view_used_params.extend(analysis.param_keys.iter().cloned());
                check_analysis_refs(
                    &param_path,
                    &analysis,
                    ir,
                    query_cols,
                    list_item_cols,
                    false,
                    false,
                    errors,
                );
            }
        } else if let Ok(ast) = parse_expr(trimmed) {
            match analyze_expr(&ast, EvalLevel::Row) {
                Ok(analysis) => {
                    view_used_params.extend(analysis.param_keys.iter().cloned());
                    check_analysis_refs(
                        &param_path,
                        &analysis,
                        ir,
                        query_cols,
                        list_item_cols,
                        false,
                        false,
                        errors,
                    );
                }
                Err(e) => {
                    errors.push(DiagnosticError::from_expr_error(2, &param_path, &e));
                }
            }
        }
    }

    if let Some(required) = action_required_args.get(&binding.action) {
        for req_arg in required {
            if !binding.params.contains_key(req_arg) {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.params"),
                    "missing_action_arg",
                    format!("param `{req_arg}` required by action `{}`", binding.action),
                    "missing",
                    "Pass every `args.<key>` required by the target ActionDef in `binding.params`",
                ));
            }
        }
    }
}

fn check_view_template(
    path: &str,
    tmpl: &str,
    ir: &IslandIr,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    list_item_cols: Option<&BTreeSet<String>>,
    view_used_params: &mut BTreeSet<String>,
    errors: &mut Vec<DiagnosticError>,
) {
    if looks_like_unwrapped_display_formula(tmpl) {
        errors.push(DiagnosticError::sanitized(
            2,
            path,
            "unwrapped_template_expr",
            "template expression wrapped in `{{...}}`",
            tmpl.trim().to_string(),
            "Wrap dynamic expressions referencing `queries.*`, `state.*`, or `item.*` in `{{...}}` so they evaluate instead of rendering raw formula text",
        ));
        return;
    }
    if let Some(analysis) = check_template_str(path, tmpl, EvalLevel::Row, errors) {
        view_used_params.extend(analysis.param_keys.iter().cloned());
        check_analysis_refs(
            path,
            &analysis,
            ir,
            query_cols,
            list_item_cols,
            false,
            false,
            errors,
        );
    }
}

/// Defense-in-depth Gate 2 lint: detects raw unwrapped `holm-expr` formulas in TemplateString
/// display fields referencing runtime scopes (`queries.`, `state.`, `item.`).
fn looks_like_unwrapped_display_formula(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("{{") || trimmed.contains("}}") {
        return false;
    }
    let has_runtime_scope = ["queries.", "state.", "item."].iter().any(|prefix| {
        let bytes = trimmed.as_bytes();
        let p = prefix.as_bytes();
        let mut i = 0usize;
        while i + p.len() <= bytes.len() {
            if &bytes[i..i + p.len()] == p {
                let before_ok =
                    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                let after_ok = i + p.len() < bytes.len()
                    && (bytes[i + p.len()].is_ascii_alphabetic() || bytes[i + p.len()] == b'_');
                if before_ok && after_ok {
                    return true;
                }
            }
            i += 1;
        }
        false
    });
    if !has_runtime_scope {
        return false;
    }
    match parse_expr(trimmed) {
        Ok(ast) => !matches!(ast, Expr::Literal(_)),
        Err(_) => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn check_analysis_refs(
    path: &str,
    analysis: &ExprAnalysis,
    ir: &IslandIr,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    allowed_fields: Option<&BTreeSet<String>>,
    allow_args: bool,
    allow_form: bool,
    errors: &mut Vec<DiagnosticError>,
) {
    for (qid, col) in &analysis.queries {
        match query_cols.get(qid) {
            None => errors.push(DiagnosticError::sanitized(
                2,
                path,
                "unknown_query_ref",
                "defined query id",
                format!("queries.{qid}.{col}"),
                "Reference a query defined in `queries`",
            )),
            Some(cols) if !cols.contains(col) => {
                let avail: Vec<&str> = cols.iter().map(String::as_str).take(20).collect();
                let hint = if avail.is_empty() {
                    format!("Query `queries.{qid}` produces no output columns; check its aggregate/compute/entity schema")
                } else {
                    format!(
                        "Reference a column produced by `queries.{qid}`. Available columns: {}",
                        avail.join(", ")
                    )
                };
                errors.push(DiagnosticError::sanitized(
                    2,
                    path,
                    "unknown_query_column",
                    format!("output column of `queries.{qid}`"),
                    format!("queries.{qid}.{col}"),
                    hint,
                ));
            }
            _ => {}
        }
    }

    for skey in &analysis.state_keys {
        if !ir.state.contains_key(skey) {
            errors.push(DiagnosticError::sanitized(
                2,
                path,
                "unknown_state_key",
                "declared key in `state`",
                format!("state.{skey}"),
                "Declare the state field in `state`",
            ));
        }
    }

    if let Some(fields) = allowed_fields {
        for fname in &analysis.field_names {
            if !fields.contains(fname) {
                let is_row_action_record_id = (path.ends_with(".params.record_id")
                    || path.ends_with(".params.id"))
                    && (path.contains(".on_delete.")
                        || path.contains(".on_tap.")
                        || path.contains(".item_template."));
                let avail: Vec<&str> = fields.iter().map(String::as_str).take(20).collect();
                let avail_str = avail.join(", ");
                let hint = if is_row_action_record_id {
                    format!(
                        "Use `item._id` for row primary key (not `record_id`/`id`). Available fields: {avail_str}"
                    )
                } else {
                    format!("Available fields in this scope: {avail_str}")
                };
                errors.push(DiagnosticError::sanitized(
                    2,
                    path,
                    "unknown_field_ref",
                    "valid field/column in current context",
                    fname.clone(),
                    hint,
                ));
            }
        }
    } else if !analysis.field_names.is_empty() {
        for fname in &analysis.field_names {
            let hint = if allow_form || allow_args {
                let mut suggestions: Vec<String> = Vec::new();
                if allow_form {
                    suggestions.push(format!("`form.{fname}` (form input)"));
                }
                if allow_args {
                    suggestions.push(format!("`args.{fname}` (action param)"));
                }
                if ir.state.contains_key(fname) {
                    suggestions.push(format!("`state.{fname}` (declared state)"));
                }
                let state_list: Vec<String> = ir
                    .state
                    .keys()
                    .take(8)
                    .map(|k| format!("state.{k}"))
                    .collect();
                let state_note = if state_list.is_empty() {
                    String::new()
                } else {
                    format!(" Declared state: {}.", state_list.join(", "))
                };
                format!(
                    "Bare identifier `{fname}` is unbound inside actions. Use {}.{}",
                    suggestions.join(" or "),
                    state_note
                )
            } else if path.ends_with(".record_id") {
                "In edit forms use `{{params.record_id}}` (template) matching `navigate.params`; inside `List.item_template` use `item._id`".to_string()
            } else if path.contains(".params.") {
                "In secondary views use `params.record_id` matching `navigate.params`; inside `List.item_template` use `item._id`".to_string()
            } else {
                "Row fields can only be referenced inside queries or `List.item_template` (row primary key is `item._id`; in edit views use `{{params.record_id}}` / `params.record_id`)".to_string()
            };
            let expected = if allow_form || allow_args {
                "namespaced path (`form.*` / `args.*` / `state.*` / `queries.*`)"
            } else {
                "namespaced path (`state.*` / `queries.*` / `params.*`)"
            };
            errors.push(DiagnosticError::sanitized(
                2,
                path,
                "unbound_field_ref",
                expected,
                fname.clone(),
                hint,
            ));
        }
    }

    if !allow_args {
        for arg in &analysis.arg_keys {
            errors.push(DiagnosticError::sanitized(
                2,
                path,
                "args_outside_action",
                "action context",
                format!("args.{arg}"),
                "`args.*` may only be referenced inside `actions`",
            ));
        }
    }

    if !allow_form {
        for fkey in &analysis.form_keys {
            errors.push(DiagnosticError::sanitized(
                2,
                path,
                "form_outside_action",
                "action context",
                format!("form.{fkey}"),
                "`form.*` may only be referenced inside `actions`",
            ));
        }
    }
}

/// Validates a `ProgressBar.current` / `ProgressBar.target` numeric spec.
///
/// Dual-branch like `ActionBinding.params`: specs containing `{{` / starting with `expr(` are
/// validated as templates; everything else is parsed as a bare expression (so a typo such as
/// `queries.today.total_ml` pointing at an unknown query is still caught). A statically
/// resolvable `target <= 0` is rejected as `invalid_progress_target`.
#[allow(clippy::too_many_arguments)]
fn check_progress_numeric_spec(
    path: &str,
    raw: &str,
    is_target: bool,
    ir: &IslandIr,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    list_item_cols: Option<&BTreeSet<String>>,
    view_used_params: &mut BTreeSet<String>,
    errors: &mut Vec<DiagnosticError>,
) {
    let trimmed = raw.trim();
    let analysis = if trimmed.contains("{{") || trimmed.starts_with("expr(") {
        check_template_str(path, raw, EvalLevel::Row, errors)
    } else {
        check_expr_str(path, trimmed, EvalLevel::Row, errors)
    };
    if let Some(analysis) = analysis {
        view_used_params.extend(analysis.param_keys.iter().cloned());
        check_analysis_refs(
            path,
            &analysis,
            ir,
            query_cols,
            list_item_cols,
            false,
            false,
            errors,
        );
    }
    if is_target {
        if let Some(value) = static_numeric_value(trimmed) {
            if value <= 0.0 {
                errors.push(DiagnosticError::sanitized(
                    2,
                    path,
                    "invalid_progress_target",
                    "target > 0",
                    format!("{value}"),
                    "Set ProgressBar `target` to a number greater than 0",
                ));
            }
        }
    }
}

/// Resolves a spec that is a plain numeric literal (optionally negated, optionally wrapped in a
/// single `{{ }}`) to its value; returns `None` for anything dynamic.
fn static_numeric_value(trimmed: &str) -> Option<f64> {
    let inner = match trimmed
        .strip_prefix("{{")
        .and_then(|r| r.strip_suffix("}}"))
    {
        Some(inner) if !inner.contains("{{") && !inner.contains("}}") => inner.trim(),
        Some(_) => return None,
        None => trimmed,
    };
    let ast = parse_expr_or_prefixed(inner).ok()?;
    literal_number(&ast)
}

fn literal_number(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::Literal(v) => v.as_f64(),
        Expr::Unary {
            op: holm_expr::UnaryOp::Neg,
            expr,
        } => literal_number(expr).map(|n| -n),
        Expr::Unary {
            op: holm_expr::UnaryOp::Pos,
            expr,
        } => literal_number(expr),
        _ => None,
    }
}

fn check_expr_str(
    path: &str,
    raw: &str,
    level: EvalLevel,
    errors: &mut Vec<DiagnosticError>,
) -> Option<ExprAnalysis> {
    let ast = match parse_expr_or_prefixed(raw) {
        Ok(ast) => ast,
        Err(e) => {
            errors.push(DiagnosticError::from_expr_error(2, path, &e));
            return None;
        }
    };
    match analyze_expr(&ast, level) {
        Ok(analysis) => Some(analysis),
        Err(e) => {
            errors.push(DiagnosticError::from_expr_error(2, path, &e));
            None
        }
    }
}

fn check_template_str(
    path: &str,
    tmpl: &str,
    level: EvalLevel,
    errors: &mut Vec<DiagnosticError>,
) -> Option<ExprAnalysis> {
    match analyze_template(tmpl, level) {
        Ok(analysis) => Some(analysis),
        Err(e) => {
            errors.push(DiagnosticError::from_expr_error(2, path, &e));
            None
        }
    }
}

fn collect_legacy_edit_forms_missing_record_id(
    view_id: &str,
    node: &ViewNode,
    out: &mut BTreeSet<(String, String)>,
) {
    if let ViewNodeKind::Form {
        mode: holm_ir::FormMode::Edit,
        record_id,
        ..
    } = &node.kind
    {
        if record_id
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
        {
            out.insert((view_id.to_string(), node.id.clone()));
        }
    }
    for (_, child) in node.all_child_nodes() {
        collect_legacy_edit_forms_missing_record_id(view_id, child, out);
    }
}

fn validate_edit_form_record_ids_gate2(
    view_id: &str,
    node: &ViewNode,
    allow_legacy_edit_form_without_record_id: bool,
    grandfathered_edit_forms: &BTreeSet<(String, String)>,
    errors: &mut Vec<DiagnosticError>,
) {
    if let ViewNodeKind::Form {
        mode: holm_ir::FormMode::Edit,
        record_id,
        ..
    } = &node.kind
    {
        let missing_or_empty = record_id
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty);
        let is_grandfathered = allow_legacy_edit_form_without_record_id
            || grandfathered_edit_forms.contains(&(view_id.to_string(), node.id.clone()));
        if missing_or_empty && !is_grandfathered {
            let path = format!("views.{view_id}.{}", node.id);
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{path}.record_id"),
                "edit_form_missing_record_id",
                "non-empty record_id template (e.g. \"{{params.record_id}}\")",
                "missing or empty record_id",
                "Edit forms must specify `record_id` (e.g. `\"{{params.record_id}}\"`) matching the navigate action params so the record hydrates and updates properly",
            ));
        }
    }
    for (_, child) in node.all_child_nodes() {
        validate_edit_form_record_ids_gate2(
            view_id,
            child,
            allow_legacy_edit_form_without_record_id,
            grandfathered_edit_forms,
            errors,
        );
    }
}

fn collect_field_input_ids(node: &ViewNode, out: &mut BTreeSet<String>) {
    if matches!(node.kind, ViewNodeKind::FieldInput { .. }) {
        out.insert(node.id.clone());
    }
    for (_, child) in node.all_child_nodes() {
        collect_field_input_ids(child, out);
    }
}

fn parse_query_data_ref(data: &str) -> Option<&str> {
    let trimmed = data.trim();
    let rest = trimmed.strip_prefix("queries.")?;
    if rest.is_empty() || rest.contains('.') {
        return None;
    }
    Some(rest)
}

fn parse_expr_or_prefixed(input: &str) -> Result<Expr, ExprError> {
    match parse_prefixed_expr(input)? {
        Some(expr) => Ok(expr),
        None => parse_expr(input),
    }
}

fn prefill_value_compatible(val: &HolmValue, spec: &FieldSpec) -> bool {
    match (spec.field_type, val) {
        (FieldType::Text, HolmValue::Text(_)) => true,
        (FieldType::Enum, HolmValue::Text(s)) => spec
            .enum_values
            .as_ref()
            .is_some_and(|vals| vals.iter().any(|v| v == s)),
        (FieldType::Number, HolmValue::Int(_)) => true,
        (FieldType::Number, HolmValue::Float(f)) => f.is_finite(),
        (FieldType::Bool, HolmValue::Bool(_)) => true,
        (FieldType::Timestamp, HolmValue::TimestampMs(_) | HolmValue::Int(_)) => true,
        _ => false,
    }
}

fn collect_action_data_form_keys(steps: &[ActionStep], entity: &str, out: &mut BTreeSet<String>) {
    for step in steps {
        match step {
            ActionStep::InsertRecord {
                entity: step_entity,
                data,
            }
            | ActionStep::UpdateRecord {
                entity: step_entity,
                data,
                ..
            } if step_entity == entity => {
                for expr_str in data.values() {
                    let trimmed = expr_str.trim();
                    let analysis = if trimmed.contains("{{") {
                        analyze_template(trimmed, EvalLevel::Row).ok()
                    } else {
                        parse_expr_or_prefixed(trimmed)
                            .ok()
                            .and_then(|expr| analyze_expr(&expr, EvalLevel::Row).ok())
                    };
                    if let Some(a) = analysis {
                        out.extend(a.form_keys);
                    }
                }
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                collect_action_data_form_keys(then, entity, out);
                collect_action_data_form_keys(else_steps, entity, out);
            }
            _ => {}
        }
    }
}

fn validate_system_fields_in_forms_gate2(
    view_id: &str,
    node: &ViewNode,
    candidate_ir: &IslandIr,
    base_ir: Option<&IslandIr>,
    errors: &mut Vec<DiagnosticError>,
) {
    if let ViewNodeKind::Form {
        entity,
        submit_action,
        children,
        ..
    } = &node.kind
    {
        if let Some(es) = candidate_ir.schema.entities.get(entity) {
            let base_view_root = base_ir.and_then(|b| b.views.get(view_id));
            // 1. Disallow FieldInput binding to `system: true` unless unchanged in `base_ir`.
            for child in children {
                validate_form_descendant_system_inputs(view_id, child, es, base_view_root, errors);
            }
            // 2. Disallow `form.<system_field>` inside `submit_action` InsertRecord/UpdateRecord data
            //    (including inside `coalesce(form.<system_field>, ...)`) unless form & action are unchanged in `base_ir`.
            let form_unchanged = base_view_root
                .and_then(|r| r.find_node(&node.id))
                .is_some_and(|base_node| base_node == node);
            let action_unchanged = base_ir
                .and_then(|b| b.actions.get(submit_action))
                .is_some_and(|base_act| candidate_ir.actions.get(submit_action) == Some(base_act));
            let grandfathered = form_unchanged && action_unchanged;
            if !grandfathered {
                if let Some(adef) = candidate_ir.actions.get(submit_action) {
                    let mut used_form_keys = BTreeSet::new();
                    collect_action_data_form_keys(&adef.steps, entity, &mut used_form_keys);
                    for fk in used_form_keys {
                        if es.fields.get(&fk).is_some_and(|f| f.system) {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("views.{view_id}.{}.submit_action", node.id),
                                "system_field_in_form_action",
                                "omit engine-managed system fields from form submit actions",
                                format!("form.{fk}"),
                                "Remove `form.<system_field>` references from form `insert_record`/`update_record`; the runtime manages `system: true` fields automatically",
                            ));
                        }
                    }
                }
            }
        }
    }

    for (_, child) in node.all_child_nodes() {
        validate_system_fields_in_forms_gate2(view_id, child, candidate_ir, base_ir, errors);
    }
}

fn validate_form_descendant_system_inputs(
    view_id: &str,
    node: &ViewNode,
    entity_spec: &EntitySpec,
    base_view_root: Option<&ViewNode>,
    errors: &mut Vec<DiagnosticError>,
) {
    if let ViewNodeKind::FieldInput { field, .. } = &node.kind {
        if entity_spec.fields.get(field).is_some_and(|f| f.system) {
            let grandfathered = base_view_root
                .and_then(|r| r.find_node(&node.id))
                .is_some_and(|base_node| {
                    matches!(&base_node.kind, ViewNodeKind::FieldInput { field: bf, .. } if bf == field)
                });
            if !grandfathered {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("views.{view_id}.{}.field", node.id),
                    "system_field_in_form",
                    "non-system field",
                    field.clone(),
                    "Fields marked `system: true` are engine-managed and cannot be bound to a `field_input`",
                ));
            }
        }
        return;
    }
    if matches!(node.kind, ViewNodeKind::Form { .. }) {
        return;
    }
    for (_, child) in node.all_child_nodes() {
        validate_form_descendant_system_inputs(view_id, child, entity_spec, base_view_root, errors);
    }
}
