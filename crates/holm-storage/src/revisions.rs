use rusqlite::{params, OptionalExtension, Row, Transaction};
use serde_json::{json, Value};

use crate::error::{Result, StorageError};
use crate::types::{op_kind, IslandRow, RevisionRow};
use crate::HolmStorage;

impl HolmStorage {
    /// Create a new island with its initial immutable revision (`schema_rev = 1`) and record an `oplog` entry.
    pub fn create_island(
        &self,
        island_id: &str,
        name: &str,
        ir_json: &str,
        summary: &str,
        now_ms: i64,
    ) -> Result<RevisionRow> {
        if island_id.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "island_id must not be empty".to_string(),
            ));
        }
        if name.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "name must not be empty".to_string(),
            ));
        }
        let _: Value = serde_json::from_str(ir_json)?;

        let mut inner = self.lock_inner()?;
        let rev_id = inner.ulid.next_for_ms(now_ms);
        let op_id = inner.ulid.next_for_ms(now_ms);
        let hlc_ts = inner.clock.tick(now_ms);
        let device_id = inner.clock.node_id().to_string();

        let tx = inner.conn.transaction()?;

        let exists: bool = tx
            .query_row(
                "SELECT 1 FROM islands WHERE island_id = ?1",
                params![island_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if exists {
            return Err(StorageError::IslandAlreadyExists(island_id.to_string()));
        }

        let schema_rev: i64 = 1;
        let next_sort_order: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM islands",
            [],
            |row| row.get(0),
        )?;
        tx.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)",
            params![island_id, name, rev_id, now_ms, now_ms, next_sort_order],
        )?;

        tx.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at, hlc_ts, device_id)
             VALUES (?1, ?2, NULL, ?3, ?4, NULL, ?5, ?6, ?7, ?8)",
            params![
                rev_id, island_id, schema_rev, ir_json, summary, now_ms, hlc_ts, device_id
            ],
        )?;

        let oplog_payload = json!({
            "rev_id": rev_id,
            "parent_rev_id": Value::Null,
            "schema_rev": schema_rev,
            "name": name,
            "summary": summary,
            "ir_json": ir_json,
            "patch_json": Value::Null,
            "created_at": now_ms,
        });
        insert_revision_oplog(&tx, &op_id, island_id, &hlc_ts, &oplog_payload)?;

        tx.commit()?;

        Ok(RevisionRow {
            rev_id,
            island_id: island_id.to_string(),
            parent_rev_id: None,
            schema_rev,
            ir_json: ir_json.to_string(),
            patch_json: None,
            summary: summary.to_string(),
            created_at: now_ms,
        })
    }

    /// Append a new immutable revision to an existing island, advancing `head_rev_id` and recording `oplog`.
    /// When `bump_schema_rev` is true, `schema_rev` strictly increments above the highest historical `schema_rev`
    /// for this island; otherwise it inherits the current head's `schema_rev`.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_revision(
        &self,
        island_id: &str,
        name_opt: Option<&str>,
        ir_json: &str,
        patch_json_opt: Option<&str>,
        summary: &str,
        bump_schema_rev: bool,
        now_ms: i64,
    ) -> Result<RevisionRow> {
        let _: Value = serde_json::from_str(ir_json)?;
        if let Some(patch_json) = patch_json_opt {
            let _: Value = serde_json::from_str(patch_json)?;
        }

        let mut inner = self.lock_inner()?;
        let rev_id = inner.ulid.next_for_ms(now_ms);
        let op_id = inner.ulid.next_for_ms(now_ms);
        let hlc_ts = inner.clock.tick(now_ms);
        let device_id = inner.clock.node_id().to_string();

        let tx = inner.conn.transaction()?;

        let (current_name, current_head_rev_id): (String, String) = tx
            .query_row(
                "SELECT name, head_rev_id FROM islands WHERE island_id = ?1",
                params![island_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::IslandNotFound(island_id.to_string()))?;

        let head_schema_rev: i64 = tx
            .query_row(
                "SELECT schema_rev FROM revisions WHERE rev_id = ?1",
                params![current_head_rev_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::RevisionNotFound(current_head_rev_id.clone()))?;

        let max_schema_rev: i64 = tx.query_row(
            "SELECT COALESCE(MAX(schema_rev), 0) FROM revisions WHERE island_id = ?1",
            params![island_id],
            |row| row.get(0),
        )?;

        let new_schema_rev = if bump_schema_rev {
            max_schema_rev + 1
        } else {
            head_schema_rev
        };
        let new_name = name_opt
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(current_name.as_str());

        tx.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at, hlc_ts, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                rev_id,
                island_id,
                current_head_rev_id,
                new_schema_rev,
                ir_json,
                patch_json_opt,
                summary,
                now_ms,
                hlc_ts,
                device_id,
            ],
        )?;

        tx.execute(
            "UPDATE islands SET head_rev_id = ?1, name = ?2, updated_at = ?3 WHERE island_id = ?4",
            params![rev_id, new_name, now_ms, island_id],
        )?;

        let oplog_payload = json!({
            "rev_id": rev_id,
            "parent_rev_id": current_head_rev_id,
            "schema_rev": new_schema_rev,
            "name": new_name,
            "summary": summary,
            "ir_json": ir_json,
            "patch_json": patch_json_opt,
            "created_at": now_ms,
        });
        insert_revision_oplog(&tx, &op_id, island_id, &hlc_ts, &oplog_payload)?;

        tx.commit()?;

        Ok(RevisionRow {
            rev_id,
            island_id: island_id.to_string(),
            parent_rev_id: Some(current_head_rev_id),
            schema_rev: new_schema_rev,
            ir_json: ir_json.to_string(),
            patch_json: patch_json_opt.map(ToString::to_string),
            summary: summary.to_string(),
            created_at: now_ms,
        })
    }

    /// Lossless Time Machine rollback: appends a brand-new Head Revision with a new ULID and a strictly
    /// monotonic `schema_rev` using the target revision's `ir_json`. Zero rows in `records` are deleted
    /// or mutated, preserving all newer records and hidden/unknown fields intact.
    pub fn append_rollback_revision(
        &self,
        island_id: &str,
        target_rev_id: &str,
        now_ms: i64,
    ) -> Result<RevisionRow> {
        let mut inner = self.lock_inner()?;
        let rev_id = inner.ulid.next_for_ms(now_ms);
        let op_id = inner.ulid.next_for_ms(now_ms);
        let hlc_ts = inner.clock.tick(now_ms);
        let device_id = inner.clock.node_id().to_string();

        let tx = inner.conn.transaction()?;

        let (current_name, current_head_rev_id): (String, String) = tx
            .query_row(
                "SELECT name, head_rev_id FROM islands WHERE island_id = ?1",
                params![island_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StorageError::IslandNotFound(island_id.to_string()))?;

        let target = tx
            .query_row(
                "SELECT rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at
                 FROM revisions
                 WHERE rev_id = ?1 AND island_id = ?2",
                params![target_rev_id, island_id],
                map_revision_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::RevisionNotFound(target_rev_id.to_string()))?;

        let max_schema_rev: i64 = tx.query_row(
            "SELECT COALESCE(MAX(schema_rev), 0) FROM revisions WHERE island_id = ?1",
            params![island_id],
            |row| row.get(0),
        )?;
        let new_schema_rev = max_schema_rev + 1;
        let summary = format!("Rollback to {} ({})", target.rev_id, target.summary);

        tx.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at, hlc_ts, device_id, rollback_target_rev_id)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8, ?9, ?10)",
            params![
                rev_id,
                island_id,
                current_head_rev_id,
                new_schema_rev,
                target.ir_json,
                summary,
                now_ms,
                hlc_ts,
                device_id,
                target.rev_id,
            ],
        )?;

        // A Time Machine switch onto a retained fork branch settles that branch.
        tx.execute(
            "UPDATE revision_branches SET status = 'resolved'
             WHERE island_id = ?1 AND status = 'active_fork' AND branch_rev_id = ?2",
            params![island_id, target.rev_id],
        )?;

        tx.execute(
            "UPDATE islands SET head_rev_id = ?1, updated_at = ?2 WHERE island_id = ?3",
            params![rev_id, now_ms, island_id],
        )?;

        let oplog_payload = json!({
            "rev_id": rev_id,
            "parent_rev_id": current_head_rev_id,
            "rollback_target_rev_id": target.rev_id,
            "schema_rev": new_schema_rev,
            "name": current_name,
            "summary": summary,
            "ir_json": target.ir_json,
            "patch_json": Value::Null,
            "created_at": now_ms,
        });
        insert_revision_oplog(&tx, &op_id, island_id, &hlc_ts, &oplog_payload)?;

        tx.commit()?;

        Ok(RevisionRow {
            rev_id,
            island_id: island_id.to_string(),
            parent_rev_id: Some(current_head_rev_id),
            schema_rev: new_schema_rev,
            ir_json: target.ir_json,
            patch_json: None,
            summary,
            created_at: now_ms,
        })
    }

    /// List all active (non-archived) islands ordered by `sort_order ASC, created_at ASC, island_id ASC`.
    pub fn list_islands(&self) -> Result<Vec<IslandRow>> {
        let inner = self.lock_inner()?;
        let mut stmt = inner.conn.prepare(
            "SELECT island_id, name, head_rev_id, created_at, updated_at, archived_at
             FROM islands
             WHERE archived_at IS NULL
             ORDER BY sort_order ASC, created_at ASC, island_id ASC",
        )?;
        let rows = stmt
            .query_map([], map_island_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Atomically persist a user-defined island order into `islands.sort_order`.
    ///
    /// Unknown or archived IDs are ignored safely. Any existing islands omitted from
    /// `ordered_island_ids` keep their relative current order after the explicitly listed ones.
    pub fn reorder_islands(&self, ordered_island_ids: &[String]) -> Result<()> {
        let mut inner = self.lock_inner()?;
        let tx = inner.conn.transaction()?;

        let current_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT island_id FROM islands ORDER BY sort_order ASC, created_at ASC, island_id ASC",
            )?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            rows
        };

        let existing: std::collections::HashSet<&str> =
            current_ids.iter().map(String::as_str).collect();
        let mut seen = std::collections::HashSet::new();
        let mut final_order = Vec::with_capacity(current_ids.len());

        for id in ordered_island_ids {
            if existing.contains(id.as_str()) && seen.insert(id.as_str()) {
                final_order.push(id.as_str());
            }
        }
        for id in &current_ids {
            if seen.insert(id.as_str()) {
                final_order.push(id.as_str());
            }
        }

        for (idx, island_id) in final_order.iter().enumerate() {
            tx.execute(
                "UPDATE islands SET sort_order = ?1 WHERE island_id = ?2",
                params![idx as i64, island_id],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    /// Count active (`deleted_at IS NULL`) records per `island_id`.
    pub fn count_active_records_by_island(
        &self,
    ) -> Result<std::collections::BTreeMap<String, u64>> {
        let inner = self.lock_inner()?;
        let mut stmt = inner.conn.prepare(
            "SELECT island_id, COUNT(*)
             FROM records
             WHERE deleted_at IS NULL
             GROUP BY island_id",
        )?;
        let mut counts = std::collections::BTreeMap::new();
        let rows = stmt.query_map([], |row| {
            let island_id: String = row.get(0)?;
            let count: i64 = row.get(1)?;
            Ok((island_id, u64::try_from(count).unwrap_or(0)))
        })?;
        for pair in rows {
            let (island_id, count) = pair?;
            counts.insert(island_id, count);
        }
        Ok(counts)
    }

    /// Get metadata for a single island by `island_id`.
    pub fn get_island(&self, island_id: &str) -> Result<Option<IslandRow>> {
        let inner = self.lock_inner()?;
        let row = inner
            .conn
            .query_row(
                "SELECT island_id, name, head_rev_id, created_at, updated_at, archived_at
                 FROM islands
                 WHERE island_id = ?1",
                params![island_id],
                map_island_row,
            )
            .optional()?;
        Ok(row)
    }

    /// Soft-archive an island by setting `archived_at`.
    pub fn archive_island(&self, island_id: &str, now_ms: i64) -> Result<()> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "UPDATE islands SET archived_at = ?1, updated_at = ?1 WHERE island_id = ?2 AND archived_at IS NULL",
            params![now_ms, island_id],
        )?;
        if affected == 0 {
            return Err(StorageError::IslandNotFound(island_id.to_string()));
        }
        Ok(())
    }

    /// Permanently delete an island and all of its dependent rows (`revision_branches`, `revisions`,
    /// `records`, `sync_pending_ops`, `attachment_refs`, unreferenced `media_attachments`, `islands`)
    /// inside a single atomic transaction, append an `island_delete` tombstone entry to `oplog`,
    /// and unlink any orphaned local media files strictly after commit when this storage has a
    /// sibling `attachments/` directory.
    pub fn delete_island(&self, island_id: &str, now_ms: i64) -> Result<()> {
        let outcome = self.delete_island_with_orphans(island_id, now_ms)?;
        if !outcome.orphan_paths.is_empty() {
            if let Some(root) = self.attachments_root() {
                if root.exists() && root.join("attachments").exists() {
                    let _ = crate::attachments_v5::unlink_safe_paths(root, &outcome.orphan_paths);
                }
            }
        }
        Ok(())
    }

    /// Permanently delete an island inside a single atomic transaction and unlink orphaned local
    /// media files strictly post-commit under the caller-provided `attachments_root` (the base
    /// directory containing the `attachments/` folder, matching `rel_path` values).
    pub fn delete_island_with_attachments(
        &self,
        attachments_root: &std::path::Path,
        island_id: &str,
        now_ms: i64,
    ) -> Result<Vec<String>> {
        let outcome = self.delete_island_with_orphans(island_id, now_ms)?;
        if outcome.orphan_paths.is_empty()
            || !attachments_root.exists()
            || !attachments_root.join("attachments").exists()
        {
            return Ok(Vec::new());
        }
        Ok(crate::attachments_v5::unlink_safe_paths(
            attachments_root,
            &outcome.orphan_paths,
        ))
    }

    /// Permanently delete an island inside a single atomic transaction and return any local media
    /// attachment paths that became unreferenced. Callers MUST unlink `orphan_paths` only **after**
    /// this call returns `Ok` (i.e. after transaction commit).
    pub fn delete_island_with_orphans(
        &self,
        island_id: &str,
        now_ms: i64,
    ) -> Result<crate::attachments_v5::DeleteIslandOutcome> {
        if island_id.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "island_id must not be empty".to_string(),
            ));
        }

        let mut inner = self.lock_inner()?;
        let op_id = inner.ulid.next_for_ms(now_ms);
        let hlc_ts = inner.clock.tick(now_ms);
        let tx = inner.conn.transaction()?;

        let exists: bool = tx
            .query_row(
                "SELECT 1 FROM islands WHERE island_id = ?1",
                params![island_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !exists {
            return Err(StorageError::IslandNotFound(island_id.to_string()));
        }

        let ir_att_candidates =
            crate::attachments_v5::collect_island_ir_attachment_ids_conn(&tx, island_id)?;
        // Delete in FK-safe order (revision_branches -> revisions -> records -> sync_pending_ops -> attachment_refs/media -> islands).
        // Also match any branch referencing a revision belonging to this island for defensive safety.
        tx.execute(
            "DELETE FROM revision_branches
             WHERE island_id = ?1
                OR branch_rev_id IN (SELECT rev_id FROM revisions WHERE island_id = ?1)",
            params![island_id],
        )?;
        tx.execute(
            "DELETE FROM revisions WHERE island_id = ?1",
            params![island_id],
        )?;
        tx.execute(
            "DELETE FROM records WHERE island_id = ?1",
            params![island_id],
        )?;
        tx.execute(
            "DELETE FROM sync_pending_ops WHERE island_id = ?1",
            params![island_id],
        )?;
        tx.execute(
            "DELETE FROM cross_island_grants WHERE source_island_id = ?1 OR target_island_id = ?1",
            params![island_id],
        )?;
        tx.execute(
            "DELETE FROM reminder_fire_log WHERE island_id = ?1",
            params![island_id],
        )?;
        tx.execute(
            "DELETE FROM island_reminder_prefs WHERE scope_id = ?1",
            params![island_id],
        )?;
        tx.execute(
            "DELETE FROM mcp_island_permissions WHERE island_id = ?1",
            params![island_id],
        )?;
        tx.execute(
            "DELETE FROM mcp_audit_log WHERE island_id = ?1",
            params![island_id],
        )?;
        crate::local_v7::cascade_delete_island_agent_rows_conn(&tx, island_id)?;
        crate::local_v8::cascade_delete_island_v8_rows_conn(&tx, island_id)?;
        let orphan_paths = crate::attachments_v5::collect_and_delete_island_attachments_conn(
            &tx,
            island_id,
            &ir_att_candidates,
        )?;
        tx.execute(
            "DELETE FROM islands WHERE island_id = ?1",
            params![island_id],
        )?;

        let oplog_payload = json!({
            "island_id": island_id,
            "deleted_at": now_ms,
            "hlc_ts": hlc_ts,
        });
        let payload_json = serde_json::to_string(&oplog_payload)?;
        tx.execute(
            "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                op_id,
                island_id,
                hlc_ts,
                op_kind::ISLAND_DELETE,
                payload_json
            ],
        )?;

        tx.commit()?;
        Ok(crate::attachments_v5::DeleteIslandOutcome {
            deleted: true,
            orphan_paths,
        })
    }

    /// Fetch the current head revision of an island.
    pub fn get_head_revision(&self, island_id: &str) -> Result<RevisionRow> {
        let inner = self.lock_inner()?;
        let head_rev_id: String = inner
            .conn
            .query_row(
                "SELECT head_rev_id FROM islands WHERE island_id = ?1",
                params![island_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| StorageError::IslandNotFound(island_id.to_string()))?;

        inner
            .conn
            .query_row(
                "SELECT rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at
                 FROM revisions
                 WHERE rev_id = ?1",
                params![head_rev_id],
                map_revision_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::RevisionNotFound(head_rev_id))
    }

    /// List all revisions of an island ordered newest first (`created_at DESC, rev_id DESC`).
    pub fn list_revisions(&self, island_id: &str) -> Result<Vec<RevisionRow>> {
        let inner = self.lock_inner()?;
        let mut stmt = inner.conn.prepare(
            "SELECT rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at
             FROM revisions
             WHERE island_id = ?1
             ORDER BY created_at DESC, rev_id DESC",
        )?;
        let rows = stmt
            .query_map(params![island_id], map_revision_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Fetch a single revision by its ULID `rev_id`.
    pub fn get_revision(&self, rev_id: &str) -> Result<Option<RevisionRow>> {
        let inner = self.lock_inner()?;
        let row = inner
            .conn
            .query_row(
                "SELECT rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at
                 FROM revisions
                 WHERE rev_id = ?1",
                params![rev_id],
                map_revision_row,
            )
            .optional()?;
        Ok(row)
    }
}

fn insert_revision_oplog(
    tx: &Transaction<'_>,
    op_id: &str,
    island_id: &str,
    hlc_ts: &str,
    payload: &Value,
) -> Result<()> {
    let payload_json = serde_json::to_string(payload)?;
    tx.execute(
        "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
         VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
        params![
            op_id,
            island_id,
            hlc_ts,
            op_kind::REVISION_COMMIT,
            payload_json
        ],
    )?;
    Ok(())
}

pub(crate) fn map_island_row(row: &Row<'_>) -> rusqlite::Result<IslandRow> {
    Ok(IslandRow {
        island_id: row.get(0)?,
        name: row.get(1)?,
        head_rev_id: row.get(2)?,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
        archived_at: row.get(5)?,
    })
}

pub(crate) fn map_revision_row(row: &Row<'_>) -> rusqlite::Result<RevisionRow> {
    Ok(RevisionRow {
        rev_id: row.get(0)?,
        island_id: row.get(1)?,
        parent_rev_id: row.get(2)?,
        schema_rev: row.get(3)?,
        ir_json: row.get(4)?,
        patch_json: row.get(5)?,
        summary: row.get(6)?,
        created_at: row.get(7)?,
    })
}
