use holm_agent_bridge::BridgeError;
use holm_html::HtmlError;
use holm_model_hub::HubCodecError;
use holm_runtime::{ImportError, RuntimeError};
use holm_storage::StorageError;
use holm_sync::SyncError;

/// Flat error type exposed across UniFFI to Swift / Kotlin.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum HolmFfiError {
    #[error("Storage error: {message}")]
    Storage { message: String },

    #[error("Invalid input: {message}")]
    InvalidInput { message: String },

    #[error("Not found: {message}")]
    NotFound { message: String },

    #[error("Validation failed: {message}")]
    ValidationFailed { message: String },

    #[error("Runtime error: {message}")]
    Runtime { message: String },

    #[error("Bridge error: {message}")]
    Bridge { message: String },

    #[error("Sync error: {message}")]
    Sync { message: String },
}

impl From<StorageError> for HolmFfiError {
    fn from(err: StorageError) -> Self {
        match &err {
            StorageError::IslandNotFound(_)
            | StorageError::RevisionNotFound(_)
            | StorageError::RecordNotFound { .. } => Self::NotFound {
                message: err.to_string(),
            },
            StorageError::InvalidArgument(_) | StorageError::Json(_) => Self::InvalidInput {
                message: err.to_string(),
            },
            _ => Self::Storage {
                message: err.to_string(),
            },
        }
    }
}

impl From<RuntimeError> for HolmFfiError {
    fn from(err: RuntimeError) -> Self {
        match &err {
            RuntimeError::ViewNotFound { .. }
            | RuntimeError::ActionNotFound { .. }
            | RuntimeError::EntityNotFound { .. }
            | RuntimeError::QueryNotFound { .. }
            | RuntimeError::RecordNotFound { .. } => Self::NotFound {
                message: err.to_string(),
            },
            _ => Self::Runtime {
                message: err.to_string(),
            },
        }
    }
}

impl From<BridgeError> for HolmFfiError {
    fn from(err: BridgeError) -> Self {
        match err {
            BridgeError::Storage(e) => e.into(),
            BridgeError::Runtime(e) => e.into(),
            BridgeError::IslandNotFound { .. }
            | BridgeError::TargetNodeNotFound { .. }
            | BridgeError::SessionNotFound { .. } => Self::NotFound {
                message: err.to_string(),
            },
            BridgeError::Json(_) | BridgeError::InvalidRequest(_) => Self::InvalidInput {
                message: err.to_string(),
            },
            BridgeError::SessionNotReady { .. }
            | BridgeError::SessionAlreadyReady { .. }
            | BridgeError::SessionBusy { .. }
            | BridgeError::LockPoisoned => Self::Bridge {
                message: err.to_string(),
            },
        }
    }
}

impl From<HubCodecError> for HolmFfiError {
    fn from(err: HubCodecError) -> Self {
        Self::InvalidInput {
            message: err.to_string(),
        }
    }
}

impl From<SyncError> for HolmFfiError {
    fn from(err: SyncError) -> Self {
        match err {
            SyncError::Storage(e) => e.into(),
            SyncError::InvalidKeyMaterial(_) | SyncError::InvalidInput(_) => Self::InvalidInput {
                message: err.to_string(),
            },
            SyncError::Json(_) | SyncError::RandomFailure(_) | SyncError::Crypto(_) => Self::Sync {
                message: err.to_string(),
            },
        }
    }
}

impl From<HtmlError> for HolmFfiError {
    fn from(err: HtmlError) -> Self {
        match err {
            HtmlError::Storage(e) => e.into(),
            HtmlError::IslandNotFound(id) => Self::NotFound {
                message: format!("island '{id}' not found"),
            },
            HtmlError::ValidationFailed { diagnostics } => {
                let msg = diagnostics
                    .iter()
                    .map(|d| format!("[Gate {} {}] {}: {}", d.gate, d.code, d.path, d.hint))
                    .collect::<Vec<_>>()
                    .join("; ");
                Self::ValidationFailed { message: msg }
            }
            _ => Self::InvalidInput {
                message: err.to_string(),
            },
        }
    }
}

impl From<ImportError> for HolmFfiError {
    fn from(err: ImportError) -> Self {
        Self::InvalidInput {
            message: err.to_string(),
        }
    }
}
