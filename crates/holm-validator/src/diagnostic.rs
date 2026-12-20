use holm_expr::ExprError;
use holm_ir::{FieldType, PatchDiagnostic};
use holm_runtime::{RuntimeError, StorageErrorKind};
use holm_storage::StorageError;
use serde::{Deserialize, Serialize};

/// Strongly sanitized validation diagnostic shared across Gates 1..=4, Time Machine rollback, and Shaper self-healing.
///
/// Raw user record values and raw SQLite error strings are strictly forbidden from all fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticError {
    pub gate: u8,
    pub path: String,
    pub code: String,
    pub expected: String,
    pub actual: String,
    pub hint: String,
}

impl DiagnosticError {
    /// Mandatory sanitized constructor that strips any forbidden SQL error fragments or oversized raw snippets.
    #[must_use]
    pub fn sanitized(
        gate: u8,
        path: impl Into<String>,
        code: impl Into<String>,
        expected: impl Into<String>,
        actual: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self {
            gate,
            path: sanitize_text(&path.into(), 160),
            code: sanitize_code(&code.into()),
            expected: sanitize_text(&expected.into(), 120),
            actual: sanitize_text(&actual.into(), 120),
            hint: sanitize_text(&hint.into(), 240),
        }
    }

    /// Maps a [`StorageError`] strictly to controlled metadata without exposing raw SQLite error strings.
    #[must_use]
    pub fn from_storage_error(
        gate: u8,
        path: impl Into<String>,
        entity: Option<&str>,
        field_name: Option<&str>,
        field_type: Option<FieldType>,
        err: &StorageError,
    ) -> Self {
        let kind = StorageErrorKind::from(err);
        let code = match kind {
            StorageErrorKind::Sqlite => "storage_sqlite_error",
            StorageErrorKind::Json => "storage_json_error",
            StorageErrorKind::IslandAlreadyExists => "storage_island_already_exists",
            StorageErrorKind::IslandNotFound => "storage_island_not_found",
            StorageErrorKind::RevisionNotFound => "storage_revision_not_found",
            StorageErrorKind::RecordNotFound => "storage_record_not_found",
            StorageErrorKind::InvalidArgument => "storage_invalid_argument",
            StorageErrorKind::LockPoisoned => "storage_lock_poisoned",
        };
        let expected = match (entity, field_name, field_type) {
            (Some(e), Some(f), Some(ft)) => format!("{e}.{f}:{}", field_type_label(ft)),
            (Some(e), _, _) => format!("valid storage state for entity `{e}`"),
            _ => "valid storage state".to_string(),
        };
        Self::sanitized(
            gate,
            path,
            code,
            expected,
            format!("storage_kind:{kind:?}"),
            "Check schema compatibility and storage integrity without mutating raw records",
        )
    }

