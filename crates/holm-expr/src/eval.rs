use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;

use crate::analyze::{analyze_expr, EvalLevel};
use crate::ast::{BinaryOp, Expr, PathRef, UnaryOp, MAX_EVAL_STEPS};
use crate::builtins::{
    compare_values, compute_streak, eval_scalar_builtin, local_datetime, require_number,
    require_timestamp, validate_call, BuiltinKind,
};
use crate::context::{EvalClock, GroupEvalContext, RowEvalContext};
use crate::error::ExprError;
use crate::parser::{parse_expr, parse_prefixed_expr, parse_template, TemplatePart};
use crate::value::{normalize_float, ExprValue};

struct EvalBudget {
    steps: usize,
    limit: usize,
}

impl EvalBudget {
    fn new(limit: usize) -> Self {
        Self { steps: 0, limit }
    }

    fn step(&mut self) -> Result<(), ExprError> {
        self.steps += 1;
        if self.steps > self.limit {
            return Err(ExprError::BudgetExceeded {
                kind: "eval_steps",
                limit: self.limit,
                actual: self.steps,
            });
        }
        Ok(())
    }
}

enum EvalTarget<'a> {
    Row(&'a RowEvalContext),
    Group {
        ctx: &'a GroupEvalContext,
        inside_aggregate: Option<&'a str>,
    },
}

impl<'a> EvalTarget<'a> {
    fn clock(&self) -> EvalClock {
        match self {
            Self::Row(ctx) => ctx.clock,
            Self::Group { ctx, .. } => ctx.clock,
        }
    }

    fn resolve_path(&self, path: &PathRef) -> Result<ExprValue, ExprError> {
        let (state, params, args, form, queries) = match self {
            Self::Row(ctx) => (&ctx.state, &ctx.params, &ctx.args, &ctx.form, &ctx.queries),
            Self::Group { ctx, .. } => {
                (&ctx.state, &ctx.params, &ctx.args, &ctx.form, &ctx.queries)
            }
        };
        match path {
            PathRef::Field(name) => match self {
                Self::Row(ctx) => Ok(ctx.fields.get(name).cloned().unwrap_or(ExprValue::Null)),
                Self::Group { .. } => Err(ExprError::RowFieldOutsideAggregate {
                    field: name.clone(),
                }),
            },
            PathRef::State(k) => Ok(state.get(k).cloned().unwrap_or(ExprValue::Null)),
            PathRef::Param(k) => Ok(params.get(k).cloned().unwrap_or(ExprValue::Null)),
            PathRef::Arg(k) => Ok(args.get(k).cloned().unwrap_or(ExprValue::Null)),
            PathRef::Form(k) => Ok(form.get(k).cloned().unwrap_or(ExprValue::Null)),
            PathRef::Query { query_id, field } => queries
                .get(query_id)
                .and_then(|cols| cols.get(field))
                .cloned()
                .ok_or_else(|| ExprError::MissingQueryValue {
                    query_id: query_id.clone(),
                    field: field.clone(),
                }),
        }
    }
}

/// Evaluates a parsed expression in a row-level context (aggregates forbidden).
pub fn eval_row(expr: &Expr, ctx: &RowEvalContext) -> Result<ExprValue, ExprError> {
    let _ = analyze_expr(expr, EvalLevel::Row)?;
    let mut budget = EvalBudget::new(MAX_EVAL_STEPS);
    eval_inner(expr, &EvalTarget::Row(ctx), &mut budget)
}

/// Evaluates a parsed expression in a group-level context (aggregates allowed, no nesting).
pub fn eval_group(expr: &Expr, ctx: &GroupEvalContext) -> Result<ExprValue, ExprError> {
    let _ = analyze_expr(expr, EvalLevel::Group)?;
    let mut budget = EvalBudget::new(MAX_EVAL_STEPS);
    eval_inner(
        expr,
        &EvalTarget::Group {
            ctx,
            inside_aggregate: None,
        },
        &mut budget,
    )
}

/// Parses and evaluates a raw expression or `"expr(...)"`-prefixed string in a row context.
pub fn eval_row_str(input: &str, ctx: &RowEvalContext) -> Result<ExprValue, ExprError> {
    let expr = match parse_prefixed_expr(input)? {
        Some(expr) => expr,
        None => parse_expr(input)?,
    };
    eval_row(&expr, ctx)
}

