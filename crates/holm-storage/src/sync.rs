//! Storage primitives for the cross-device E2EE sync engine (`holm-sync`).
//!
//! * [`SyncTx`] — a single SQLite transaction handle exposing raw (tombstone-aware) row access,
//!   op ledgers, Revision DAG helpers and an uncommitted-state shadow clone for Gate 3.
//! * Plain `HolmStorage` helpers for the push cursor, downloaded-blob ledger, revision branches and
//!   full oplog baseline synthesis.

use std::collections::{BTreeMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::error::{Result, StorageError};
use crate::hlc::{compare_hlc, HlcClock, MonotonicUlid};
use crate::schema::initialize_connection;
use crate::seed::ulid_shaped_from_digest;
use crate::types::{op_kind, IndexSlotBinding, IslandRow, OplogEntry, RevisionRow};
use crate::{HolmStorage, StorageInner};

/// `revision_branches.status` values.
pub mod branch_status {
    pub const ACTIVE_FORK: &str = "active_fork";
    pub const RESOLVED: &str = "resolved";
    pub const QUARANTINED: &str = "quarantined";
}

/// `sync_downloaded_blobs.status` values.
pub mod blob_status {
    pub const INGESTED: &str = "ingested";
    pub const CORRUPT_QUARANTINED: &str = "corrupt_quarantined";
}

/// Raw, tombstone-aware `records` row (includes `deleted_hlc`).
#[derive(Debug, Clone, PartialEq)]
pub struct SyncRecord {
    pub island_id: String,
    pub entity: String,
    pub record_id: String,
    pub schema_rev: i64,
    pub payload: BTreeMap<String, Value>,
    pub field_hlcs: BTreeMap<String, String>,
    pub idx_text_1: Option<String>,
    pub idx_num_1: Option<f64>,
    pub idx_ts_1: Option<i64>,
    pub hlc_ts: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub deleted_hlc: Option<String>,
}

/// Parked remote op awaiting a prerequisite (`sync_pending_ops`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingOp {
    pub op_id: String,
    pub island_id: String,
    pub device_id: String,
    pub hlc_ts: String,
    pub op_kind: String,
    pub payload_json: String,
    pub reason: String,
    pub received_at: i64,
}

/// Row of `revision_branches`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionBranch {
    pub branch_rev_id: String,
    pub island_id: String,
    pub base_rev_id: Option<String>,
    pub hlc_ts: String,
    pub device_id: String,
    pub summary: String,
    pub status: String,
    pub diagnostic_json: Option<String>,
    pub detected_at: i64,
}

/// Sync metadata of a `revisions` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionMeta {
    pub hlc_ts: String,
    pub device_id: String,
    pub rollback_target_rev_id: Option<String>,
}

/// Row of `sync_downloaded_blobs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedBlob {
    pub blob_name: String,
    pub etag: Option<String>,
    pub size_bytes: i64,
    pub status: String,
}

/// One SQLite transaction for the sync merge pipeline. Dropping without [`HolmStorage::sync_transaction`]
/// committing rolls everything back.
pub struct SyncTx<'a> {
    tx: Transaction<'a>,
    clock: &'a mut HlcClock,
}

