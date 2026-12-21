use std::collections::{BTreeMap, BTreeSet};

use holm_expr::{
    analyze_expr, analyze_template, parse_expr, parse_prefixed_expr, EvalLevel, Expr, ExprAnalysis,
    ExprError,
};
use holm_ir::{
    ActionBinding, ActionDef, ActionStep, BucketFillSpec, FieldType, IslandIr, QuerySpec, ViewNode,
    ViewNodeKind,
};
use holm_runtime::{
    query_output_columns, topological_query_order, validate_reminders, RuntimeError,
};

use crate::diagnostic::DiagnosticError;

/// Runs Gate 2: static expression analysis, two-level context rules, reference integrity,
/// cross-query DAG cycle detection, caller-vs-action arg matching, and schema backward compatibility.
pub fn run_gate2(
    base_ir: Option<&IslandIr>,
    candidate_ir: &IslandIr,
    errors: &mut Vec<DiagnosticError>,
) {
    // 1. Precompute query output columns for cross-query, view, and action checks.
    let mut query_cols: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (qid, qspec) in &candidate_ir.queries {
        let entity_spec = candidate_ir.schema.entities.get(&qspec.entity);
        query_cols.insert(qid.clone(), query_output_columns(qspec, entity_spec));
    }

    // 2. Validate every query's expressions, field/state/query refs, and compute DAG.
    for (qid, qspec) in &candidate_ir.queries {
        validate_query_gate2(qid, qspec, candidate_ir, &query_cols, errors);
    }

    // 3. Cross-query DAG cycle check.
    if let Err(err) = topological_query_order(&candidate_ir.queries) {
        if matches!(err, RuntimeError::QueryCycle { .. }) {
            errors.push(DiagnosticError::from_runtime_error(
                2, "queries", None, &err,
            ));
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

    // 5. Validate all views, bindings, args matching, and route params.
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
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    let base_path = format!("queries.{qid}");
    if let Some(ref source_id) = spec.source_island_id {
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
        // Check chaining: disallow depending on another cross-island query (max hop = 1).
        for (col, agg_raw) in &spec.aggregate {
            let path = format!("{base_path}.aggregate.{col}");
            if let Some(analysis) = check_expr_str(&path, agg_raw, EvalLevel::Group, errors) {
                for (dep, _col) in &analysis.queries {
                    if ir
                        .queries
                        .get(dep)
                        .is_some_and(|q| q.source_island_id.is_some())
                    {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            path.clone(),
                            "cross_island_depth_exceeded",
                            "local query or direct cross-island query",
                            dep.clone(),
                            "Cross-island queries cannot chain on another cross-island query",
                        ));
                    }
                }
            }
        }
        // Cross-island entity schema is resolved lazily at runtime with graceful degradation.
        return;
    }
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

    let mut entity_cols: BTreeSet<String> = entity_spec.fields.keys().cloned().collect();
    entity_cols.insert("_id".to_string());
    entity_cols.insert("_created_at".to_string());
    entity_cols.insert("_updated_at".to_string());

    if let Some(ref filter) = spec.filter {
        let path = format!("{base_path}.filter");
        if let Some(analysis) = check_expr_str(&path, filter, EvalLevel::Row, errors) {
            check_analysis_refs(
                &path,
                &analysis,
                ir,
                query_cols,
                Some(&entity_cols),
                false,
                false,
                errors,
            );
        }
    }

    if let Some(ref group_by) = spec.group_by {
        let path = format!("{base_path}.group_by");
        if let Some(analysis) = check_expr_str(&path, group_by, EvalLevel::Row, errors) {
            check_analysis_refs(
                &path,
                &analysis,
                ir,
                query_cols,
                Some(&entity_cols),
                false,
                false,
                errors,
            );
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
                if let Some(f) = field {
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
            check_analysis_refs(
                &path,
                &analysis,
                ir,
                query_cols,
                Some(&entity_cols),
                false,
                false,
                errors,
            );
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
                check_analysis_refs(
                    &path,
                    &analysis,
                    ir,
                    query_cols,
                    Some(&entity_cols),
                    false,
                    false,
                    errors,
                );
            }
            Ok(analysis) => {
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
            }
            Err(ExprError::RowFieldOutsideAggregate { .. }) => {
                if let Some(analysis) = check_expr_str(&path, comp_raw, EvalLevel::Row, errors) {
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
        }
    }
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
        | ViewNodeKind::MetricGrid { children, .. }
        | ViewNodeKind::ActionChips { children } => {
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
                        if !cols.contains(x) {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.x"),
                                "unknown_query_column",
                                format!("column of queries.{qid}"),
                                x.clone(),
                                "Ensure chart `x` matches `group_alias` or an output column of the query",
                            ));
                        }
                        if !cols.contains(y) {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("{path}.y"),
                                "unknown_query_column",
                                format!("numeric column of queries.{qid}"),
                                y.clone(),
                                "Ensure chart `y` matches an output column of the query",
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
            ..
        } => {
            let item_cols = match parse_query_data_ref(data) {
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
            Some(cols) if !cols.contains(col) => errors.push(DiagnosticError::sanitized(
                2,
                path,
                "unknown_query_column",
                format!("output column of `queries.{qid}`"),
                format!("queries.{qid}.{col}"),
                "Reference a column produced by the target query",
            )),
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
