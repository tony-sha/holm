use std::collections::BTreeMap;

use holm_expr::{
    eval_row, eval_template, parse_expr, parse_prefixed_expr, EvalClock, Expr, ExprError,
    RowEvalContext,
};
use holm_ir::{
    ActionStep, FieldSpec, FieldType, HapticStyle, HolmValue, IslandIr, PresentationMode, Tone,
};
use holm_storage::HolmStorage;
use serde::{Deserialize, Serialize};

use crate::arena::{build_resolved_arena_with_queries, ResolvedArena};
use crate::error::RuntimeError;
use crate::query::{evaluate_queries, EvaluatedQueries};
use crate::value::{
    coerce_and_validate_field, entity_index_binding, expr_to_holm, holm_map_to_expr,
    holm_to_storage_json, resolve_view_state, validate_clock,
};

/// Maximum cross-island action dispatch recursion depth (`0` = caller island, `1` = direct target).
pub const MAX_CROSS_ISLAND_DEPTH: u8 = 1;

/// Input bundle passed to [`execute_action`].
#[derive(Debug, Clone, PartialEq)]
pub struct ActionRequest<'a> {
    pub island_id: &'a str,
    pub action_id: &'a str,
    pub active_view_id: &'a str,
    pub args: BTreeMap<String, HolmValue>,
    pub form_draft: BTreeMap<String, HolmValue>,
    pub view_state: BTreeMap<String, HolmValue>,
    pub route_params: BTreeMap<String, HolmValue>,
    pub clock: EvalClock,
    pub snapshot_seq: u64,
    /// When `true` (e.g. Gate 3 shadow dry-run), cross-island side effects must not write target data.
    pub dry_run: bool,
    /// Current cross-island dispatch depth; values above [`MAX_CROSS_ISLAND_DEPTH`] are rejected.
    pub cross_island_depth: u8,
}

/// Declarative navigation instruction emitted by an executed action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NavigationInstruction {
    Navigate {
        view_id: String,
        presentation: PresentationMode,
        params: BTreeMap<String, HolmValue>,
    },
    Dismiss,
}

/// Toast notification side-effect emitted by an executed action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToastEffect {
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
}

/// Exact reference to a record created by an executed action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsertedRecordRef {
    pub entity_id: String,
    pub record_id: String,
}

/// Structured result of executing a declarative [`holm_ir::ActionDef`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionOutcome {
    pub succeeded: bool,
    pub new_state: BTreeMap<String, HolmValue>,
    pub field_errors: BTreeMap<String, String>,
    pub navigation: Vec<NavigationInstruction>,
    pub toasts: Vec<ToastEffect>,
    pub haptics: Vec<HapticStyle>,
    pub mutated: bool,
    #[serde(default)]
    pub inserted_records: Vec<InsertedRecordRef>,
    #[serde(default)]
    pub had_delete: bool,
    pub resolved_arena: Option<ResolvedArena>,
}