/// Parses and evaluates a raw expression or `"expr(...)"`-prefixed string in a group context.
pub fn eval_group_str(input: &str, ctx: &GroupEvalContext) -> Result<ExprValue, ExprError> {
    let expr = match parse_prefixed_expr(input)? {
        Some(expr) => expr,
        None => parse_expr(input)?,
    };
    eval_group(&expr, ctx)
}

/// Evaluates a string template (`"text {{expr}}"` or `"expr(...)"`) against a row context
/// using strict canonical value formatting (`TimestampMs` renders as raw epoch ms).
///
/// Use [`eval_display_template`] for human-facing UI text slots that should format timestamps
/// in the user's local timezone.
pub fn eval_template(template: &str, ctx: &RowEvalContext) -> Result<String, ExprError> {
    let parts = parse_template(template)?;
    let mut budget = EvalBudget::new(MAX_EVAL_STEPS);
    let mut out = String::new();
    for part in parts {
        match part {
            TemplatePart::Literal(s) => out.push_str(&s),
            TemplatePart::Expr(expr) => {
                let _ = analyze_expr(&expr, EvalLevel::Row)?;
                let val = eval_inner(&expr, &EvalTarget::Row(ctx), &mut budget)?;
                out.push_str(&val.to_display_string());
            }
        }
    }
    Ok(out)
}

/// Evaluates a human-facing UI display template (`"text {{expr}}"` or `"expr(...)"`) against a
/// row context, formatting `TimestampMs` in `ctx.clock.tz_offset_secs`.
#[allow(dead_code)]
pub fn eval_display_template(template: &str, ctx: &RowEvalContext) -> Result<String, ExprError> {
    let parts = parse_template(template)?;
    let mut budget = EvalBudget::new(MAX_EVAL_STEPS);
    let mut out = String::new();
    for part in parts {
        match part {
            TemplatePart::Literal(s) => out.push_str(&s),
            TemplatePart::Expr(expr) => {
                let _ = analyze_expr(&expr, EvalLevel::Row)?;
                let val = eval_inner(&expr, &EvalTarget::Row(ctx), &mut budget)?;
                out.push_str(&val.to_display_string_in_tz(ctx.clock.tz_offset_secs));
            }
        }
    }
    Ok(out)
}

/// Evaluates a string template (`"text {{expr}}"` or `"expr(...)"`) against a group context
/// using strict canonical value formatting.
pub fn eval_template_group(template: &str, ctx: &GroupEvalContext) -> Result<String, ExprError> {
    let parts = parse_template(template)?;
    let mut budget = EvalBudget::new(MAX_EVAL_STEPS);
    let mut out = String::new();
    for part in parts {
        match part {
            TemplatePart::Literal(s) => out.push_str(&s),
            TemplatePart::Expr(expr) => {
                let _ = analyze_expr(&expr, EvalLevel::Group)?;
                let val = eval_inner(
                    &expr,
                    &EvalTarget::Group {
                        ctx,
                        inside_aggregate: None,
                    },
                    &mut budget,
                )?;
                out.push_str(&val.to_display_string());
            }
        }
    }
    Ok(out)
}

/// Evaluates a human-facing UI display template against a group context, formatting
/// `TimestampMs` in `ctx.clock.tz_offset_secs`.
#[allow(dead_code)]
pub fn eval_display_template_group(
    template: &str,
    ctx: &GroupEvalContext,
) -> Result<String, ExprError> {
    let parts = parse_template(template)?;
    let mut budget = EvalBudget::new(MAX_EVAL_STEPS);
    let mut out = String::new();
    for part in parts {
        match part {
            TemplatePart::Literal(s) => out.push_str(&s),
            TemplatePart::Expr(expr) => {
                let _ = analyze_expr(&expr, EvalLevel::Group)?;
                let val = eval_inner(
                    &expr,
                    &EvalTarget::Group {
                        ctx,
                        inside_aggregate: None,
                    },
                    &mut budget,
                )?;
                out.push_str(&val.to_display_string_in_tz(ctx.clock.tz_offset_secs));
            }
        }
    }
    Ok(out)
}

