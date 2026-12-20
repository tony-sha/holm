use holm_expr::ExprError;
use holm_storage::StorageError;
use thiserror::Error;

/// Coarse classification of storage failures so diagnostics never expose raw SQL messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum StorageErrorKind {
    #[error("sqlite engine error")]
    Sqlite,
    #[error("json serialization error")]
    Json,
    #[error("island already exists")]
    IslandAlreadyExists,
    #[error("island not found")]
    IslandNotFound,
    #[error("revision not found")]
    RevisionNotFound,
    #[error("record not found")]
    RecordNotFound,
    #[error("invalid argument")]
    InvalidArgument,
    #[error("storage lock poisoned")]
    LockPoisoned,
}

impl From<&StorageError> for StorageErrorKind {
    fn from(err: &StorageError) -> Self {
        match err {
            StorageError::Sqlite(_) => Self::Sqlite,
            StorageError::Json(_) => Self::Json,
            StorageError::IslandAlreadyExists(_) => Self::IslandAlreadyExists,
            StorageError::IslandNotFound(_) => Self::IslandNotFound,
            StorageError::RevisionNotFound(_) => Self::RevisionNotFound,
            StorageError::RecordNotFound { .. } => Self::RecordNotFound,
            StorageError::InvalidArgument(_) => Self::InvalidArgument,
            StorageError::LockPoisoned => Self::LockPoisoned,
        }
    }
}

/// Structured runtime errors produced by query evaluation, arena resolution, and action execution.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RuntimeError {
    #[error("storage error ({kind})")]
    Storage { kind: StorageErrorKind },

    #[error("expression error in {context}: {source}")]
    Expr {
        context: String,
        #[source]
        source: ExprError,
    },

    #[error("entity `{entity}` not found in schema")]
    EntityNotFound { entity: String },

    #[error("view `{view_id}` not found")]
    ViewNotFound { view_id: String },

    #[error("action `{action_id}` not found")]
    ActionNotFound { action_id: String },

    #[error("query `{query_id}` not found")]
    QueryNotFound { query_id: String },

    #[error("cyclic query dependency detected: {cycle:?}")]
    QueryCycle { cycle: Vec<String> },

    #[error("record `{record_id}` not found in entity `{entity}`")]
    RecordNotFound { entity: String, record_id: String },

    #[error("field type mismatch on `{entity}.{field}`: expected {expected}, got {actual_type}")]
    FieldTypeMismatch {
        entity: String,
        field: String,
        expected: &'static str,
        actual_type: &'static str,
    },

    #[error("missing required field `{entity}.{field}`")]
    MissingRequiredField { entity: String, field: String },

    #[error("constraint violation on `{entity}.{field}` ({code}): {message}")]
    ConstraintViolation {
        entity: String,
        field: String,
        code: &'static str,
        message: String,
    },

    #[error("invalid state key `{key}`")]
    StateKeyNotFound { key: String },

    #[error("invalid clock: {message}")]
    InvalidClock { message: String },
}

impl From<StorageError> for RuntimeError {
    fn from(err: StorageError) -> Self {
        Self::Storage {
            kind: StorageErrorKind::from(&err),
        }
    }
}