/// Executes a declarative action defined in `ir.actions` against `storage`.
pub fn execute_action(
    ir: &IslandIr,
    storage: &HolmStorage,
    req: ActionRequest<'_>,
) -> Result<ActionOutcome, RuntimeError> {
    validate_clock(req.clock)?;

    let action_def = ir
        .actions
        .get(req.action_id)
        .ok_or_else(|| RuntimeError::ActionNotFound {
            action_id: req.action_id.to_string(),
        })?;

    let schema_rev = storage
        .get_head_revision(req.island_id)
        .map(|r| r.schema_rev)
        .unwrap_or(1);

    let coerced_form = coerce_form_draft_for_ir(ir, &req.form_draft);

    let mut runner = ActionRunner {
        ir,
        storage,
        island_id: req.island_id,
        schema_rev,
        clock: req.clock,
        state: resolve_view_state(&ir.state, &req.view_state),
        params: req.route_params,
        args: req.args,
        form: coerced_form,
        queries_cache: None,
        queries_dirty: true,
        field_errors: BTreeMap::new(),
        navigation: Vec::new(),
        toasts: Vec::new(),
        haptics: Vec::new(),
        mutated: false,
        inserted_records: Vec::new(),
        had_delete: false,
        aborted_by_validation: false,
    };

    runner.run_steps(&action_def.steps)?;

    if runner.aborted_by_validation {
        return Ok(ActionOutcome {
            succeeded: false,
            new_state: runner.state,
            field_errors: runner.field_errors,
            navigation: Vec::new(),
            toasts: Vec::new(),
            haptics: Vec::new(),
            mutated: false,
            inserted_records: Vec::new(),
            had_delete: false,
            resolved_arena: None,
        });
    }

    let evaluated = runner.ensure_queries()?.clone();
    let view_id = if ir.views.contains_key(req.active_view_id) {
        req.active_view_id
    } else {
        "home"
    };
    let root_view = ir
        .views
        .get(view_id)
        .ok_or_else(|| RuntimeError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;

    let arena = build_resolved_arena_with_queries(
        ir,
        storage,
        req.island_id,
        root_view,
        &evaluated,
        &runner.state,
        &runner.params,
        req.clock,
        req.snapshot_seq,
        None,
    )?;

    Ok(ActionOutcome {
        succeeded: true,
        new_state: runner.state,
        field_errors: BTreeMap::new(),
        navigation: runner.navigation,
        toasts: runner.toasts,
        haptics: runner.haptics,
        mutated: runner.mutated,
        inserted_records: runner.inserted_records,
        had_delete: runner.had_delete,
        resolved_arena: Some(arena),
    })
}

struct ActionRunner<'a> {
    ir: &'a IslandIr,
    storage: &'a HolmStorage,
    island_id: &'a str,
    schema_rev: i64,
    clock: EvalClock,
    state: BTreeMap<String, HolmValue>,
    params: BTreeMap<String, HolmValue>,
    args: BTreeMap<String, HolmValue>,
    form: BTreeMap<String, HolmValue>,
    queries_cache: Option<EvaluatedQueries>,
    queries_dirty: bool,
    field_errors: BTreeMap<String, String>,
    navigation: Vec<NavigationInstruction>,
    toasts: Vec<ToastEffect>,
    haptics: Vec<HapticStyle>,
    mutated: bool,
    inserted_records: Vec<InsertedRecordRef>,
    had_delete: bool,
    aborted_by_validation: bool,
}

impl<'a> ActionRunner<'a> {
    fn ensure_queries(&mut self) -> Result<&EvaluatedQueries, RuntimeError> {
        if self.queries_dirty || self.queries_cache.is_none() {
            let evaluated = evaluate_queries(
                self.ir,
                self.storage,
                self.island_id,
                &self.state,
                &self.params,
                self.clock,
            )?;
            self.queries_cache = Some(evaluated);
            self.queries_dirty = false;
        }
        Ok(self.queries_cache.as_ref().expect("populated above"))
    }

    fn build_row_ctx(&mut self) -> Result<RowEvalContext, RuntimeError> {
        let queries = self.ensure_queries()?.scalar_by_query.clone();
        let mut ctx = RowEvalContext::new(self.clock);
        ctx.state = holm_map_to_expr(&self.state)?;
        ctx.params = holm_map_to_expr(&self.params)?;
        ctx.args = holm_map_to_expr(&self.args)?;
        ctx.form = holm_map_to_expr(&self.form)?;
        ctx.queries = queries;
        Ok(ctx)
    }

    fn eval_expr(&mut self, raw: &str, context_label: &str) -> Result<HolmValue, RuntimeError> {
        let ast = parse_expr_or_prefixed(raw).map_err(|e| RuntimeError::Expr {
            context: context_label.to_string(),
            source: e,
        })?;
        let ctx = self.build_row_ctx()?;
        let val = eval_row(&ast, &ctx).map_err(|e| RuntimeError::Expr {
            context: context_label.to_string(),
            source: e,
        })?;
        Ok(expr_to_holm(&val))
    }

    fn eval_bool(&mut self, raw: &str, context_label: &str) -> Result<bool, RuntimeError> {
        let val = self.eval_expr(raw, context_label)?;
        match val {
            HolmValue::Bool(b) => Ok(b),
            other => Err(RuntimeError::Expr {
                context: context_label.to_string(),
                source: ExprError::TypeMismatch {
                    context: context_label.to_string(),
                    expected: "bool".to_string(),
                    actual: other.type_name().to_string(),
                },
            }),
        }
    }