    /// Maps an [`ExprError`] to structural metadata without exposing any user runtime values.
    #[must_use]
    pub fn from_expr_error(gate: u8, path: impl Into<String>, err: &ExprError) -> Self {
        let path = path.into();
        match err {
            ExprError::Lex { message, position } => Self::sanitized(
                gate,
                path,
                "expr_lex_error",
                "valid expression syntax",
                format!("lex_error_at_{position}"),
                format!(
                    "Lex error at col {position}: {message}. Use ASCII quotes, `==`/`!=`, `&&`/`||`, ternary `cond ? a : b`"
                ),
            ),
            ExprError::Parse { position, .. } => Self::sanitized(
                gate,
                path,
                "expr_parse_error",
                "valid expression syntax",
                format!("parse_error_at_{position}"),
                "Fix expression syntax or parentheses",
            ),
            ExprError::BudgetExceeded {
                kind,
                limit,
                actual,
            } => Self::sanitized(
                gate,
                path,
                "expr_budget_exceeded",
                format!("{kind} <= {limit}"),
                format!("{kind} == {actual}"),
                "Simplify expression depth or node count",
            ),
            ExprError::UnknownFunction { name } => Self::sanitized(
                gate,
                path,
                "expr_unknown_function",
                "whitelisted built-in function",
                format!("function `{name}`"),
                "Use only built-in functions allowed by the Holm sandbox",
            ),
            ExprError::InvalidArity {
                name,
                expected,
                actual,
            } => Self::sanitized(
                gate,
                path,
                "expr_invalid_arity",
                format!("{name} expects {expected} args"),
                format!("{actual} args"),
                builtin_signature_hint(name, expected),
            ),
            ExprError::InvalidPath { path: sym, .. } => Self::sanitized(
                gate,
                path,
                "expr_invalid_path",
                "valid namespace path (item/state/params/args/form/queries)",
                format!("path `{sym}`"),
                "Use a valid field or namespace path",
            ),
            ExprError::MissingQueryValue { query_id, field } => Self::sanitized(
                gate,
                path,
                "expr_missing_query_value",
                format!("queries.{query_id}.{field}"),
                "missing query column",
                "Ensure the referenced query exists and outputs this column",
            ),
            ExprError::AggregateNotAllowedInRowContext { name } => Self::sanitized(
                gate,
                path,
                "expr_aggregate_in_row_context",
                "row-level scalar expression",
                format!("aggregate `{name}`"),
                "Move aggregate calls into query `aggregate` or `compute`",
            ),
            ExprError::NestedAggregate { outer, inner } => Self::sanitized(
                gate,
                path,
                "expr_nested_aggregate",
                "non-nested aggregate",
                format!("{outer}({inner}(...))"),
                "Aggregates cannot be nested inside other aggregates",
            ),
            ExprError::RowFieldOutsideAggregate { field } => Self::sanitized(
                gate,
                path,
                "expr_row_field_outside_aggregate",
                "aggregate call wrapping row field",
                format!("bare field `{field}`"),
                "Wrap row fields inside an aggregate function such as sum/avg/min/max",
            ),
            ExprError::TypeMismatch {
                context,
                expected,
                actual,
            } => Self::sanitized(
                gate,
                path,
                "expr_type_mismatch",
                expected.clone(),
                actual.clone(),
                format!("Ensure operands in `{context}` match expected types"),
            ),
            ExprError::MathDomain { .. } => Self::sanitized(
                gate,
                path,
                "expr_math_domain",
                "finite arithmetic result (non-zero divisor)",
                "math_domain_error",
                "Guard division with max(..., 1) or check numeric bounds",
            ),
            ExprError::InvalidClock { .. } => Self::sanitized(
                gate,
                path,
                "expr_invalid_clock",
                "valid EvalClock",
                "invalid_clock",
                "Provide a valid UTC timestamp and timezone offset",
            ),
        }
    }

    /// Maps a [`RuntimeError`] strictly to sanitized metadata without leaking record values or raw SQL text.
    #[must_use]
    pub fn from_runtime_error(
        gate: u8,
        path: impl Into<String>,
        field_type: Option<FieldType>,
        err: &RuntimeError,
    ) -> Self {
        let path = path.into();
        match err {
            RuntimeError::Storage { kind } => Self::sanitized(
                gate,
                path,
                "runtime_storage_error",
                "accessible storage",
                format!("storage_kind:{kind:?}"),
                "Verify storage connection and schema state",
            ),
            RuntimeError::Expr { context, source } => {
                let mut diag = Self::from_expr_error(gate, path, source);
                if diag.hint.is_empty() {
                    diag.hint = format!("Check expression in `{context}`");
                }
                diag
            }
            RuntimeError::EntityNotFound { entity } => Self::sanitized(
                gate,
                path,
                "unknown_entity",
                "defined schema entity",
                format!("entity `{entity}`"),
                "Define the entity in `schema.entities` or update the reference",
            ),
            RuntimeError::ViewNotFound { view_id } => Self::sanitized(
                gate,
                path,
                "unknown_view",
                "defined view id",
                format!("view `{view_id}`"),
                "Define the view in `views` or update the navigation target",
            ),
            RuntimeError::ActionNotFound { action_id } => Self::sanitized(
                gate,
                path,
                "unknown_action",
                "defined action id",
                format!("action `{action_id}`"),
                "Define the action in `actions` or fix the binding",
            ),
            RuntimeError::QueryNotFound { query_id } => Self::sanitized(
                gate,
                path,
                "unknown_query",
                "defined query id",
                format!("query `{query_id}`"),
                "Define the query in `queries`",
            ),
            RuntimeError::QueryCycle { cycle } => Self::sanitized(
                gate,
                path,
                "query_cycle",
                "acyclic query dependency DAG",
                format!("cycle involving {} queries", cycle.len()),
                "Break circular `queries.<id>.<col>` references",
            ),
            RuntimeError::RecordNotFound { entity, .. } => Self::sanitized(
                gate,
                path,
                "record_not_found",
                format!("existing record in `{entity}`"),
                "missing_record",
                "Check record reference or handle empty state",
            ),
            RuntimeError::FieldTypeMismatch {
                entity,
                field,
                expected,
                actual_type,
            } => Self::sanitized(
                gate,
                path,
                "record_field_type_conflict",
                format!("{entity}.{field}:{expected}"),
                format!("stored_type:{actual_type}"),
                "Keep stored field types compatible or rollback to a compatible revision",
            ),
            RuntimeError::MissingRequiredField { entity, field } => Self::sanitized(
                gate,
                path,
                "required_field_missing_in_records",
                format!("non-null `{entity}.{field}` or schema default"),
                "missing_or_null",
                "Provide a `default` on the required field or keep it optional",
            ),
            RuntimeError::ConstraintViolation {
                entity,
                field,
                code,
                ..
            } => Self::sanitized(
                gate,
                path,
                *code,
                field_type
                    .map(|ft| format!("{entity}.{field}:{}", field_type_label(ft)))
                    .unwrap_or_else(|| format!("valid constraint on `{entity}.{field}`")),
                "constraint_violation",
                "Ensure candidate schema constraints match stored records",
            ),
            RuntimeError::StateKeyNotFound { key } => Self::sanitized(
                gate,
                path,
                "unknown_state_key",
                "defined state key",
                format!("state.{key}"),
                "Declare the state field in `state`",
            ),
            RuntimeError::InvalidClock { .. } => Self::sanitized(
                gate,
                path,
                "invalid_clock",
                "valid EvalClock",
                "out_of_range_clock",
                "Supply a valid epoch millisecond timestamp and timezone offset",
            ),
        }
    }

