use thiserror::Error;

/// Errors surfaced by the eval harness itself (configuration, I/O, case loading).
///
/// Never embeds API keys: callers only pass env-var *names* and non-secret diagnostics.
#[derive(Debug, Error)]
pub enum EvalError {
    #[error("I/O error on {path}: {message}")]
    Io { path: String, message: String },
    #[error("failed to parse {what}: {message}")]
    Parse { what: String, message: String },
    #[error("invalid configuration: {0}")]
    Config(String),
    #[error("golden case set is invalid: {0}")]
    InvalidCases(String),
    #[error("storage/engine error: {0}")]
    Engine(String),
}

impl EvalError {
    pub fn io(path: impl AsRef<std::path::Path>, err: &std::io::Error) -> Self {
        Self::Io {
            path: path.as_ref().display().to_string(),
            message: err.to_string(),
        }
    }

    pub fn parse(what: impl Into<String>, err: impl std::fmt::Display) -> Self {
        Self::Parse {
            what: what.into(),
            message: err.to_string(),
        }
    }
}

impl From<holm_storage::StorageError> for EvalError {
    fn from(err: holm_storage::StorageError) -> Self {
        Self::Engine(err.to_string())
    }
}

impl From<holm_agent_bridge::BridgeError> for EvalError {
    fn from(err: holm_agent_bridge::BridgeError) -> Self {
        Self::Engine(err.to_string())
    }
}

impl From<serde_json::Error> for EvalError {
    fn from(err: serde_json::Error) -> Self {
        Self::Parse {
            what: "json".to_string(),
            message: err.to_string(),
        }
    }
}