    fn run_steps(&mut self, steps: &[ActionStep]) -> Result<(), RuntimeError> {
        for step in steps {
            if self.aborted_by_validation {
                break;
            }
            match step {
                ActionStep::Validate {
                    condition,
                    field_id,
                    message,
                } => {
                    let ast =
                        parse_expr_or_prefixed(condition).map_err(|e| RuntimeError::Expr {
                            context: "action.validate".to_string(),
                            source: e,
                        })?;
                    let ctx = self.build_row_ctx()?;
                    let passed = match eval_row(&ast, &ctx) {
                        Ok(val) => matches!(val, holm_expr::ExprValue::Bool(true)),
                        // Missing or wrong-type user form input fails validation cleanly into FieldErrors.
                        Err(ExprError::TypeMismatch { .. }) => false,
                        Err(e) => {
                            return Err(RuntimeError::Expr {
                                context: "action.validate".to_string(),
                                source: e,
                            });
                        }
                    };
                    if !passed {
                        let key = field_id.clone().unwrap_or_else(|| "_form".to_string());
                        self.field_errors.insert(key, message.clone());
                        self.aborted_by_validation = true;
                        return Ok(());
                    }
                }
                ActionStep::SetState { key, value } => {
                    if !self.ir.state.contains_key(key) {
                        return Err(RuntimeError::StateKeyNotFound { key: key.clone() });
                    }
                    let evaluated = self.eval_expr(value, "action.set_state")?;
                    self.state.insert(key.clone(), evaluated);
                    self.queries_dirty = true;
                }
                ActionStep::Branch {
                    when,
                    then,
                    else_steps,
                } => {
                    let cond = self.eval_bool(when, "action.branch.when")?;
                    if cond {
                        self.run_steps(then)?;
                    } else {
                        self.run_steps(else_steps)?;
                    }
                }
                ActionStep::InsertRecord { entity, data } => {
                    let entity_spec = self.ir.schema.entities.get(entity).ok_or_else(|| {
                        RuntimeError::EntityNotFound {
                            entity: entity.clone(),
                        }
                    })?;

                    let mut payload = BTreeMap::new();
                    for (field_name, expr_str) in data {
                        let raw_val = self
                            .eval_expr(expr_str, &format!("action.insert_record.{field_name}"))?;
                        let typed_val = if let Some(field_spec) = entity_spec.fields.get(field_name)
                        {
                            coerce_and_validate_field(entity, field_name, field_spec, raw_val)?
                        } else {
                            raw_val
                        };
                        payload.insert(field_name.clone(), holm_to_storage_json(&typed_val)?);
                    }

                    // Backfill schema defaults for fields omitted from `data`, and enforce required fields.
                    for (field_name, field_spec) in &entity_spec.fields {
                        if !payload.contains_key(field_name) {
                            if let Some(default) = &field_spec.default {
                                payload.insert(field_name.clone(), holm_to_storage_json(default)?);
                            } else if field_spec.required {
                                return Err(RuntimeError::MissingRequiredField {
                                    entity: entity.clone(),
                                    field: field_name.clone(),
                                });
                            }
                        }
                    }

                    let binding = entity_index_binding(entity_spec);
                    let inserted = self.storage.insert_record(
                        self.island_id,
                        entity,
                        self.schema_rev,
                        payload,
                        &binding,
                        self.clock.now_ms,
                    )?;
                    self.inserted_records.push(InsertedRecordRef {
                        entity_id: entity.clone(),
                        record_id: inserted.record_id,
                    });
                    self.mutated = true;
                    self.queries_dirty = true;
                }
                ActionStep::UpdateRecord {
                    entity,
                    record_id,
                    data,
                } => {
                    let entity_spec = self.ir.schema.entities.get(entity).ok_or_else(|| {
                        RuntimeError::EntityNotFound {
                            entity: entity.clone(),
                        }
                    })?;
                    let resolved_id = self.eval_string_id(
                        record_id,
                        "action.update_record.record_id",
                        Some(entity),
                    )?;

                    let mut partial = BTreeMap::new();
                    for (field_name, expr_str) in data {
                        let raw_val = self
                            .eval_expr(expr_str, &format!("action.update_record.{field_name}"))?;
                        let typed_val = if let Some(field_spec) = entity_spec.fields.get(field_name)
                        {
                            coerce_and_validate_field(entity, field_name, field_spec, raw_val)?
                        } else {
                            raw_val
                        };
                        partial.insert(field_name.clone(), holm_to_storage_json(&typed_val)?);
                    }

                    let binding = entity_index_binding(entity_spec);
                    self.storage.update_record(
                        self.island_id,
                        entity,
                        &resolved_id,
                        self.schema_rev,
                        partial,
                        &binding,
                        self.clock.now_ms,
                    )?;
                    self.mutated = true;
                    self.queries_dirty = true;
                }
                ActionStep::DeleteRecord { entity, record_id } => {
                    if !self.ir.schema.entities.contains_key(entity) {
                        return Err(RuntimeError::EntityNotFound {
                            entity: entity.clone(),
                        });
                    }
                    let resolved_id = self.eval_string_id(
                        record_id,
                        "action.delete_record.record_id",
                        Some(entity),
                    )?;
                    self.storage.soft_delete_record(
                        self.island_id,
                        entity,
                        &resolved_id,
                        self.clock.now_ms,
                    )?;
                    self.had_delete = true;
                    self.mutated = true;
                    self.queries_dirty = true;
                }
                ActionStep::Navigate {
                    view_id,
                    presentation,
                    params,
                } => {
                    if !self.ir.views.contains_key(view_id) {
                        return Err(RuntimeError::ViewNotFound {
                            view_id: view_id.clone(),
                        });
                    }
                    let mut resolved_params = BTreeMap::new();
                    for (k, expr_str) in params {
                        let val =
                            self.eval_expr(expr_str, &format!("action.navigate.params.{k}"))?;
                        resolved_params.insert(k.clone(), val);
                    }
                    self.navigation.push(NavigationInstruction::Navigate {
                        view_id: view_id.clone(),
                        presentation: *presentation,
                        params: resolved_params,
                    });
                }
                ActionStep::Dismiss => {
                    self.navigation.push(NavigationInstruction::Dismiss);
                }
                ActionStep::Toast { message, tone } => {
                    let ctx = self.build_row_ctx()?;
                    let rendered =
                        eval_template(message, &ctx).map_err(|e| RuntimeError::Expr {
                            context: "action.toast.message".to_string(),
                            source: e,
                        })?;
                    self.toasts.push(ToastEffect {
                        message: rendered,
                        tone: *tone,
                    });
                }
                ActionStep::Haptic { style } => {
                    self.haptics.push(*style);
                }
                // Cross-island execution & grant enforcement land in WS-B.
                ActionStep::NavigateIsland { .. }
                | ActionStep::DispatchIslandAction { .. }
                | ActionStep::InsertCrossIslandRecord { .. } => {}
            }
        }
        Ok(())
    }

