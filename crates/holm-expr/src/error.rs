use thiserror::Error;

/// Errors produced during lexing, parsing, static analysis, or evaluation of Holm expressions.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExprError {
    /// Lexical error in input text.
    #[error("lex error at byte {position}: {message}")]
    Lex { message: String, position: usize },

    /// Syntactic error in expression or template text.
    #[error("parse error at byte {position}: {message}")]
    Parse { message: String, position: usize },

    /// Static or runtime safety budget exceeded (AST depth, AST nodes, or eval steps).
    #[error("safety budget exceeded ({kind}): {actual} > limit {limit}")]
    BudgetExceeded {
        kind: &'static str,
        limit: usize,
        actual: usize,
    },

    /// Function name is not in the Holm sandbox whitelist.
    #[error("unknown function `{name}`")]
    UnknownFunction { name: String },

    /// Wrong number of arguments passed to a built-in function.
    #[error("invalid argument count for `{name}`: expected {expected}, got {actual}")]
    InvalidArity {
        name: String,
        expected: String,
        actual: usize,
    },

    /// Malformed identifier path or unknown namespace prefix.
    #[error("invalid path `{path}`: {reason}")]
    InvalidPath { path: String, reason: String },

    /// Referenced `queries.<query_id>.<field>` was not provided in context.
    #[error("missing query value `queries.{query_id}.{field}`")]
    MissingQueryValue { query_id: String, field: String },

    /// Aggregate function invoked in row-level context.
    #[error("aggregate function `{name}` is not allowed in row context")]
    AggregateNotAllowedInRowContext { name: String },

    /// Aggregate function nested inside another aggregate function's argument.
    #[error("nested aggregate `{inner}` is not allowed inside `{outer}`")]
    NestedAggregate { outer: String, inner: String },

    /// Bare row field referenced in group context outside of any aggregate function.
    #[error("row field `{field}` cannot be referenced outside an aggregate in group context")]
    RowFieldOutsideAggregate { field: String },

    /// Type mismatch in operator or function evaluation.
    #[error("type mismatch in {context}: expected {expected}, got {actual}")]
    TypeMismatch {
        context: String,
        expected: String,
        actual: String,
    },

    /// Arithmetic or math domain error (division by zero, NaN/Inf, overflow, invalid range).
    #[error("math domain error: {message}")]
    MathDomain { message: String },

    /// Clock contains an out-of-range timestamp or timezone offset.
    #[error("invalid eval clock: {message}")]
    InvalidClock { message: String },
}
