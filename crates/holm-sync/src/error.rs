use holm_storage::StorageError;
use thiserror::Error;

/// Failure classification when decoding/decrypting a single remote `.holmblob`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncBlobFailureKind {
    /// Envelope header unreadable, bad magic/version, or unsafe file/device name.
    InvalidFrame,
    /// `key_fingerprint` does not match local `MasterKey` (not quarantined; retryable after key fix).
    KeyFingerprintMismatch,
    /// Poly1305 authentication failed (tampered ciphertext/AAD or corrupt key; not quarantined).
    AuthenticationFailed,
    /// AEAD decrypted cleanly, but inner `codec_byte`/deflate/JSON/cross-check failed (quarantined).
    CorruptPayload,
}

/// Unified error type for `holm-sync`.
#[derive(Debug, Error)]
pub enum SyncError {
    #[error("invalid key material: {0}")]
    InvalidKeyMaterial(String),

    #[error("invalid sync argument: {0}")]
    InvalidInput(String),

    #[error("entropy generation failed: {0}")]
    RandomFailure(String),

    #[error("storage error: {0}")]
    Storage(#[from] StorageError),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("crypto error: {0}")]
    Crypto(String),
}

pub type Result<T> = std::result::Result<T, SyncError>;
