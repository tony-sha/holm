use std::collections::BTreeMap;

use holm_expr::{
    analyze_expr, analyze_template, eval_row, eval_template, parse_expr, parse_prefixed_expr,
    EvalClock, Expr, ExprError, RowEvalContext,
};
use holm_ir::{
    ActionStep, FieldSpec, FieldType, HapticStyle, HolmValue, IslandIr, PresentationMode, Tone,
};
use holm_storage::{CrossIslandCapability, HolmStorage};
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

/// Structured capability required by a cross-island write or dispatch action step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossIslandActionCapability {
    WriteRecord,
    DispatchAction,
}

impl From<CrossIslandActionCapability> for CrossIslandCapability {
    fn from(cap: CrossIslandActionCapability) -> Self {
        match cap {
            CrossIslandActionCapability::WriteRecord => Self::WriteRecord,
            CrossIslandActionCapability::DispatchAction => Self::DispatchAction,
        }
    }
}

/// Cross-island read-only deep-link navigation emitted by [`ActionStep::NavigateIsland`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossIslandNavigation {
    pub target_island_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, HolmValue>,
}

/// Outcome status of a single cross-island action step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CrossIslandStepStatus {
    /// Cross-island step succeeded (record inserted, action dispatched, or navigation emitted).
    Succeeded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inserted_record_id: Option<String>,
    },
    /// `dry_run = true` sandbox validation passed without writing target island data.
    DryRunValidated,
    /// Denied by default because no active local `cross_island_grants` entry exists.
    GrantRequired {
        capability: CrossIslandActionCapability,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        field_names: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
        message: String,
    },
    /// Blocked because `cross_island_depth >= MAX_CROSS_ISLAND_DEPTH` (prevents `A -> B -> A` loops).
    DepthLimitExceeded {
        depth: u8,
        max_depth: u8,
        message: String,
    },
    /// Target island does not exist (deleted or unavailable).
    TargetIslandMissing { message: String },
    /// Target entity, view, or action does not exist on the target island.
    TargetMissing { message: String },
    /// Target entity schema is incompatible with the payload (missing required field, type/constraint error).
    TargetSchemaIncompatible { message: String },
    /// Invalid cross-island target (e.g. empty ID or self-referencing island).
    InvalidTarget { message: String },
    /// Target action execution failed without rolling back local action writes.
    TargetExecutionFailed { message: String },
}

/// Per-step result record for a cross-island action step executed alongside a local action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossIslandStepOutcome {
    pub op: String,
    pub target_island_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_entity_or_action: Option<String>,
    pub status: CrossIslandStepStatus,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_island_nav: Option<CrossIslandNavigation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cross_island_outcomes: Vec<CrossIslandStepOutcome>,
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
        dry_run: req.dry_run,
        cross_island_depth: req.cross_island_depth,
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
        cross_island_nav: None,
        cross_island_outcomes: Vec::new(),
        pending_cross_island: Vec::new(),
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
            cross_island_nav: None,
            cross_island_outcomes: Vec::new(),
            resolved_arena: None,
        });
    }

    // Preserve-local, isolate-cross-island: execute deferred cross-island write/dispatch steps
    // strictly after local steps have committed successfully.
    runner.flush_pending_cross_island();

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
        cross_island_nav: runner.cross_island_nav,
        cross_island_outcomes: runner.cross_island_outcomes,
        resolved_arena: Some(arena),
    })
}

enum PendingCrossIslandStep {
    DispatchAction {
        target_island_id: String,
        action_id: String,
        args: BTreeMap<String, HolmValue>,
    },
    InsertRecord {
        target_island_id: String,
        entity: String,
        data: BTreeMap<String, HolmValue>,
    },
}