fn eval_inner(
    expr: &Expr,
    target: &EvalTarget<'_>,
    budget: &mut EvalBudget,
) -> Result<ExprValue, ExprError> {
    budget.step()?;

    match expr {
        Expr::Literal(val) => match val {
            ExprValue::Float(f) => ExprValue::float(*f),
            other => Ok(other.clone()),
        },
        Expr::Path(path) => target.resolve_path(path),
        Expr::Unary { op, expr } => {
            let val = eval_inner(expr, target, budget)?;
            eval_unary(*op, val)
        }
        Expr::Binary { op, left, right } => eval_binary(*op, left, right, target, budget),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            let c = eval_inner(cond, target, budget)?;
            match c {
                ExprValue::Bool(true) => eval_inner(then_expr, target, budget),
                ExprValue::Bool(false) => eval_inner(else_expr, target, budget),
                other => Err(ExprError::TypeMismatch {
                    context: "ternary condition".to_string(),
                    expected: "bool".to_string(),
                    actual: other.type_name().to_string(),
                }),
            }
        }
        Expr::Call { name, args } => {
            let spec = validate_call(name, args.len())?;
            match spec.kind {
                BuiltinKind::Aggregate => match target {
                    EvalTarget::Row(_) => {
                        Err(ExprError::AggregateNotAllowedInRowContext { name: name.clone() })
                    }
                    EvalTarget::Group {
                        inside_aggregate: Some(outer),
                        ..
                    } => Err(ExprError::NestedAggregate {
                        outer: (*outer).to_string(),
                        inner: name.clone(),
                    }),
                    EvalTarget::Group {
                        ctx,
                        inside_aggregate: None,
                    } => eval_aggregate(name, args, ctx, budget),
                },
                BuiltinKind::Scalar => {
                    if name == "coalesce" {
                        for arg in args {
                            let val = eval_inner(arg, target, budget)?;
                            if !val.is_null() {
                                return Ok(val);
                            }
                        }
                        return Ok(ExprValue::Null);
                    }
                    let mut eval_args = Vec::with_capacity(args.len());
                    for arg in args {
                        eval_args.push(eval_inner(arg, target, budget)?);
                    }
                    eval_scalar_builtin(name, eval_args, target.clock())
                }
            }
        }
    }
}

fn eval_unary(op: UnaryOp, val: ExprValue) -> Result<ExprValue, ExprError> {
    match op {
        UnaryOp::Neg => match val {
            ExprValue::Int(n) => {
                let negated = n.checked_neg().ok_or_else(|| ExprError::MathDomain {
                    message: "integer overflow in unary negation".to_string(),
                })?;
                Ok(ExprValue::Int(negated))
            }
            ExprValue::Float(f) => ExprValue::float(-f),
            other => Err(ExprError::TypeMismatch {
                context: "unary `-`".to_string(),
                expected: "number".to_string(),
                actual: other.type_name().to_string(),
            }),
        },
        UnaryOp::Pos => match val {
            ExprValue::Int(n) => Ok(ExprValue::Int(n)),
            ExprValue::Float(f) => ExprValue::float(f),
            other => Err(ExprError::TypeMismatch {
                context: "unary `+`".to_string(),
                expected: "number".to_string(),
                actual: other.type_name().to_string(),
            }),
        },
        UnaryOp::Not => match val {
            ExprValue::Bool(b) => Ok(ExprValue::Bool(!b)),
            other => Err(ExprError::TypeMismatch {
                context: "unary `!`".to_string(),
                expected: "bool".to_string(),
                actual: other.type_name().to_string(),
            }),
        },
    }
}