impl HolmStorage {
    /// Run `f` inside a single immediate SQLite transaction holding the storage lock. Commits when
    /// `f` returns `Ok`, rolls back when it returns `Err`.
    pub fn sync_transaction<T, E, F>(&self, f: F) -> std::result::Result<T, E>
    where
        E: From<StorageError>,
        F: FnOnce(&mut SyncTx<'_>) -> std::result::Result<T, E>,
    {
        let mut inner = self.lock_inner().map_err(E::from)?;
        let StorageInner { conn, clock, .. } = &mut *inner;
        let tx = conn
            .transaction()
            .map_err(|e| E::from(StorageError::from(e)))?;
        let mut sync_tx = SyncTx { tx, clock };
        let out = f(&mut sync_tx)?;
        sync_tx
            .tx
            .commit()
            .map_err(|e| E::from(StorageError::from(e)))?;
        Ok(out)
    }
}

fn map_sync_record(row: &Row<'_>) -> rusqlite::Result<(SyncRecordRaw, Option<String>)> {
    Ok((
        SyncRecordRaw {
            island_id: row.get(0)?,
            entity: row.get(1)?,
            record_id: row.get(2)?,
            schema_rev: row.get(3)?,
            payload_json: row.get(4)?,
            field_hlcs_json: row.get(5)?,
            idx_text_1: row.get(6)?,
            idx_num_1: row.get(7)?,
            idx_ts_1: row.get(8)?,
            hlc_ts: row.get(9)?,
            created_at: row.get(10)?,
            updated_at: row.get(11)?,
            deleted_at: row.get(12)?,
        },
        row.get(13)?,
    ))
}

struct SyncRecordRaw {
    island_id: String,
    entity: String,
    record_id: String,
    schema_rev: i64,
    payload_json: String,
    field_hlcs_json: String,
    idx_text_1: Option<String>,
    idx_num_1: Option<f64>,
    idx_ts_1: Option<i64>,
    hlc_ts: String,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

const SYNC_RECORD_COLUMNS: &str = "island_id, entity, record_id, schema_rev,
    payload_json, field_hlcs_json, idx_text_1, idx_num_1, idx_ts_1,
    hlc_ts, created_at, updated_at, deleted_at, deleted_hlc";

fn finish_sync_record(raw: SyncRecordRaw, deleted_hlc: Option<String>) -> Result<SyncRecord> {
    Ok(SyncRecord {
        payload: serde_json::from_str(&raw.payload_json)?,
        field_hlcs: serde_json::from_str(&raw.field_hlcs_json)?,
        island_id: raw.island_id,
        entity: raw.entity,
        record_id: raw.record_id,
        schema_rev: raw.schema_rev,
        idx_text_1: raw.idx_text_1,
        idx_num_1: raw.idx_num_1,
        idx_ts_1: raw.idx_ts_1,
        hlc_ts: raw.hlc_ts,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
        deleted_at: raw.deleted_at,
        deleted_hlc,
    })
}

fn map_branch(row: &Row<'_>) -> rusqlite::Result<RevisionBranch> {
    Ok(RevisionBranch {
        branch_rev_id: row.get(0)?,
        island_id: row.get(1)?,
        base_rev_id: row.get(2)?,
        hlc_ts: row.get(3)?,
        device_id: row.get(4)?,
        summary: row.get(5)?,
        status: row.get(6)?,
        diagnostic_json: row.get(7)?,
        detected_at: row.get(8)?,
    })
}

const BRANCH_COLUMNS: &str =
    "branch_rev_id, island_id, base_rev_id, hlc_ts, device_id, summary, status, diagnostic_json, detected_at";

impl SyncTx<'_> {
    /// Direct SQLite connection of the open transaction.
    fn conn(&self) -> &Connection {
        &self.tx
    }

    // ---------------------------------------------------------------- clock

    /// Observe a remote HLC so subsequent local ticks are strictly greater.
    pub fn observe_hlc(&mut self, hlc_ts: &str) {
        self.clock.observe(hlc_ts);
    }

    /// `node_id` (device id) of the local HLC clock.
    pub fn local_device_id(&self) -> String {
        self.clock.node_id().to_string()
    }

    // ---------------------------------------------------------------- op ledgers

    /// `true` when `op_id` already took effect locally: either applied from a remote blob
    /// (`sync_applied_ops`) or authored on this device (`oplog`).
    pub fn is_op_applied(&self, op_id: &str) -> Result<bool> {
        let found = self
            .conn()
            .query_row(
                "SELECT 1 FROM sync_applied_ops WHERE op_id = ?1
                 UNION ALL SELECT 1 FROM oplog WHERE op_id = ?1 LIMIT 1",
                params![op_id],
                |_| Ok(()),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn mark_op_applied(
        &mut self,
        op_id: &str,
        island_id: &str,
        device_id: &str,
        hlc_ts: &str,
        now_ms: i64,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO sync_applied_ops (op_id, island_id, device_id, hlc_ts, applied_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![op_id, island_id, device_id, hlc_ts, now_ms],
        )?;
        Ok(())
    }

    pub fn list_pending_ops(&self) -> Result<Vec<PendingOp>> {
        let mut stmt = self.conn().prepare(
            "SELECT op_id, island_id, device_id, hlc_ts, op_kind, payload_json, reason, received_at
             FROM sync_pending_ops ORDER BY hlc_ts ASC, op_id ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(PendingOp {
                    op_id: row.get(0)?,
                    island_id: row.get(1)?,
                    device_id: row.get(2)?,
                    hlc_ts: row.get(3)?,
                    op_kind: row.get(4)?,
                    payload_json: row.get(5)?,
                    reason: row.get(6)?,
                    received_at: row.get(7)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn upsert_pending_op(&mut self, op: &PendingOp) -> Result<()> {
        self.conn().execute(
            "INSERT INTO sync_pending_ops
                (op_id, island_id, device_id, hlc_ts, op_kind, payload_json, reason, received_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(op_id) DO UPDATE SET reason = excluded.reason",
            params![
                op.op_id,
                op.island_id,
                op.device_id,
                op.hlc_ts,
                op.op_kind,
                op.payload_json,
                op.reason,
                op.received_at
            ],
        )?;
        Ok(())
    }

    pub fn delete_pending_op(&mut self, op_id: &str) -> Result<()> {
        self.conn().execute(
            "DELETE FROM sync_pending_ops WHERE op_id = ?1",
            params![op_id],
        )?;
        Ok(())
    }

    pub fn count_pending_ops(&self) -> Result<u64> {
        let n: i64 = self
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_pending_ops", [], |row| {
                row.get(0)
            })?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    // ---------------------------------------------------------------- islands & revisions

    pub fn get_island(&self, island_id: &str) -> Result<Option<IslandRow>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT island_id, name, head_rev_id, created_at, updated_at, archived_at
                 FROM islands WHERE island_id = ?1",
                params![island_id],
                crate::revisions::map_island_row,
            )
            .optional()?)
    }

    pub fn insert_island(&mut self, row: &IslandRow) -> Result<()> {
        let next_sort_order: i64 = self.conn().query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM islands",
            [],
            |r| r.get(0),
        )?;
        self.conn().execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                row.island_id,
                row.name,
                row.head_rev_id,
                row.created_at,
                row.updated_at,
                row.archived_at,
                next_sort_order
            ],
        )?;
        Ok(())
    }