struct ActionRunner<'a> {
    ir: &'a IslandIr,
    storage: &'a HolmStorage,
    island_id: &'a str,
    schema_rev: i64,
    clock: EvalClock,
    dry_run: bool,
    cross_island_depth: u8,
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
    cross_island_nav: Option<CrossIslandNavigation>,
    cross_island_outcomes: Vec<CrossIslandStepOutcome>,
    pending_cross_island: Vec<PendingCrossIslandStep>,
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
                        if entity_spec.fields.get(field_name).is_some_and(|f| f.system)
                            && matches!(raw_val, HolmValue::Null)
                        {
                            // System fields left null/unset fall through to engine auto-fill.
                            continue;
                        }
                        let typed_val = if let Some(field_spec) = entity_spec.fields.get(field_name)
                        {
                            match coerce_and_validate_field(entity, field_name, field_spec, raw_val)
                            {
                                Ok(v) => v,
                                Err(err) if is_action_field_error(&err) => {
                                    self.field_errors.insert(
                                        field_name.clone(),
                                        friendly_action_field_error(field_name, &err, field_spec),
                                    );
                                    continue;
                                }
                                Err(err) => return Err(err),
                            }
                        } else {
                            raw_val
                        };
                        payload.insert(field_name.clone(), holm_to_storage_json(&typed_val)?);
                    }

                    // Auto-fill missing/null `system: true` fields (e.g. order_idx, created_at, updated_at).
                    crate::system_fields::fill_system_fields_json_for_insert(
                        self.storage,
                        self.island_id,
                        entity,
                        entity_spec,
                        &mut payload,
                        self.clock.now_ms,
                        &mut BTreeMap::new(),
                    )?;

                    // Backfill schema defaults for fields omitted from `data`, and enforce required fields.
                    for (field_name, field_spec) in &entity_spec.fields {
                        if !payload.contains_key(field_name)
                            && !self.field_errors.contains_key(field_name)
                        {
                            if let Some(default) = &field_spec.default {
                                payload.insert(field_name.clone(), holm_to_storage_json(default)?);
                            } else if field_spec.required {
                                let err = RuntimeError::MissingRequiredField {
                                    entity: entity.clone(),
                                    field: field_name.clone(),
                                };
                                self.field_errors.insert(
                                    field_name.clone(),
                                    friendly_action_field_error(field_name, &err, field_spec),
                                );
                            }
                        }
                    }

                    if !self.field_errors.is_empty() {
                        self.aborted_by_validation = true;
                        return Ok(());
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
                        let is_system_field =
                            entity_spec.fields.get(field_name).is_some_and(|f| f.system);
                        if is_system_field && expr_references_form(expr_str) {
                            // Protect engine-managed system fields (e.g. order_idx, created_at)
                            // from being overwritten by stale form drafts.
                            continue;
                        }
                        let raw_val = self
                            .eval_expr(expr_str, &format!("action.update_record.{field_name}"))?;
                        if is_system_field && matches!(raw_val, HolmValue::Null) {
                            continue;
                        }
                        let typed_val = if let Some(field_spec) = entity_spec.fields.get(field_name)
                        {
                            match coerce_and_validate_field(entity, field_name, field_spec, raw_val)
                            {
                                Ok(v) => v,
                                Err(err) if is_action_field_error(&err) => {
                                    self.field_errors.insert(
                                        field_name.clone(),
                                        friendly_action_field_error(field_name, &err, field_spec),
                                    );
                                    continue;
                                }
                                Err(err) => return Err(err),
                            }
                        } else {
                            raw_val
                        };
                        partial.insert(field_name.clone(), holm_to_storage_json(&typed_val)?);
                    }

                    // Auto-refresh `system: true` `updated_at` timestamp if not explicitly set.
                    if entity_spec
                        .fields
                        .get("updated_at")
                        .is_some_and(|f| f.system && f.field_type == FieldType::Timestamp)
                        && !partial.contains_key("updated_at")
                    {
                        partial.insert(
                            "updated_at".to_string(),
                            serde_json::json!(self.clock.now_ms),
                        );
                    }

                    if !self.field_errors.is_empty() {
                        self.aborted_by_validation = true;
                        return Ok(());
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
                ActionStep::NavigateIsland {
                    target_island_id,
                    view_id,
                    params,
                } => {
                    let target = target_island_id.trim().to_string();
                    let mut resolved_params = BTreeMap::new();
                    for (k, expr_str) in params {
                        if let Ok(val) =
                            self.eval_expr(expr_str, &format!("action.navigate_island.params.{k}"))
                        {
                            resolved_params.insert(k.clone(), val);
                        }
                    }
                    self.handle_navigate_island(target, view_id.clone(), resolved_params);
                }
                ActionStep::DispatchIslandAction {
                    target_island_id,
                    action_id,
                    args,
                } => {
                    let mut resolved_args = BTreeMap::new();
                    for (k, expr_str) in args {
                        let val = self.eval_expr(
                            expr_str,
                            &format!("action.dispatch_island_action.args.{k}"),
                        )?;
                        resolved_args.insert(k.clone(), val);
                    }
                    self.pending_cross_island
                        .push(PendingCrossIslandStep::DispatchAction {
                            target_island_id: target_island_id.trim().to_string(),
                            action_id: action_id.trim().to_string(),
                            args: resolved_args,
                        });
                }
                ActionStep::InsertCrossIslandRecord {
                    target_island_id,
                    entity,
                    data,
                } => {
                    let mut resolved_data = BTreeMap::new();
                    for (field_name, expr_str) in data {
                        let val = self.eval_expr(
                            expr_str,
                            &format!("action.insert_cross_island_record.{field_name}"),
                        )?;
                        resolved_data.insert(field_name.clone(), val);
                    }
                    self.pending_cross_island
                        .push(PendingCrossIslandStep::InsertRecord {
                            target_island_id: target_island_id.trim().to_string(),
                            entity: entity.trim().to_string(),
                            data: resolved_data,
                        });
                }
            }
        }
        Ok(())
    }

    fn handle_navigate_island(
        &mut self,
        target_island_id: String,
        view_id: Option<String>,
        params: BTreeMap<String, HolmValue>,
    ) {
        let record_outcome =
            |this: &mut Self, status: CrossIslandStepStatus, warn_toast: Option<&str>| {
                if let Some(msg) = warn_toast {
                    this.toasts.push(ToastEffect {
                        message: msg.to_string(),
                        tone: Some(Tone::Warning),
                    });
                }
                this.cross_island_outcomes.push(CrossIslandStepOutcome {
                    op: "navigate_island".to_string(),
                    target_island_id: target_island_id.clone(),
                    target_entity_or_action: view_id.clone(),
                    status,
                });
            };

        if target_island_id.is_empty()
            || target_island_id == self.island_id
            || target_island_id == self.ir.meta.island_id
        {
            let msg = "跨岛跳转目标无效或指向当前小岛".to_string();
            record_outcome(
                self,
                CrossIslandStepStatus::InvalidTarget {
                    message: msg.clone(),
                },
                Some(&msg),
            );
            return;
        }

        let target_head = match self.storage.get_head_revision(&target_island_id) {
            Ok(rev) => rev,
            Err(_) => {
                let msg = format!("目标小岛「{target_island_id}」已移除或暂不可用");
                record_outcome(
                    self,
                    CrossIslandStepStatus::TargetIslandMissing {
                        message: msg.clone(),
                    },
                    if self.dry_run { None } else { Some(&msg) },
                );
                return;
            }
        };

        let target_ir: IslandIr = match serde_json::from_str(&target_head.ir_json) {
            Ok(ir) => ir,
            Err(_) => {
                let msg = format!("目标小岛「{target_island_id}」结构定义无法解析");
                record_outcome(
                    self,
                    CrossIslandStepStatus::TargetSchemaIncompatible {
                        message: msg.clone(),
                    },
                    if self.dry_run { None } else { Some(&msg) },
                );
                return;
            }
        };

        if let Some(ref vid) = view_id {
            if !target_ir.views.contains_key(vid) {
                let msg = format!("目标小岛「{}」中不存在视图 `{vid}`", target_ir.meta.name);
                record_outcome(
                    self,
                    CrossIslandStepStatus::TargetMissing {
                        message: msg.clone(),
                    },
                    if self.dry_run { None } else { Some(&msg) },
                );
                return;
            }
        }

        if self.dry_run {
            record_outcome(self, CrossIslandStepStatus::DryRunValidated, None);
            return;
        }

        self.cross_island_nav = Some(CrossIslandNavigation {
            target_island_id: target_island_id.clone(),
            view_id: view_id.clone(),
            params,
        });
        record_outcome(
            self,
            CrossIslandStepStatus::Succeeded {
                inserted_record_id: None,
            },
            None,
        );
    }

    fn flush_pending_cross_island(&mut self) {
        let pending = std::mem::take(&mut self.pending_cross_island);
        for step in pending {
            match step {
                PendingCrossIslandStep::DispatchAction {
                    target_island_id,
                    action_id,
                    args,
                } => {
                    self.execute_cross_island_dispatch(target_island_id, action_id, args);
                }
                PendingCrossIslandStep::InsertRecord {
                    target_island_id,
                    entity,
                    data,
                } => {
                    self.execute_cross_island_insert(target_island_id, entity, data);
                }
            }
        }
    }

    fn execute_cross_island_insert(
        &mut self,
        target_island_id: String,
        entity: String,
        data: BTreeMap<String, HolmValue>,
    ) {
        let op = "insert_cross_island_record".to_string();
        let push_warn = |this: &mut Self, status: CrossIslandStepStatus, toast: Option<String>| {
            if let Some(message) = toast {
                this.toasts.push(ToastEffect {
                    message,
                    tone: Some(Tone::Warning),
                });
            }
            this.cross_island_outcomes.push(CrossIslandStepOutcome {
                op: op.clone(),
                target_island_id: target_island_id.clone(),
                target_entity_or_action: Some(entity.clone()),
                status,
            });
        };

        if target_island_id.is_empty()
            || target_island_id == self.island_id
            || target_island_id == self.ir.meta.island_id
        {
            let msg = "跨岛写入目标无效或指向当前小岛".to_string();
            push_warn(
                self,
                CrossIslandStepStatus::InvalidTarget {
                    message: msg.clone(),
                },
                Some(msg),
            );
            return;
        }

        if entity.is_empty() {
            let msg = "跨岛写入未指定目标实体名称".to_string();
            push_warn(
                self,
                CrossIslandStepStatus::TargetMissing {
                    message: msg.clone(),
                },
                Some(msg),
            );
            return;
        }

        let next_depth = self.cross_island_depth.saturating_add(1);
        if next_depth > MAX_CROSS_ISLAND_DEPTH {
            let msg = format!(
                "已拦截跨岛递归写入（当前深度 {}，上限 {MAX_CROSS_ISLAND_DEPTH}）",
                self.cross_island_depth
            );
            push_warn(
                self,
                CrossIslandStepStatus::DepthLimitExceeded {
                    depth: next_depth,
                    max_depth: MAX_CROSS_ISLAND_DEPTH,
                    message: msg.clone(),
                },
                Some(msg),
            );
            return;
        }

        // Deny by default in live mode; skip grant check in Gate 3 dry-run sandbox.
        if !self.dry_run {
            let granted = self
                .storage
                .has_active_cross_island_grant(
                    self.island_id,
                    &target_island_id,
                    CrossIslandCapability::WriteRecord,
                )
                .unwrap_or(false);
            if !granted {
                let field_names: Vec<String> = data.keys().cloned().collect();
                let msg = format!(
                    "需要授权才能向小岛「{target_island_id}」的 `{entity}` 写入记录（本岛操作已保存）"
                );
                push_warn(
                    self,
                    CrossIslandStepStatus::GrantRequired {
                        capability: CrossIslandActionCapability::WriteRecord,
                        field_names,
                        action_id: None,
                        message: msg.clone(),
                    },
                    Some(msg),
                );
                return;
            }
        }

        let target_head = match self.storage.get_head_revision(&target_island_id) {
            Ok(rev) => rev,
            Err(_) => {
                let msg =
                    format!("目标小岛「{target_island_id}」已移除或暂不可用（本岛操作已保存）");
                push_warn(
                    self,
                    CrossIslandStepStatus::TargetIslandMissing {
                        message: msg.clone(),
                    },
                    if self.dry_run { None } else { Some(msg) },
                );
                return;
            }
        };

        let target_ir: IslandIr = match serde_json::from_str(&target_head.ir_json) {
            Ok(ir) => ir,
            Err(_) => {
                let msg =
                    format!("目标小岛「{target_island_id}」结构定义无法解析（本岛操作已保存）");
                push_warn(
                    self,
                    CrossIslandStepStatus::TargetSchemaIncompatible {
                        message: msg.clone(),
                    },
                    if self.dry_run { None } else { Some(msg) },
                );
                return;
            }
        };

        let Some(entity_spec) = target_ir.schema.entities.get(&entity) else {
            let msg = format!(
                "目标小岛「{}」中已不存在实体 `{entity}`（本岛操作已保存）",
                target_ir.meta.name
            );
            push_warn(
                self,
                CrossIslandStepStatus::TargetMissing {
                    message: msg.clone(),
                },
                if self.dry_run { None } else { Some(msg) },
            );
            return;
        };

        // Validate payload directly using holm-runtime's own field coercion/validation (no holm-validator dependency).
        let mut payload = BTreeMap::new();
        for (field_name, raw_val) in data {
            if entity_spec
                .fields
                .get(&field_name)
                .is_some_and(|f| f.system)
                && matches!(raw_val, HolmValue::Null)
            {
                continue;
            }
            let typed_val = if let Some(field_spec) = entity_spec.fields.get(&field_name) {
                match coerce_and_validate_field(&entity, &field_name, field_spec, raw_val) {
                    Ok(v) => v,
                    Err(err) => {
                        let friendly = friendly_action_field_error(&field_name, &err, field_spec);
                        let msg = format!(
                            "目标小岛「{}」字段校验失败：{friendly}（本岛操作已保存）",
                            target_ir.meta.name
                        );
                        push_warn(
                            self,
                            CrossIslandStepStatus::TargetSchemaIncompatible {
                                message: msg.clone(),
                            },
                            if self.dry_run { None } else { Some(msg) },
                        );
                        return;
                    }
                }
            } else {
                raw_val
            };
            match holm_to_storage_json(&typed_val) {
                Ok(json_val) => {
                    payload.insert(field_name, json_val);
                }
                Err(err) => {
                    let msg = format!(
                        "目标小岛「{}」字段编码失败：{err}（本岛操作已保存）",
                        target_ir.meta.name
                    );
                    push_warn(
                        self,
                        CrossIslandStepStatus::TargetSchemaIncompatible {
                            message: msg.clone(),
                        },
                        if self.dry_run { None } else { Some(msg) },
                    );
                    return;
                }
            }
        }

        // Auto-fill target entity's `system: true` fields before required-field check.
        if let Err(err) = crate::system_fields::fill_system_fields_json_for_insert(
            self.storage,
            &target_island_id,
            &entity,
            entity_spec,
            &mut payload,
            self.clock.now_ms,
            &mut BTreeMap::new(),
        ) {
            let msg = format!(
                "目标小岛「{}」系统字段填充失败：{err}（本岛操作已保存）",
                target_ir.meta.name
            );
            push_warn(
                self,
                CrossIslandStepStatus::TargetExecutionFailed {
                    message: msg.clone(),
                },
                if self.dry_run { None } else { Some(msg) },
            );
            return;
        }

        // Backfill defaults for omitted fields and verify required fields without defaults.
        for (field_name, field_spec) in &entity_spec.fields {
            if !payload.contains_key(field_name) {
                if let Some(default) = &field_spec.default {
                    match holm_to_storage_json(default) {
                        Ok(json_val) => {
                            payload.insert(field_name.clone(), json_val);
                        }
                        Err(err) => {
                            let msg = format!(
                                "目标小岛「{}」默认值编码失败：{err}（本岛操作已保存）",
                                target_ir.meta.name
                            );
                            push_warn(
                                self,
                                CrossIslandStepStatus::TargetSchemaIncompatible {
                                    message: msg.clone(),
                                },
                                if self.dry_run { None } else { Some(msg) },
                            );
                            return;
                        }
                    }
                } else if field_spec.required {
                    let msg = format!(
                        "目标小岛「{}」实体 `{entity}` 新增必填字段 `{field_name}` 且无默认值（本岛操作已保存）",
                        target_ir.meta.name
                    );
                    push_warn(
                        self,
                        CrossIslandStepStatus::TargetSchemaIncompatible {
                            message: msg.clone(),
                        },
                        if self.dry_run { None } else { Some(msg) },
                    );
                    return;
                }
            }
        }

        if self.dry_run {
            push_warn(self, CrossIslandStepStatus::DryRunValidated, None);
            return;
        }

        let binding = entity_index_binding(entity_spec);
        match self.storage.insert_record(
            &target_island_id,
            &entity,
            target_head.schema_rev,
            payload,
            &binding,
            self.clock.now_ms,
        ) {
            Ok(inserted) => {
                push_warn(
                    self,
                    CrossIslandStepStatus::Succeeded {
                        inserted_record_id: Some(inserted.record_id),
                    },
                    None,
                );
            }
            Err(err) => {
                let msg = format!(
                    "向目标小岛「{}」写入失败：{err}（本岛操作已保存）",
                    target_ir.meta.name
                );
                push_warn(
                    self,
                    CrossIslandStepStatus::TargetExecutionFailed {
                        message: msg.clone(),
                    },
                    Some(msg),
                );
            }
        }
    }

    fn execute_cross_island_dispatch(
        &mut self,
        target_island_id: String,
        action_id: String,
        args: BTreeMap<String, HolmValue>,
    ) {
        let op = "dispatch_island_action".to_string();
        let push_warn = |this: &mut Self, status: CrossIslandStepStatus, toast: Option<String>| {
            if let Some(message) = toast {
                this.toasts.push(ToastEffect {
                    message,
                    tone: Some(Tone::Warning),
                });
            }
            this.cross_island_outcomes.push(CrossIslandStepOutcome {
                op: op.clone(),
                target_island_id: target_island_id.clone(),
                target_entity_or_action: Some(action_id.clone()),
                status,
            });
        };

        if target_island_id.is_empty()
            || target_island_id == self.island_id
            || target_island_id == self.ir.meta.island_id
        {
            let msg = "跨岛动作目标无效或指向当前小岛".to_string();
            push_warn(
                self,
                CrossIslandStepStatus::InvalidTarget {
                    message: msg.clone(),
                },
                Some(msg),
            );
            return;
        }

        if action_id.is_empty() {
            let msg = "跨岛动作未指定目标 action_id".to_string();
            push_warn(
                self,
                CrossIslandStepStatus::TargetMissing {
                    message: msg.clone(),
                },
                Some(msg),
            );
            return;
        }

        let next_depth = self.cross_island_depth.saturating_add(1);
        if next_depth > MAX_CROSS_ISLAND_DEPTH {
            let msg = format!(
                "已拦截跨岛递归动作派发（当前深度 {}，上限 {MAX_CROSS_ISLAND_DEPTH}）",
                self.cross_island_depth
            );
            push_warn(
                self,
                CrossIslandStepStatus::DepthLimitExceeded {
                    depth: next_depth,
                    max_depth: MAX_CROSS_ISLAND_DEPTH,
                    message: msg.clone(),
                },
                Some(msg),
            );
            return;
        }

        // Deny by default in live mode; skip grant check in Gate 3 dry-run sandbox.
        if !self.dry_run {
            let granted = self
                .storage
                .has_active_cross_island_grant(
                    self.island_id,
                    &target_island_id,
                    CrossIslandCapability::DispatchAction,
                )
                .unwrap_or(false);
            if !granted {
                let field_names: Vec<String> = args.keys().cloned().collect();
                let msg = format!(
                    "需要授权才能触发小岛「{target_island_id}」的动作 `{action_id}`（本岛操作已保存）"
                );
                push_warn(
                    self,
                    CrossIslandStepStatus::GrantRequired {
                        capability: CrossIslandActionCapability::DispatchAction,
                        field_names,
                        action_id: Some(action_id.clone()),
                        message: msg.clone(),
                    },
                    Some(msg),
                );
                return;
            }
        }

        let target_head = match self.storage.get_head_revision(&target_island_id) {
            Ok(rev) => rev,
            Err(_) => {
                let msg =
                    format!("目标小岛「{target_island_id}」已移除或暂不可用（本岛操作已保存）");
                push_warn(
                    self,
                    CrossIslandStepStatus::TargetIslandMissing {
                        message: msg.clone(),
                    },
                    if self.dry_run { None } else { Some(msg) },
                );
                return;
            }
        };

        let target_ir: IslandIr = match serde_json::from_str(&target_head.ir_json) {
            Ok(ir) => ir,
            Err(_) => {
                let msg =
                    format!("目标小岛「{target_island_id}」结构定义无法解析（本岛操作已保存）");
                push_warn(
                    self,
                    CrossIslandStepStatus::TargetSchemaIncompatible {
                        message: msg.clone(),
                    },
                    if self.dry_run { None } else { Some(msg) },
                );
                return;
            }
        };

        if !target_ir.actions.contains_key(&action_id) {
            let msg = format!(
                "目标小岛「{}」中已不存在动作 `{action_id}`（本岛操作已保存）",
                target_ir.meta.name
            );
            push_warn(
                self,
                CrossIslandStepStatus::TargetMissing {
                    message: msg.clone(),
                },
                if self.dry_run { None } else { Some(msg) },
            );
            return;
        }

        if self.dry_run {
            push_warn(self, CrossIslandStepStatus::DryRunValidated, None);
            return;
        }

        let target_view_id = if target_ir.views.contains_key("home") {
            "home"
        } else if let Some(first) = target_ir.views.keys().next() {
            first.as_str()
        } else {
            let msg = format!(
                "目标小岛「{}」缺少可用视图（本岛操作已保存）",
                target_ir.meta.name
            );
            push_warn(
                self,
                CrossIslandStepStatus::TargetMissing {
                    message: msg.clone(),
                },
                Some(msg),
            );
            return;
        };

        match execute_action(
            &target_ir,
            self.storage,
            ActionRequest {
                island_id: &target_island_id,
                action_id: &action_id,
                active_view_id: target_view_id,
                args,
                form_draft: BTreeMap::new(),
                view_state: BTreeMap::new(),
                route_params: BTreeMap::new(),
                clock: self.clock,
                snapshot_seq: 0,
                dry_run: false,
                cross_island_depth: next_depth,
            },
        ) {
            Ok(inner) => {
                if inner.succeeded && inner.field_errors.is_empty() {
                    let inserted_id = inner.inserted_records.first().map(|r| r.record_id.clone());
                    push_warn(
                        self,
                        CrossIslandStepStatus::Succeeded {
                            inserted_record_id: inserted_id,
                        },
                        None,
                    );
                } else {
                    let msg = format!(
                        "目标小岛「{}」动作 `{action_id}` 校验未通过（本岛操作已保存）",
                        target_ir.meta.name
                    );
                    push_warn(
                        self,
                        CrossIslandStepStatus::TargetExecutionFailed {
                            message: msg.clone(),
                        },
                        Some(msg),
                    );
                }
                // Surface any nested cross-island outcomes (e.g., DepthLimitExceeded on A->B->A).
                self.cross_island_outcomes
                    .extend(inner.cross_island_outcomes);
                self.toasts.extend(inner.toasts);
            }
            Err(err) => {
                let msg = format!(
                    "目标小岛「{}」动作 `{action_id}` 执行失败：{err}（本岛操作已保存）",
                    target_ir.meta.name
                );
                push_warn(
                    self,
                    CrossIslandStepStatus::TargetExecutionFailed {
                        message: msg.clone(),
                    },
                    Some(msg),
                );
            }
        }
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

fn is_action_field_error(err: &RuntimeError) -> bool {
    matches!(
        err,
        RuntimeError::FieldTypeMismatch { .. }
            | RuntimeError::ConstraintViolation { .. }
            | RuntimeError::MissingRequiredField { .. }
    )
}

fn friendly_action_field_error(field_name: &str, err: &RuntimeError, spec: &FieldSpec) -> String {
    let is_amount = field_name.eq_ignore_ascii_case("amount");
    match err {
        RuntimeError::MissingRequiredField { .. } => {
            if spec.field_type == FieldType::Number {
                if is_amount {
                    "请输入有效数字金额，例如 28.5".to_string()
                } else {
                    "请输入有效数字".to_string()
                }
            } else {
                "请填写这项必填内容".to_string()
            }
        }
        RuntimeError::FieldTypeMismatch { expected, .. } => match *expected {
            "number" => {
                if is_amount {
                    "请输入有效数字金额，例如 28.5".to_string()
                } else {
                    "请输入有效数字".to_string()
                }
            }
            "timestamp" => "请输入有效日期时间".to_string(),
            "bool" => "请选择是或否".to_string(),
            "enum" => "请选择列表中的有效选项".to_string(),
            _ => "输入格式不正确".to_string(),
        },
        RuntimeError::ConstraintViolation { code, message, .. } => match *code {
            "below_min" => {
                if is_amount && spec.min.is_some_and(|m| m > 0.0) {
                    "金额必须大于 0".to_string()
                } else if let Some(min) = spec.min {
                    format!("数值不能小于 {min}")
                } else {
                    message.clone()
                }
            }
            "above_max" => {
                if let Some(max) = spec.max {
                    format!("数值不能超过 {max}")
                } else {
                    message.clone()
                }
            }
            "non_finite_float" => {
                if is_amount {
                    "请输入有效数字金额，例如 28.5".to_string()
                } else {
                    "请输入有效数字".to_string()
                }
            }
            "enum_mismatch" => "请选择列表中的有效选项".to_string(),
            _ => message.clone(),
        },
        other => other.to_string(),
    }
}

fn expr_references_form(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.contains("{{") {
        if let Ok(analysis) = analyze_template(trimmed, holm_expr::EvalLevel::Row) {
            return !analysis.form_keys.is_empty();
        }
        return trimmed.contains("form.");
    }
    let parsed = if trimmed.starts_with("expr(") {
        parse_prefixed_expr(trimmed).ok().flatten()
    } else {
        parse_expr(trimmed).ok()
    };
    if let Some(ast) = parsed {
        if let Ok(analysis) = analyze_expr(&ast, holm_expr::EvalLevel::Row) {
            return !analysis.form_keys.is_empty();
        }
    }
    trimmed.contains("form.")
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

#[cfg(test)]
mod cross_island_tests {
    use super::*;
    use holm_ir::{ActionDef, EntitySpec, IslandMeta, SchemaSpec, ViewNode, ViewNodeKind};

    const NOW_MS: i64 = 1_797_480_000_000;
    const TZ_OFFSET: i32 = 8 * 3600;

    fn empty_page_views() -> BTreeMap<String, ViewNode> {
        let mut views = BTreeMap::new();
        views.insert(
            "home".to_string(),
            ViewNode {
                id: "home_page".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "Home".to_string(),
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
        views
    }

    fn base_island(island_id: &str, name: &str, entity: &str, require_category: bool) -> IslandIr {
        let mut fields = BTreeMap::new();
        fields.insert(
            "note".to_string(),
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
        fields.insert(
            "amount".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: true,
                min: Some(0.0),
                max: Some(10000.0),
                enum_values: None,
                default: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        if require_category {
            fields.insert(
                "category".to_string(),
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
        }
        let mut entities = BTreeMap::new();
        entities.insert(
            entity.to_string(),
            EntitySpec {
                label: None,
                fields,
            },
        );
        IslandIr {
            ir_version: holm_ir::IR_VERSION_V0_5.to_string(),
            meta: IslandMeta {
                island_id: island_id.to_string(),
                name: name.to_string(),
                icon: "sparkles".to_string(),
                accent: "amber".to_string(),
                description: None,
                capabilities: Vec::new(),
                cover_attachment_id: None,
            },
            schema: SchemaSpec { entities },
            state: BTreeMap::new(),
            queries: BTreeMap::new(),
            views: empty_page_views(),
            actions: BTreeMap::new(),
            integrations: None,
            theme: None,
            reminders: Vec::new(),
        }
    }

    fn make_req<'a>(
        island_id: &'a str,
        action_id: &'a str,
        dry_run: bool,
        cross_island_depth: u8,
    ) -> ActionRequest<'a> {
        ActionRequest {
            island_id,
            action_id,
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock: EvalClock::new(NOW_MS, TZ_OFFSET),
            snapshot_seq: 1,
            dry_run,
            cross_island_depth,
        }
    }

    #[test]
    fn cross_island_grant_lifecycle_and_local_preservation() {
        let storage = HolmStorage::open_in_memory().expect("open storage");

        let mut source = base_island("coffee_a", "Coffee", "cup", false);
        let mut local_data = BTreeMap::new();
        local_data.insert("note".to_string(), "\"Latte\"".to_string());
        local_data.insert("amount".to_string(), "32".to_string());
        let mut cross_data = BTreeMap::new();
        cross_data.insert("note".to_string(), "\"Coffee: Latte\"".to_string());
        cross_data.insert("amount".to_string(), "32".to_string());
        source.actions.insert(
            "log_and_bill".to_string(),
            ActionDef {
                confirm: None,
                steps: vec![
                    ActionStep::InsertRecord {
                        entity: "cup".to_string(),
                        data: local_data,
                    },
                    ActionStep::InsertCrossIslandRecord {
                        target_island_id: "ledger_b".to_string(),
                        entity: "expense".to_string(),
                        data: cross_data,
                    },
                ],
            },
        );
        let target = base_island("ledger_b", "Ledger", "expense", false);

        storage
            .create_island(
                "coffee_a",
                "Coffee",
                &serde_json::to_string(&source).unwrap(),
                "init",
                NOW_MS,
            )
            .unwrap();
        storage
            .create_island(
                "ledger_b",
                "Ledger",
                &serde_json::to_string(&target).unwrap(),
                "init",
                NOW_MS,
            )
            .unwrap();

        // 1. Unauthorized: local write succeeds, cross-island returns GrantRequired.
        let r1 = execute_action(
            &source,
            &storage,
            make_req("coffee_a", "log_and_bill", false, 0),
        )
        .expect("action succeeds locally");
        assert!(r1.succeeded);
        assert!(r1.mutated);
        assert_eq!(r1.inserted_records.len(), 1);
        assert_eq!(r1.cross_island_outcomes.len(), 1);
        assert!(matches!(
            &r1.cross_island_outcomes[0].status,
            CrossIslandStepStatus::GrantRequired {
                capability: CrossIslandActionCapability::WriteRecord,
                ..
            }
        ));
        assert_eq!(
            storage
                .list_records("ledger_b", "expense", None)
                .unwrap()
                .len(),
            0
        );

        // 2. Dry-run (Gate 3 sandbox): validates target WITHOUT grant and WITHOUT writing.
        let dry = execute_action(
            &source,
            &storage,
            make_req("coffee_a", "log_and_bill", true, 0),
        )
        .expect("dry run succeeds");
        assert!(dry.succeeded);
        assert!(matches!(
            &dry.cross_island_outcomes[0].status,
            CrossIslandStepStatus::DryRunValidated
        ));
        assert_eq!(
            storage
                .list_records("ledger_b", "expense", None)
                .unwrap()
                .len(),
            0
        );

        // 3. Grant enabled -> both local and cross-island writes succeed.
        let oplog_before = storage.list_unsynced_oplog().unwrap().len();
        storage
            .set_cross_island_grant(
                "coffee_a",
                "ledger_b",
                CrossIslandCapability::WriteRecord,
                true,
                Some("auto bill"),
                NOW_MS,
            )
            .unwrap();
        // Local-only grants must never enqueue E2EE sync ops.
        assert_eq!(storage.list_unsynced_oplog().unwrap().len(), oplog_before);
        let r2 = execute_action(
            &source,
            &storage,
            make_req("coffee_a", "log_and_bill", false, 0),
        )
        .expect("authorized action succeeds");
        assert!(r2.succeeded);
        assert!(matches!(
            &r2.cross_island_outcomes[0].status,
            CrossIslandStepStatus::Succeeded {
                inserted_record_id: Some(_)
            }
        ));
        assert_eq!(
            storage
                .list_records("ledger_b", "expense", None)
                .unwrap()
                .len(),
            1
        );

        // 4. Revoked -> blocked again immediately, local write still succeeds.
        storage
            .set_cross_island_grant(
                "coffee_a",
                "ledger_b",
                CrossIslandCapability::WriteRecord,
                false,
                None,
                NOW_MS + 1000,
            )
            .unwrap();
        let r3 = execute_action(
            &source,
            &storage,
            make_req("coffee_a", "log_and_bill", false, 0),
        )
        .expect("revoked action still saves local");
        assert!(r3.succeeded);
        assert!(matches!(
            &r3.cross_island_outcomes[0].status,
            CrossIslandStepStatus::GrantRequired { .. }
        ));
        assert_eq!(
            storage
                .list_records("ledger_b", "expense", None)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            storage.list_records("coffee_a", "cup", None).unwrap().len(),
            4
        );

        // 5. Re-grant, then break target schema (new required field without default).
        storage
            .set_cross_island_grant(
                "coffee_a",
                "ledger_b",
                CrossIslandCapability::WriteRecord,
                true,
                None,
                NOW_MS + 2000,
            )
            .unwrap();
        let broken_target = base_island("ledger_b", "Ledger", "expense", true);
        storage
            .commit_revision(
                "ledger_b",
                None,
                &serde_json::to_string(&broken_target).unwrap(),
                None,
                "require category",
                true,
                NOW_MS + 2000,
            )
            .unwrap();
        let r4 = execute_action(
            &source,
            &storage,
            make_req("coffee_a", "log_and_bill", false, 0),
        )
        .expect("schema mismatch preserves local");
        assert!(r4.succeeded);
        assert!(matches!(
            &r4.cross_island_outcomes[0].status,
            CrossIslandStepStatus::TargetSchemaIncompatible { .. }
        ));

        // 6. Delete target island -> clears bidirectional grants, recreating same ID starts ungranted.
        storage.delete_island("ledger_b", NOW_MS + 3000).unwrap();
        assert!(storage
            .list_cross_island_grants(Some("coffee_a"))
            .unwrap()
            .is_empty());
        let r5 = execute_action(
            &source,
            &storage,
            make_req("coffee_a", "log_and_bill", false, 0),
        )
        .expect("deleted target preserves local");
        assert!(r5.succeeded);
        assert!(matches!(
            &r5.cross_island_outcomes[0].status,
            CrossIslandStepStatus::GrantRequired { .. }
        ));
        // Recreate target island with identical ID: no ghost grant resurrected.
        storage
            .create_island(
                "ledger_b",
                "Ledger Reborn",
                &serde_json::to_string(&target).unwrap(),
                "recreate",
                NOW_MS + 4000,
            )
            .unwrap();
        assert!(!storage
            .has_active_cross_island_grant(
                "coffee_a",
                "ledger_b",
                CrossIslandCapability::WriteRecord
            )
            .unwrap());
    }

    #[test]
    fn cross_island_dispatch_blocks_a_to_b_to_a_recursion_and_nav_requires_no_grant() {
        let storage = HolmStorage::open_in_memory().expect("open storage");

        let mut island_a = base_island("island_a", "A", "item", false);
        island_a.actions.insert(
            "bounce_to_b".to_string(),
            ActionDef {
                confirm: None,
                steps: vec![
                    ActionStep::NavigateIsland {
                        target_island_id: "island_b".to_string(),
                        view_id: Some("home".to_string()),
                        params: BTreeMap::new(),
                    },
                    ActionStep::DispatchIslandAction {
                        target_island_id: "island_b".to_string(),
                        action_id: "bounce_to_a".to_string(),
                        args: BTreeMap::new(),
                    },
                ],
            },
        );
        let mut island_b = base_island("island_b", "B", "item", false);
        island_b.actions.insert(
            "bounce_to_a".to_string(),
            ActionDef {
                confirm: None,
                steps: vec![ActionStep::DispatchIslandAction {
                    target_island_id: "island_a".to_string(),
                    action_id: "bounce_to_b".to_string(),
                    args: BTreeMap::new(),
                }],
            },
        );

        storage
            .create_island(
                "island_a",
                "A",
                &serde_json::to_string(&island_a).unwrap(),
                "init",
                NOW_MS,
            )
            .unwrap();
        storage
            .create_island(
                "island_b",
                "B",
                &serde_json::to_string(&island_b).unwrap(),
                "init",
                NOW_MS,
            )
            .unwrap();

        // Grant BOTH directions explicitly to prove MAX_CROSS_ISLAND_DEPTH = 1 stops A -> B -> A.
        storage
            .set_cross_island_grant(
                "island_a",
                "island_b",
                CrossIslandCapability::DispatchAction,
                true,
                None,
                NOW_MS,
            )
            .unwrap();
        storage
            .set_cross_island_grant(
                "island_b",
                "island_a",
                CrossIslandCapability::DispatchAction,
                true,
                None,
                NOW_MS,
            )
            .unwrap();

        let res = execute_action(
            &island_a,
            &storage,
            make_req("island_a", "bounce_to_b", false, 0),
        )
        .expect("no stack overflow / loop");
        assert!(res.succeeded);
        assert_eq!(
            res.cross_island_nav
                .as_ref()
                .map(|n| n.target_island_id.as_str()),
            Some("island_b")
        );
        assert!(res.cross_island_outcomes.iter().any(|o| matches!(
            o.status,
            CrossIslandStepStatus::DepthLimitExceeded {
                max_depth: MAX_CROSS_ISLAND_DEPTH,
                ..
            }
        )));
    }

    #[test]
    fn insert_record_maps_invalid_numeric_text_to_field_error_without_mutation() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let mut fields = BTreeMap::new();
        fields.insert(
            "title".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: true,
                default: None,
                enum_values: None,
                min: None,
                max: None,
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
                enum_values: None,
                min: Some(0.01),
                max: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        let mut entities = BTreeMap::new();
        entities.insert(
            "transaction".to_string(),
            EntitySpec {
                label: Some("账单".to_string()),
                fields,
            },
        );
        let mut data = BTreeMap::new();
        data.insert("title".to_string(), "form.title".to_string());
        data.insert("amount".to_string(), "form.amount".to_string());
        let mut actions = BTreeMap::new();
        actions.insert(
            "create_tx".to_string(),
            ActionDef {
                steps: vec![ActionStep::InsertRecord {
                    entity: "transaction".to_string(),
                    data,
                }],
                confirm: None,
            },
        );
        let ir = IslandIr {
            ir_version: "1.0".to_string(),
            meta: IslandMeta {
                island_id: "daily_ledger".to_string(),
                name: "极简日常记账".to_string(),
                description: Some("记账".to_string()),
                icon: "wallet".to_string(),
                accent: "emerald".to_string(),
                capabilities: vec!["local_storage".to_string()],
                cover_attachment_id: None,
            },
            schema: SchemaSpec { entities },
            state: BTreeMap::new(),
            queries: BTreeMap::new(),
            views: empty_page_views(),
            actions,
            reminders: Vec::new(),
            integrations: None,
            theme: None,
        };
        let ir_json = serde_json::to_string(&ir).unwrap();
        storage
            .create_island("daily_ledger", "极简日常记账", &ir_json, "init", NOW_MS)
            .unwrap();

        let mut bad_draft = BTreeMap::new();
        bad_draft.insert("title".to_string(), HolmValue::Text("午餐".to_string()));
        bad_draft.insert("amount".to_string(), HolmValue::Text("abc".to_string()));
        let out = execute_action(
            &ir,
            &storage,
            ActionRequest {
                island_id: "daily_ledger",
                action_id: "create_tx",
                active_view_id: "home",
                args: BTreeMap::new(),
                form_draft: bad_draft,
                view_state: BTreeMap::new(),
                route_params: BTreeMap::new(),
                clock: EvalClock::new(NOW_MS, TZ_OFFSET),
                snapshot_seq: 1,
                dry_run: false,
                cross_island_depth: 0,
            },
        )
        .expect("should return structured validation outcome, not fatal error");
        assert!(!out.succeeded);
        assert!(!out.mutated);
        assert!(out.field_errors.contains_key("amount"));
        assert!(storage
            .list_records("daily_ledger", "transaction", None)
            .unwrap()
            .is_empty());
    }
}
