use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ast::{Expr, PathRef};
use crate::builtins::{validate_call, BuiltinKind};
use crate::error::ExprError;
use crate::parser::{parse_template, TemplatePart};

/// Evaluation level determining whether aggregate functions or bare row fields are allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvalLevel {
    Row,
    Group,
}

/// Time-based refresh requirement inferred statically from an expression's built-in calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RefreshPolicy {
    OnMutationOnly,
    OnDayBoundary,
    OnMinuteTick,
}

impl RefreshPolicy {
    /// Returns the stricter of two refresh policies.
    pub fn merge(self, other: Self) -> Self {
        self.max(other)
    }
}

/// Static dependency and safety summary for a Holm expression or template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExprAnalysis {
    /// Referenced scalar queries `(query_id, field)`.
    pub queries: BTreeSet<(String, String)>,
    /// Referenced `state.<key>` keys.
    pub state_keys: BTreeSet<String>,
    /// Referenced row field names (`field` or `item.field`).
    pub field_names: BTreeSet<String>,
    /// Referenced `params.<key>` keys.
    pub param_keys: BTreeSet<String>,
    /// Referenced `args.<key>` keys.
    pub arg_keys: BTreeSet<String>,
    /// Referenced `form.<key>` keys.
    pub form_keys: BTreeSet<String>,
    /// Strictest refresh policy required by any time-dependent function in the expression.
    pub refresh_policy: RefreshPolicy,
    /// Whether the expression uses at least one aggregate function.
    pub uses_aggregates: bool,
    /// Maximum AST depth.
    pub ast_depth: usize,
    /// Total AST node count.
    pub ast_nodes: usize,
}

impl ExprAnalysis {
    fn new(ast_depth: usize, ast_nodes: usize) -> Self {
        Self {
            queries: BTreeSet::new(),
            state_keys: BTreeSet::new(),
            field_names: BTreeSet::new(),
            param_keys: BTreeSet::new(),
            arg_keys: BTreeSet::new(),
            form_keys: BTreeSet::new(),
            refresh_policy: RefreshPolicy::OnMutationOnly,
            uses_aggregates: false,
            ast_depth,
            ast_nodes,
        }
    }

    /// Merges another analysis into `self`.
    pub fn merge(&mut self, other: Self) {
        self.queries.extend(other.queries);
        self.state_keys.extend(other.state_keys);
        self.field_names.extend(other.field_names);
        self.param_keys.extend(other.param_keys);
        self.arg_keys.extend(other.arg_keys);
        self.form_keys.extend(other.form_keys);
        self.refresh_policy = self.refresh_policy.merge(other.refresh_policy);
        self.uses_aggregates |= other.uses_aggregates;
        self.ast_depth = self.ast_depth.max(other.ast_depth);
        self.ast_nodes = self.ast_nodes.saturating_add(other.ast_nodes);
    }
}

/// Statically validates an AST against `level` rules and extracts all symbol & time dependencies.
pub fn analyze_expr(expr: &Expr, level: EvalLevel) -> Result<ExprAnalysis, ExprError> {
    let (depth, nodes) = expr.validate_budget()?;
    let mut analysis = ExprAnalysis::new(depth, nodes);
    walk_expr(expr, level, None, &mut analysis)?;
    Ok(analysis)
}

/// Statically analyzes all expressions inside an `"expr(...)"` or `"text {{expr}}"` template.
pub fn analyze_template(template: &str, level: EvalLevel) -> Result<ExprAnalysis, ExprError> {
    let parts = parse_template(template)?;
    let mut total = ExprAnalysis::new(0, 0);
    for part in parts {
        if let TemplatePart::Expr(expr) = part {
            let sub = analyze_expr(&expr, level)?;
            total.merge(sub);
        }
    }
    Ok(total)
}

fn walk_expr(
    expr: &Expr,
    level: EvalLevel,
    inside_aggregate: Option<&str>,
    analysis: &mut ExprAnalysis,
) -> Result<(), ExprError> {
    match expr {
        Expr::Literal(_) => Ok(()),
        Expr::Path(path) => match path {
            PathRef::Field(name) => {
                if level == EvalLevel::Group && inside_aggregate.is_none() {
                    return Err(ExprError::RowFieldOutsideAggregate {
                        field: name.clone(),
                    });
                }
                analysis.field_names.insert(name.clone());
                Ok(())
            }
            PathRef::State(k) => {
                analysis.state_keys.insert(k.clone());
                Ok(())
            }
            PathRef::Param(k) => {
                analysis.param_keys.insert(k.clone());
                Ok(())
            }
            PathRef::Arg(k) => {
                analysis.arg_keys.insert(k.clone());
                Ok(())
            }
            PathRef::Form(k) => {
                analysis.form_keys.insert(k.clone());
                Ok(())
            }
            PathRef::Query { query_id, field } => {
                analysis.queries.insert((query_id.clone(), field.clone()));
                Ok(())
            }
        },
        Expr::Unary { expr, .. } => walk_expr(expr, level, inside_aggregate, analysis),
        Expr::Binary { left, right, .. } => {
            walk_expr(left, level, inside_aggregate, analysis)?;
            walk_expr(right, level, inside_aggregate, analysis)
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            walk_expr(cond, level, inside_aggregate, analysis)?;
            walk_expr(then_expr, level, inside_aggregate, analysis)?;
            walk_expr(else_expr, level, inside_aggregate, analysis)
        }
        Expr::Call { name, args } => {
            let spec = validate_call(name, args.len())?;
            analysis.refresh_policy = analysis.refresh_policy.merge(spec.refresh_policy);

            match spec.kind {
                BuiltinKind::Aggregate => {
                    analysis.uses_aggregates = true;
                    if level == EvalLevel::Row {
                        return Err(ExprError::AggregateNotAllowedInRowContext {
                            name: name.clone(),
                        });
                    }
                    if let Some(outer) = inside_aggregate {
                        return Err(ExprError::NestedAggregate {
                            outer: outer.to_string(),
                            inner: name.clone(),
                        });
                    }
                    for arg in args {
                        walk_expr(arg, level, Some(name.as_str()), analysis)?;
                    }
                    Ok(())
                }
                BuiltinKind::Scalar => {
                    for arg in args {
                        walk_expr(arg, level, inside_aggregate, analysis)?;
                    }
                    Ok(())
                }
            }
        }
    }
}