    pub fn set_island_head(
        &mut self,
        island_id: &str,
        head_rev_id: &str,
        name: &str,
        updated_at: i64,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE islands
             SET head_rev_id = ?1, name = ?2, updated_at = MAX(updated_at, ?3)
             WHERE island_id = ?4",
            params![head_rev_id, name, updated_at, island_id],
        )?;
        Ok(())
    }

    /// Delete an island and all dependent rows (`revision_branches`, `revisions`, `records`,
    /// `sync_pending_ops`, `islands`) inside the current sync transaction. Returns `true` if
    /// the island existed and was deleted.
    pub fn delete_island_rows(&mut self, island_id: &str) -> Result<bool> {
        Ok(self.delete_island_rows_with_orphans(island_id)?.deleted)
    }

    /// Delete an island and all dependent rows inside the current sync transaction, returning
    /// `DeleteIslandOutcome` containing any local media attachment paths that became unreferenced.
    /// Callers MUST unlink `orphan_paths` only **after** the transaction commits.
    pub fn delete_island_rows_with_orphans(
        &mut self,
        island_id: &str,
    ) -> Result<crate::attachments_v5::DeleteIslandOutcome> {
        let exists = self.get_island(island_id)?.is_some();
        if !exists {
            return Ok(crate::attachments_v5::DeleteIslandOutcome {
                deleted: false,
                orphan_paths: Vec::new(),
            });
        }
        let ir_att_candidates =
            crate::attachments_v5::collect_island_ir_attachment_ids_conn(self.conn(), island_id)?;
        self.conn().execute(
            "DELETE FROM revision_branches
             WHERE island_id = ?1
                OR branch_rev_id IN (SELECT rev_id FROM revisions WHERE island_id = ?1)",
            params![island_id],
        )?;
        self.conn().execute(
            "DELETE FROM revisions WHERE island_id = ?1",
            params![island_id],
        )?;
        self.conn().execute(
            "DELETE FROM records WHERE island_id = ?1",
            params![island_id],
        )?;
        self.conn().execute(
            "DELETE FROM sync_pending_ops WHERE island_id = ?1",
            params![island_id],
        )?;
        self.conn().execute(
            "DELETE FROM cross_island_grants WHERE source_island_id = ?1 OR target_island_id = ?1",
            params![island_id],
        )?;
        self.conn().execute(
            "DELETE FROM reminder_fire_log WHERE island_id = ?1",
            params![island_id],
        )?;
        self.conn().execute(
            "DELETE FROM island_reminder_prefs WHERE scope_id = ?1",
            params![island_id],
        )?;
        self.conn().execute(
            "DELETE FROM mcp_island_permissions WHERE island_id = ?1",
            params![island_id],
        )?;
        self.conn().execute(
            "DELETE FROM mcp_audit_log WHERE island_id = ?1",
            params![island_id],
        )?;
        crate::local_v7::cascade_delete_island_agent_rows_conn(self.conn(), island_id)?;
        crate::local_v8::cascade_delete_island_v8_rows_conn(self.conn(), island_id)?;
        let orphan_paths = crate::attachments_v5::collect_and_delete_island_attachments_conn(
            self.conn(),
            island_id,
            &ir_att_candidates,
        )?;
        self.conn().execute(
            "DELETE FROM islands WHERE island_id = ?1",
            params![island_id],
        )?;
        Ok(crate::attachments_v5::DeleteIslandOutcome {
            deleted: true,
            orphan_paths,
        })
    }