fn eval_binary(
    op: BinaryOp,
    left: &Expr,
    right: &Expr,
    target: &EvalTarget<'_>,
    budget: &mut EvalBudget,
) -> Result<ExprValue, ExprError> {
    match op {
        BinaryOp::And => {
            let lval = eval_inner(left, target, budget)?;
            match lval {
                ExprValue::Bool(false) => Ok(ExprValue::Bool(false)),
                ExprValue::Bool(true) => {
                    let rval = eval_inner(right, target, budget)?;
                    match rval {
                        ExprValue::Bool(b) => Ok(ExprValue::Bool(b)),
                        other => Err(ExprError::TypeMismatch {
                            context: "logical `&&` right operand".to_string(),
                            expected: "bool".to_string(),
                            actual: other.type_name().to_string(),
                        }),
                    }
                }
                other => Err(ExprError::TypeMismatch {
                    context: "logical `&&` left operand".to_string(),
                    expected: "bool".to_string(),
                    actual: other.type_name().to_string(),
                }),
            }
        }
        BinaryOp::Or => {
            let lval = eval_inner(left, target, budget)?;
            match lval {
                ExprValue::Bool(true) => Ok(ExprValue::Bool(true)),
                ExprValue::Bool(false) => {
                    let rval = eval_inner(right, target, budget)?;
                    match rval {
                        ExprValue::Bool(b) => Ok(ExprValue::Bool(b)),
                        other => Err(ExprError::TypeMismatch {
                            context: "logical `||` right operand".to_string(),
                            expected: "bool".to_string(),
                            actual: other.type_name().to_string(),
                        }),
                    }
                }
                other => Err(ExprError::TypeMismatch {
                    context: "logical `||` left operand".to_string(),
                    expected: "bool".to_string(),
                    actual: other.type_name().to_string(),
                }),
            }
        }
        _ => {
            let lval = eval_inner(left, target, budget)?;
            let rval = eval_inner(right, target, budget)?;
            match op {
                BinaryOp::Add => eval_add(&lval, &rval),
                BinaryOp::Sub => eval_sub(&lval, &rval),
                BinaryOp::Mul => eval_mul(&lval, &rval),
                BinaryOp::Div => eval_div(&lval, &rval),
                BinaryOp::Mod => eval_mod(&lval, &rval),
                BinaryOp::Eq => Ok(ExprValue::Bool(values_equal(&lval, &rval))),
                BinaryOp::Ne => Ok(ExprValue::Bool(!values_equal(&lval, &rval))),
                BinaryOp::Lt => {
                    let ord = compare_values(&lval, &rval, "operator `<`")?;
                    Ok(ExprValue::Bool(ord == Ordering::Less))
                }
                BinaryOp::Le => {
                    let ord = compare_values(&lval, &rval, "operator `<=`")?;
                    Ok(ExprValue::Bool(ord != Ordering::Greater))
                }
                BinaryOp::Gt => {
                    let ord = compare_values(&lval, &rval, "operator `>`")?;
                    Ok(ExprValue::Bool(ord == Ordering::Greater))
                }
                BinaryOp::Ge => {
                    let ord = compare_values(&lval, &rval, "operator `>=`")?;
                    Ok(ExprValue::Bool(ord != Ordering::Less))
                }
                BinaryOp::And | BinaryOp::Or => unreachable!(),
            }
        }
    }
}

fn eval_add(l: &ExprValue, r: &ExprValue) -> Result<ExprValue, ExprError> {
    match (l, r) {
        (ExprValue::Int(a), ExprValue::Int(b)) => {
            a.checked_add(*b)
                .map(ExprValue::Int)
                .ok_or_else(|| ExprError::MathDomain {
                    message: "integer overflow in `+`".to_string(),
                })
        }
        (ExprValue::Int(_), ExprValue::Float(_))
        | (ExprValue::Float(_), ExprValue::Int(_))
        | (ExprValue::Float(_), ExprValue::Float(_)) => {
            let af = require_number(l, "operator `+`")?;
            let bf = require_number(r, "operator `+`")?;
            ExprValue::float(af + bf)
        }
        _ => Err(ExprError::TypeMismatch {
            context: "operator `+`".to_string(),
            expected: "numbers".to_string(),
            actual: format!("({}, {})", l.type_name(), r.type_name()),
        }),
    }
}

fn eval_sub(l: &ExprValue, r: &ExprValue) -> Result<ExprValue, ExprError> {
    match (l, r) {
        (ExprValue::Int(a), ExprValue::Int(b)) => {
            a.checked_sub(*b)
                .map(ExprValue::Int)
                .ok_or_else(|| ExprError::MathDomain {
                    message: "integer overflow in `-`".to_string(),
                })
        }
        (ExprValue::Int(_), ExprValue::Float(_))
        | (ExprValue::Float(_), ExprValue::Int(_))
        | (ExprValue::Float(_), ExprValue::Float(_)) => {
            let af = require_number(l, "operator `-`")?;
            let bf = require_number(r, "operator `-`")?;
            ExprValue::float(af - bf)
        }
        _ => Err(ExprError::TypeMismatch {
            context: "operator `-`".to_string(),
            expected: "numbers".to_string(),
            actual: format!("({}, {})", l.type_name(), r.type_name()),
        }),
    }
}

