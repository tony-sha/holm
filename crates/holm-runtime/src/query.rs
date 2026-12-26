use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, TimeZone};
use holm_expr::{
    analyze_expr, eval_group_str, eval_row, eval_row_str, parse_expr, parse_prefixed_expr,
    BinaryOp, EvalClock, EvalLevel, Expr, ExprError, ExprValue, PathRef, RefreshPolicy,
};
use holm_ir::{
    BucketFillSpec, EntitySpec, HolmValue, IslandIr, OrderSpec, QuerySpec, SortDirection,
};
use holm_storage::{HolmStorage, IndexSlotBinding, RecordFilter};
use serde::{Deserialize, Serialize};

use crate::error::RuntimeError;
use crate::value::{
    entity_index_binding, expr_to_holm, holm_map_to_expr, hydrate_record, resolve_view_state,
    validate_clock,
};

/// Default maximum row count returned by a query when `limit` is omitted.
pub const DEFAULT_QUERY_LIMIT: usize = 500;

/// Structured degradation status for a cross-island read-only query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueryDegradationStatus {
    #[default]
    None,
    TargetIslandMissing,
    TargetEntityMissing,
    TargetFieldMissing,
    TargetSchemaIncompatible,
}

/// Structured degradation metadata attached when a cross-island query cannot be fulfilled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryDegradation {
    pub query_id: String,
    pub status: QueryDegradationStatus,
    pub target_island_id: String,
    pub target_entity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_field: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_empty_label: Option<String>,
}

/// Evaluated output of all queries in an [`IslandIr`], preserving per-query rows, scalar projections, and refresh policy.
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedQueries {
    pub rows_by_query: BTreeMap<String, Vec<BTreeMap<String, HolmValue>>>,
    pub scalar_by_query: BTreeMap<String, BTreeMap<String, ExprValue>>,
    pub degradation_by_query: BTreeMap<String, QueryDegradation>,
    pub refresh_policy: RefreshPolicy,
    pub execution_order: Vec<String>,
}

impl EvaluatedQueries {
    /// Returns rows for `query_id`, or `None` if unknown.
    #[must_use]
    pub fn rows(&self, query_id: &str) -> Option<&[BTreeMap<String, HolmValue>]> {
        self.rows_by_query.get(query_id).map(Vec::as_slice)
    }

    /// Returns degradation metadata for `query_id` if a cross-island query degraded gracefully.
    #[must_use]
    pub fn degradation(&self, query_id: &str) -> Option<&QueryDegradation> {
        self.degradation_by_query.get(query_id)
    }
}

/// Evaluates all queries in `ir` following cross-query DAG topological order.
pub fn evaluate_queries(
    ir: &IslandIr,
    storage: &HolmStorage,
    island_id: &str,
    view_state: &BTreeMap<String, HolmValue>,
    route_params: &BTreeMap<String, HolmValue>,
    clock: EvalClock,
) -> Result<EvaluatedQueries, RuntimeError> {
    validate_clock(clock)?;

    let effective_state = resolve_view_state(&ir.state, view_state);
    let state_expr = holm_map_to_expr(&effective_state)?;
    let params_expr = holm_map_to_expr(route_params)?;

    let order = topological_query_order(&ir.queries)?;
    let mut rows_by_query = BTreeMap::new();
    let mut scalar_by_query: BTreeMap<String, BTreeMap<String, ExprValue>> = BTreeMap::new();
    let mut degradation_by_query: BTreeMap<String, QueryDegradation> = BTreeMap::new();
    let mut total_policy = RefreshPolicy::OnMutationOnly;

    for qid in &order {
        let spec = &ir.queries[qid];
        let (rows, policy, degradation) = if let Some(raw_target) = &spec.source_island_id {
            evaluate_cross_island_query(
                qid,
                spec,
                raw_target.trim(),
                ir,
                storage,
                island_id,
                &state_expr,
                &params_expr,
                &scalar_by_query,
                clock,
            )
        } else {
            let (rows, policy) = evaluate_single_query(
                qid,
                spec,
                ir,
                storage,
                island_id,
                &state_expr,
                &params_expr,
                &scalar_by_query,
                clock,
            )?;
            (rows, policy, None)
        };
        total_policy = total_policy.merge(policy);

        if let Some(deg) = degradation {
            degradation_by_query.insert(qid.clone(), deg);
        } else if let Some(first_row) = rows.first() {
            scalar_by_query.insert(qid.clone(), holm_map_to_expr(first_row)?);
        }
        rows_by_query.insert(qid.clone(), rows);
    }

    Ok(EvaluatedQueries {
        rows_by_query,
        scalar_by_query,
        degradation_by_query,
        refresh_policy: total_policy,
        execution_order: order,
    })
}

/// Computes a deterministic topological execution order for `queries`, detecting any dependency cycle.
pub fn topological_query_order(
    queries: &BTreeMap<String, QuerySpec>,
) -> Result<Vec<String>, RuntimeError> {
    let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut dependents: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for qid in queries.keys() {
        deps.insert(qid.clone(), BTreeSet::new());
        dependents.insert(qid.clone(), BTreeSet::new());
    }

    for (qid, spec) in queries {
        let mut refs = BTreeSet::new();
        collect_query_refs_in_spec(spec, &mut refs)?;
        for dep in refs {
            if dep == *qid {
                return Err(RuntimeError::QueryCycle {
                    cycle: vec![qid.clone(), dep],
                });
            }
            if queries.contains_key(&dep) {
                deps.get_mut(qid).expect("qid present").insert(dep.clone());
                dependents
                    .get_mut(&dep)
                    .expect("dep present")
                    .insert(qid.clone());
            }
        }
    }

    let mut ready: BTreeSet<String> = deps
        .iter()
        .filter_map(|(qid, d)| {
            if d.is_empty() {
                Some(qid.clone())
            } else {
                None
            }
        })
        .collect();
    let mut order = Vec::with_capacity(queries.len());

    while let Some(qid) = ready.pop_first() {
        order.push(qid.clone());
        if let Some(children) = dependents.get(&qid) {
            for child in children {
                if let Some(child_deps) = deps.get_mut(child) {
                    child_deps.remove(&qid);
                    if child_deps.is_empty() {
                        ready.insert(child.clone());
                    }
                }
            }
        }
    }

    if order.len() != queries.len() {
        let remaining: Vec<String> = deps
            .into_iter()
            .filter_map(|(qid, d)| if d.is_empty() { None } else { Some(qid) })
            .collect();
        return Err(RuntimeError::QueryCycle { cycle: remaining });
    }

    Ok(order)
}