    pub fn get_revision(&self, rev_id: &str) -> Result<Option<RevisionRow>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at
                 FROM revisions WHERE rev_id = ?1",
                params![rev_id],
                crate::revisions::map_revision_row,
            )
            .optional()?)
    }

    pub fn revision_meta(&self, rev_id: &str) -> Result<Option<RevisionMeta>> {
        let meta = self
            .conn()
            .query_row(
                "SELECT hlc_ts, device_id, rollback_target_rev_id, created_at
                 FROM revisions WHERE rev_id = ?1",
                params![rev_id],
                |row| {
                    let hlc: Option<String> = row.get(0)?;
                    let device: Option<String> = row.get(1)?;
                    let rollback: Option<String> = row.get(2)?;
                    let created_at: i64 = row.get(3)?;
                    Ok(RevisionMeta {
                        hlc_ts: hlc
                            .unwrap_or_else(|| format!("{:016}-0000-legacy", created_at.max(0))),
                        device_id: device.unwrap_or_else(|| "legacy".to_string()),
                        rollback_target_rev_id: rollback,
                    })
                },
            )
            .optional()?;
        Ok(meta)
    }

    pub fn insert_revision(&mut self, row: &RevisionRow, meta: &RevisionMeta) -> Result<()> {
        self.conn().execute(
            "INSERT INTO revisions
                (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at,
                 hlc_ts, device_id, rollback_target_rev_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                row.rev_id,
                row.island_id,
                row.parent_rev_id,
                row.schema_rev,
                row.ir_json,
                row.patch_json,
                row.summary,
                row.created_at,
                meta.hlc_ts,
                meta.device_id,
                meta.rollback_target_rev_id
            ],
        )?;
        Ok(())
    }

    /// `true` when `ancestor` equals `descendant` or is reachable by following `parent_rev_id`
    /// links upward from `descendant` (general DAG ancestor test; cycle-safe).
    pub fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool> {
        let mut seen = HashSet::new();
        let mut cursor = Some(descendant.to_string());
        while let Some(id) = cursor {
            if id == ancestor {
                return Ok(true);
            }
            if !seen.insert(id.clone()) {
                break;
            }
            cursor = self
                .conn()
                .query_row(
                    "SELECT parent_rev_id FROM revisions WHERE rev_id = ?1",
                    params![id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten();
        }
        Ok(false)
    }

    /// Revisions on the parent chain from `descendant` (inclusive) up to `ancestor` (exclusive).
    pub fn revisions_between(&self, ancestor: &str, descendant: &str) -> Result<Vec<String>> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut cursor = Some(descendant.to_string());
        while let Some(id) = cursor {
            if id == ancestor || !seen.insert(id.clone()) {
                break;
            }
            out.push(id.clone());
            cursor = self
                .conn()
                .query_row(
                    "SELECT parent_rev_id FROM revisions WHERE rev_id = ?1",
                    params![id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten();
        }
        Ok(out)
    }

    // ---------------------------------------------------------------- revision branches

    pub fn get_branch(&self, branch_rev_id: &str) -> Result<Option<RevisionBranch>> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {BRANCH_COLUMNS} FROM revision_branches WHERE branch_rev_id = ?1"),
                params![branch_rev_id],
                map_branch,
            )
            .optional()?)
    }

    pub fn list_branches(&self, island_id: &str) -> Result<Vec<RevisionBranch>> {
        let mut stmt = self.conn().prepare(&format!(
            "SELECT {BRANCH_COLUMNS} FROM revision_branches
             WHERE island_id = ?1 ORDER BY detected_at ASC, hlc_ts ASC, branch_rev_id ASC"
        ))?;
        let rows = stmt
            .query_map(params![island_id], map_branch)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn upsert_branch(&mut self, branch: &RevisionBranch) -> Result<()> {
        self.conn().execute(
            "INSERT INTO revision_branches
                (branch_rev_id, island_id, base_rev_id, hlc_ts, device_id, summary, status, diagnostic_json, detected_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(branch_rev_id) DO UPDATE SET
                status = excluded.status, diagnostic_json = excluded.diagnostic_json",
            params![
                branch.branch_rev_id,
                branch.island_id,
                branch.base_rev_id,
                branch.hlc_ts,
                branch.device_id,
                branch.summary,
                branch.status,
                branch.diagnostic_json,
                branch.detected_at
            ],
        )?;
        Ok(())
    }

    pub fn set_branch_status(&mut self, branch_rev_id: &str, status: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE revision_branches SET status = ?1 WHERE branch_rev_id = ?2",
            params![status, branch_rev_id],
        )?;
        Ok(())
    }

    // ---------------------------------------------------------------- records

    /// Fetch a record row **including tombstones**.
    pub fn get_record_raw(
        &self,
        island_id: &str,
        entity: &str,
        record_id: &str,
    ) -> Result<Option<SyncRecord>> {
        let raw = self
            .conn()
            .query_row(
                &format!(
                    "SELECT {SYNC_RECORD_COLUMNS} FROM records
                     WHERE island_id = ?1 AND entity = ?2 AND record_id = ?3"
                ),
                params![island_id, entity, record_id],
                map_sync_record,
            )
            .optional()?;
        raw.map(|(r, deleted_hlc)| finish_sync_record(r, deleted_hlc))
            .transpose()
    }

    /// Insert or fully replace a record row (tombstone-aware).
    pub fn put_record(&mut self, rec: &SyncRecord) -> Result<()> {
        let payload_json = serde_json::to_string(&rec.payload)?;
        let field_hlcs_json = serde_json::to_string(&rec.field_hlcs)?;
        self.conn().execute(
            "INSERT INTO records (
                island_id, entity, record_id, schema_rev, payload_json, field_hlcs_json,
                idx_text_1, idx_num_1, idx_ts_1, hlc_ts, created_at, updated_at, deleted_at, deleted_hlc
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(island_id, entity, record_id) DO UPDATE SET
                schema_rev = excluded.schema_rev,
                payload_json = excluded.payload_json,
                field_hlcs_json = excluded.field_hlcs_json,
                idx_text_1 = excluded.idx_text_1,
                idx_num_1 = excluded.idx_num_1,
                idx_ts_1 = excluded.idx_ts_1,
                hlc_ts = excluded.hlc_ts,
                created_at = excluded.created_at,
                updated_at = excluded.updated_at,
                deleted_at = excluded.deleted_at,
                deleted_hlc = excluded.deleted_hlc",
            params![
                rec.island_id,
                rec.entity,
                rec.record_id,
                rec.schema_rev,
                payload_json,
                field_hlcs_json,
                rec.idx_text_1,
                rec.idx_num_1,
                rec.idx_ts_1,
                rec.hlc_ts,
                rec.created_at,
                rec.updated_at,
                rec.deleted_at,
                rec.deleted_hlc
            ],
        )?;
        Ok(())
    }

    /// Re-extract fixed index slots for every row (tombstones included) of `(island, entity)`.
    pub fn backfill_index_slots(
        &mut self,
        island_id: &str,
        entity: &str,
        binding: &IndexSlotBinding,
    ) -> Result<usize> {
        let rows: Vec<(String, String)> = {
            let mut stmt = self.conn().prepare(
                "SELECT record_id, payload_json FROM records WHERE island_id = ?1 AND entity = ?2",
            )?;
            let mapped = stmt
                .query_map(params![island_id, entity], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            mapped
        };
        let mut count = 0usize;
        for (record_id, payload_json) in rows {
            let payload: BTreeMap<String, Value> = serde_json::from_str(&payload_json)?;
            let (idx_text_1, idx_num_1, idx_ts_1) = binding.extract(&payload);
            self.conn().execute(
                "UPDATE records SET idx_text_1 = ?1, idx_num_1 = ?2, idx_ts_1 = ?3
                 WHERE island_id = ?4 AND entity = ?5 AND record_id = ?6",
                params![idx_text_1, idx_num_1, idx_ts_1, island_id, entity, record_id],
            )?;
            count += 1;
        }
        Ok(count)
    }

    // ---------------------------------------------------------------- shadow clone

    /// Gate 3 helper: snapshot the **current transaction state (including uncommitted writes)**
    /// into a fresh isolated `:memory:` [`HolmStorage`].
    ///
    /// Copies `islands`, `revisions`, and `records` via SQL rather than `sqlite3_backup`, because
    /// SQLite's online backup API deadlocks when invoked on a connection with an open write tx.
    pub fn shadow_clone(&self) -> Result<HolmStorage> {
        let mut dst = Connection::open_in_memory()?;
        initialize_connection(&dst)?;
        let dst_tx = dst.transaction()?;

        {
            let mut src_islands = self.conn().prepare(
                "SELECT island_id, name, head_rev_id, created_at, updated_at, archived_at, sort_order FROM islands",
            )?;
            let mut ins_island = dst_tx.prepare(
                "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            let mut rows = src_islands.query([])?;
            while let Some(row) = rows.next()? {
                ins_island.execute(params![
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, Option<i64>>(5)?,
                    row.get::<_, i64>(6)?,
                ])?;
            }
        }

        {
            let mut src_revs = self.conn().prepare(
                "SELECT rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary,
                        created_at, hlc_ts, device_id, rollback_target_rev_id
                 FROM revisions",
            )?;
            let mut ins_rev = dst_tx.prepare(
                "INSERT INTO revisions
                    (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary,
                     created_at, hlc_ts, device_id, rollback_target_rev_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            let mut rows = src_revs.query([])?;
            while let Some(row) = rows.next()? {
                ins_rev.execute(params![
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                ])?;
            }
        }

        {
            let mut src_recs = self
                .conn()
                .prepare(&format!("SELECT {SYNC_RECORD_COLUMNS} FROM records"))?;
            let mut ins_rec = dst_tx.prepare(
                "INSERT INTO records (
                    island_id, entity, record_id, schema_rev, payload_json, field_hlcs_json,
                    idx_text_1, idx_num_1, idx_ts_1, hlc_ts, created_at, updated_at, deleted_at, deleted_hlc
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            )?;
            let mut rows = src_recs.query([])?;
            while let Some(row) = rows.next()? {
                ins_rec.execute(params![
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<f64>>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, i64>(10)?,
                    row.get::<_, i64>(11)?,
                    row.get::<_, Option<i64>>(12)?,
                    row.get::<_, Option<String>>(13)?,
                ])?;
            }
        }

        dst_tx.commit()?;
        Ok(HolmStorage {
            inner: std::sync::Mutex::new(StorageInner {
                conn: dst,
                clock: self.clock.clone(),
                ulid: MonotonicUlid::default(),
            }),
            attachments_root: None,
        })
    }
}

fn deterministic_op_id(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    ulid_shaped_from_digest(&hasher.finalize())
}

fn max_hlc<'a>(hlcs: impl Iterator<Item = &'a String>) -> Option<String> {
    hlcs.fold(None, |best: Option<&String>, cur| match best {
        Some(b) if compare_hlc(b, cur).is_ge() => Some(b),
        _ => Some(cur),
    })
    .cloned()
}

impl HolmStorage {
    /// Persisted local `device_id` (equals the HLC `node_id`).
    pub fn device_id(&self) -> Result<String> {
        self.node_id()
    }

    /// All unsynced local `oplog` entries across islands ordered by `(hlc_ts, op_id)`.
    pub fn list_unsynced_oplog(&self) -> Result<Vec<OplogEntry>> {
        let inner = self.lock_inner()?;
        let mut stmt = inner.conn.prepare(
            "SELECT op_id, island_id, hlc_ts, op_kind, payload_json, synced_at
             FROM oplog WHERE synced_at IS NULL ORDER BY hlc_ts ASC, op_id ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(OplogEntry {
                    op_id: row.get(0)?,
                    island_id: row.get(1)?,
                    hlc_ts: row.get(2)?,
                    op_kind: row.get(3)?,
                    payload_json: row.get(4)?,
                    synced_at: row.get(5)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Mark `op_ids` as pushed (`synced_at = now_ms`); returns the number of rows changed.
    pub fn mark_oplog_synced(&self, op_ids: &[String], now_ms: i64) -> Result<u64> {
        let mut inner = self.lock_inner()?;
        let tx = inner.conn.transaction()?;
        let mut changed = 0u64;
        {
            let mut stmt = tx.prepare(
                "UPDATE oplog SET synced_at = ?1 WHERE op_id = ?2 AND synced_at IS NULL",
            )?;
            for op_id in op_ids {
                changed += stmt.execute(params![now_ms, op_id])? as u64;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    /// Number of `oplog` entries not yet pushed.
    pub fn pending_push_count(&self) -> Result<u64> {
        let inner = self.lock_inner()?;
        let n: i64 = inner.conn.query_row(
            "SELECT COUNT(*) FROM oplog WHERE synced_at IS NULL",
            [],
            |row| row.get(0),
        )?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    /// Whether at least one local `oplog` entry has already been marked pushed (`synced_at IS NOT NULL`).
    /// Used when switching to a fresh backend after disconnecting, even when `sync_downloaded_blobs` is empty.
    pub fn has_pushed_oplog(&self) -> Result<bool> {
        let inner = self.lock_inner()?;
        let found = inner
            .conn
            .query_row(
                "SELECT 1 FROM oplog WHERE synced_at IS NOT NULL LIMIT 1",
                [],
                |_| Ok(()),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Reset every `oplog.synced_at` to `NULL`; returns the number of rows reset.
    pub fn reset_push_cursor(&self) -> Result<u64> {
        let inner = self.lock_inner()?;
        let n = inner.conn.execute(
            "UPDATE oplog SET synced_at = NULL WHERE synced_at IS NOT NULL",
            [],
        )?;
        Ok(n as u64)
    }

    /// Allocate the next per-device monotonic blob `seq` (gaps are tolerated by receivers).
    pub fn next_push_seq(&self, device_id: &str, now_ms: i64) -> Result<u64> {
        let mut inner = self.lock_inner()?;
        let tx = inner.conn.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO sync_device_state (device_id, last_push_seq, updated_at)
             VALUES (?1, 0, ?2)",
            params![device_id, now_ms],
        )?;
        tx.execute(
            "UPDATE sync_device_state SET last_push_seq = last_push_seq + 1, updated_at = ?2
             WHERE device_id = ?1",
            params![device_id, now_ms],
        )?;
        let seq: i64 = tx.query_row(
            "SELECT last_push_seq FROM sync_device_state WHERE device_id = ?1",
            params![device_id],
            |row| row.get(0),
        )?;
        tx.commit()?;
        Ok(u64::try_from(seq).unwrap_or(0))
    }

    // ---------------------------------------------------------------- downloaded blob ledger

    pub fn list_downloaded_blob_names(&self) -> Result<Vec<String>> {
        let inner = self.lock_inner()?;
        let mut stmt = inner
            .conn
            .prepare("SELECT blob_name FROM sync_downloaded_blobs ORDER BY blob_name ASC")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn mark_blobs_downloaded(&self, blobs: &[DownloadedBlob], now_ms: i64) -> Result<()> {
        let mut inner = self.lock_inner()?;
        let tx = inner.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO sync_downloaded_blobs (blob_name, etag, size_bytes, status, ingested_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(blob_name) DO UPDATE SET
                    etag = excluded.etag, size_bytes = excluded.size_bytes,
                    status = excluded.status, ingested_at = excluded.ingested_at",
            )?;
            for blob in blobs {
                stmt.execute(params![
                    blob.blob_name,
                    blob.etag,
                    blob.size_bytes,
                    blob.status,
                    now_ms
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn clear_downloaded_blobs(&self) -> Result<u64> {
        let inner = self.lock_inner()?;
        Ok(inner
            .conn
            .execute("DELETE FROM sync_downloaded_blobs", [])? as u64)
    }

    // ---------------------------------------------------------------- revision branches

    pub fn list_revision_branches(&self, island_id: &str) -> Result<Vec<RevisionBranch>> {
        let inner = self.lock_inner()?;
        let mut stmt = inner.conn.prepare(&format!(
            "SELECT {BRANCH_COLUMNS} FROM revision_branches
             WHERE island_id = ?1 ORDER BY detected_at ASC, hlc_ts ASC, branch_rev_id ASC"
        ))?;
        let rows = stmt
            .query_map(params![island_id], map_branch)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Manually settle (dismiss) a revision branch.
    pub fn resolve_revision_branch(&self, branch_rev_id: &str) -> Result<()> {
        let inner = self.lock_inner()?;
        let n = inner.conn.execute(
            "UPDATE revision_branches SET status = 'resolved' WHERE branch_rev_id = ?1",
            params![branch_rev_id],
        )?;
        if n == 0 {
            return Err(StorageError::RevisionNotFound(branch_rev_id.to_string()));
        }
        Ok(())
    }

    // ---------------------------------------------------------------- baseline synthesis

    /// Idempotently synthesize a full baseline `oplog` from existing islands / revisions / records
    /// (tombstones included) at their **original HLCs**, reset every `synced_at` to `NULL` and clear
    /// the downloaded-blob ledger so a brand-new empty backend receives the complete history.
    /// Returns the number of `oplog` entries now pending push.
    pub fn synthesize_full_oplog_baseline(&self, _now_ms: i64) -> Result<u64> {
        let mut inner = self.lock_inner()?;
        let local_node = inner.clock.node_id().to_string();
        let tx = inner.conn.transaction()?;

        // 1. Revisions (parents before children via `(hlc_ts, rev_id)`), skipping those already
        //    covered by a local `revision_commit` oplog entry.
        let revisions: Vec<(RevisionRow, String, Option<String>, String)> = {
            let mut stmt = tx.prepare(
                "SELECT r.rev_id, r.island_id, r.parent_rev_id, r.schema_rev, r.ir_json, r.patch_json,
                        r.summary, r.created_at,
                        COALESCE(r.hlc_ts, printf('%016d-0000-legacy', r.created_at)),
                        r.rollback_target_rev_id, i.name
                 FROM revisions r JOIN islands i ON i.island_id = r.island_id
                 ORDER BY 9 ASC, r.rev_id ASC",
            )?;
            let mapped = stmt
                .query_map([], |row| {
                    Ok((
                        RevisionRow {
                            rev_id: row.get(0)?,
                            island_id: row.get(1)?,
                            parent_rev_id: row.get(2)?,
                            schema_rev: row.get(3)?,
                            ir_json: row.get(4)?,
                            patch_json: row.get(5)?,
                            summary: row.get(6)?,
                            created_at: row.get(7)?,
                        },
                        row.get::<_, String>(8)?,
                        row.get::<_, Option<String>>(9)?,
                        row.get::<_, String>(10)?,
                    ))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            mapped
        };
        for (rev, hlc_ts, rollback_target, island_name) in &revisions {
            let covered = tx
                .query_row(
                    "SELECT 1 FROM oplog WHERE op_kind = 'revision_commit'
                       AND json_extract(payload_json, '$.rev_id') = ?1 LIMIT 1",
                    params![rev.rev_id],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if covered {
                continue;
            }
            let mut payload = json!({
                "rev_id": rev.rev_id,
                "parent_rev_id": rev.parent_rev_id,
                "schema_rev": rev.schema_rev,
                "name": island_name,
                "summary": rev.summary,
                "ir_json": rev.ir_json,
                "patch_json": rev.patch_json,
                "created_at": rev.created_at,
            });
            if let Some(target) = rollback_target {
                payload["rollback_target_rev_id"] = json!(target);
            }
            tx.execute(
                "INSERT OR IGNORE INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                params![
                    deterministic_op_id(&["holm:baseline-rev:v1", &rev.rev_id]),
                    rev.island_id,
                    hlc_ts,
                    op_kind::REVISION_COMMIT,
                    serde_json::to_string(&payload)?
                ],
            )?;
        }

        // 2. Records with data that did not originate on this device (pulled or merged).
        let records: Vec<(SyncRecordRaw, Option<String>)> = {
            let mut stmt = tx.prepare(&format!(
                "SELECT {SYNC_RECORD_COLUMNS} FROM records
                 ORDER BY island_id ASC, entity ASC, record_id ASC"
            ))?;
            let mapped = stmt
                .query_map([], map_sync_record)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            mapped
        };
        for (raw, deleted_hlc) in records {
            let rec = finish_sync_record(raw, deleted_hlc)?;
            let foreign = |hlc: &String| {
                HlcClock::parse(hlc)
                    .map(|(_, _, node)| node != local_node)
                    .unwrap_or(true)
            };
            let has_foreign = rec.field_hlcs.values().any(foreign)
                || rec.deleted_hlc.as_ref().is_some_and(foreign)
                || (rec.field_hlcs.is_empty() && foreign(&rec.hlc_ts));
            if !has_foreign {
                continue;
            }

            if !rec.payload.is_empty() || rec.deleted_at.is_none() {
                let upsert_hlc = max_hlc(rec.field_hlcs.values()).unwrap_or(rec.hlc_ts.clone());
                let payload = json!({
                    "entity": rec.entity,
                    "record_id": rec.record_id,
                    "schema_rev": rec.schema_rev,
                    "changed_fields": rec.payload,
                    "field_hlcs": rec.field_hlcs,
                    "hlc_ts": upsert_hlc,
                    "created_at": rec.created_at,
                    "updated_at": rec.updated_at,
                    "is_create": true,
                });
                tx.execute(
                    "INSERT OR IGNORE INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                    params![
                        deterministic_op_id(&[
                            "holm:baseline-upsert:v1",
                            &rec.island_id,
                            &rec.entity,
                            &rec.record_id,
                            &upsert_hlc
                        ]),
                        rec.island_id,
                        upsert_hlc,
                        op_kind::RECORD_UPSERT,
                        serde_json::to_string(&payload)?
                    ],
                )?;
            }
            if let Some(deleted_at) = rec.deleted_at {
                let del_hlc = rec.deleted_hlc.clone().unwrap_or(rec.hlc_ts.clone());
                let payload = json!({
                    "entity": rec.entity,
                    "record_id": rec.record_id,
                    "deleted_at": deleted_at,
                    "hlc_ts": del_hlc,
                });
                tx.execute(
                    "INSERT OR IGNORE INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                    params![
                        deterministic_op_id(&[
                            "holm:baseline-delete:v1",
                            &rec.island_id,
                            &rec.entity,
                            &rec.record_id,
                            &del_hlc
                        ]),
                        rec.island_id,
                        del_hlc,
                        op_kind::RECORD_DELETE,
                        serde_json::to_string(&payload)?
                    ],
                )?;
            }
        }

        // 3. Reset cursor + ledger.
        tx.execute("UPDATE oplog SET synced_at = NULL", [])?;
        tx.execute("DELETE FROM sync_downloaded_blobs", [])?;
        let pending: i64 = tx.query_row(
            "SELECT COUNT(*) FROM oplog WHERE synced_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(u64::try_from(pending).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_clone_sees_uncommitted_writes_in_sync_transaction() {
        let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_test")).unwrap();
        storage
            .create_island("isl", "Island", "{}", "init", 100)
            .unwrap();
        storage
            .sync_transaction::<(), StorageError, _>(|tx| {
                let mut payload = BTreeMap::new();
                payload.insert(
                    "title".to_string(),
                    Value::String("uncommitted".to_string()),
                );
                let mut hlcs = BTreeMap::new();
                hlcs.insert(
                    "title".to_string(),
                    "0000000000000200-0000-dev_test".to_string(),
                );
                tx.put_record(&SyncRecord {
                    island_id: "isl".to_string(),
                    entity: "item".to_string(),
                    record_id: "r1".to_string(),
                    schema_rev: 1,
                    payload,
                    field_hlcs: hlcs,
                    idx_text_1: None,
                    idx_num_1: None,
                    idx_ts_1: None,
                    hlc_ts: "0000000000000200-0000-dev_test".to_string(),
                    created_at: 200,
                    updated_at: 200,
                    deleted_at: None,
                    deleted_hlc: None,
                })?;
                let shadow = tx.shadow_clone()?;
                let rec = shadow.get_record("isl", "item", "r1")?;
                assert!(rec.is_some(), "shadow_clone must see uncommitted writes");
                assert_eq!(
                    rec.unwrap().payload.get("title").and_then(|v| v.as_str()),
                    Some("uncommitted")
                );
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn has_pushed_oplog_tracks_synced_rows_and_resets_on_baseline() {
        let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_local")).unwrap();
        storage
            .create_island("isl", "Island", "{}", "init", 100)
            .unwrap();
        assert!(!storage.has_pushed_oplog().unwrap());

        let unsynced = storage.list_unsynced_oplog().unwrap();
        assert!(!unsynced.is_empty());
        let ids: Vec<String> = unsynced.into_iter().map(|e| e.op_id).collect();
        storage.mark_oplog_synced(&ids, 200).unwrap();
        assert!(storage.has_pushed_oplog().unwrap());
        assert!(storage.list_unsynced_oplog().unwrap().is_empty());
        assert!(storage.list_downloaded_blob_names().unwrap().is_empty());

        let pending_first = storage.synthesize_full_oplog_baseline(300).unwrap();
        let pending_second = storage.synthesize_full_oplog_baseline(400).unwrap();
        assert_eq!(pending_first, pending_second);
        assert!(!storage.has_pushed_oplog().unwrap());
        assert!(!storage.list_unsynced_oplog().unwrap().is_empty());
    }
}
