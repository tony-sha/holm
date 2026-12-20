use std::collections::BTreeMap;

use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, OptionalExtension, Row};
use serde_json::{json, Value};

use crate::error::{Result, StorageError};
use crate::types::{op_kind, IndexSlotBinding, OplogEntry, RecordFilter, StoredRecord};
use crate::HolmStorage;

impl HolmStorage {
    /// Insert a new business record with ULID `record_id`, monotonic row & field HLCs,
    /// fixed index slot projection, and an atomic `oplog` entry in the same transaction.
    pub fn insert_record(
        &self,
        island_id: &str,
        entity: &str,
        schema_rev: i64,
        payload_map: BTreeMap<String, Value>,
        binding: &IndexSlotBinding,
        now_ms: i64,
    ) -> Result<StoredRecord> {
        if island_id.trim().is_empty() || entity.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "island_id and entity must not be empty".to_string(),
            ));
        }

        let mut inner = self.lock_inner()?;
        let record_id = inner.ulid.next_for_ms(now_ms);
        let op_id = inner.ulid.next_for_ms(now_ms);
        let hlc_ts = inner.clock.tick(now_ms);

        let mut field_hlcs = BTreeMap::new();
        for key in payload_map.keys() {
            field_hlcs.insert(key.clone(), hlc_ts.clone());
        }

        let (idx_text_1, idx_num_1, idx_ts_1) = binding.extract(&payload_map);
        let payload_json = serde_json::to_string(&payload_map)?;
        let field_hlcs_json = serde_json::to_string(&field_hlcs)?;

        let oplog_payload = serde_json::to_string(&json!({
            "entity": entity,
            "record_id": record_id,
            "schema_rev": schema_rev,
            "changed_fields": payload_map,
            "field_hlcs": field_hlcs,
            "hlc_ts": hlc_ts,
            "created_at": now_ms,
            "updated_at": now_ms,
            "is_create": true,
        }))?;

        let tx = inner.conn.transaction()?;
        tx.execute(
            "INSERT INTO records (
                island_id, entity, record_id, schema_rev,
                payload_json, field_hlcs_json,
                idx_text_1, idx_num_1, idx_ts_1,
                hlc_ts, created_at, updated_at, deleted_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL)",
            params![
                island_id,
                entity,
                record_id,
                schema_rev,
                payload_json,
                field_hlcs_json,
                idx_text_1,
                idx_num_1,
                idx_ts_1,
                hlc_ts,
                now_ms,
                now_ms,
            ],
        )?;

        tx.execute(
            "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                op_id,
                island_id,
                hlc_ts,
                op_kind::RECORD_UPSERT,
                oplog_payload,
            ],
        )?;

        tx.commit()?;

        Ok(StoredRecord {
            island_id: island_id.to_string(),
            entity: entity.to_string(),
            record_id,
            schema_rev,
            payload: payload_map,
            field_hlcs,
            idx_text_1,
            idx_num_1,
            idx_ts_1,
            hlc_ts,
            created_at: now_ms,
            updated_at: now_ms,
            deleted_at: None,
        })
    }

    /// Partially update an existing active record:
    /// - Merges only keys supplied in `partial_payload_map` into the existing `payload_json`.
    /// - Preserves any unknown/hidden fields already present in `payload_json` and their `field_hlcs`.
    /// - Advances row-level `hlc_ts` and refreshes `field_hlcs_json` ONLY for fields whose values changed.
    /// - Re-extracts fixed index slots from the merged payload and appends an `oplog` entry in the same tx.
    #[allow(clippy::too_many_arguments)]
    pub fn update_record(
        &self,
        island_id: &str,
        entity: &str,
        record_id: &str,
        schema_rev: i64,
        partial_payload_map: BTreeMap<String, Value>,
        binding: &IndexSlotBinding,
        now_ms: i64,
    ) -> Result<StoredRecord> {
        let mut inner = self.lock_inner()?;
        let op_id = inner.ulid.next_for_ms(now_ms);
        let hlc_ts = inner.clock.tick(now_ms);

        let tx = inner.conn.transaction()?;

        let existing = tx
            .query_row(
                "SELECT island_id, entity, record_id, schema_rev,
                        payload_json, field_hlcs_json,
                        idx_text_1, idx_num_1, idx_ts_1,
                        hlc_ts, created_at, updated_at, deleted_at
                 FROM records
                 WHERE island_id = ?1 AND entity = ?2 AND record_id = ?3 AND deleted_at IS NULL",
                params![island_id, entity, record_id],
                read_raw_record_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::RecordNotFound {
                island_id: island_id.to_string(),
                entity: entity.to_string(),
                record_id: record_id.to_string(),
            })?;

        let mut merged_payload = existing.payload()?;
        let mut field_hlcs = existing.field_hlcs()?;
        let mut changed_fields = BTreeMap::new();
        let mut changed_field_hlcs = BTreeMap::new();

        for (key, new_val) in partial_payload_map {
            let changed = merged_payload.get(&key) != Some(&new_val);
            merged_payload.insert(key.clone(), new_val.clone());
            if changed {
                field_hlcs.insert(key.clone(), hlc_ts.clone());
                changed_fields.insert(key.clone(), new_val);
                changed_field_hlcs.insert(key, hlc_ts.clone());
            }
        }

        let (idx_text_1, idx_num_1, idx_ts_1) = binding.extract(&merged_payload);
        let payload_json = serde_json::to_string(&merged_payload)?;
        let field_hlcs_json = serde_json::to_string(&field_hlcs)?;

        tx.execute(
            "UPDATE records
             SET schema_rev = ?1,
                 payload_json = ?2,
                 field_hlcs_json = ?3,
                 idx_text_1 = ?4,
                 idx_num_1 = ?5,
                 idx_ts_1 = ?6,
                 hlc_ts = ?7,
                 updated_at = ?8
             WHERE island_id = ?9 AND entity = ?10 AND record_id = ?11 AND deleted_at IS NULL",
            params![
                schema_rev,
                payload_json,
                field_hlcs_json,
                idx_text_1,
                idx_num_1,
                idx_ts_1,
                hlc_ts,
                now_ms,
                island_id,
                entity,
                record_id,
            ],
        )?;

        let oplog_payload = serde_json::to_string(&json!({
            "entity": entity,
            "record_id": record_id,
            "schema_rev": schema_rev,
            "changed_fields": changed_fields,
            "field_hlcs": changed_field_hlcs,
            "hlc_ts": hlc_ts,
            "created_at": existing.created_at,
            "updated_at": now_ms,
            "is_create": false,
        }))?;

        tx.execute(
            "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                op_id,
                island_id,
                hlc_ts,
                op_kind::RECORD_UPSERT,
                oplog_payload,
            ],
        )?;

        tx.commit()?;

        Ok(StoredRecord {
            island_id: existing.island_id,
            entity: existing.entity,
            record_id: existing.record_id,
            schema_rev,
            payload: merged_payload,
            field_hlcs,
            idx_text_1,
            idx_num_1,
            idx_ts_1,
            hlc_ts,
            created_at: existing.created_at,
            updated_at: now_ms,
            deleted_at: None,
        })
    }

    /// Soft-delete a record by writing a `deleted_at` tombstone and recording a `record_delete` oplog entry.
    pub fn soft_delete_record(
        &self,
        island_id: &str,
        entity: &str,
        record_id: &str,
        now_ms: i64,
    ) -> Result<()> {
        let mut inner = self.lock_inner()?;
        let op_id = inner.ulid.next_for_ms(now_ms);
        let hlc_ts = inner.clock.tick(now_ms);

        let tx = inner.conn.transaction()?;
        let affected = tx.execute(
            "UPDATE records
             SET deleted_at = ?1, updated_at = ?1, hlc_ts = ?2, deleted_hlc = ?2
             WHERE island_id = ?3 AND entity = ?4 AND record_id = ?5 AND deleted_at IS NULL",
            params![now_ms, hlc_ts, island_id, entity, record_id],
        )?;
        if affected == 0 {
            return Err(StorageError::RecordNotFound {
                island_id: island_id.to_string(),
                entity: entity.to_string(),
                record_id: record_id.to_string(),
            });
        }

        let oplog_payload = serde_json::to_string(&json!({
            "entity": entity,
            "record_id": record_id,
            "deleted_at": now_ms,
            "hlc_ts": hlc_ts,
        }))?;
        tx.execute(
            "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                op_id,
                island_id,
                hlc_ts,
                op_kind::RECORD_DELETE,
                oplog_payload,
            ],
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Fetch a single active (non-deleted) record by `(island_id, entity, record_id)`.
    pub fn get_record(
        &self,
        island_id: &str,
        entity: &str,
        record_id: &str,
    ) -> Result<Option<StoredRecord>> {
        let inner = self.lock_inner()?;
        let raw = inner
            .conn
            .query_row(
                "SELECT island_id, entity, record_id, schema_rev,
                        payload_json, field_hlcs_json,
                        idx_text_1, idx_num_1, idx_ts_1,
                        hlc_ts, created_at, updated_at, deleted_at
                 FROM records
                 WHERE island_id = ?1 AND entity = ?2 AND record_id = ?3 AND deleted_at IS NULL",
                params![island_id, entity, record_id],
                read_raw_record_row,
            )
            .optional()?;
        raw.map(RawRecordRow::into_stored).transpose()
    }

    /// List records for `(island_id, entity)` with optional SQL index-slot pushdown filters.
    pub fn list_records(
        &self,
        island_id: &str,
        entity: &str,
        filter_opt: Option<&RecordFilter>,
    ) -> Result<Vec<StoredRecord>> {
        let inner = self.lock_inner()?;
        let default_filter = RecordFilter::default();
        let filter = filter_opt.unwrap_or(&default_filter);

        let mut sql = String::from(
            "SELECT island_id, entity, record_id, schema_rev,
                    payload_json, field_hlcs_json,
                    idx_text_1, idx_num_1, idx_ts_1,
                    hlc_ts, created_at, updated_at, deleted_at
             FROM records
             WHERE island_id = ? AND entity = ?",
        );
        let mut values: Vec<SqlValue> = vec![
            SqlValue::Text(island_id.to_string()),
            SqlValue::Text(entity.to_string()),
        ];

        if !filter.include_deleted {
            sql.push_str(" AND deleted_at IS NULL");
        }
        if let Some(min_ts) = filter.ts_1_min {
            sql.push_str(" AND idx_ts_1 >= ?");
            values.push(SqlValue::Integer(min_ts));
        }
        if let Some(max_ts) = filter.ts_1_max {
            sql.push_str(" AND idx_ts_1 <= ?");
            values.push(SqlValue::Integer(max_ts));
        }
        if let Some(min_num) = filter.num_1_min {
            sql.push_str(" AND idx_num_1 >= ?");
            values.push(SqlValue::Real(min_num));
        }
        if let Some(max_num) = filter.num_1_max {
            sql.push_str(" AND idx_num_1 <= ?");
            values.push(SqlValue::Real(max_num));
        }
        if let Some(ref eq_text) = filter.text_1_eq {
            sql.push_str(" AND idx_text_1 = ?");
            values.push(SqlValue::Text(eq_text.clone()));
        }
        if let Some(ref prefix) = filter.text_1_prefix {
            if !prefix.is_empty() {
                sql.push_str(" AND idx_text_1 >= ?");
                values.push(SqlValue::Text(prefix.clone()));
                if let Some(upper) = next_utf8_prefix(prefix) {
                    sql.push_str(" AND idx_text_1 < ?");
                    values.push(SqlValue::Text(upper));
                }
            }
        }

        sql.push_str(" ORDER BY idx_ts_1 DESC, created_at DESC, record_id DESC");

        if let Some(limit) = filter.limit {
            sql.push_str(" LIMIT ?");
            values.push(SqlValue::Integer(limit as i64));
            if let Some(offset) = filter.offset {
                sql.push_str(" OFFSET ?");
                values.push(SqlValue::Integer(offset as i64));
            }
        } else if let Some(offset) = filter.offset {
            sql.push_str(" LIMIT -1 OFFSET ?");
            values.push(SqlValue::Integer(offset as i64));
        }

        let mut stmt = inner.conn.prepare(&sql)?;
        let raw_rows = stmt
            .query_map(params_from_iter(values.iter()), read_raw_record_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        raw_rows
            .into_iter()
            .map(RawRecordRow::into_stored)
            .collect()
    }

    /// Re-extract `idx_text_1`, `idx_num_1`, `idx_ts_1` from `payload_json` for all records of
    /// `(island_id, entity)` within a single transaction when `IndexSlotBinding` changes.
    /// Does not modify `payload_json`, `hlc_ts`, `field_hlcs_json`, or `oplog`.
    pub fn backfill_index_slots(
        &self,
        island_id: &str,
        entity: &str,
        binding: &IndexSlotBinding,
    ) -> Result<usize> {
        let mut inner = self.lock_inner()?;
        let tx = inner.conn.transaction()?;

        let rows: Vec<(String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT record_id, payload_json
                 FROM records
                 WHERE island_id = ?1 AND entity = ?2",
            )?;
            let mapped = stmt.query_map(params![island_id, entity], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            mapped.collect::<std::result::Result<Vec<_>, _>>()?
        };

        let mut updated_count = 0usize;
        {
            let mut update_stmt = tx.prepare(
                "UPDATE records
                 SET idx_text_1 = ?1, idx_num_1 = ?2, idx_ts_1 = ?3
                 WHERE island_id = ?4 AND entity = ?5 AND record_id = ?6",
            )?;
            for (record_id, payload_json) in rows {
                let payload: BTreeMap<String, Value> = serde_json::from_str(&payload_json)?;
                let (idx_text_1, idx_num_1, idx_ts_1) = binding.extract(&payload);
                update_stmt.execute(params![
                    idx_text_1, idx_num_1, idx_ts_1, island_id, entity, record_id
                ])?;
                updated_count += 1;
            }
        }

        tx.commit()?;
        Ok(updated_count)
    }

    /// List local `oplog` entries for an island ordered by `hlc_ts ASC, op_id ASC`.
    pub fn list_oplog(&self, island_id: &str, unsynced_only: bool) -> Result<Vec<OplogEntry>> {
        let inner = self.lock_inner()?;
        let sql = if unsynced_only {
            "SELECT op_id, island_id, hlc_ts, op_kind, payload_json, synced_at
             FROM oplog
             WHERE island_id = ?1 AND synced_at IS NULL
             ORDER BY hlc_ts ASC, op_id ASC"
        } else {
            "SELECT op_id, island_id, hlc_ts, op_kind, payload_json, synced_at
             FROM oplog
             WHERE island_id = ?1
             ORDER BY hlc_ts ASC, op_id ASC"
        };
        let mut stmt = inner.conn.prepare(sql)?;
        let rows = stmt
            .query_map(params![island_id], |row| {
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
}

pub(crate) struct RawRecordRow {
    pub(crate) island_id: String,
    pub(crate) entity: String,
    pub(crate) record_id: String,
    pub(crate) schema_rev: i64,
    pub(crate) payload_json: String,
    pub(crate) field_hlcs_json: String,
    pub(crate) idx_text_1: Option<String>,
    pub(crate) idx_num_1: Option<f64>,
    pub(crate) idx_ts_1: Option<i64>,
    pub(crate) hlc_ts: String,
    pub(crate) created_at: i64,
    pub(crate) updated_at: i64,
    pub(crate) deleted_at: Option<i64>,
}

impl RawRecordRow {
    pub(crate) fn payload(&self) -> Result<BTreeMap<String, Value>> {
        Ok(serde_json::from_str(&self.payload_json)?)
    }

    pub(crate) fn field_hlcs(&self) -> Result<BTreeMap<String, String>> {
        Ok(serde_json::from_str(&self.field_hlcs_json)?)
    }

    pub(crate) fn into_stored(self) -> Result<StoredRecord> {
        let payload = self.payload()?;
        let field_hlcs = self.field_hlcs()?;
        Ok(StoredRecord {
            island_id: self.island_id,
            entity: self.entity,
            record_id: self.record_id,
            schema_rev: self.schema_rev,
            payload,
            field_hlcs,
            idx_text_1: self.idx_text_1,
            idx_num_1: self.idx_num_1,
            idx_ts_1: self.idx_ts_1,
            hlc_ts: self.hlc_ts,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        })
    }
}

pub(crate) fn read_raw_record_row(row: &Row<'_>) -> rusqlite::Result<RawRecordRow> {
    Ok(RawRecordRow {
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
    })
}

/// Compute the tightest exclusive upper bound string for UTF-8 prefix range scans.
fn next_utf8_prefix(prefix: &str) -> Option<String> {
    let mut chars: Vec<char> = prefix.chars().collect();
    while let Some(c) = chars.pop() {
        let code = c as u32;
        let next = if code == 0xD7FF {
            char::from_u32(0xE000)
        } else if code < 0x10_FFFF {
            char::from_u32(code + 1)
        } else {
            None
        };
        if let Some(next_char) = next {
            chars.push(next_char);
            return Some(chars.into_iter().collect());
        }
    }
    None
}
