use thiserror::Error;

/// Unified error type for `holm-storage` operations.
#[derive(Debug, Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("island already exists: {0}")]
    IslandAlreadyExists(String),

    #[error("island not found: {0}")]
    IslandNotFound(String),

    #[error("revision not found: {0}")]
    RevisionNotFound(String),

    #[error("record not found: {island_id}/{entity}/{record_id}")]
    RecordNotFound {
        island_id: String,
        entity: String,
        record_id: String,
    },

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("internal storage lock poisoned")]
    LockPoisoned,
}

pub type Result<T> = std::result::Result<T, StorageError>;
