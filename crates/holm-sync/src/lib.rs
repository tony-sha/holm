//! Pure synchronous Zero-Knowledge E2EE incremental sync engine for Holm.
//!
//! Zero `tokio`, zero network IO, zero async FFI callbacks: Swift/host transports fetch and
//! upload opaque `.holmblob` byte frames while `holm-sync` owns cryptography, envelope framing,
//! deterministic global ordering, fixed-point replay, field-level HLC LWW, tombstone semilattice,
//! Revision DAG convergence, and Gate 2+3 validation.

pub mod crypto;
pub mod engine;
pub mod envelope;
pub mod error;

pub use crypto::{
    compute_island_tag, compute_key_fingerprint, crc16_ccitt_false, derive_island_sync_key,
    describe_master_key, format_pairing_uri, format_recovery_code, generate_identity,
    import_key_material, parse_pairing_uri, parse_recovery_code, validate_safe_blob_name,
    validate_safe_device_id, MasterKey, SyncKeyBundle,
};
pub use engine::{
    ingest_remote_blobs, prepare_push, prepare_push_with_options,
    rescan_quarantined_blobs_for_v2_once, EncryptedDeltaBlob, RemoteSyncBlob, SchemaRecordConflict,
    SyncApplyReport, SyncBlobFailure,
};
pub use envelope::{
    build_canonical_aad, open_envelope, seal_batch, SyncDeltaBatch, SyncOpEnvelope, BATCH_VERSION,
    BATCH_VERSION_GLOBAL_PREFS, CODEC_DEFLATE, CODEC_RAW, ENVELOPE_MAGIC, ENVELOPE_VERSION,
    MAX_DECOMPRESSED_BYTES, MAX_OPS_PER_BLOB, MAX_UNCOMPRESSED_BATCH_BYTES,
};
pub use error::{Result, SyncBlobFailureKind, SyncError};