fn collect_query_refs_in_spec(
    spec: &QuerySpec,
    out: &mut BTreeSet<String>,
) -> Result<(), RuntimeError> {
    let mut exprs: Vec<(&str, &str)> = Vec::new();
    if let Some(f) = &spec.filter {
        exprs.push(("filter", f));
    }
    if let Some(g) = &spec.group_by {
        exprs.push(("group_by", g));
    }
    for (col, agg) in &spec.aggregate {
        exprs.push((col, agg));
    }
    for (col, comp) in &spec.compute {
        exprs.push((col, comp));
    }
    if let Some(order) = &spec.order_by {
        exprs.push(("order_by", &order.expr));
    }

    for (ctx, raw) in exprs {
        let expr = parse_query_expr(raw).map_err(|e| RuntimeError::Expr {
            context: format!("query {ctx}"),
            source: e,
        })?;
        collect_expr_query_deps(&expr, out);
    }
    Ok(())
}

fn collect_expr_query_deps(expr: &Expr, out: &mut BTreeSet<String>) {
    match expr {
        Expr::Literal(_) => {}
        Expr::Path(PathRef::Query { query_id, .. }) => {
            out.insert(query_id.clone());
        }
        Expr::Path(_) => {}
        Expr::Unary { expr, .. } => collect_expr_query_deps(expr, out),
        Expr::Binary { left, right, .. } => {
            collect_expr_query_deps(left, out);
            collect_expr_query_deps(right, out);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            collect_expr_query_deps(cond, out);
            collect_expr_query_deps(then_expr, out);
            collect_expr_query_deps(else_expr, out);
        }
        Expr::Call { args, .. } => {
            for arg in args {
                collect_expr_query_deps(arg, out);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_cross_island_query(
    qid: &str,
    spec: &QuerySpec,
    target_island_id: &str,
    caller_ir: &IslandIr,
    storage: &HolmStorage,
    caller_island_id: &str,
    state_expr: &BTreeMap<String, ExprValue>,
    params_expr: &BTreeMap<String, ExprValue>,
    scalar_queries: &BTreeMap<String, BTreeMap<String, ExprValue>>,
    clock: EvalClock,
) -> (
    Vec<BTreeMap<String, HolmValue>>,
    RefreshPolicy,
    Option<QueryDegradation>,
) {
    let make_deg =
        |status: QueryDegradationStatus, missing_field: Option<String>, message: String| {
            (
                Vec::new(),
                RefreshPolicy::OnMutationOnly,
                Some(QueryDegradation {
                    query_id: qid.to_string(),
                    status,
                    target_island_id: target_island_id.to_string(),
                    target_entity: spec.entity.clone(),
                    missing_field,
                    message,
                    fallback_empty_label: spec.fallback_empty_label.clone(),
                }),
            )
        };

    if target_island_id.is_empty() {
        return make_deg(
            QueryDegradationStatus::TargetIslandMissing,
            None,
            format!("跨岛查询 `{qid}` 未指定有效的源小岛 ID"),
        );
    }

    // Disallow self-referencing cross-island queries (prevents trivial cycles).
    if target_island_id == caller_island_id || target_island_id == caller_ir.meta.island_id {
        return make_deg(
            QueryDegradationStatus::TargetSchemaIncompatible,
            None,
            format!("跨岛查询 `{qid}` 不能引用当前小岛 `{target_island_id}`"),
        );
    }

    // Max hop = 1: disallow chaining a cross-island query on top of another cross-island query.
    let mut deps = BTreeSet::new();
    if collect_query_refs_in_spec(spec, &mut deps).is_ok() {
        for dep in &deps {
            if let Some(dep_spec) = caller_ir.queries.get(dep) {
                if dep_spec.source_island_id.is_some() {
                    return make_deg(
                        QueryDegradationStatus::TargetSchemaIncompatible,
                        None,
                        format!("跨岛查询 `{qid}` 不能链式依赖另一个跨岛查询 `{dep}`"),
                    );
                }
            }
        }
    }

    // Load target island head IR strictly read-only; never evaluate target island's queries.
    let target_head = match storage.get_head_revision(target_island_id) {
        Ok(rev) => rev,
        Err(_) => {
            return make_deg(
                QueryDegradationStatus::TargetIslandMissing,
                None,
                spec.fallback_empty_label
                    .clone()
                    .unwrap_or_else(|| format!("源小岛「{target_island_id}」已移除或暂不可用")),
            );
        }
    };

    let target_ir: IslandIr = match serde_json::from_str(&target_head.ir_json) {
        Ok(ir) => ir,
        Err(_) => {
            return make_deg(
                QueryDegradationStatus::TargetSchemaIncompatible,
                None,
                format!("源小岛「{target_island_id}」的结构定义无法解析"),
            );
        }
    };

    let Some(target_entity_spec) = target_ir.schema.entities.get(&spec.entity) else {
        return make_deg(
            QueryDegradationStatus::TargetEntityMissing,
            None,
            spec.fallback_empty_label.clone().unwrap_or_else(|| {
                format!(
                    "源小岛「{}」中已不存在实体 `{}`",
                    target_ir.meta.name, spec.entity
                )
            }),
        );
    };

    // Validate referenced fields against the target entity schema before execution.
    if let Some(missing) = find_missing_cross_island_field(spec, target_entity_spec) {
        return make_deg(
            QueryDegradationStatus::TargetFieldMissing,
            Some(missing.clone()),
            spec.fallback_empty_label.clone().unwrap_or_else(|| {
                format!(
                    "源小岛「{}」的实体 `{}` 已变更，缺少字段 `{missing}`",
                    target_ir.meta.name, spec.entity
                )
            }),
        );
    }

    match evaluate_single_query(
        qid,
        spec,
        &target_ir,
        storage,
        target_island_id,
        state_expr,
        params_expr,
        scalar_queries,
        clock,
    ) {
        Ok((rows, policy)) => (rows, policy, None),
        Err(RuntimeError::EntityNotFound { .. }) => make_deg(
            QueryDegradationStatus::TargetEntityMissing,
            None,
            spec.fallback_empty_label.clone().unwrap_or_else(|| {
                format!(
                    "源小岛「{}」中已不存在实体 `{}`",
                    target_ir.meta.name, spec.entity
                )
            }),
        ),
        Err(err) => make_deg(
            QueryDegradationStatus::TargetSchemaIncompatible,
            None,
            spec.fallback_empty_label.clone().unwrap_or_else(|| {
                format!(
                    "源小岛「{}」的数据结构与当前聚合查询不兼容：{err}",
                    target_ir.meta.name
                )
            }),
        ),
    }
}

fn find_missing_cross_island_field(spec: &QuerySpec, entity_spec: &EntitySpec) -> Option<String> {
    let mut base_fields: BTreeSet<&str> =
        ["_id", "_created_at", "_updated_at"].into_iter().collect();
    for k in entity_spec.fields.keys() {
        base_fields.insert(k.as_str());
    }

    let check_expr_fields = |raw: &str, allowed: &BTreeSet<String>| -> Option<String> {
        let ast = parse_query_expr(raw).ok()?;
        let mut refs = BTreeSet::new();
        collect_field_refs(&ast, &mut refs);
        refs.into_iter().find(|f| !allowed.contains(f))
    };

    let base_owned: BTreeSet<String> = base_fields.iter().map(|s| (*s).to_string()).collect();

    if let Some(ref f) = spec.filter {
        if let Some(missing) = check_expr_fields(f, &base_owned) {
            return Some(missing);
        }
    }
    if let Some(ref g) = spec.group_by {
        if let Some(missing) = check_expr_fields(g, &base_owned) {
            return Some(missing);
        }
    }
    if let Some(BucketFillSpec::LastNDays {
        field: Some(ref f), ..
    }) = spec.fill_empty_buckets
    {
        if !base_owned.contains(f) {
            return Some(f.clone());
        }
    }
    for agg_raw in spec.aggregate.values() {
        if let Some(missing) = check_expr_fields(agg_raw, &base_owned) {
            return Some(missing);
        }
    }

    let output_cols = query_output_columns(spec, Some(entity_spec));
    let mut compute_allowed = output_cols.clone();
    compute_allowed.extend(base_owned.iter().cloned());
    for comp_raw in spec.compute.values() {
        if let Some(missing) = check_expr_fields(comp_raw, &compute_allowed) {
            return Some(missing);
        }
    }

    if let Some(ref order) = spec.order_by {
        if let Some(missing) = check_expr_fields(&order.expr, &output_cols) {
            return Some(missing);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn evaluate_single_query(
    qid: &str,
    spec: &QuerySpec,
    ir: &IslandIr,
    storage: &HolmStorage,
    island_id: &str,
    state_expr: &BTreeMap<String, ExprValue>,
    params_expr: &BTreeMap<String, ExprValue>,
    scalar_queries: &BTreeMap<String, BTreeMap<String, ExprValue>>,
    clock: EvalClock,
) -> Result<(Vec<BTreeMap<String, HolmValue>>, RefreshPolicy), RuntimeError> {
    let entity_spec =
        ir.schema
            .entities
            .get(&spec.entity)
            .ok_or_else(|| RuntimeError::EntityNotFound {
                entity: spec.entity.clone(),
            })?;

    let mut refresh_policy = RefreshPolicy::OnMutationOnly;
    let binding = entity_index_binding(entity_spec);

    // Stage 1: Index-pushdown Scan
    let filter_ast = match &spec.filter {
        Some(raw) => {
            let ast = parse_query_expr(raw).map_err(|e| RuntimeError::Expr {
                context: format!("queries.{qid}.filter"),
                source: e,
            })?;
            let analysis = analyze_expr(&ast, EvalLevel::Row).map_err(|e| RuntimeError::Expr {
                context: format!("queries.{qid}.filter"),
                source: e,
            })?;
            refresh_policy = refresh_policy.merge(analysis.refresh_policy);
            Some(ast)
        }
        None => None,
    };

    let pushdown_filter = build_index_pushdown_filter(
        filter_ast.as_ref(),
        &binding,
        state_expr,
        params_expr,
        scalar_queries,
        clock,
    );

    let stored_records = storage.list_records(island_id, &spec.entity, Some(&pushdown_filter))?;

    // Stage 2: RowContext Filter
    let mut filtered_rows: Vec<BTreeMap<String, HolmValue>> = Vec::new();
    for rec in &stored_records {
        let row = hydrate_record(rec, &spec.entity, entity_spec)?;
        if let Some(ref ast) = filter_ast {
            let mut row_ctx = holm_expr::RowEvalContext::new(clock);
            row_ctx.fields = holm_map_to_expr(&row)?;
            row_ctx.state = state_expr.clone();
            row_ctx.params = params_expr.clone();
            row_ctx.queries = scalar_queries.clone();

            let passed = eval_row(ast, &row_ctx).map_err(|e| RuntimeError::Expr {
                context: format!("queries.{qid}.filter"),
                source: e,
            })?;
            match passed {
                ExprValue::Bool(true) => filtered_rows.push(row),
                ExprValue::Bool(false) | ExprValue::Null => {}
                other => {
                    return Err(RuntimeError::Expr {
                        context: format!("queries.{qid}.filter"),
                        source: ExprError::TypeMismatch {
                            context: "query filter".to_string(),
                            expected: "bool".to_string(),
                            actual: other.type_name().to_string(),
                        },
                    });
                }
            }
        } else {
            filtered_rows.push(row);
        }
    }

    // Stage 3 & 4: GroupBy + fill_empty_buckets + Aggregate + Compute
    let mut output_rows = if let Some(ref group_by_raw) = spec.group_by {
        let group_expr = parse_query_expr(group_by_raw).map_err(|e| RuntimeError::Expr {
            context: format!("queries.{qid}.group_by"),
            source: e,
        })?;
        let analysis =
            analyze_expr(&group_expr, EvalLevel::Row).map_err(|e| RuntimeError::Expr {
                context: format!("queries.{qid}.group_by"),
                source: e,
            })?;
        refresh_policy = refresh_policy.merge(analysis.refresh_policy);

        let group_alias = spec.group_alias.as_deref().unwrap_or("_group");
        let mut groups: BTreeMap<String, (HolmValue, Vec<BTreeMap<String, HolmValue>>)> =
            BTreeMap::new();

        for row in filtered_rows {
            let mut row_ctx = holm_expr::RowEvalContext::new(clock);
            row_ctx.fields = holm_map_to_expr(&row)?;
            row_ctx.state = state_expr.clone();
            row_ctx.params = params_expr.clone();
            row_ctx.queries = scalar_queries.clone();

            let key_val =
                expr_to_holm(
                    &eval_row(&group_expr, &row_ctx).map_err(|e| RuntimeError::Expr {
                        context: format!("queries.{qid}.group_by"),
                        source: e,
                    })?,
                );
            let bucket_id = bucket_sort_key(&key_val);
            groups
                .entry(bucket_id)
                .or_insert_with(|| (key_val, Vec::new()))
                .1
                .push(row);
        }

        if let Some(ref fill_spec) = spec.fill_empty_buckets {
            apply_fill_empty_buckets(fill_spec, clock, &mut groups)?;
        }

        let mut out = Vec::with_capacity(groups.len());
        for (_bucket_id, (bucket_val, group_rows)) in groups {
            let is_empty_bucket = group_rows.is_empty();
            let mut out_row = BTreeMap::new();
            out_row.insert("_group_key".to_string(), bucket_val.clone());
            out_row.insert(group_alias.to_string(), bucket_val);

            let agg_policy = evaluate_aggregates_and_compute(
                qid,
                spec,
                &group_rows,
                is_empty_bucket && spec.fill_empty_buckets.is_some(),
                state_expr,
                params_expr,
                scalar_queries,
                clock,
                &mut out_row,
            )?;
            refresh_policy = refresh_policy.merge(agg_policy);
            out.push(out_row);
        }
        out
    } else if !spec.aggregate.is_empty() {
        let mut out_row = BTreeMap::new();
        let agg_policy = evaluate_aggregates_and_compute(
            qid,
            spec,
            &filtered_rows,
            false,
            state_expr,
            params_expr,
            scalar_queries,
            clock,
            &mut out_row,
        )?;
        refresh_policy = refresh_policy.merge(agg_policy);
        vec![out_row]
    } else {
        // Non-grouped row query; apply any row-level `compute` fields.
        let mut out = Vec::with_capacity(filtered_rows.len());
        for mut row in filtered_rows {
            if !spec.compute.is_empty() {
                let comp_policy = evaluate_row_computes(
                    qid,
                    &spec.compute,
                    state_expr,
                    params_expr,
                    scalar_queries,
                    clock,
                    &mut row,
                )?;
                refresh_policy = refresh_policy.merge(comp_policy);
            }
            out.push(row);
        }
        out
    };

    // Stage 5: OrderBy & Limit (default 500)
    if let Some(ref order_spec) = spec.order_by {
        let order_policy = sort_rows_by_order(
            qid,
            order_spec,
            &mut output_rows,
            state_expr,
            params_expr,
            scalar_queries,
            clock,
        )?;
        refresh_policy = refresh_policy.merge(order_policy);
    }

    let limit = spec
        .limit
        .map(|l| l as usize)
        .unwrap_or(DEFAULT_QUERY_LIMIT);
    if output_rows.len() > limit {
        output_rows.truncate(limit);
    }

    Ok((output_rows, refresh_policy))
}

#[allow(clippy::too_many_arguments)]
fn evaluate_aggregates_and_compute(
    qid: &str,
    spec: &QuerySpec,
    group_rows: &[BTreeMap<String, HolmValue>],
    allow_empty_bucket_zero_fallback: bool,
    state_expr: &BTreeMap<String, ExprValue>,
    params_expr: &BTreeMap<String, ExprValue>,
    scalar_queries: &BTreeMap<String, BTreeMap<String, ExprValue>>,
    clock: EvalClock,
    out_row: &mut BTreeMap<String, HolmValue>,
) -> Result<RefreshPolicy, RuntimeError> {
    let mut policy = RefreshPolicy::OnMutationOnly;

    let mut group_ctx = holm_expr::GroupEvalContext::new(clock);
    group_ctx.rows = group_rows
        .iter()
        .map(holm_map_to_expr)
        .collect::<Result<Vec<_>, _>>()?;
    group_ctx.state = state_expr.clone();
    group_ctx.params = params_expr.clone();
    group_ctx.queries = scalar_queries.clone();

    for (col, agg_raw) in &spec.aggregate {
        let expr = parse_query_expr(agg_raw).map_err(|e| RuntimeError::Expr {
            context: format!("queries.{qid}.aggregate.{col}"),
            source: e,
        })?;
        let analysis = analyze_expr(&expr, EvalLevel::Group).map_err(|e| RuntimeError::Expr {
            context: format!("queries.{qid}.aggregate.{col}"),
            source: e,
        })?;
        policy = policy.merge(analysis.refresh_policy);

        let val = match eval_group_str(agg_raw, &group_ctx) {
            Ok(ExprValue::Null) if allow_empty_bucket_zero_fallback => HolmValue::Int(0),
            Ok(v) => expr_to_holm(&v),
            Err(ExprError::TypeMismatch { .. }) if allow_empty_bucket_zero_fallback => {
                HolmValue::Int(0)
            }
            Err(e) => {
                return Err(RuntimeError::Expr {
                    context: format!("queries.{qid}.aggregate.{col}"),
                    source: e,
                });
            }
        };
        out_row.insert(col.clone(), val);
    }

    if !spec.compute.is_empty() {
        let compute_order = order_compute_columns(&spec.compute)?;
        for col in compute_order {
            let comp_raw = &spec.compute[&col];
            let expr = parse_query_expr(comp_raw).map_err(|e| RuntimeError::Expr {
                context: format!("queries.{qid}.compute.{col}"),
                source: e,
            })?;
            // Check whether this compute expression uses aggregate functions.
            let group_analysis = analyze_expr(&expr, EvalLevel::Group);
            let uses_aggs = matches!(group_analysis, Ok(ref a) if a.uses_aggregates);

            if uses_aggs {
                let analysis = group_analysis.expect("ok checked");
                policy = policy.merge(analysis.refresh_policy);
                let val = eval_group_str(comp_raw, &group_ctx).map_err(|e| RuntimeError::Expr {
                    context: format!("queries.{qid}.compute.{col}"),
                    source: e,
                })?;
                out_row.insert(col, expr_to_holm(&val));
            } else {
                let analysis =
                    analyze_expr(&expr, EvalLevel::Row).map_err(|e| RuntimeError::Expr {
                        context: format!("queries.{qid}.compute.{col}"),
                        source: e,
                    })?;
                policy = policy.merge(analysis.refresh_policy);

                let mut row_ctx = holm_expr::RowEvalContext::new(clock);
                row_ctx.fields = holm_map_to_expr(out_row)?;
                row_ctx.state = state_expr.clone();
                row_ctx.params = params_expr.clone();
                row_ctx.queries = scalar_queries.clone();

                let val = eval_row_str(comp_raw, &row_ctx).map_err(|e| RuntimeError::Expr {
                    context: format!("queries.{qid}.compute.{col}"),
                    source: e,
                })?;
                out_row.insert(col, expr_to_holm(&val));
            }
        }
    }

    Ok(policy)
}

fn evaluate_row_computes(
    qid: &str,
    compute: &BTreeMap<String, String>,
    state_expr: &BTreeMap<String, ExprValue>,
    params_expr: &BTreeMap<String, ExprValue>,
    scalar_queries: &BTreeMap<String, BTreeMap<String, ExprValue>>,
    clock: EvalClock,
    row: &mut BTreeMap<String, HolmValue>,
) -> Result<RefreshPolicy, RuntimeError> {
    let mut policy = RefreshPolicy::OnMutationOnly;
    let compute_order = order_compute_columns(compute)?;

    for col in compute_order {
        let comp_raw = &compute[&col];
        let expr = parse_query_expr(comp_raw).map_err(|e| RuntimeError::Expr {
            context: format!("queries.{qid}.compute.{col}"),
            source: e,
        })?;
        let analysis = analyze_expr(&expr, EvalLevel::Row).map_err(|e| RuntimeError::Expr {
            context: format!("queries.{qid}.compute.{col}"),
            source: e,
        })?;
        policy = policy.merge(analysis.refresh_policy);

        let mut row_ctx = holm_expr::RowEvalContext::new(clock);
        row_ctx.fields = holm_map_to_expr(row)?;
        row_ctx.state = state_expr.clone();
        row_ctx.params = params_expr.clone();
        row_ctx.queries = scalar_queries.clone();

        let val = eval_row_str(comp_raw, &row_ctx).map_err(|e| RuntimeError::Expr {
            context: format!("queries.{qid}.compute.{col}"),
            source: e,
        })?;
        row.insert(col, expr_to_holm(&val));
    }

    Ok(policy)
}

fn order_compute_columns(compute: &BTreeMap<String, String>) -> Result<Vec<String>, RuntimeError> {
    let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut dependents: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for col in compute.keys() {
        deps.insert(col.clone(), BTreeSet::new());
        dependents.insert(col.clone(), BTreeSet::new());
    }

    for (col, raw) in compute {
        if let Ok(expr) = parse_query_expr(raw) {
            let mut field_refs = BTreeSet::new();
            collect_field_refs(&expr, &mut field_refs);
            for r in field_refs {
                if r != *col && compute.contains_key(&r) {
                    deps.get_mut(col).expect("col").insert(r.clone());
                    dependents.get_mut(&r).expect("r").insert(col.clone());
                }
            }
        }
    }

    let mut ready: BTreeSet<String> = deps
        .iter()
        .filter_map(|(c, d)| if d.is_empty() { Some(c.clone()) } else { None })
        .collect();
    let mut order = Vec::with_capacity(compute.len());

    while let Some(c) = ready.pop_first() {
        order.push(c.clone());
        if let Some(children) = dependents.get(&c) {
            for ch in children {
                if let Some(d) = deps.get_mut(ch) {
                    d.remove(&c);
                    if d.is_empty() {
                        ready.insert(ch.clone());
                    }
                }
            }
        }
    }

    // Any remaining columns (e.g. self-ref or cycle) are appended deterministically.
    for col in compute.keys() {
        if !order.contains(col) {
            order.push(col.clone());
        }
    }
    Ok(order)
}

fn collect_field_refs(expr: &Expr, out: &mut BTreeSet<String>) {
    match expr {
        Expr::Literal(_) => {}
        Expr::Path(PathRef::Field(name)) => {
            out.insert(name.clone());
        }
        Expr::Path(_) => {}
        Expr::Unary { expr, .. } => collect_field_refs(expr, out),
        Expr::Binary { left, right, .. } => {
            collect_field_refs(left, out);
            collect_expr_field_refs(right, out);
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            collect_field_refs(cond, out);
            collect_field_refs(then_expr, out);
            collect_field_refs(else_expr, out);
        }
        Expr::Call { args, .. } => {
            for arg in args {
                collect_field_refs(arg, out);
            }
        }
    }
}

fn collect_expr_field_refs(expr: &Expr, out: &mut BTreeSet<String>) {
    collect_field_refs(expr, out);
}

fn sort_rows_by_order(
    qid: &str,
    order_spec: &OrderSpec,
    rows: &mut Vec<BTreeMap<String, HolmValue>>,
    state_expr: &BTreeMap<String, ExprValue>,
    params_expr: &BTreeMap<String, ExprValue>,
    scalar_queries: &BTreeMap<String, BTreeMap<String, ExprValue>>,
    clock: EvalClock,
) -> Result<RefreshPolicy, RuntimeError> {
    let expr = parse_query_expr(&order_spec.expr).map_err(|e| RuntimeError::Expr {
        context: format!("queries.{qid}.order_by"),
        source: e,
    })?;
    let analysis = analyze_expr(&expr, EvalLevel::Row).map_err(|e| RuntimeError::Expr {
        context: format!("queries.{qid}.order_by"),
        source: e,
    })?;

    let mut keyed: Vec<(HolmValue, BTreeMap<String, HolmValue>)> = Vec::with_capacity(rows.len());
    for row in rows.drain(..) {
        let mut row_ctx = holm_expr::RowEvalContext::new(clock);
        row_ctx.fields = holm_map_to_expr(&row)?;
        row_ctx.state = state_expr.clone();
        row_ctx.params = params_expr.clone();
        row_ctx.queries = scalar_queries.clone();

        let key = eval_row(&expr, &row_ctx).map_err(|e| RuntimeError::Expr {
            context: format!("queries.{qid}.order_by"),
            source: e,
        })?;
        keyed.push((expr_to_holm(&key), row));
    }

    keyed.sort_by(|(a, _), (b, _)| {
        let ord = compare_holm_values(a, b);
        match order_spec.direction {
            SortDirection::Asc => ord,
            SortDirection::Desc => ord.reverse(),
        }
    });

    *rows = keyed.into_iter().map(|(_, row)| row).collect();
    Ok(analysis.refresh_policy)
}

fn compare_holm_values(a: &HolmValue, b: &HolmValue) -> Ordering {
    match (a, b) {
        (HolmValue::Null, HolmValue::Null) => Ordering::Equal,
        (HolmValue::Null, _) => Ordering::Less,
        (_, HolmValue::Null) => Ordering::Greater,
        (HolmValue::Bool(x), HolmValue::Bool(y)) => x.cmp(y),
        (HolmValue::Int(x), HolmValue::Int(y)) => x.cmp(y),
        (HolmValue::Float(x), HolmValue::Float(y)) => x.total_cmp(y),
        (HolmValue::Int(x), HolmValue::Float(y)) => (*x as f64).total_cmp(y),
        (HolmValue::Float(x), HolmValue::Int(y)) => x.total_cmp(&(*y as f64)),
        (HolmValue::TimestampMs(x), HolmValue::TimestampMs(y)) => x.cmp(y),
        (HolmValue::Text(x), HolmValue::Text(y)) => x.cmp(y),
        _ => a.type_name().cmp(b.type_name()),
    }
}

type RowMap = BTreeMap<String, HolmValue>;
type BucketGroupMap = BTreeMap<String, (HolmValue, Vec<RowMap>)>;

fn apply_fill_empty_buckets(
    fill_spec: &BucketFillSpec,
    clock: EvalClock,
    groups: &mut BucketGroupMap,
) -> Result<(), RuntimeError> {
    match fill_spec {
        BucketFillSpec::LastNDays { days, .. } => {
            if *days == 0 {
                return Ok(());
            }
            let offset = FixedOffset::east_opt(clock.tz_offset_secs).ok_or_else(|| {
                RuntimeError::InvalidClock {
                    message: "tz_offset_secs out of range".to_string(),
                }
            })?;
            let today = DateTime::from_timestamp_millis(clock.now_ms)
                .ok_or_else(|| RuntimeError::InvalidClock {
                    message: "now_ms out of range".to_string(),
                })?
                .with_timezone(&offset)
                .date_naive();

            for i in (0..*days).rev() {
                let d = today - Duration::days(i64::from(i));
                let date_str = format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
                let bucket_val = HolmValue::Text(date_str.clone());
                groups
                    .entry(bucket_sort_key(&bucket_val))
                    .or_insert_with(|| (bucket_val, Vec::new()));
            }
            Ok(())
        }
    }
}

fn bucket_sort_key(val: &HolmValue) -> String {
    match val {
        HolmValue::Null => "0:null".to_string(),
        HolmValue::Bool(b) => format!("1:{b}"),
        HolmValue::Int(i) => format!("2:{i:020}"),
        HolmValue::Float(f) => format!("3:{f}"),
        HolmValue::Text(s) => format!("4:{s}"),
        HolmValue::TimestampMs(ms) => format!("5:{ms:020}"),
    }
}

/// Derives a conservative SQLite `RecordFilter` from `filter_ast` and `IndexSlotBinding`.
///
/// Never narrows out rows that would pass full `RowContext` filter evaluation.
#[must_use]
pub fn build_index_pushdown_filter(
    filter_ast: Option<&Expr>,
    binding: &IndexSlotBinding,
    state_expr: &BTreeMap<String, ExprValue>,
    params_expr: &BTreeMap<String, ExprValue>,
    scalar_queries: &BTreeMap<String, BTreeMap<String, ExprValue>>,
    clock: EvalClock,
) -> RecordFilter {
    let mut filter = RecordFilter::default();
    let Some(ast) = filter_ast else {
        return filter;
    };

    let mut conjuncts = Vec::new();
    collect_and_conjuncts(ast, &mut conjuncts);

    let mut eval_ctx = holm_expr::RowEvalContext::new(clock);
    eval_ctx.state = state_expr.clone();
    eval_ctx.params = params_expr.clone();
    eval_ctx.queries = scalar_queries.clone();

    for expr in conjuncts {
        match expr {
            // is_today(ts_field)
            Expr::Call { name, args }
                if name == "is_today"
                    && args.len() == 1
                    && matches_field(&args[0], binding.ts_1.as_deref()) =>
            {
                if let Some((start_ms, end_ms)) = local_today_bounds(clock) {
                    narrow_ts_min(&mut filter.ts_1_min, start_ms);
                    narrow_ts_max(&mut filter.ts_1_max, end_ms);
                }
            }
            // in_month(ts_field, offset_expr)
            Expr::Call { name, args }
                if name == "in_month"
                    && args.len() == 2
                    && matches_field(&args[0], binding.ts_1.as_deref()) =>
            {
                if let Ok(ExprValue::Int(offset)) = eval_row(&args[1], &eval_ctx) {
                    if let Some((start_ms, end_ms)) = local_month_bounds(clock, offset) {
                        narrow_ts_min(&mut filter.ts_1_min, start_ms);
                        narrow_ts_max(&mut filter.ts_1_max, end_ms);
                    }
                }
            }
            // days_since(ts_field) < N  or  days_since(ts_field) <= N
            Expr::Binary { op, left, right } if matches!(op, BinaryOp::Lt | BinaryOp::Le) => {
                if let Expr::Call { name, args } = left.as_ref() {
                    if name == "days_since"
                        && args.len() == 1
                        && matches_field(&args[0], binding.ts_1.as_deref())
                    {
                        if let Ok(val) = eval_row(right, &eval_ctx) {
                            if let Some(n) = val.as_i64() {
                                let days_back = if *op == BinaryOp::Lt {
                                    n.saturating_sub(1)
                                } else {
                                    n
                                };
                                if let Some(min_ms) = local_day_offset_start(clock, -days_back) {
                                    narrow_ts_min(&mut filter.ts_1_min, min_ms);
                                }
                            }
                        }
                    }
                }
            }
            // text_field == <constant/state/param expr>
            Expr::Binary {
                op: BinaryOp::Eq,
                left,
                right,
            } => {
                if matches_field(left, binding.text_1.as_deref()) && !expr_uses_row_fields(right) {
                    if let Ok(ExprValue::Text(s)) = eval_row(right, &eval_ctx) {
                        filter.text_1_eq = Some(s);
                    }
                } else if matches_field(right, binding.text_1.as_deref())
                    && !expr_uses_row_fields(left)
                {
                    if let Ok(ExprValue::Text(s)) = eval_row(left, &eval_ctx) {
                        filter.text_1_eq = Some(s);
                    }
                }
            }
            _ => {}
        }
    }

    filter
}

fn collect_and_conjuncts<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    match expr {
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            collect_and_conjuncts(left, out);
            collect_and_conjuncts(right, out);
        }
        other => out.push(other),
    }
}

fn matches_field(expr: &Expr, target: Option<&str>) -> bool {
    match (expr, target) {
        (Expr::Path(PathRef::Field(name)), Some(expected)) => name == expected,
        _ => false,
    }
}

fn expr_uses_row_fields(expr: &Expr) -> bool {
    match expr {
        Expr::Path(PathRef::Field(_)) => true,
        Expr::Literal(_) | Expr::Path(_) => false,
        Expr::Unary { expr, .. } => expr_uses_row_fields(expr),
        Expr::Binary { left, right, .. } => {
            expr_uses_row_fields(left) || expr_uses_row_fields(right)
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            expr_uses_row_fields(cond)
                || expr_uses_row_fields(then_expr)
                || expr_uses_row_fields(else_expr)
        }
        Expr::Call { args, .. } => args.iter().any(expr_uses_row_fields),
    }
}

fn narrow_ts_min(slot: &mut Option<i64>, candidate: i64) {
    *slot = Some(match *slot {
        Some(cur) => cur.max(candidate),
        None => candidate,
    });
}

fn narrow_ts_max(slot: &mut Option<i64>, candidate: i64) {
    *slot = Some(match *slot {
        Some(cur) => cur.min(candidate),
        None => candidate,
    });
}

fn local_today_bounds(clock: EvalClock) -> Option<(i64, i64)> {
    let offset = FixedOffset::east_opt(clock.tz_offset_secs)?;
    let local_dt = DateTime::from_timestamp_millis(clock.now_ms)?.with_timezone(&offset);
    let date = local_dt.date_naive();
    let start = local_date_start_ms(date, offset)?;
    let next_day = date.succ_opt()?;
    let end = local_date_start_ms(next_day, offset)?.checked_sub(1)?;
    Some((start, end))
}

fn local_day_offset_start(clock: EvalClock, day_offset: i64) -> Option<i64> {
    let offset = FixedOffset::east_opt(clock.tz_offset_secs)?;
    let local_dt = DateTime::from_timestamp_millis(clock.now_ms)?.with_timezone(&offset);
    let date = local_dt.date_naive() + Duration::days(day_offset);
    local_date_start_ms(date, offset)
}

fn local_month_bounds(clock: EvalClock, month_offset: i64) -> Option<(i64, i64)> {
    let offset = FixedOffset::east_opt(clock.tz_offset_secs)?;
    let local_dt = DateTime::from_timestamp_millis(clock.now_ms)?.with_timezone(&offset);
    let base_date = local_dt.date_naive();

    let total_months = i64::from(base_date.year()) * 12 + i64::from(base_date.month() - 1);
    let target = total_months.checked_add(month_offset)?;
    let target_year = i32::try_from(target.div_euclid(12)).ok()?;
    let target_month = (target.rem_euclid(12) + 1) as u32;

    let start_date = NaiveDate::from_ymd_opt(target_year, target_month, 1)?;
    let next_target = target.checked_add(1)?;
    let next_year = i32::try_from(next_target.div_euclid(12)).ok()?;
    let next_month = (next_target.rem_euclid(12) + 1) as u32;
    let next_date = NaiveDate::from_ymd_opt(next_year, next_month, 1)?;

    let start_ms = local_date_start_ms(start_date, offset)?;
    let end_ms = local_date_start_ms(next_date, offset)?.checked_sub(1)?;
    Some((start_ms, end_ms))
}

fn local_date_start_ms(date: NaiveDate, offset: FixedOffset) -> Option<i64> {
    let naive_dt = date.and_hms_opt(0, 0, 0)?;
    offset
        .from_local_datetime(&naive_dt)
        .single()
        .map(|dt| dt.timestamp_millis())
}

fn parse_query_expr(raw: &str) -> Result<Expr, ExprError> {
    match parse_prefixed_expr(raw)? {
        Some(expr) => Ok(expr),
        None => parse_expr(raw),
    }
}

/// Checks whether `spec` is a valid query that produces scalar outputs (either ungrouped aggregate or `limit == Some(1)`).
#[must_use]
pub fn query_output_columns(
    spec: &QuerySpec,
    entity_spec: Option<&EntitySpec>,
) -> BTreeSet<String> {
    let mut cols = BTreeSet::new();
    if spec.group_by.is_some() || !spec.aggregate.is_empty() {
        if spec.group_by.is_some() {
            let alias = spec.group_alias.as_deref().unwrap_or("_group");
            cols.insert(alias.to_string());
            cols.insert("_group_key".to_string());
        }
        for k in spec.aggregate.keys() {
            cols.insert(k.clone());
        }
        for k in spec.compute.keys() {
            cols.insert(k.clone());
        }
    } else {
        cols.insert("_id".to_string());
        cols.insert("_created_at".to_string());
        cols.insert("_updated_at".to_string());
        if let Some(es) = entity_spec {
            for k in es.fields.keys() {
                cols.insert(k.clone());
            }
        }
        for k in spec.compute.keys() {
            cols.insert(k.clone());
        }
    }
    cols
}

#[cfg(test)]
mod cross_island_tests {
    use super::*;
    use holm_ir::{FieldSpec, FieldType, IslandMeta, SchemaSpec, ViewNode, ViewNodeKind};

    const NOW_MS: i64 = 1_797_480_000_000;
    const TZ_OFFSET: i32 = 8 * 3600;

    fn make_source_ir(island_id: &str, include_amount: bool) -> IslandIr {
        let mut fields = BTreeMap::new();
        fields.insert(
            "title".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: true,
                min: None,
                max: None,
                enum_values: None,
                default: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        if include_amount {
            fields.insert(
                "amount".to_string(),
                FieldSpec {
                    field_type: FieldType::Number,
                    required: true,
                    min: Some(0.0),
                    max: None,
                    enum_values: None,
                    default: None,
                    enum_labels: None,
                    index_slot: None,
                    deprecated_at: None,
                    system: false,
                },
            );
        }
        let mut entities = BTreeMap::new();
        entities.insert(
            "expense".to_string(),
            EntitySpec {
                label: None,
                fields,
            },
        );
        let mut views = BTreeMap::new();
        views.insert(
            "home".to_string(),
            ViewNode {
                id: "home_page".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "Source".to_string(),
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
                island_id: island_id.to_string(),
                name: "Ledger".to_string(),
                icon: "banknote".to_string(),
                accent: "amber".to_string(),
                description: None,
                capabilities: Vec::new(),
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

    fn make_dashboard_ir(source_island_id: &str, entity: &str) -> IslandIr {
        let mut queries = BTreeMap::new();
        let mut agg = BTreeMap::new();
        agg.insert("total".to_string(), "sum(amount)".to_string());
        agg.insert("cnt".to_string(), "count()".to_string());
        queries.insert(
            "ext_spend".to_string(),
            QuerySpec {
                source_island_id: Some(source_island_id.to_string()),
                fallback_empty_label: Some("账本暂不可用".to_string()),
                entity: entity.to_string(),
                filter: None,
                group_by: None,
                group_alias: None,
                fill_empty_buckets: None,
                aggregate: agg,
                compute: BTreeMap::new(),
                order_by: None,
                limit: None,
            },
        );
        let mut views = BTreeMap::new();
        views.insert(
            "home".to_string(),
            ViewNode {
                id: "dash_page".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "Cockpit".to_string(),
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
                island_id: "cockpit".to_string(),
                name: "Cockpit".to_string(),
                icon: "square.grid.2x2".to_string(),
                accent: "indigo".to_string(),
                description: None,
                capabilities: Vec::new(),
                cover_attachment_id: None,
            },
            schema: SchemaSpec {
                entities: BTreeMap::new(),
            },
            state: BTreeMap::new(),
            queries,
            views,
            actions: BTreeMap::new(),
            integrations: None,
            theme: None,
            reminders: Vec::new(),
        }
    }

    #[test]
    fn cross_island_read_aggregation_and_degradation() {
        let storage = HolmStorage::open_in_memory().expect("open storage");
        let ledger_ir = make_source_ir("ledger_src", true);
        let ledger_json = serde_json::to_string(&ledger_ir).expect("serialize ledger");
        storage
            .create_island("ledger_src", "Ledger", &ledger_json, "init", NOW_MS)
            .expect("create ledger");

        let mut p1 = BTreeMap::new();
        p1.insert("title".to_string(), serde_json::json!("Coffee"));
        p1.insert("amount".to_string(), serde_json::json!(28));
        storage
            .insert_record(
                "ledger_src",
                "expense",
                1,
                p1,
                &IndexSlotBinding::default(),
                NOW_MS,
            )
            .expect("insert 1");
        let mut p2 = BTreeMap::new();
        p2.insert("title".to_string(), serde_json::json!("Lunch"));
        p2.insert("amount".to_string(), serde_json::json!(42));
        storage
            .insert_record(
                "ledger_src",
                "expense",
                1,
                p2,
                &IndexSlotBinding::default(),
                NOW_MS,
            )
            .expect("insert 2");

        let dash_ir = make_dashboard_ir("ledger_src", "expense");
        let dash_json = serde_json::to_string(&dash_ir).expect("serialize dash");
        storage
            .create_island("cockpit", "Cockpit", &dash_json, "init", NOW_MS)
            .expect("create cockpit");

        let clock = EvalClock::new(NOW_MS, TZ_OFFSET);
        let ok_res = evaluate_queries(
            &dash_ir,
            &storage,
            "cockpit",
            &BTreeMap::new(),
            &BTreeMap::new(),
            clock,
        )
        .expect("cross-island query succeeds");
        assert!(ok_res.degradation("ext_spend").is_none());
        let rows = ok_res.rows("ext_spend").expect("rows present");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("total"), Some(&HolmValue::Float(70.0)));
        assert_eq!(rows[0].get("cnt"), Some(&HolmValue::Int(2)));

        // Target field removed -> TargetFieldMissing
        let changed_ir = make_source_ir("ledger_src", false);
        let changed_json = serde_json::to_string(&changed_ir).expect("serialize changed");
        storage
            .commit_revision(
                "ledger_src",
                None,
                &changed_json,
                None,
                "drop amount",
                true,
                NOW_MS + 1000,
            )
            .expect("commit changed");
        let field_deg = evaluate_queries(
            &dash_ir,
            &storage,
            "cockpit",
            &BTreeMap::new(),
            &BTreeMap::new(),
            clock,
        )
        .expect("degrades cleanly on missing field");
        let deg = field_deg.degradation("ext_spend").expect("degradation set");
        assert_eq!(deg.status, QueryDegradationStatus::TargetFieldMissing);
        assert_eq!(deg.missing_field.as_deref(), Some("amount"));
        assert!(field_deg.rows("ext_spend").unwrap().is_empty());

        // Target entity missing -> TargetEntityMissing
        let wrong_entity_ir = make_dashboard_ir("ledger_src", "missing_entity");
        let ent_deg = evaluate_queries(
            &wrong_entity_ir,
            &storage,
            "cockpit",
            &BTreeMap::new(),
            &BTreeMap::new(),
            clock,
        )
        .expect("degrades cleanly on missing entity");
        assert_eq!(
            ent_deg.degradation("ext_spend").unwrap().status,
            QueryDegradationStatus::TargetEntityMissing
        );

        // Target island deleted -> TargetIslandMissing
        storage
            .delete_island("ledger_src", NOW_MS + 2000)
            .expect("delete ledger");
        let missing_deg = evaluate_queries(
            &dash_ir,
            &storage,
            "cockpit",
            &BTreeMap::new(),
            &BTreeMap::new(),
            clock,
        )
        .expect("degrades cleanly on deleted island");
        let deg = missing_deg.degradation("ext_spend").expect("degradation");
        assert_eq!(deg.status, QueryDegradationStatus::TargetIslandMissing);
        assert_eq!(deg.message, "账本暂不可用");
    }

    #[test]
    fn cross_island_rejects_self_reference_and_chaining() {
        let storage = HolmStorage::open_in_memory().expect("open storage");
        let mut ir = make_dashboard_ir("cockpit", "expense");
        let mut chained = BTreeMap::new();
        chained.insert("v".to_string(), "queries.ext_spend.total".to_string());
        ir.queries.insert(
            "ext_chain".to_string(),
            QuerySpec {
                source_island_id: Some("other_island".to_string()),
                fallback_empty_label: None,
                entity: "expense".to_string(),
                filter: None,
                group_by: None,
                group_alias: None,
                fill_empty_buckets: None,
                aggregate: BTreeMap::new(),
                compute: chained,
                order_by: None,
                limit: None,
            },
        );
        let clock = EvalClock::new(NOW_MS, TZ_OFFSET);
        let res = evaluate_queries(
            &ir,
            &storage,
            "cockpit",
            &BTreeMap::new(),
            &BTreeMap::new(),
            clock,
        )
        .expect("no panic or hard error");
        assert_eq!(
            res.degradation("ext_spend").unwrap().status,
            QueryDegradationStatus::TargetSchemaIncompatible
        );
        assert_eq!(
            res.degradation("ext_chain").unwrap().status,
            QueryDegradationStatus::TargetSchemaIncompatible
        );
    }
}
