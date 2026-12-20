use serde::{Deserialize, Serialize};

use crate::error::ExprError;

/// Maximum allowed AST nesting depth.
pub const MAX_AST_DEPTH: usize = 32;
/// Maximum allowed AST node count.
pub const MAX_AST_NODES: usize = 256;
/// Maximum allowed runtime evaluation steps.
pub const MAX_EVAL_STEPS: usize = 4096;

/// Resolved identifier path within a Holm expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathRef {
    /// Current row field (`mg` or `item._id`).
    Field(String),
    /// Transient view state (`state.<key>`).
    State(String),
    /// Route parameter (`params.<key>`).
    Param(String),
    /// Action argument (`args.<key>`).
    Arg(String),
    /// Form draft field (`form.<key>`).
    Form(String),
    /// Scalar query output (`queries.<query_id>.<field>`).
    Query { query_id: String, field: String },
}

impl PathRef {
    /// Resolves raw dot-separated segments into a typed `PathRef`.
    pub fn from_segments(segments: &[String]) -> Result<Self, ExprError> {
        let joined = segments.join(".");
        match segments {
            [name] => match name.as_str() {
                "state" | "params" | "args" | "form" | "queries" | "item" => {
                    Err(ExprError::InvalidPath {
                        path: joined,
                        reason: "namespace prefix requires a field/key segment".to_string(),
                    })
                }
                _ => Ok(Self::Field(name.clone())),
            },
            [ns, key] => match ns.as_str() {
                "item" => Ok(Self::Field(key.clone())),
                "state" => Ok(Self::State(key.clone())),
                "params" => Ok(Self::Param(key.clone())),
                "args" => Ok(Self::Arg(key.clone())),
                "form" => Ok(Self::Form(key.clone())),
                "queries" => Err(ExprError::InvalidPath {
                    path: joined,
                    reason: "queries path must have format `queries.<query_id>.<field>`"
                        .to_string(),
                }),
                _ => Err(ExprError::InvalidPath {
                    path: joined,
                    reason: format!("unknown path namespace `{ns}`"),
                }),
            },
            [ns, query_id, field] if ns == "queries" => Ok(Self::Query {
                query_id: query_id.clone(),
                field: field.clone(),
            }),
            _ => Err(ExprError::InvalidPath {
                path: joined,
                reason: "unsupported path segment count".to_string(),
            }),
        }
    }
}

/// Unary prefix operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnaryOp {
    Neg,
    Pos,
    Not,
}

/// Binary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

/// Parsed expression AST node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Expr {
    Literal(crate::value::ExprValue),
    Path(PathRef),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Ternary {
        cond: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
}

impl Expr {
    /// Computes `(max_depth, node_count)` iteratively and enforces AST budget limits.
    pub fn validate_budget(&self) -> Result<(usize, usize), ExprError> {
        let mut stack: Vec<(&Expr, usize)> = vec![(self, 1)];
        let mut max_depth: usize = 0;
        let mut node_count: usize = 0;

        while let Some((node, depth)) = stack.pop() {
            if depth > MAX_AST_DEPTH {
                return Err(ExprError::BudgetExceeded {
                    kind: "ast_depth",
                    limit: MAX_AST_DEPTH,
                    actual: depth,
                });
            }
            node_count += 1;
            if node_count > MAX_AST_NODES {
                return Err(ExprError::BudgetExceeded {
                    kind: "ast_nodes",
                    limit: MAX_AST_NODES,
                    actual: node_count,
                });
            }
            if depth > max_depth {
                max_depth = depth;
            }

            match node {
                Self::Literal(_) | Self::Path(_) => {}
                Self::Unary { expr, .. } => stack.push((expr, depth + 1)),
                Self::Binary { left, right, .. } => {
                    stack.push((right, depth + 1));
                    stack.push((left, depth + 1));
                }
                Self::Ternary {
                    cond,
                    then_expr,
                    else_expr,
                } => {
                    stack.push((else_expr, depth + 1));
                    stack.push((then_expr, depth + 1));
                    stack.push((cond, depth + 1));
                }
                Self::Call { args, .. } => {
                    for arg in args.iter().rev() {
                        stack.push((arg, depth + 1));
                    }
                }
            }
        }

        Ok((max_depth, node_count))
    }
}