    /// Converts a [`PatchDiagnostic`] into a Gate 1 [`DiagnosticError`] for unified self-healing.
    #[must_use]
    pub fn from_patch_diagnostic(diag: &PatchDiagnostic) -> Self {
        Self::sanitized(
            1,
            diag.path.clone(),
            format!("patch_{:?}", diag.code).to_lowercase(),
            "valid patch operation",
            format!("{:?}", diag.code),
            diag.message.clone(),
        )
    }
}

/// Complete report returned by [`crate::validate_candidate`] and [`crate::validate_rollback`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub valid: bool,
    pub errors: Vec<DiagnosticError>,
}

impl ValidationReport {
    #[must_use]
    pub fn from_errors(errors: Vec<DiagnosticError>) -> Self {
        Self {
            valid: errors.is_empty(),
            errors,
        }
    }

    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.valid && self.errors.is_empty()
    }
}

pub(crate) const fn field_type_label(ft: FieldType) -> &'static str {
    match ft {
        FieldType::Text => "text",
        FieldType::Number => "number",
        FieldType::Timestamp => "timestamp",
        FieldType::Enum => "enum",
        FieldType::Bool => "bool",
    }
}

fn builtin_signature_hint(name: &str, expected: &str) -> String {
    match name {
        "count" => "Use `count()` with 0 args (never `count(*)` or `count(field)`)".to_string(),
        "sum" | "avg" | "streak" => {
            format!("Use `{name}(field_expr)` with exactly 1 arg")
        }
        "min" | "max" => {
            "Use `min(field)`/`max(field)` (1 arg aggregate) or `min(a, b)`/`max(a, b)` (2 args scalar)".to_string()
        }
        "round" => "Use `round(x)` or `round(x, digits)` (1 or 2 args)".to_string(),
        "floor" | "ceil" | "abs" | "len" | "lower" | "is_today" | "hours_since"
        | "days_since" | "day" | "year" | "month" | "format_month" => {
            format!("Use `{name}(x)` with exactly 1 arg")
        }
        "pow" | "contains" | "in_month" => {
            format!("Use `{name}(a, b)` with exactly 2 args")
        }
        "clamp" => "Use `clamp(x, min_val, max_val)` with exactly 3 args".to_string(),
        "now" => "Use `now()` with 0 args".to_string(),
        "coalesce" | "concat" => {
            format!("Use `{name}(a, b, ...)` with at least 1 arg")
        }
        _ => format!("Pass {expected} arguments to `{name}(...)`"),
    }
}

fn sanitize_code(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "validation_error".to_string()
    } else {
        cleaned
    }
}

fn sanitize_text(raw: &str, max_chars: usize) -> String {
    // Strip any accidental SQLite / SQL internal markers.
    let lower = raw.to_ascii_lowercase();
    let sql_markers = [
        "sqlite_",
        "no such table",
        "no such column",
        "near \"",
        "unique constraint failed",
        "sql error",
        "select ",
        "insert into",
        "update records",
        "payload_json",
    ];
    if sql_markers.iter().any(|m| lower.contains(m)) {
        return "[redacted_internal_detail]".to_string();
    }

    let mut out = String::new();
    for ch in raw.chars().take(max_chars) {
        if ch.is_control() && ch != ' ' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}
