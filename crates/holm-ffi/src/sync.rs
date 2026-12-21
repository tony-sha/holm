//! Flat Mozilla UniFFI sync exports and DTOs (design v2 §2.6).
//!
//! Strictly flat records/enums, zero `serde_json::Value`, zero recursion, and zero async callbacks.

use std::sync::{Arc, Mutex};

use holm_agent_bridge::ShaperSessionStore;
use holm_storage::{blob_status, branch_status, DownloadedBlob, HolmStorage, RevisionBranch};
use holm_sync::{
    describe_master_key, generate_identity, import_key_material, ingest_remote_blobs, prepare_push,
    prepare_push_with_options, rescan_quarantined_blobs_for_v2_once, validate_safe_device_id,
    EncryptedDeltaBlob, MasterKey, RemoteSyncBlob, SchemaRecordConflict, SyncApplyReport,
    SyncBlobFailure, SyncBlobFailureKind, SyncKeyBundle,
};

use crate::{HolmEngine, HolmFfiError};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiEncryptedDeltaBlob {
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub op_ids: Vec<String>,
}

impl From<EncryptedDeltaBlob> for FfiEncryptedDeltaBlob {
    fn from(v: EncryptedDeltaBlob) -> Self {
        Self {
            file_name: v.file_name,
            bytes: v.bytes,
            op_ids: v.op_ids,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRemoteSyncBlob {
    pub name: String,
    pub bytes: Vec<u8>,
    pub etag: Option<String>,
}

impl From<FfiRemoteSyncBlob> for RemoteSyncBlob {
    fn from(v: FfiRemoteSyncBlob) -> Self {
        Self {
            name: v.name,
            bytes: v.bytes,
            etag: v.etag,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDownloadedBlobStatus {
    Ingested,
    CorruptQuarantined,
}

impl FfiDownloadedBlobStatus {
    fn as_db_str(self) -> &'static str {
        match self {
            Self::Ingested => blob_status::INGESTED,
            Self::CorruptQuarantined => blob_status::CORRUPT_QUARANTINED,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDownloadedBlobRecord {
    pub blob_name: String,
    pub etag: Option<String>,
    pub size_bytes: i64,
    pub status: FfiDownloadedBlobStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSyncBlobFailureKind {
    InvalidFrame,
    KeyFingerprintMismatch,
    AuthenticationFailed,
    CorruptPayload,
}

impl From<SyncBlobFailureKind> for FfiSyncBlobFailureKind {
    fn from(v: SyncBlobFailureKind) -> Self {
        match v {
            SyncBlobFailureKind::InvalidFrame => Self::InvalidFrame,
            SyncBlobFailureKind::KeyFingerprintMismatch => Self::KeyFingerprintMismatch,
            SyncBlobFailureKind::AuthenticationFailed => Self::AuthenticationFailed,
            SyncBlobFailureKind::CorruptPayload => Self::CorruptPayload,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSyncBlobFailure {
    pub blob_name: String,
    pub kind: FfiSyncBlobFailureKind,
    pub message: String,
}

impl From<SyncBlobFailure> for FfiSyncBlobFailure {
    fn from(v: SyncBlobFailure) -> Self {
        Self {
            blob_name: v.blob_name,
            kind: v.kind.into(),
            message: v.message,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSchemaRecordConflict {
    pub island_id: String,
    pub entity: String,
    pub field_name: String,
    pub code: String,
    pub hint: String,
}

impl From<SchemaRecordConflict> for FfiSchemaRecordConflict {
    fn from(v: SchemaRecordConflict) -> Self {
        Self {
            island_id: v.island_id,
            entity: v.entity,
            field_name: v.field_name,
            code: v.code,
            hint: v.hint,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSyncApplyReport {
    pub applied_ops_count: u64,
    pub skipped_duplicate_ops_count: u64,
    pub pending_ops_count: u64,
    pub affected_island_ids: Vec<String>,
    pub new_island_ids: Vec<String>,
    pub schema_updated_island_ids: Vec<String>,
    pub quarantined_rev_ids: Vec<String>,
    pub new_fork_branch_rev_ids: Vec<String>,
    pub schema_record_conflicts: Vec<FfiSchemaRecordConflict>,
    pub blob_failures: Vec<FfiSyncBlobFailure>,
    pub warnings: Vec<String>,
}

impl From<SyncApplyReport> for FfiSyncApplyReport {
    fn from(v: SyncApplyReport) -> Self {
        Self {
            applied_ops_count: v.applied_ops_count,
            skipped_duplicate_ops_count: v.skipped_duplicate_ops_count,
            pending_ops_count: v.pending_ops_count,
            affected_island_ids: v.affected_island_ids,
            new_island_ids: v.new_island_ids,
            schema_updated_island_ids: v.schema_updated_island_ids,
            quarantined_rev_ids: v.quarantined_rev_ids,
            new_fork_branch_rev_ids: v.new_fork_branch_rev_ids,
            schema_record_conflicts: v
                .schema_record_conflicts
                .into_iter()
                .map(Into::into)
                .collect(),
            blob_failures: v.blob_failures.into_iter().map(Into::into).collect(),
            warnings: v.warnings,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRevisionBranchStatus {
    ActiveFork,
    Resolved,
    Quarantined,
}

impl FfiRevisionBranchStatus {
    fn from_db_str(s: &str) -> Self {
        match s {
            branch_status::ACTIVE_FORK => Self::ActiveFork,
            branch_status::QUARANTINED => Self::Quarantined,
            _ => Self::Resolved,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRevisionBranchInfo {
    pub branch_rev_id: String,
    pub island_id: String,
    pub base_rev_id: Option<String>,
    pub hlc_ts: String,
    pub device_id: String,
    pub summary: String,
    pub status: FfiRevisionBranchStatus,
    pub diagnostic_json: Option<String>,
    pub detected_at_ms: i64,
}

impl From<RevisionBranch> for FfiRevisionBranchInfo {
    fn from(v: RevisionBranch) -> Self {
        Self {
            branch_rev_id: v.branch_rev_id,
            island_id: v.island_id,
            base_rev_id: v.base_rev_id,
            hlc_ts: v.hlc_ts,
            device_id: v.device_id,
            summary: v.summary,
            status: FfiRevisionBranchStatus::from_db_str(&v.status),
            diagnostic_json: v.diagnostic_json,
            detected_at_ms: v.detected_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSyncKeyBundle {
    pub master_key: Vec<u8>,
    pub mnemonic: Option<String>,
    pub recovery_code: String,
    pub pairing_uri: String,
    pub key_fingerprint_hex: String,
}

impl From<SyncKeyBundle> for FfiSyncKeyBundle {
    fn from(v: SyncKeyBundle) -> Self {
        Self {
            master_key: v.master_key.as_bytes().to_vec(),
            mnemonic: v.mnemonic,
            recovery_code: v.recovery_code,
            pairing_uri: v.pairing_uri,
            key_fingerprint_hex: v.key_fingerprint_hex,
        }
    }
}

/// Top-level pure key helper: generates a fresh 12-word BIP39 identity and derives `MasterKey`.
#[uniffi::export]
pub fn sync_generate_identity() -> Result<FfiSyncKeyBundle, HolmFfiError> {
    Ok(generate_identity()?.into())
}

/// Top-level pure key helper: imports a 12-word mnemonic, `HLMK1-...` Base32 code, or `holm://pair/v1?k=` URI.
#[uniffi::export]
pub fn sync_import_key_material(input: String) -> Result<FfiSyncKeyBundle, HolmFfiError> {
    Ok(import_key_material(&input)?.into())
}

/// Top-level pure key helper: describes an existing raw 32-byte `MasterKey`.
#[uniffi::export]
pub fn sync_describe_master_key(master_key: Vec<u8>) -> Result<FfiSyncKeyBundle, HolmFfiError> {
    Ok(describe_master_key(&master_key)?.into())
}

impl HolmEngine {
    /// Rust-only helper for tests that need an in-memory engine pinned to an explicit `device_id`.
    pub fn open_in_memory_with_device_id(device_id: &str) -> Result<Arc<Self>, HolmFfiError> {
        validate_safe_device_id(device_id)?;
        let storage = HolmStorage::open_in_memory_with_node_id(Some(device_id))?;
        Ok(Arc::new(Self {
            storage: Mutex::new(storage),
            shaper: Mutex::new(ShaperSessionStore::new()),
            agent_state: Mutex::new(holm_agent_bridge::AgentToolState::new()),
        }))
    }
}

#[uniffi::export]
impl HolmEngine {
    /// Opens or creates a file-backed Holm database bound to a persistent `device_id` (`[A-Za-z0-9_.-]`, 1..=128).
    #[uniffi::constructor]
    pub fn open_with_device_id(
        db_path: String,
        device_id: String,
    ) -> Result<Arc<Self>, HolmFfiError> {
        validate_safe_device_id(&device_id)?;
        let storage = HolmStorage::open_with_node_id(db_path, Some(&device_id))?;
        Ok(Arc::new(Self {
            storage: Mutex::new(storage),
            shaper: Mutex::new(ShaperSessionStore::new()),
            agent_state: Mutex::new(holm_agent_bridge::AgentToolState::new()),
        }))
    }

    /// Packages unsynced local `oplog` entries into encrypted per-island `.holmblob` batches.
    pub fn sync_prepare_push(
        &self,
        device_id: String,
        master_key: Vec<u8>,
    ) -> Result<Vec<FfiEncryptedDeltaBlob>, HolmFfiError> {
        let key = MasterKey::from_slice(&master_key)?;
        let storage = self.lock_storage()?;
        let blobs = prepare_push(&storage, &device_id, &key)?;
        Ok(blobs.into_iter().map(Into::into).collect())
    }

    /// Packages unsynced local `oplog` entries with explicit opt-in for global Shaper Memory sync (`batch_version = 2`).
    pub fn sync_prepare_push_with_options(
        &self,
        device_id: String,
        master_key: Vec<u8>,
        include_global_prefs: bool,
    ) -> Result<Vec<FfiEncryptedDeltaBlob>, HolmFfiError> {
        let key = MasterKey::from_slice(&master_key)?;
        let storage = self.lock_storage()?;
        let blobs = prepare_push_with_options(&storage, &device_id, &key, include_global_prefs)?;
        Ok(blobs.into_iter().map(Into::into).collect())
    }

    /// Runs the one-time v0.2.0 rescan of quarantined blobs so v2 global preference envelopes can be retried.
    pub fn sync_rescan_quarantined_v2_once(&self) -> Result<Vec<String>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(rescan_quarantined_blobs_for_v2_once(&storage)?)
    }

    /// Marks uploaded `op_ids` as pushed (`synced_at = now_ms`).
    pub fn sync_mark_pushed(&self, op_ids: Vec<String>, now_ms: i64) -> Result<u64, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.mark_oplog_synced(&op_ids, now_ms)?)
    }

    /// Decrypts, validates, globally orders, and applies remote `.holmblob` frames inside one SQLite tx.
    pub fn sync_ingest_remote_blobs(
        &self,
        blobs: Vec<FfiRemoteSyncBlob>,
        master_key: Vec<u8>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiSyncApplyReport, HolmFfiError> {
        let key = MasterKey::from_slice(&master_key)?;
        let raw_blobs: Vec<RemoteSyncBlob> = blobs.into_iter().map(Into::into).collect();
        let storage = self.lock_storage()?;
        let report = ingest_remote_blobs(&storage, &raw_blobs, &key, now_ms, tz_offset_secs)?;
        Ok(report.into())
    }

    /// Lists blob names already recorded in `sync_downloaded_blobs`.
    pub fn sync_list_downloaded_blobs(&self) -> Result<Vec<String>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.list_downloaded_blob_names()?)
    }

    /// Records ingested or permanently corrupt blobs in `sync_downloaded_blobs`.
    pub fn sync_mark_blobs_downloaded(
        &self,
        blobs: Vec<FfiDownloadedBlobRecord>,
        now_ms: i64,
    ) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        let records: Vec<DownloadedBlob> = blobs
            .into_iter()
            .map(|b| DownloadedBlob {
                blob_name: b.blob_name,
                etag: b.etag,
                size_bytes: b.size_bytes,
                status: b.status.as_db_str().to_string(),
            })
            .collect();
        storage.mark_blobs_downloaded(&records, now_ms)?;
        Ok(())
    }

    /// Lists fork / quarantined revision branches for `island_id`.
    pub fn sync_list_revision_branches(
        &self,
        island_id: String,
    ) -> Result<Vec<FfiRevisionBranchInfo>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let rows = storage.list_revision_branches(&island_id)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Marks a revision branch as `resolved`.
    pub fn sync_resolve_revision_branch(&self, branch_rev_id: String) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        storage.resolve_revision_branch(&branch_rev_id)?;
        Ok(())
    }

    /// Counts local `oplog` entries awaiting upload (`synced_at IS NULL`).
    pub fn sync_pending_push_count(&self) -> Result<u64, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.pending_push_count()?)
    }

    /// Returns whether at least one local `oplog` entry has already been marked pushed.
    pub fn sync_has_pushed_oplog(&self) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.has_pushed_oplog()?)
    }

    /// Resets `oplog.synced_at` to `NULL` so local operations can be re-pushed.
    pub fn sync_reset_push_cursor(&self) -> Result<u64, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.reset_push_cursor()?)
    }

    /// Idempotently synthesizes a full baseline `oplog` for all existing islands/revisions/records
    /// (including pulled remote history) and clears `sync_downloaded_blobs`.
    pub fn sync_synthesize_full_oplog_baseline(&self, now_ms: i64) -> Result<u64, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.synthesize_full_oplog_baseline(now_ms)?)
    }
}