    fn eval_string_id(
        &mut self,
        expr_str: &str,
        context: &str,
        entity_hint: Option<&str>,
    ) -> Result<String, RuntimeError> {
        let val = self.eval_expr(expr_str, context)?;
        match val {
            HolmValue::Text(s) if !s.trim().is_empty() => Ok(s),
            HolmValue::Text(_) | HolmValue::Null => Err(RuntimeError::RecordNotFound {
                entity: entity_hint.unwrap_or_default().to_string(),
                record_id: String::new(),
            }),
            other => Err(RuntimeError::Expr {
                context: context.to_string(),
                source: ExprError::TypeMismatch {
                    context: context.to_string(),
                    expected: "text".to_string(),
                    actual: other.type_name().to_string(),
                },
            }),
        }
    }
}

/// Coerces string-encoded numbers/timestamps/booleans in `form_draft` to match known entity `FieldSpec` types.
fn coerce_form_draft_for_ir(
    ir: &IslandIr,
    draft: &BTreeMap<String, HolmValue>,
) -> BTreeMap<String, HolmValue> {
    let mut field_hints: BTreeMap<&str, &FieldSpec> = BTreeMap::new();
    for entity_spec in ir.schema.entities.values() {
        for (field_name, field_spec) in &entity_spec.fields {
            field_hints.entry(field_name.as_str()).or_insert(field_spec);
        }
    }

    let mut out = BTreeMap::new();
    for (k, v) in draft {
        let coerced = match (field_hints.get(k.as_str()), v) {
            (Some(spec), HolmValue::Text(s)) => {
                coerce_text_input(spec.field_type, s).unwrap_or_else(|| v.clone())
            }
            _ => v.clone(),
        };
        out.insert(k.clone(), coerced);
    }
    out
}

fn coerce_text_input(field_type: FieldType, raw: &str) -> Option<HolmValue> {
    let trimmed = raw.trim();
    match field_type {
        FieldType::Number => {
            if let Ok(i) = trimmed.parse::<i64>() {
                Some(HolmValue::Int(i))
            } else {
                trimmed
                    .parse::<f64>()
                    .ok()
                    .filter(|f| f.is_finite())
                    .map(HolmValue::Float)
            }
        }
        FieldType::Timestamp => trimmed.parse::<i64>().ok().map(HolmValue::TimestampMs),
        FieldType::Bool => match trimmed {
            "true" => Some(HolmValue::Bool(true)),
            "false" => Some(HolmValue::Bool(false)),
            _ => None,
        },
        FieldType::Text | FieldType::Enum => None,
    }
}

fn parse_expr_or_prefixed(input: &str) -> Result<Expr, ExprError> {
    match parse_prefixed_expr(input)? {
        Some(expr) => Ok(expr),
        None => parse_expr(input),
    }
}
