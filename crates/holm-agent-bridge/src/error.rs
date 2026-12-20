use holm_runtime::RuntimeError;
use holm_storage::StorageError;
use thiserror::Error;

/// Errors returned by `holm-agent-bridge`.
#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("storage error: {0}")]
    Storage(#[from] StorageError),

    #[error("runtime error: {0}")]
    Runtime(#[from] RuntimeError),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("island '{island_id}' not found")]
    IslandNotFound { island_id: String },

    #[error("target view node '{node_id}' not found in island '{island_id}'")]
    TargetNodeNotFound { island_id: String, node_id: String },

    #[error("shaper session '{session_id}' not found")]
    SessionNotFound { session_id: String },

    #[error("shaper session '{session_id}' is not ready to commit")]
    SessionNotReady { session_id: String },

    #[error("shaper session '{session_id}' is already finalized and awaiting commit or discard")]
    SessionAlreadyReady { session_id: String },

    #[error("shaper session '{session_id}' already has an operation in flight")]
    SessionBusy { session_id: String },

    #[error("invalid shape request: {0}")]
    InvalidRequest(String),

    #[error("internal lock poisoned")]
    LockPoisoned,
}
