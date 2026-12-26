use holm_validator::DiagnosticError;
use thiserror::Error;

/// Errors emitted by the `holm-html` offline export and import engine.
#[derive(Debug, Error)]
pub enum HtmlError {
    #[error("island not found: {0}")]
    IslandNotFound(String),

    #[error("storage error: {0}")]
    Storage(#[from] holm_storage::StorageError),

    #[error("runtime error: {0}")]
    Runtime(#[from] holm_runtime::RuntimeError),

    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("import payload exceeds maximum size limit ({actual} > {max} bytes)")]
    PayloadTooLarge { actual: usize, max: usize },

    #[error("could not locate <script type=\"application/json\" id=\"holm-spec\"> block in HTML")]
    SpecBlockNotFound,

    #[error("unrecognized import format: expected .holm.json object or HTML with #holm-spec")]
    InvalidImportFormat,

    #[error("unsupported package format: {0}")]
    UnsupportedPackageFormat(String),

    #[error("unsupported package version: {0}")]
    UnsupportedPackageVersion(u32),

    #[error("unsupported IR version: {0} (expected 0.5 or 1.0)")]
    UnsupportedIrVersion(String),

    #[error("invalid theme pack color in {slot}: {value} (expected #RRGGBB)")]
    InvalidThemeColor { slot: String, value: String },

    #[error("invalid island_id: {0}")]
    InvalidIslandId(String),

    #[error("could not resolve a unique island_id after {attempts} attempts for '{original}'")]
    IslandIdConflictExhausted { original: String, attempts: u32 },

    #[error("validation failed with {} error(s)", diagnostics.len())]
    ValidationFailed { diagnostics: Vec<DiagnosticError> },
}