fn eval_mul(l: &ExprValue, r: &ExprValue) -> Result<ExprValue, ExprError> {
    match (l, r) {
        (ExprValue::Int(a), ExprValue::Int(b)) => {
            a.checked_mul(*b)
                .map(ExprValue::Int)
                .ok_or_else(|| ExprError::MathDomain {
                    message: "integer overflow in `*`".to_string(),
                })
        }
        (ExprValue::Int(_), ExprValue::Float(_))
        | (ExprValue::Float(_), ExprValue::Int(_))
        | (ExprValue::Float(_), ExprValue::Float(_)) => {
            let af = require_number(l, "operator `*`")?;
            let bf = require_number(r, "operator `*`")?;
            ExprValue::float(af * bf)
        }
        _ => Err(ExprError::TypeMismatch {
            context: "operator `*`".to_string(),
            expected: "numbers".to_string(),
            actual: format!("({}, {})", l.type_name(), r.type_name()),
        }),
    }
}

fn eval_div(l: &ExprValue, r: &ExprValue) -> Result<ExprValue, ExprError> {
    let af = require_number(l, "operator `/`")?;
    let bf = require_number(r, "operator `/`")?;
    if bf == 0.0 {
        return Err(ExprError::MathDomain {
            message: "division by zero".to_string(),
        });
    }
    ExprValue::float(af / bf)
}

fn eval_mod(l: &ExprValue, r: &ExprValue) -> Result<ExprValue, ExprError> {
    match (l, r) {
        (ExprValue::Int(a), ExprValue::Int(b)) => {
            if *b == 0 {
                return Err(ExprError::MathDomain {
                    message: "modulo by zero".to_string(),
                });
            }
            a.checked_rem(*b)
                .map(ExprValue::Int)
                .ok_or_else(|| ExprError::MathDomain {
                    message: "integer overflow in `%`".to_string(),
                })
        }
        (ExprValue::Int(_), ExprValue::Float(_))
        | (ExprValue::Float(_), ExprValue::Int(_))
        | (ExprValue::Float(_), ExprValue::Float(_)) => {
            let af = require_number(l, "operator `%`")?;
            let bf = require_number(r, "operator `%`")?;
            if bf == 0.0 {
                return Err(ExprError::MathDomain {
                    message: "modulo by zero".to_string(),
                });
            }
            ExprValue::float(af % bf)
        }
        _ => Err(ExprError::TypeMismatch {
            context: "operator `%`".to_string(),
            expected: "numbers".to_string(),
            actual: format!("({}, {})", l.type_name(), r.type_name()),
        }),
    }
}

fn values_equal(l: &ExprValue, r: &ExprValue) -> bool {
    match (l, r) {
        (ExprValue::Null, ExprValue::Null) => true,
        (ExprValue::Bool(a), ExprValue::Bool(b)) => a == b,
        (ExprValue::Int(a), ExprValue::Int(b)) => a == b,
        (ExprValue::Float(a), ExprValue::Float(b)) => a == b,
        (ExprValue::Int(a), ExprValue::Float(b)) => (*a as f64) == *b,
        (ExprValue::Float(a), ExprValue::Int(b)) => *a == (*b as f64),
        (ExprValue::Text(a), ExprValue::Text(b)) => a == b,
        (ExprValue::TimestampMs(a), ExprValue::TimestampMs(b)) => a == b,
        _ => false,
    }
}

