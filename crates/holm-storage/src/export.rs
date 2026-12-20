use rusqlite::{params, OptionalExtension};

use crate::error::{Result, StorageError};
use crate::records::{read_raw_record_row, RawRecordRow};
use crate::revisions::{map_island_row, map_revision_row};
use crate::types::IslandExport;
use crate::HolmStorage;

const EXPORT_VERSION: u32 = 1;

impl HolmStorage {
    /// Export an island's metadata, full revision history, and all active (non-deleted) records
    /// including any hidden/unknown fields in a consistent read transaction.
    pub fn export_island(&self, island_id: &str) -> Result<IslandExport> {
        let mut inner = self.lock_inner()?;
        let tx = inner.conn.transaction()?;

        let island = tx
            .query_row(
                "SELECT island_id, name, head_rev_id, created_at, updated_at, archived_at
                 FROM islands
                 WHERE island_id = ?1",
                params![island_id],
                map_island_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::IslandNotFound(island_id.to_string()))?;

        let revisions = {
            let mut stmt = tx.prepare(
                "SELECT rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at
                 FROM revisions
                 WHERE island_id = ?1
                 ORDER BY created_at ASC, rev_id ASC",
            )?;
            let mapped = stmt.query_map(params![island_id], map_revision_row)?;
            mapped.collect::<std::result::Result<Vec<_>, _>>()?
        };

        let raw_records = {
            let mut stmt = tx.prepare(
                "SELECT island_id, entity, record_id, schema_rev,
                        payload_json, field_hlcs_json,
                        idx_text_1, idx_num_1, idx_ts_1,
                        hlc_ts, created_at, updated_at, deleted_at
                 FROM records
                 WHERE island_id = ?1 AND deleted_at IS NULL
                 ORDER BY entity ASC, created_at ASC, record_id ASC",
            )?;
            let mapped = stmt.query_map(params![island_id], read_raw_record_row)?;
            mapped.collect::<std::result::Result<Vec<_>, _>>()?
        };

        tx.commit()?;

        let records = raw_records
            .into_iter()
            .map(RawRecordRow::into_stored)
            .collect::<Result<Vec<_>>>()?;

        Ok(IslandExport {
            export_version: EXPORT_VERSION,
            island,
            revisions,
            records,
        })
    }

    /// Day-1 JSON escape hatch: serialize `export_island` to pretty-printed deterministic JSON.
    pub fn export_island_json(&self, island_id: &str) -> Result<String> {
        let export = self.export_island(island_id)?;
        Ok(serde_json::to_string_pretty(&export)?)
    }
}
