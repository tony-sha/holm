//! Non-Turing-complete two-level expression and template sandbox for Holm.

mod analyze;
mod ast;
mod builtins;
mod context;
mod error;
mod eval;
mod lexer;
mod parser;
mod value;

pub use analyze::{analyze_expr, analyze_template, EvalLevel, ExprAnalysis, RefreshPolicy};
pub use ast::{BinaryOp, Expr, PathRef, UnaryOp, MAX_AST_DEPTH, MAX_AST_NODES, MAX_EVAL_STEPS};
pub use context::{EvalClock, GroupEvalContext, RowEvalContext};
pub use error::ExprError;
pub use eval::{
    eval_group, eval_group_str, eval_row, eval_row_str, eval_template, eval_template_group,
};
pub use parser::{parse_expr, parse_prefixed_expr, parse_template, TemplatePart};
pub use value::ExprValue;