fn eval_aggregate(
    name: &str,
    args: &[Expr],
    ctx: &GroupEvalContext,
    budget: &mut EvalBudget,
) -> Result<ExprValue, ExprError> {
    if name == "count" {
        return Ok(ExprValue::Int(ctx.rows.len() as i64));
    }

    let arg_expr = &args[0];

    let mut row_ctx = RowEvalContext {
        fields: BTreeMap::new(),
        state: ctx.state.clone(),
        params: ctx.params.clone(),
        args: ctx.args.clone(),
        form: ctx.form.clone(),
        queries: ctx.queries.clone(),
        clock: ctx.clock,
    };

    match name {
        "sum" => {
            let mut acc: f64 = 0.0;
            for row in &ctx.rows {
                row_ctx.fields = row.clone();
                let val = eval_inner(arg_expr, &EvalTarget::Row(&row_ctx), budget)?;
                if val.is_null() {
                    continue;
                }
                let n = require_number(&val, "sum")?;
                acc = normalize_float(acc + n)?;
            }
            ExprValue::float(acc)
        }
        "avg" => {
            let mut acc: f64 = 0.0;
            let mut count: usize = 0;
            for row in &ctx.rows {
                row_ctx.fields = row.clone();
                let val = eval_inner(arg_expr, &EvalTarget::Row(&row_ctx), budget)?;
                if val.is_null() {
                    continue;
                }
                let n = require_number(&val, "avg")?;
                acc = normalize_float(acc + n)?;
                count += 1;
            }
            if count == 0 {
                Ok(ExprValue::Null)
            } else {
                ExprValue::float(acc / (count as f64))
            }
        }
        "min" => {
            let mut best: Option<ExprValue> = None;
            for row in &ctx.rows {
                row_ctx.fields = row.clone();
                let val = eval_inner(arg_expr, &EvalTarget::Row(&row_ctx), budget)?;
                if val.is_null() {
                    continue;
                }
                best = match best {
                    None => Some(val),
                    Some(cur) => {
                        if compare_values(&val, &cur, "min")? == Ordering::Less {
                            Some(val)
                        } else {
                            Some(cur)
                        }
                    }
                };
            }
            Ok(best.unwrap_or(ExprValue::Null))
        }
        "max" => {
            let mut best: Option<ExprValue> = None;
            for row in &ctx.rows {
                row_ctx.fields = row.clone();
                let val = eval_inner(arg_expr, &EvalTarget::Row(&row_ctx), budget)?;
                if val.is_null() {
                    continue;
                }
                best = match best {
                    None => Some(val),
                    Some(cur) => {
                        if compare_values(&val, &cur, "max")? == Ordering::Greater {
                            Some(val)
                        } else {
                            Some(cur)
                        }
                    }
                };
            }
            Ok(best.unwrap_or(ExprValue::Null))
        }
        "streak" => {
            let mut dates: BTreeSet<NaiveDate> = BTreeSet::new();
            for row in &ctx.rows {
                row_ctx.fields = row.clone();
                let val = eval_inner(arg_expr, &EvalTarget::Row(&row_ctx), budget)?;
                if val.is_null() {
                    continue;
                }
                let ts = require_timestamp(&val, "streak")?;
                let d = local_datetime(ts, ctx.clock.tz_offset_secs)?.date_naive();
                dates.insert(d);
            }
            let days = compute_streak(&dates, ctx.clock)?;
            Ok(ExprValue::Int(days))
        }
        _ => Err(ExprError::UnknownFunction {
            name: name.to_string(),
        }),
    }
}

#[cfg(test)]
mod display_template_tests {
    use super::*;

    const TS_2026_12_25_CN_1830: i64 = 1_798_194_600_000;
    const TS_2026_12_25_CN_MIDNIGHT: i64 = 1_798_128_000_000;
    const TZ_PLUS_8: i32 = 8 * 3600;

    #[test]
    fn eval_template_stays_canonical_while_eval_display_template_formats_local_tz() {
        let mut ctx = RowEvalContext::new(EvalClock::new(TS_2026_12_25_CN_1830, TZ_PLUS_8));
        ctx.fields.insert(
            "due_at".to_string(),
            ExprValue::TimestampMs(TS_2026_12_25_CN_1830),
        );
        ctx.fields.insert(
            "day_at".to_string(),
            ExprValue::TimestampMs(TS_2026_12_25_CN_MIDNIGHT),
        );

        assert_eq!(eval_template("{{due_at}}", &ctx).unwrap(), "1798194600000");
        assert_eq!(
            eval_display_template("{{due_at}} / {{day_at}}", &ctx).unwrap(),
            "2026-12-25 18:30 / 2026-12-25"
        );

        let mut gctx = GroupEvalContext::new(EvalClock::new(TS_2026_12_25_CN_1830, TZ_PLUS_8));
        gctx.rows.push(ctx.fields.clone());
        assert_eq!(
            eval_template_group("{{max(due_at)}}", &gctx).unwrap(),
            "1798194600000"
        );
        assert_eq!(
            eval_display_template_group("最近 {{max(due_at)}}", &gctx).unwrap(),
            "最近 2026-12-25 18:30"
        );
    }
}
