//! Pure synchronous E2EE sync engine (`prepare_push`, `ingest_remote_blobs`) implementing
//! global HLC ordering, fixed-point replay, field-level HLC LWW, tombstone semilattice,
//! Revision DAG ancestry fast-forward/fork convergence, and Gate 2+3 quarantine (design v2 §2.4-§2.5).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use holm_ir::{FieldType, IslandIr};
use holm_runtime::{ir_entity_binding, json_to_holm};
use holm_storage::{
    blob_status, branch_status, compare_hlc, op_kind, validate_memory_input, HlcClock, HolmStorage,
    IslandRow, MemoryCategory, MemorySyncTx, OplogEntry, PendingOp, RevisionBranch, RevisionMeta,
    RevisionRow, ShaperMemory, SyncRecord, SyncTx, GLOBAL_PREFS_ISLAND_ID, SEED_HLC,
};
use holm_validator::{validate_rollback, validate_synced_revision};
use serde::Deserialize;
use serde_json::Value;

use crate::crypto::{validate_safe_blob_name, validate_safe_device_id, MasterKey};
use crate::envelope::{
    open_envelope, seal_batch, SyncDeltaBatch, SyncOpEnvelope, BATCH_VERSION,
    BATCH_VERSION_GLOBAL_PREFS, MAX_OPS_PER_BLOB, MAX_UNCOMPRESSED_BATCH_BYTES,
};
use crate::error::{Result, SyncBlobFailureKind, SyncError};

const CLOCK_SKEW_WARN_MS: u64 = 86_400_000;

/// One encrypted `.holmblob` produced by [`prepare_push`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedDeltaBlob {
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub op_ids: Vec<String>,
}

/// One remote `.holmblob` passed into [`ingest_remote_blobs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteSyncBlob {
    pub name: String,
    pub bytes: Vec<u8>,
    pub etag: Option<String>,
}

/// Per-blob decode/auth/payload failure reported in [`SyncApplyReport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncBlobFailure {
    pub blob_name: String,
    pub kind: SyncBlobFailureKind,
    pub message: String,
}

/// Redacted schema-vs-record conflict detected after ingesting remote records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaRecordConflict {
    pub island_id: String,
    pub entity: String,
    pub field_name: String,
    pub code: String,
    pub hint: String,
}

/// Full outcome of [`ingest_remote_blobs`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncApplyReport {
    pub applied_ops_count: u64,
    pub skipped_duplicate_ops_count: u64,
    pub pending_ops_count: u64,
    pub affected_island_ids: Vec<String>,
    pub new_island_ids: Vec<String>,
    pub schema_updated_island_ids: Vec<String>,
    pub quarantined_rev_ids: Vec<String>,
    pub new_fork_branch_rev_ids: Vec<String>,
    pub schema_record_conflicts: Vec<SchemaRecordConflict>,
    pub blob_failures: Vec<SyncBlobFailure>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RecordUpsertPayload {
    entity: String,
    record_id: String,
    schema_rev: i64,
    changed_fields: BTreeMap<String, Value>,
    #[serde(default)]
    field_hlcs: BTreeMap<String, String>,
    hlc_ts: String,
    #[serde(default)]
    created_at: Option<i64>,
    updated_at: i64,
    #[serde(default)]
    is_create: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
struct RecordDeletePayload {
    entity: String,
    record_id: String,
    deleted_at: i64,
    hlc_ts: String,
}

#[derive(Debug, Clone, Deserialize)]
struct IslandDeletePayload {
    #[serde(default)]
    #[allow(dead_code)]
    island_id: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    deleted_at: i64,
    #[serde(default)]
    #[allow(dead_code)]
    hlc_ts: String,
}

#[derive(Debug, Clone, Deserialize)]
struct RevisionCommitPayload {
    rev_id: String,
    #[serde(default)]
    parent_rev_id: Option<String>,
    #[serde(default)]
    rollback_target_rev_id: Option<String>,
    schema_rev: i64,
    name: String,
    summary: String,
    ir_json: String,
    #[serde(default)]
    patch_json: Option<String>,
    created_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct MemoryUpsertPayload {
    memory_id: String,
    category: MemoryCategory,
    key_slug: String,
    content: String,
    enabled: bool,
    #[serde(default)]
    field_hlcs: BTreeMap<String, String>,
    hlc_ts: String,
    #[serde(default)]
    created_at: Option<i64>,
    updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct MemoryDeletePayload {
    memory_id: String,
    deleted_at: i64,
    hlc_ts: String,
}

#[derive(Debug, Clone)]
enum ParsedOpPayload {
    RevisionCommit(RevisionCommitPayload),
    RecordUpsert(RecordUpsertPayload),
    RecordDelete(RecordDeletePayload),
    IslandDelete(IslandDeletePayload),
    MemoryUpsert(MemoryUpsertPayload),
    MemoryDelete(MemoryDeletePayload),
    Unknown,
}

impl ParsedOpPayload {
    fn parse(op_kind_str: &str, payload_json: &str) -> std::result::Result<Self, String> {
        match op_kind_str {
            op_kind::REVISION_COMMIT => serde_json::from_str::<RevisionCommitPayload>(payload_json)
                .map(Self::RevisionCommit)
                .map_err(|e| format!("invalid revision_commit payload: {e}")),
            op_kind::RECORD_UPSERT => serde_json::from_str::<RecordUpsertPayload>(payload_json)
                .map(Self::RecordUpsert)
                .map_err(|e| format!("invalid record_upsert payload: {e}")),
            op_kind::RECORD_DELETE => serde_json::from_str::<RecordDeletePayload>(payload_json)
                .map(Self::RecordDelete)
                .map_err(|e| format!("invalid record_delete payload: {e}")),
            op_kind::ISLAND_DELETE => serde_json::from_str::<IslandDeletePayload>(payload_json)
                .map(Self::IslandDelete)
                .map_err(|e| format!("invalid island_delete payload: {e}")),
            op_kind::MEMORY_UPSERT => serde_json::from_str::<MemoryUpsertPayload>(payload_json)
                .map(Self::MemoryUpsert)
                .map_err(|e| format!("invalid memory_upsert payload: {e}")),
            op_kind::MEMORY_DELETE => serde_json::from_str::<MemoryDeletePayload>(payload_json)
                .map(Self::MemoryDelete)
                .map_err(|e| format!("invalid memory_delete payload: {e}")),
            _ => Ok(Self::Unknown),
        }
    }

    fn is_memory_op(&self) -> bool {
        matches!(self, Self::MemoryUpsert(_) | Self::MemoryDelete(_))
    }

    fn is_business_op(&self) -> bool {
        matches!(
            self,
            Self::RevisionCommit(_)
                | Self::RecordUpsert(_)
                | Self::RecordDelete(_)
                | Self::IslandDelete(_)
        )
    }
}

#[derive(Debug, Clone)]
struct CandidateOp {
    op_id: String,
    island_id: String,
    device_id: String,
    hlc_ts: String,
    op_kind: String,
    payload_json: String,
    parsed: ParsedOpPayload,
    received_at: i64,
    was_pending: bool,
}

enum OpStepOutcome {
    Applied,
    SkippedDuplicate,
    Park(&'static str),
}

/// One-time v0.2.0 upgrade helper releasing previously `corrupt_quarantined` blobs for re-fetch.
pub fn rescan_quarantined_blobs_for_v2_once(storage: &HolmStorage) -> Result<Vec<String>> {
    Ok(storage.rescan_quarantined_blobs_for_v2_once()?)
}

/// Package all unsynced local `oplog` entries into per-island encrypted `.holmblob` batches
/// respecting `MAX_OPS_PER_BLOB = 200` and `MAX_UNCOMPRESSED_BATCH_BYTES = 512 KiB`.
///
/// Global Shaper Memory sync (`GLOBAL_PREFS_ISLAND_ID`, `batch_version = 2`) is **disabled by
/// default** to avoid permanently alerting v0.1.0 peers before all devices upgrade to v0.2.0.
/// Use [`prepare_push_with_options`] with `include_global_prefs = true` after user opt-in.
pub fn prepare_push(
    storage: &HolmStorage,
    device_id: &str,
    master_key: &MasterKey,
) -> Result<Vec<EncryptedDeltaBlob>> {
    prepare_push_with_options(storage, device_id, master_key, false)
}

/// Same as [`prepare_push`], with explicit opt-in for replicating `GLOBAL_PREFS_ISLAND_ID`
/// (`shaper_memories`, sealed with `batch_version = 2`).
pub fn prepare_push_with_options(
    storage: &HolmStorage,
    device_id: &str,
    master_key: &MasterKey,
    include_global_prefs: bool,
) -> Result<Vec<EncryptedDeltaBlob>> {
    validate_safe_device_id(device_id)?;
    let entries = storage.list_unsynced_oplog()?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }

    // Group by island_id preserving deterministic order.
    let mut by_island: BTreeMap<String, Vec<OplogEntry>> = BTreeMap::new();
    for entry in entries {
        if !include_global_prefs && entry.island_id == GLOBAL_PREFS_ISLAND_ID {
            continue;
        }
        by_island
            .entry(entry.island_id.clone())
            .or_default()
            .push(entry);
    }
    if by_island.is_empty() {
        return Ok(Vec::new());
    }

    let mut used_names = HashSet::new();
    let mut out = Vec::new();

    for (island_id, island_entries) in by_island {
        let is_global_prefs = island_id == GLOBAL_PREFS_ISLAND_ID;
        let (v2_entries, v1_entries): (Vec<OplogEntry>, Vec<OplogEntry>) = island_entries
            .into_iter()
            .partition(|e| is_global_prefs || e.op_kind == op_kind::ISLAND_DELETE);

        for (batch_version, entries_group) in [
            (BATCH_VERSION, v1_entries),
            (BATCH_VERSION_GLOBAL_PREFS, v2_entries),
        ] {
            if entries_group.is_empty() {
                continue;
            }
            let mut current: Vec<SyncOpEnvelope> = Vec::new();
            let mut est_bytes: usize = 256;

            for entry in entries_group {
                let env = SyncOpEnvelope {
                    op_id: entry.op_id,
                    op_kind: entry.op_kind,
                    hlc_ts: entry.hlc_ts,
                    payload_json: entry.payload_json,
                };
                let op_size = env.op_id.len()
                    + env.op_kind.len()
                    + env.hlc_ts.len()
                    + env.payload_json.len()
                    + 64;

                let would_exceed = !current.is_empty()
                    && (current.len() >= MAX_OPS_PER_BLOB
                        || est_bytes + op_size > MAX_UNCOMPRESSED_BATCH_BYTES);
                if would_exceed {
                    let batch_ops = std::mem::take(&mut current);
                    est_bytes = 256;
                    out.push(seal_island_batch(
                        storage,
                        master_key,
                        device_id,
                        &island_id,
                        batch_version,
                        batch_ops,
                        &mut used_names,
                    )?);
                }
                est_bytes += op_size;
                current.push(env);
            }

            if !current.is_empty() {
                out.push(seal_island_batch(
                    storage,
                    master_key,
                    device_id,
                    &island_id,
                    batch_version,
                    current,
                    &mut used_names,
                )?);
            }
        }
    }

    Ok(out)
}

fn seal_island_batch(
    storage: &HolmStorage,
    master_key: &MasterKey,
    device_id: &str,
    island_id: &str,
    batch_version: u8,
    ops: Vec<SyncOpEnvelope>,
    used_names: &mut HashSet<String>,
) -> Result<EncryptedDeltaBlob> {
    let min_hlc = ops
        .first()
        .map(|o| o.hlc_ts.clone())
        .unwrap_or_else(|| SEED_HLC.to_string());
    let max_hlc = ops
        .last()
        .map(|o| o.hlc_ts.clone())
        .unwrap_or_else(|| SEED_HLC.to_string());
    let op_ids: Vec<String> = ops.iter().map(|o| o.op_id.clone()).collect();

    let seq = storage.next_push_seq(device_id, 0)?;
    let batch = SyncDeltaBatch {
        batch_version,
        island_id: island_id.to_string(),
        device_id: device_id.to_string(),
        seq,
        min_hlc,
        max_hlc: max_hlc.clone(),
        ops,
    };
    let bytes = seal_batch(master_key, &batch)?;

    let sanitized_hlc = sanitize_hlc_for_filename(&max_hlc);
    let base_name = format!("{sanitized_hlc}-{device_id}.holmblob");
    let file_name = if max_hlc == SEED_HLC || used_names.contains(&base_name) {
        format!("{sanitized_hlc}-s{seq}-{device_id}.holmblob")
    } else {
        base_name
    };
    validate_safe_blob_name(&file_name)?;
    used_names.insert(file_name.clone());

    Ok(EncryptedDeltaBlob {
        file_name,
        bytes,
        op_ids,
    })
}

fn sanitize_hlc_for_filename(hlc: &str) -> String {
    let mut cleaned: String = hlc
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    while cleaned.starts_with('.') {
        cleaned.remove(0);
    }
    while cleaned.contains("..") {
        cleaned = cleaned.replace("..", "__");
    }
    if cleaned.is_empty() {
        "0000000000000000-0000-sync".to_string()
    } else {
        cleaned
    }
}

/// Decrypt, validate, globally sort, and apply remote `.holmblob` batches inside one atomic
/// SQLite transaction using fixed-point replay (`sync_pending_ops`).
pub fn ingest_remote_blobs(
    storage: &HolmStorage,
    blobs: &[RemoteSyncBlob],
    master_key: &MasterKey,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<SyncApplyReport> {
    // Stage A: Pure in-memory decryption & op schema validation (no DB lock).
    let mut blob_failures = Vec::new();
    let mut decoded_ops: Vec<CandidateOp> = Vec::new();

    for blob in blobs {
        if let Err(err) = validate_safe_blob_name(&blob.name) {
            blob_failures.push(SyncBlobFailure {
                blob_name: blob.name.clone(),
                kind: SyncBlobFailureKind::InvalidFrame,
                message: err.to_string(),
            });
            continue;
        }
        let batch = match open_envelope(&blob.bytes, master_key) {
            Ok(b) => b,
            Err((kind, message)) => {
                blob_failures.push(SyncBlobFailure {
                    blob_name: blob.name.clone(),
                    kind,
                    message,
                });
                continue;
            }
        };

        let mut parsed_batch_ops = Vec::with_capacity(batch.ops.len());
        let mut corrupt_msg = None;
        let is_global_prefs = batch.island_id == GLOBAL_PREFS_ISLAND_ID;
        for op in batch.ops {
            match ParsedOpPayload::parse(&op.op_kind, &op.payload_json) {
                Ok(parsed) => {
                    if parsed.is_memory_op() && !is_global_prefs {
                        corrupt_msg = Some(format!(
                            "memory op '{}' is only permitted inside {}",
                            op.op_kind, GLOBAL_PREFS_ISLAND_ID
                        ));
                        break;
                    }
                    if parsed.is_business_op() && is_global_prefs {
                        corrupt_msg = Some(format!(
                            "business op '{}' is not permitted inside {}",
                            op.op_kind, GLOBAL_PREFS_ISLAND_ID
                        ));
                        break;
                    }
                    parsed_batch_ops.push(CandidateOp {
                        op_id: op.op_id,
                        island_id: batch.island_id.clone(),
                        device_id: batch.device_id.clone(),
                        hlc_ts: op.hlc_ts,
                        op_kind: op.op_kind,
                        payload_json: op.payload_json,
                        parsed,
                        received_at: now_ms,
                        was_pending: false,
                    });
                }
                Err(msg) => {
                    corrupt_msg = Some(msg);
                    break;
                }
            }
        }
        if let Some(message) = corrupt_msg {
            blob_failures.push(SyncBlobFailure {
                blob_name: blob.name.clone(),
                kind: SyncBlobFailureKind::CorruptPayload,
                message,
            });
            continue;
        }
        decoded_ops.extend(parsed_batch_ops);
    }

    // Partition decoded ops + pending ops so business ops run in `sync_transaction` and
    // global-prefs memory ops run atomically in `memory_sync_transaction`.
    let mut business_decoded = Vec::new();
    let mut memory_decoded = Vec::new();
    let mut unknown_decoded = Vec::new();
    for op in decoded_ops {
        match op.parsed {
            ParsedOpPayload::MemoryUpsert(_) | ParsedOpPayload::MemoryDelete(_) => {
                memory_decoded.push(op);
            }
            ParsedOpPayload::Unknown => unknown_decoded.push(op),
            _ => business_decoded.push(op),
        }
    }

    // Stage B: Single atomic SQLite transaction — global sort + fixed-point replay.
    let mut orphan_attachment_paths: Vec<String> = Vec::new();
    let mut report = storage.sync_transaction::<SyncApplyReport, SyncError, _>(|tx| {
        let mut report = SyncApplyReport {
            blob_failures,
            ..Default::default()
        };

        let pending_rows = tx.list_pending_ops()?;
        let mut all_candidates = Vec::with_capacity(pending_rows.len() + business_decoded.len());
        for p in pending_rows {
            match ParsedOpPayload::parse(&p.op_kind, &p.payload_json) {
                Ok(ParsedOpPayload::Unknown) => {
                    // Forward-compat: retain unknown op_kind in `sync_pending_ops` untouched.
                    continue;
                }
                Ok(parsed) if parsed.is_memory_op() => {
                    // Handled in Stage C below.
                    continue;
                }
                Ok(parsed) => all_candidates.push(CandidateOp {
                    op_id: p.op_id,
                    island_id: p.island_id,
                    device_id: p.device_id,
                    hlc_ts: p.hlc_ts,
                    op_kind: p.op_kind,
                    payload_json: p.payload_json,
                    parsed,
                    received_at: p.received_at,
                    was_pending: true,
                }),
                Err(err) => {
                    tx.delete_pending_op(&p.op_id)?;
                    report
                        .warnings
                        .push(format!("dropped corrupt pending op {}: {err}", p.op_id));
                }
            }
        }
        all_candidates.extend(business_decoded);

        // Stage future unknown op_kinds in `sync_pending_ops` without marking `sync_applied_ops`.
        for op in unknown_decoded {
            if tx.is_op_applied(&op.op_id)? {
                report.skipped_duplicate_ops_count += 1;
                continue;
            }
            report.warnings.push(format!(
                "deferred unknown op_kind '{}' ({}) to sync_pending_ops for forward compatibility",
                op.op_kind, op.op_id
            ));
            tx.upsert_pending_op(&PendingOp {
                op_id: op.op_id,
                island_id: op.island_id,
                device_id: op.device_id,
                hlc_ts: op.hlc_ts,
                op_kind: op.op_kind,
                payload_json: op.payload_json,
                reason: "unknown_op_kind".to_string(),
                received_at: op.received_at,
            })?;
        }

        // Deduplicate within this batch & skip ops already in `sync_applied_ops` or `oplog`.
        let mut seen_in_batch = HashSet::new();
        let mut worklist: Vec<CandidateOp> = Vec::with_capacity(all_candidates.len());
        for op in all_candidates {
            if !seen_in_batch.insert(op.op_id.clone()) {
                report.skipped_duplicate_ops_count += 1;
                continue;
            }
            if tx.is_op_applied(&op.op_id)? {
                if op.was_pending {
                    tx.delete_pending_op(&op.op_id)?;
                }
                report.skipped_duplicate_ops_count += 1;
                continue;
            }
            worklist.push(op);
        }

        // Global total order: `(compare_hlc, op_id)`.
        worklist
            .sort_by(|a, b| compare_hlc(&a.hlc_ts, &b.hlc_ts).then_with(|| a.op_id.cmp(&b.op_id)));

        let mut ctx = ReplayContext {
            now_ms,
            tz_offset_secs,
            affected_islands: BTreeSet::new(),
            new_islands: BTreeSet::new(),
            schema_updated_islands: BTreeSet::new(),
            quarantined_revs: BTreeSet::new(),
            new_fork_revs: BTreeSet::new(),
            touched_records: BTreeSet::new(),
            warned_skew_devices: BTreeSet::new(),
            warnings: Vec::new(),
            applied_count: 0,
            skipped_count: 0,
            orphan_attachment_paths: Vec::new(),
        };

        // Fixed-point loop: process revision_commits first, then record ops, repeating while
        // at least one op makes progress.
        let mut remaining = worklist;
        loop {
            let mut rev_ops = Vec::new();
            let mut rec_ops = Vec::new();
            for op in remaining {
                if matches!(op.parsed, ParsedOpPayload::RevisionCommit(_)) {
                    rev_ops.push(op);
                } else {
                    rec_ops.push(op);
                }
            }

            let mut next_remaining: Vec<(CandidateOp, &'static str)> = Vec::new();
            let mut made_progress = false;

            for op in rev_ops.into_iter().chain(rec_ops) {
                match apply_single_op(tx, &op, &mut ctx)? {
                    OpStepOutcome::Applied => {
                        made_progress = true;
                        ctx.applied_count += 1;
                        tx.mark_op_applied(
                            &op.op_id,
                            &op.island_id,
                            &op.device_id,
                            &op.hlc_ts,
                            now_ms,
                        )?;
                        if op.was_pending {
                            tx.delete_pending_op(&op.op_id)?;
                        }
                        tx.observe_hlc(&op.hlc_ts);
                        check_clock_skew(&op, now_ms, &mut ctx);
                    }
                    OpStepOutcome::SkippedDuplicate => {
                        made_progress = true;
                        ctx.skipped_count += 1;
                        tx.mark_op_applied(
                            &op.op_id,
                            &op.island_id,
                            &op.device_id,
                            &op.hlc_ts,
                            now_ms,
                        )?;
                        if op.was_pending {
                            tx.delete_pending_op(&op.op_id)?;
                        }
                        tx.observe_hlc(&op.hlc_ts);
                    }
                    OpStepOutcome::Park(reason) => {
                        next_remaining.push((op, reason));
                    }
                }
            }

            if !made_progress || next_remaining.is_empty() {
                for (op, reason) in next_remaining {
                    tx.upsert_pending_op(&PendingOp {
                        op_id: op.op_id,
                        island_id: op.island_id,
                        device_id: op.device_id,
                        hlc_ts: op.hlc_ts,
                        op_kind: op.op_kind,
                        payload_json: op.payload_json,
                        reason: reason.to_string(),
                        received_at: op.received_at,
                    })?;
                }
                break;
            }
            remaining = next_remaining.into_iter().map(|(op, _)| op).collect();
        }

        // Read-only schema-vs-record compatibility check on active touched records against final head IR.
        report.schema_record_conflicts = collect_schema_record_conflicts(tx, &ctx.touched_records)?;

        report.applied_ops_count = ctx.applied_count;
        report.skipped_duplicate_ops_count += ctx.skipped_count;
        report.pending_ops_count = tx.count_pending_ops()?;
        report.affected_island_ids = ctx.affected_islands.into_iter().collect();
        report.new_island_ids = ctx.new_islands.into_iter().collect();
        report.schema_updated_island_ids = ctx.schema_updated_islands.into_iter().collect();
        report.quarantined_rev_ids = ctx.quarantined_revs.into_iter().collect();
        report.new_fork_branch_rev_ids = ctx.new_fork_revs.into_iter().collect();
        report.warnings.extend(ctx.warnings);
        orphan_attachment_paths = ctx.orphan_attachment_paths;
        Ok(report)
    })?;

    // Unlink orphaned local media attachments strictly after SQLite sync commit.
    if !orphan_attachment_paths.is_empty() {
        if let Some(root) = storage.attachments_root() {
            if root.exists() && root.join("attachments").exists() {
                let _ = holm_storage::unlink_safe_paths(root, &orphan_attachment_paths);
            }
        }
    }

    // Stage C: Apply global Shaper Memory ops atomically using HLC LWW + revivable soft delete.
    if !memory_decoded.is_empty() {
        apply_memory_batch(storage, memory_decoded, now_ms, &mut report)?;
    }

    let _ = blob_status::INGESTED; // reference constant for parity
    Ok(report)
}

fn apply_memory_batch(
    storage: &HolmStorage,
    mut ops: Vec<CandidateOp>,
    now_ms: i64,
    report: &mut SyncApplyReport,
) -> Result<()> {
    ops.sort_by(|a, b| {
        compare_hlc(&a.hlc_ts, &b.hlc_ts)
            .then_with(|| a.device_id.cmp(&b.device_id))
            .then_with(|| a.op_id.cmp(&b.op_id))
    });

    let (applied, skipped, warnings, affected) = storage
        .memory_sync_transaction::<_, SyncError, _>(|mtx| {
            let mut seen = HashSet::new();
            let mut applied = 0u64;
            let mut skipped = 0u64;
            let mut warnings = Vec::new();
            let mut touched_global = false;

            for op in ops {
                if !seen.insert(op.op_id.clone()) || mtx.is_op_applied(&op.op_id)? {
                    if op.was_pending {
                        mtx.delete_pending_op(&op.op_id)?;
                    }
                    skipped += 1;
                    continue;
                }

                let ok = match &op.parsed {
                    ParsedOpPayload::MemoryUpsert(payload) => {
                        apply_memory_upsert(mtx, &op, payload, &mut warnings)?
                    }
                    ParsedOpPayload::MemoryDelete(payload) => {
                        apply_memory_delete(mtx, &op, payload)?
                    }
                    _ => false,
                };

                mtx.mark_op_applied(&op.op_id, &op.island_id, &op.device_id, &op.hlc_ts, now_ms)?;
                if op.was_pending {
                    mtx.delete_pending_op(&op.op_id)?;
                }
                mtx.observe_hlc(&op.hlc_ts);
                if ok {
                    applied += 1;
                    touched_global = true;
                } else {
                    skipped += 1;
                }
            }

            Ok((applied, skipped, warnings, touched_global))
        })?;

    report.applied_ops_count += applied;
    report.skipped_duplicate_ops_count += skipped;
    report.warnings.extend(warnings);
    if affected
        && !report
            .affected_island_ids
            .iter()
            .any(|id| id == GLOBAL_PREFS_ISLAND_ID)
    {
        report
            .affected_island_ids
            .push(GLOBAL_PREFS_ISLAND_ID.to_string());
        report.affected_island_ids.sort();
    }
    Ok(())
}

fn hlc_wins(remote_hlc: &str, remote_device: &str, local_hlc: &str) -> bool {
    match compare_hlc(remote_hlc, local_hlc) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => {
            let local_dev = HlcClock::parse(local_hlc)
                .map(|(_, _, dev)| dev)
                .unwrap_or("");
            remote_device > local_dev
        }
    }
}

fn max_active_memory_hlc(mem: &ShaperMemory) -> String {
    mem.field_hlcs
        .values()
        .fold(None::<&String>, |best, cur| match best {
            Some(b) if compare_hlc(b, cur).is_ge() => Some(b),
            _ => Some(cur),
        })
        .cloned()
        .unwrap_or_else(|| mem.hlc_ts.clone())
}

fn apply_memory_upsert(
    mtx: &mut MemorySyncTx<'_>,
    op: &CandidateOp,
    payload: &MemoryUpsertPayload,
    warnings: &mut Vec<String>,
) -> Result<bool> {
    if let Err(err) = validate_memory_input(&payload.key_slug, &payload.content) {
        warnings.push(format!(
            "rejected remote memory_upsert '{}' failing privacy guard: {err}",
            op.op_id
        ));
        return Ok(false);
    }

    let remote_field_hlc = |field: &str| -> &str {
        payload
            .field_hlcs
            .get(field)
            .map(String::as_str)
            .unwrap_or(&payload.hlc_ts)
    };
    let remote_effective_hlc = ["category", "key_slug", "content", "enabled"]
        .into_iter()
        .map(remote_field_hlc)
        .fold(payload.hlc_ts.as_str(), |best, cur| {
            if compare_hlc(cur, best).is_gt() {
                cur
            } else {
                best
            }
        });

    let merged = match mtx.get_shaper_memory_raw(&payload.memory_id)? {
        None => {
            let field_hlcs = BTreeMap::from([
                (
                    "category".to_string(),
                    remote_field_hlc("category").to_string(),
                ),
                (
                    "key_slug".to_string(),
                    remote_field_hlc("key_slug").to_string(),
                ),
                (
                    "content".to_string(),
                    remote_field_hlc("content").to_string(),
                ),
                (
                    "enabled".to_string(),
                    remote_field_hlc("enabled").to_string(),
                ),
            ]);
            ShaperMemory {
                memory_id: payload.memory_id.clone(),
                category: payload.category,
                key_slug: payload.key_slug.trim().to_string(),
                content: payload.content.trim().to_string(),
                enabled: payload.enabled,
                hlc_ts: remote_effective_hlc.to_string(),
                field_hlcs,
                created_at: payload.created_at.unwrap_or(payload.updated_at),
                updated_at: payload.updated_at,
                deleted_at: None,
                deleted_hlc: None,
            }
        }
        Some(mut local) => {
            // Field-level HLC LWW with deterministic device_id tie-break.
            for field in ["category", "key_slug", "content", "enabled"] {
                let r_hlc = remote_field_hlc(field);
                let wins = match local.field_hlcs.get(field) {
                    Some(l_hlc) => hlc_wins(r_hlc, &op.device_id, l_hlc),
                    None => true,
                };
                if wins {
                    match field {
                        "category" => local.category = payload.category,
                        "key_slug" => local.key_slug = payload.key_slug.trim().to_string(),
                        "content" => local.content = payload.content.trim().to_string(),
                        "enabled" => local.enabled = payload.enabled,
                        _ => {}
                    }
                    local
                        .field_hlcs
                        .insert(field.to_string(), r_hlc.to_string());
                }
            }

            // Explicit HLC LWW delete/revive semantics (intentionally distinct from records
            // Delete-Wins): a strictly later memory_upsert clears the soft-delete tombstone.
            if let Some(ref d_hlc) = local.deleted_hlc {
                if compare_hlc(remote_effective_hlc, d_hlc).is_gt() {
                    local.deleted_at = None;
                    local.deleted_hlc = None;
                }
            }

            if compare_hlc(remote_effective_hlc, &local.hlc_ts).is_gt() {
                local.hlc_ts = remote_effective_hlc.to_string();
            }
            if local.created_at == 0 {
                if let Some(c) = payload.created_at {
                    local.created_at = c;
                }
            }
            local.updated_at = local.updated_at.max(payload.updated_at);
            local
        }
    };

    mtx.put_shaper_memory(&merged)?;
    Ok(true)
}

fn apply_memory_delete(
    mtx: &mut MemorySyncTx<'_>,
    op: &CandidateOp,
    payload: &MemoryDeletePayload,
) -> Result<bool> {
    let updated = match mtx.get_shaper_memory_raw(&payload.memory_id)? {
        None => ShaperMemory {
            memory_id: payload.memory_id.clone(),
            category: MemoryCategory::StyleLayout,
            key_slug: String::new(),
            content: String::new(),
            enabled: false,
            hlc_ts: payload.hlc_ts.clone(),
            field_hlcs: BTreeMap::new(),
            created_at: 0,
            updated_at: payload.deleted_at,
            deleted_at: Some(payload.deleted_at),
            deleted_hlc: Some(payload.hlc_ts.clone()),
        },
        Some(mut local) => {
            let max_active = max_active_memory_hlc(&local);
            let delete_wins_over_active = compare_hlc(&payload.hlc_ts, &max_active).is_ge();
            if delete_wins_over_active {
                let advance_tombstone = match &local.deleted_hlc {
                    Some(d) => hlc_wins(&payload.hlc_ts, &op.device_id, d),
                    None => true,
                };
                if advance_tombstone {
                    local.deleted_at = Some(
                        local
                            .deleted_at
                            .map_or(payload.deleted_at, |d| d.max(payload.deleted_at)),
                    );
                    local.deleted_hlc = Some(payload.hlc_ts.clone());
                }
            }
            if compare_hlc(&payload.hlc_ts, &local.hlc_ts).is_gt() {
                local.hlc_ts = payload.hlc_ts.clone();
            }
            local.updated_at = local.updated_at.max(payload.deleted_at);
            local
        }
    };

    mtx.put_shaper_memory(&updated)?;
    Ok(true)
}

struct ReplayContext {
    now_ms: i64,
    tz_offset_secs: i32,
    affected_islands: BTreeSet<String>,
    new_islands: BTreeSet<String>,
    schema_updated_islands: BTreeSet<String>,
    quarantined_revs: BTreeSet<String>,
    new_fork_revs: BTreeSet<String>,
    touched_records: BTreeSet<(String, String, String)>,
    warned_skew_devices: BTreeSet<String>,
    warnings: Vec<String>,
    applied_count: u64,
    skipped_count: u64,
    orphan_attachment_paths: Vec<String>,
}

fn check_clock_skew(op: &CandidateOp, now_ms: i64, ctx: &mut ReplayContext) {
    if let Some((remote_ms, _, _)) = HlcClock::parse(&op.hlc_ts) {
        let limit = (now_ms.max(0) as u64).saturating_add(CLOCK_SKEW_WARN_MS);
        if remote_ms > limit && ctx.warned_skew_devices.insert(op.device_id.clone()) {
            ctx.warnings.push(format!(
                "remote device '{}' clock is >24h ahead of local wall clock",
                op.device_id
            ));
        }
    }
}

fn apply_single_op(
    tx: &mut SyncTx<'_>,
    op: &CandidateOp,
    ctx: &mut ReplayContext,
) -> Result<OpStepOutcome> {
    match &op.parsed {
        ParsedOpPayload::RevisionCommit(payload) => apply_revision_commit(tx, op, payload, ctx),
        ParsedOpPayload::RecordUpsert(payload) => apply_record_upsert(tx, op, payload, ctx),
        ParsedOpPayload::RecordDelete(payload) => apply_record_delete(tx, op, payload, ctx),
        ParsedOpPayload::IslandDelete(payload) => apply_island_delete(tx, op, payload, ctx),
        ParsedOpPayload::MemoryUpsert(_)
        | ParsedOpPayload::MemoryDelete(_)
        | ParsedOpPayload::Unknown => Ok(OpStepOutcome::Park("deferred_non_business_op")),
    }
}

fn apply_revision_commit(
    tx: &mut SyncTx<'_>,
    op: &CandidateOp,
    payload: &RevisionCommitPayload,
    ctx: &mut ReplayContext,
) -> Result<OpStepOutcome> {
    // Already exists locally (e.g. deterministic built-in seed or duplicate rev) -> idempotent skip.
    if tx.get_revision(&payload.rev_id)?.is_some() {
        return Ok(OpStepOutcome::SkippedDuplicate);
    }

    // Missing parent revision -> park until ancestor arrives.
    let base_ir: Option<IslandIr> = match &payload.parent_rev_id {
        Some(parent_id) => match tx.get_revision(parent_id)? {
            Some(parent_rev) => {
                let ir: IslandIr = serde_json::from_str(&parent_rev.ir_json)?;
                Some(ir)
            }
            None => return Ok(OpStepOutcome::Park("missing_parent_revision")),
        },
        None => None,
    };

    let candidate_ir: IslandIr = serde_json::from_str(&payload.ir_json)?;
    if candidate_ir.meta.island_id != op.island_id {
        ctx.warnings.push(format!(
            "ignored revision '{}' whose IR island_id '{}' mismatches batch island '{}'",
            payload.rev_id, candidate_ir.meta.island_id, op.island_id
        ));
        return Ok(OpStepOutcome::SkippedDuplicate);
    }

    let existing_island = tx.get_island(&op.island_id)?;
    let shadow = tx.shadow_clone()?;
    let validation = if payload.rollback_target_rev_id.is_some() {
        validate_rollback(&candidate_ir, &shadow, ctx.now_ms, ctx.tz_offset_secs)
    } else {
        validate_synced_revision(
            base_ir.as_ref(),
            &candidate_ir,
            Some(&shadow),
            ctx.now_ms,
            ctx.tz_offset_secs,
        )
    };

    let rev_row = RevisionRow {
        rev_id: payload.rev_id.clone(),
        island_id: op.island_id.clone(),
        parent_rev_id: payload.parent_rev_id.clone(),
        schema_rev: payload.schema_rev,
        ir_json: payload.ir_json.clone(),
        patch_json: payload.patch_json.clone(),
        summary: payload.summary.clone(),
        created_at: payload.created_at,
    };
    let rev_meta = RevisionMeta {
        hlc_ts: op.hlc_ts.clone(),
        device_id: op.device_id.clone(),
        rollback_target_rev_id: payload.rollback_target_rev_id.clone(),
    };

    if !validation.is_valid() {
        if existing_island.is_some() {
            tx.insert_revision(&rev_row, &rev_meta)?;
            let diag_json = serde_json::to_string(&validation.errors)?;
            tx.upsert_branch(&RevisionBranch {
                branch_rev_id: payload.rev_id.clone(),
                island_id: op.island_id.clone(),
                base_rev_id: payload.parent_rev_id.clone(),
                hlc_ts: op.hlc_ts.clone(),
                device_id: op.device_id.clone(),
                summary: payload.summary.clone(),
                status: branch_status::QUARANTINED.to_string(),
                diagnostic_json: Some(diag_json),
                detected_at: ctx.now_ms,
            })?;
            ctx.quarantined_revs.insert(payload.rev_id.clone());
            ctx.affected_islands.insert(op.island_id.clone());
        } else {
            ctx.warnings.push(format!(
                "rejected invalid root revision '{}' for unknown island '{}'",
                payload.rev_id, op.island_id
            ));
        }
        return Ok(OpStepOutcome::Applied);
    }

    match existing_island {
        None => {
            tx.insert_island(&IslandRow {
                island_id: op.island_id.clone(),
                name: payload.name.clone(),
                head_rev_id: payload.rev_id.clone(),
                created_at: payload.created_at,
                updated_at: payload.created_at,
                archived_at: None,
            })?;
            tx.insert_revision(&rev_row, &rev_meta)?;
            ctx.new_islands.insert(op.island_id.clone());
            ctx.affected_islands.insert(op.island_id.clone());
            ctx.schema_updated_islands.insert(op.island_id.clone());
        }
        Some(island) => {
            tx.insert_revision(&rev_row, &rev_meta)?;
            let local_head = island.head_rev_id;

            if tx.is_ancestor(&local_head, &payload.rev_id)? {
                // Fast-forward along general DAG ancestry (handles patches over quarantined nodes).
                tx.set_island_head(
                    &op.island_id,
                    &payload.rev_id,
                    &payload.name,
                    payload.created_at,
                )?;
                resolve_branches_on_chain(
                    tx,
                    &local_head,
                    &payload.rev_id,
                    payload.rollback_target_rev_id.as_deref(),
                )?;
                backfill_ir_index_slots(tx, &op.island_id, &candidate_ir)?;
                ctx.affected_islands.insert(op.island_id.clone());
                ctx.schema_updated_islands.insert(op.island_id.clone());
            } else if tx.is_ancestor(&payload.rev_id, &local_head)? {
                // Historical revision strictly behind current local head.
                ctx.affected_islands.insert(op.island_id.clone());
            } else {
                // Concurrent fork: converge deterministically by total `(hlc_ts, rev_id)` order.
                let local_head_rev = tx.get_revision(&local_head)?;
                let local_meta = tx.revision_meta(&local_head)?;
                let remote_wins = match (&local_head_rev, &local_meta) {
                    (Some(_), Some(lm)) => compare_hlc(&op.hlc_ts, &lm.hlc_ts)
                        .then_with(|| payload.rev_id.cmp(&local_head))
                        .is_gt(),
                    _ => true,
                };

                if remote_wins {
                    if let (Some(lhr), Some(lm)) = (local_head_rev, local_meta) {
                        tx.upsert_branch(&RevisionBranch {
                            branch_rev_id: lhr.rev_id.clone(),
                            island_id: op.island_id.clone(),
                            base_rev_id: lhr.parent_rev_id,
                            hlc_ts: lm.hlc_ts,
                            device_id: lm.device_id,
                            summary: lhr.summary,
                            status: branch_status::ACTIVE_FORK.to_string(),
                            diagnostic_json: None,
                            detected_at: ctx.now_ms,
                        })?;
                        ctx.new_fork_revs.insert(lhr.rev_id);
                    }
                    tx.set_island_head(
                        &op.island_id,
                        &payload.rev_id,
                        &payload.name,
                        payload.created_at,
                    )?;
                    resolve_quarantined_ancestors(
                        tx,
                        &payload.rev_id,
                        payload.rollback_target_rev_id.as_deref(),
                    )?;
                    backfill_ir_index_slots(tx, &op.island_id, &candidate_ir)?;
                    ctx.affected_islands.insert(op.island_id.clone());
                    ctx.schema_updated_islands.insert(op.island_id.clone());
                } else {
                    tx.upsert_branch(&RevisionBranch {
                        branch_rev_id: payload.rev_id.clone(),
                        island_id: op.island_id.clone(),
                        base_rev_id: payload.parent_rev_id.clone(),
                        hlc_ts: op.hlc_ts.clone(),
                        device_id: op.device_id.clone(),
                        summary: payload.summary.clone(),
                        status: branch_status::ACTIVE_FORK.to_string(),
                        diagnostic_json: None,
                        detected_at: ctx.now_ms,
                    })?;
                    ctx.new_fork_revs.insert(payload.rev_id.clone());
                    ctx.affected_islands.insert(op.island_id.clone());
                }
            }
        }
    }

    Ok(OpStepOutcome::Applied)
}

fn resolve_branches_on_chain(
    tx: &mut SyncTx<'_>,
    ancestor: &str,
    descendant: &str,
    rollback_target: Option<&str>,
) -> Result<()> {
    for rev_id in tx.revisions_between(ancestor, descendant)? {
        if let Some(branch) = tx.get_branch(&rev_id)? {
            if branch.status == branch_status::QUARANTINED
                || branch.status == branch_status::ACTIVE_FORK
            {
                tx.set_branch_status(&rev_id, branch_status::RESOLVED)?;
            }
        }
    }
    if let Some(target_id) = rollback_target {
        if let Some(branch) = tx.get_branch(target_id)? {
            if branch.status == branch_status::ACTIVE_FORK
                || branch.status == branch_status::QUARANTINED
            {
                tx.set_branch_status(target_id, branch_status::RESOLVED)?;
            }
        }
    }
    Ok(())
}

fn resolve_quarantined_ancestors(
    tx: &mut SyncTx<'_>,
    descendant: &str,
    rollback_target: Option<&str>,
) -> Result<()> {
    for rev_id in tx.revisions_between("", descendant)? {
        if let Some(branch) = tx.get_branch(&rev_id)? {
            if branch.status == branch_status::QUARANTINED {
                tx.set_branch_status(&rev_id, branch_status::RESOLVED)?;
            }
        }
    }
    if let Some(target_id) = rollback_target {
        if let Some(branch) = tx.get_branch(target_id)? {
            if branch.status == branch_status::ACTIVE_FORK
                || branch.status == branch_status::QUARANTINED
            {
                tx.set_branch_status(target_id, branch_status::RESOLVED)?;
            }
        }
    }
    Ok(())
}

fn backfill_ir_index_slots(tx: &mut SyncTx<'_>, island_id: &str, ir: &IslandIr) -> Result<()> {
    for (entity_id, entity_spec) in &ir.schema.entities {
        let binding = ir_entity_binding(ir, entity_id);
        let _ = entity_spec;
        tx.backfill_index_slots(island_id, entity_id, &binding)?;
    }
    Ok(())
}

fn load_head_ir(tx: &SyncTx<'_>, island_id: &str) -> Result<Option<IslandIr>> {
    let Some(island) = tx.get_island(island_id)? else {
        return Ok(None);
    };
    let Some(rev) = tx.get_revision(&island.head_rev_id)? else {
        return Ok(None);
    };
    let ir: IslandIr = serde_json::from_str(&rev.ir_json)?;
    Ok(Some(ir))
}

fn apply_record_upsert(
    tx: &mut SyncTx<'_>,
    op: &CandidateOp,
    payload: &RecordUpsertPayload,
    ctx: &mut ReplayContext,
) -> Result<OpStepOutcome> {
    let Some(head_ir) = load_head_ir(tx, &op.island_id)? else {
        return Ok(OpStepOutcome::Park("missing_island"));
    };
    let binding = ir_entity_binding(&head_ir, &payload.entity);

    let existing = tx.get_record_raw(&op.island_id, &payload.entity, &payload.record_id)?;
    let merged = match existing {
        None => {
            if payload.is_create != Some(true) {
                return Ok(OpStepOutcome::Park("missing_base_record"));
            }
            let mut field_hlcs = BTreeMap::new();
            for k in payload.changed_fields.keys() {
                let f_hlc = payload
                    .field_hlcs
                    .get(k)
                    .cloned()
                    .unwrap_or_else(|| payload.hlc_ts.clone());
                field_hlcs.insert(k.clone(), f_hlc);
            }
            let (idx_text_1, idx_num_1, idx_ts_1) = binding.extract(&payload.changed_fields);
            let created_at = payload.created_at.unwrap_or(payload.updated_at);
            SyncRecord {
                island_id: op.island_id.clone(),
                entity: payload.entity.clone(),
                record_id: payload.record_id.clone(),
                schema_rev: payload.schema_rev,
                payload: payload.changed_fields.clone(),
                field_hlcs,
                idx_text_1,
                idx_num_1,
                idx_ts_1,
                hlc_ts: payload.hlc_ts.clone(),
                created_at,
                updated_at: payload.updated_at,
                deleted_at: None,
                deleted_hlc: None,
            }
        }
        Some(mut local) => {
            // Per-field HLC LWW; untouched concurrent local fields remain intact.
            for (k, remote_val) in &payload.changed_fields {
                let remote_f_hlc = payload
                    .field_hlcs
                    .get(k)
                    .map(String::as_str)
                    .unwrap_or(&payload.hlc_ts);
                let wins = match local.field_hlcs.get(k) {
                    Some(local_f_hlc) => compare_hlc(remote_f_hlc, local_f_hlc).is_gt(),
                    None => true,
                };
                if wins {
                    local.payload.insert(k.clone(), remote_val.clone());
                    local.field_hlcs.insert(k.clone(), remote_f_hlc.to_string());
                }
            }
            local.schema_rev = local.schema_rev.max(payload.schema_rev);
            if compare_hlc(&payload.hlc_ts, &local.hlc_ts).is_gt() {
                local.hlc_ts = payload.hlc_ts.clone();
            }
            if local.created_at == 0 {
                if let Some(c) = payload.created_at {
                    local.created_at = c;
                } else if payload.is_create == Some(true) {
                    local.created_at = payload.updated_at;
                }
            }
            local.updated_at = local.updated_at.max(payload.updated_at);
            // Delete-Wins Tombstone Semilattice: NEVER clear `deleted_at` or `deleted_hlc`.
            let (idx_text_1, idx_num_1, idx_ts_1) = binding.extract(&local.payload);
            local.idx_text_1 = idx_text_1;
            local.idx_num_1 = idx_num_1;
            local.idx_ts_1 = idx_ts_1;
            local
        }
    };

    tx.put_record(&merged)?;
    ctx.affected_islands.insert(op.island_id.clone());
    if merged.deleted_at.is_none() {
        ctx.touched_records.insert((
            op.island_id.clone(),
            payload.entity.clone(),
            payload.record_id.clone(),
        ));
    }
    Ok(OpStepOutcome::Applied)
}

fn apply_record_delete(
    tx: &mut SyncTx<'_>,
    op: &CandidateOp,
    payload: &RecordDeletePayload,
    ctx: &mut ReplayContext,
) -> Result<OpStepOutcome> {
    if tx.get_island(&op.island_id)?.is_none() {
        return Ok(OpStepOutcome::Park("missing_island"));
    }

    let updated = match tx.get_record_raw(&op.island_id, &payload.entity, &payload.record_id)? {
        None => SyncRecord {
            island_id: op.island_id.clone(),
            entity: payload.entity.clone(),
            record_id: payload.record_id.clone(),
            schema_rev: 1,
            payload: BTreeMap::new(),
            field_hlcs: BTreeMap::new(),
            idx_text_1: None,
            idx_num_1: None,
            idx_ts_1: None,
            hlc_ts: payload.hlc_ts.clone(),
            created_at: 0,
            updated_at: payload.deleted_at,
            deleted_at: Some(payload.deleted_at),
            deleted_hlc: Some(payload.hlc_ts.clone()),
        },
        Some(mut local) => {
            let advance = match &local.deleted_hlc {
                Some(d) => compare_hlc(&payload.hlc_ts, d).is_gt(),
                None => true,
            };
            if advance {
                local.deleted_at = Some(
                    local
                        .deleted_at
                        .map_or(payload.deleted_at, |d| d.max(payload.deleted_at)),
                );
                local.deleted_hlc = Some(payload.hlc_ts.clone());
            }
            if compare_hlc(&payload.hlc_ts, &local.hlc_ts).is_gt() {
                local.hlc_ts = payload.hlc_ts.clone();
            }
            local.updated_at = local.updated_at.max(payload.deleted_at);
            local
        }
    };

    tx.put_record(&updated)?;
    ctx.affected_islands.insert(op.island_id.clone());
    Ok(OpStepOutcome::Applied)
}

fn apply_island_delete(
    tx: &mut SyncTx<'_>,
    op: &CandidateOp,
    _payload: &IslandDeletePayload,
    ctx: &mut ReplayContext,
) -> Result<OpStepOutcome> {
    let outcome = tx.delete_island_rows_with_orphans(&op.island_id)?;
    ctx.orphan_attachment_paths.extend(outcome.orphan_paths);
    ctx.new_islands.remove(&op.island_id);
    ctx.schema_updated_islands.remove(&op.island_id);
    ctx.touched_records
        .retain(|(island_id, _, _)| island_id != &op.island_id);
    ctx.affected_islands.insert(op.island_id.clone());
    if outcome.deleted {
        Ok(OpStepOutcome::Applied)
    } else {
        Ok(OpStepOutcome::SkippedDuplicate)
    }
}

/// Redacted schema-vs-record compatibility check on newly ingested active records (§2.4.3 step 5).
fn collect_schema_record_conflicts(
    tx: &SyncTx<'_>,
    touched: &BTreeSet<(String, String, String)>,
) -> Result<Vec<SchemaRecordConflict>> {
    let mut conflicts = Vec::new();
    let mut seen_keys: HashSet<(String, String, String, String)> = HashSet::new();
    let mut cached_irs: BTreeMap<String, IslandIr> = BTreeMap::new();

    for (island_id, entity, record_id) in touched {
        if !cached_irs.contains_key(island_id) {
            if let Some(ir) = load_head_ir(tx, island_id)? {
                cached_irs.insert(island_id.clone(), ir);
            }
        }
        let Some(ir) = cached_irs.get(island_id) else {
            continue;
        };
        let Some(entity_spec) = ir.schema.entities.get(entity) else {
            continue;
        };
        let Some(rec) = tx.get_record_raw(island_id, entity, record_id)? else {
            continue;
        };
        if rec.deleted_at.is_some() {
            continue;
        }

        for (field_name, field_spec) in &entity_spec.fields {
            match rec.payload.get(field_name) {
                Some(val) if !val.is_null() => {
                    if json_to_holm(val, entity, field_name, Some(field_spec.field_type)).is_err() {
                        let key = (
                            island_id.clone(),
                            entity.clone(),
                            field_name.clone(),
                            "record_field_type_conflict".to_string(),
                        );
                        if seen_keys.insert(key) {
                            conflicts.push(SchemaRecordConflict {
                                island_id: island_id.clone(),
                                entity: entity.clone(),
                                field_name: field_name.clone(),
                                code: "record_field_type_conflict".to_string(),
                                hint: format!(
                                    "Remote record `{entity}.{field_name}` does not match local schema type"
                                ),
                            });
                        }
                    } else if field_spec.field_type == FieldType::Enum {
                        if let (Some(allowed), Some(s)) = (&field_spec.enum_values, val.as_str()) {
                            if !allowed.iter().any(|v| v == s) {
                                let key = (
                                    island_id.clone(),
                                    entity.clone(),
                                    field_name.clone(),
                                    "record_enum_value_conflict".to_string(),
                                );
                                if seen_keys.insert(key) {
                                    conflicts.push(SchemaRecordConflict {
                                        island_id: island_id.clone(),
                                        entity: entity.clone(),
                                        field_name: field_name.clone(),
                                        code: "record_enum_value_conflict".to_string(),
                                        hint: format!(
                                            "Remote record contains an unlisted enum option for `{entity}.{field_name}`; ask Shaper to reconcile schema"
                                        ),
                                    });
                                }
                            }
                        }
                    }
                }
                _ => {
                    if field_spec.required && field_spec.default.is_none() {
                        let key = (
                            island_id.clone(),
                            entity.clone(),
                            field_name.clone(),
                            "required_field_missing_in_records".to_string(),
                        );
                        if seen_keys.insert(key) {
                            conflicts.push(SchemaRecordConflict {
                                island_id: island_id.clone(),
                                entity: entity.clone(),
                                field_name: field_name.clone(),
                                code: "required_field_missing_in_records".to_string(),
                                hint: format!(
                                    "Remote record is missing required field `{entity}.{field_name}` without a schema default"
                                ),
                            });
                        }
                    }
                }
            }
        }
    }

    Ok(conflicts)
}
