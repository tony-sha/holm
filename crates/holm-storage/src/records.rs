use std::collections::BTreeMap;

use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{Result, StorageError};
use crate::types::{op_kind, IndexSlotBinding, OplogEntry, RecordFilter, StoredRecord};
use crate::HolmStorage;

/// Single operation inside [`HolmStorage::apply_batch_mutations_tx`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BatchMutationOp {
    Create {
        island_id: String,
        entity: String,
        schema_rev: i64,
        fields: BTreeMap<String, Value>,
        binding: IndexSlotBinding,
    },
    Update {
        island_id: String,
        entity: String,
        record_id: String,
        schema_rev: i64,
        fields: BTreeMap<String, Value>,
        binding: IndexSlotBinding,
    },
    Delete {
        island_id: String,
        entity: String,
        record_id: String,
    },
}

/// Undo snapshot emitted for each applied item in [`HolmStorage::apply_batch_mutations_tx`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BatchMutationUndoEntry {
    RevertCreate {
        island_id: String,
        entity: String,
        record_id: String,
    },
    RevertUpdate {
        island_id: String,
        entity: String,
        record_id: String,
        schema_rev: i64,
        previous_payload: BTreeMap<String, Value>,
        binding: IndexSlotBinding,
    },
    RevertDelete {
        island_id: String,
        entity: String,
        record_id: String,
    },
}

/// Result of committing a mixed batch mutation inside a single SQLite transaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchMutationOutcome {
    pub created_ids: Vec<String>,
    pub updated_ids: Vec<String>,
    pub deleted_ids: Vec<String>,
    pub undo_entries: Vec<BatchMutationUndoEntry>,
}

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

    /// Evaluation/import seam: insert a record with a caller-chosen `record_id`
    /// (stable golden ids such as `rec_seed_1`). Projection, field HLCs, oplog
    /// and transaction semantics match [`HolmStorage::insert_record`]; only the
    /// record-id allocation differs. The interactive product path always uses
    /// [`HolmStorage::insert_record`] and its minted ULIDs.
    #[allow(clippy::too_many_arguments)]
    pub fn seed_record_with_id(
        &self,
        island_id: &str,
        entity: &str,
        record_id: &str,
        schema_rev: i64,
        payload_map: BTreeMap<String, Value>,
        binding: &IndexSlotBinding,
        now_ms: i64,
    ) -> Result<StoredRecord> {
        if island_id.trim().is_empty() || entity.trim().is_empty() || record_id.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "island_id, entity and record_id must not be empty".to_string(),
            ));
        }

        let mut inner = self.lock_inner()?;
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
            "seeded": true,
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
            record_id: record_id.to_string(),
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

    /// Insert a batch of business records atomically in a single SQLite transaction.
    ///
    /// Every record receives a unique monotonic ULID `record_id`, strictly increasing row & field
    /// HLC timestamps, fixed index slot projections, and a matching `record_upsert` `oplog` entry.
    /// If any row fails, the entire transaction rolls back with zero partial writes.
    pub fn insert_records_batch(
        &self,
        island_id: &str,
        entity: &str,
        schema_rev: i64,
        payload_maps: Vec<BTreeMap<String, Value>>,
        binding: &IndexSlotBinding,
        now_ms: i64,
    ) -> Result<Vec<StoredRecord>> {
        if island_id.trim().is_empty() || entity.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "island_id and entity must not be empty".to_string(),
            ));
        }
        if payload_maps.is_empty() {
            return Ok(Vec::new());
        }

        let mut inner = self.lock_inner()?;
        let mut clock = inner.clock.clone();
        let mut ulid = inner.ulid.clone();

        let mut prepared_rows = Vec::with_capacity(payload_maps.len());
        for payload_map in payload_maps {
            let record_id = ulid.next_for_ms(now_ms);
            let op_id = ulid.next_for_ms(now_ms);
            let hlc_ts = clock.tick(now_ms);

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

            prepared_rows.push((
                record_id,
                op_id,
                hlc_ts,
                payload_map,
                field_hlcs,
                idx_text_1,
                idx_num_1,
                idx_ts_1,
                payload_json,
                field_hlcs_json,
                oplog_payload,
            ));
        }

        let mut inserted = Vec::with_capacity(prepared_rows.len());
        {
            let tx = inner.conn.transaction()?;
            {
                let mut record_stmt = tx.prepare(
                    "INSERT INTO records (
                        island_id, entity, record_id, schema_rev,
                        payload_json, field_hlcs_json,
                        idx_text_1, idx_num_1, idx_ts_1,
                        hlc_ts, created_at, updated_at, deleted_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL)",
                )?;
                let mut oplog_stmt = tx.prepare(
                    "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                )?;

                for (
                    record_id,
                    op_id,
                    hlc_ts,
                    payload_map,
                    field_hlcs,
                    idx_text_1,
                    idx_num_1,
                    idx_ts_1,
                    payload_json,
                    field_hlcs_json,
                    oplog_payload,
                ) in prepared_rows
                {
                    record_stmt.execute(params![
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
                    ])?;

                    oplog_stmt.execute(params![
                        op_id,
                        island_id,
                        hlc_ts,
                        op_kind::RECORD_UPSERT,
                        oplog_payload,
                    ])?;

                    inserted.push(StoredRecord {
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
                    });
                }
            }
            tx.commit()?;
        }

        inner.clock = clock;
        inner.ulid = ulid;
        Ok(inserted)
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
    ///
    /// Note (v0.4.0 Schema v5 invariant): `attachment_refs` and local media files are intentionally
    /// **retained** during soft delete so 4s Undo Toast, Time Machine rollback, and HLC conflict
    /// resurrection never lose photos. Physical cleanup happens only via delayed
    /// [`HolmStorage::gc_orphan_attachments`] after the grace period, or on `delete_island`.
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

    /// Restore a previously soft-deleted record by clearing `deleted_at`/`deleted_hlc`,
    /// advancing `hlc_ts` and field-level HLCs, and appending a `record_upsert` oplog entry
    /// so cross-device sync resurrects it cleanly.
    ///
    /// Compatible with attachments that have already been garbage-collected: text fields are
    /// always restored without failing on missing local media files.
    pub fn restore_record(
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
        let existing = tx
            .query_row(
                "SELECT island_id, entity, record_id, schema_rev,
                        payload_json, field_hlcs_json,
                        idx_text_1, idx_num_1, idx_ts_1,
                        hlc_ts, created_at, updated_at, deleted_at
                 FROM records
                 WHERE island_id = ?1 AND entity = ?2 AND record_id = ?3 AND deleted_at IS NOT NULL",
                params![island_id, entity, record_id],
                read_raw_record_row,
            )
            .optional()?
            .ok_or_else(|| StorageError::RecordNotFound {
                island_id: island_id.to_string(),
                entity: entity.to_string(),
                record_id: record_id.to_string(),
            })?;

        let payload = existing.payload()?;
        let mut bumped_field_hlcs = BTreeMap::new();
        for key in payload.keys() {
            bumped_field_hlcs.insert(key.clone(), hlc_ts.clone());
        }
        let field_hlcs_json = serde_json::to_string(&bumped_field_hlcs)?;

        let affected = tx.execute(
            "UPDATE records
             SET deleted_at = NULL,
                 deleted_hlc = NULL,
                 updated_at = ?1,
                 hlc_ts = ?2,
                 field_hlcs_json = ?3
             WHERE island_id = ?4 AND entity = ?5 AND record_id = ?6 AND deleted_at IS NOT NULL",
            params![
                now_ms,
                hlc_ts,
                field_hlcs_json,
                island_id,
                entity,
                record_id
            ],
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
            "schema_rev": existing.schema_rev,
            "changed_fields": payload,
            "field_hlcs": bumped_field_hlcs,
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

    /// Apply a mixed batch of `create`, `update`, and `delete` operations inside a single
    /// atomic SQLite transaction with HLC updates, index-slot projections, `oplog` entries, and
    /// reversible undo snapshots. Rolls back everything on any error.
    pub fn apply_batch_mutations_tx(
        &self,
        ops: &[BatchMutationOp],
        now_ms: i64,
    ) -> Result<BatchMutationOutcome> {
        if ops.is_empty() {
            return Ok(BatchMutationOutcome {
                created_ids: Vec::new(),
                updated_ids: Vec::new(),
                deleted_ids: Vec::new(),
                undo_entries: Vec::new(),
            });
        }

        let mut inner = self.lock_inner()?;
        let mut clock = inner.clock.clone();
        let mut ulid = inner.ulid.clone();

        let mut created_ids = Vec::new();
        let mut updated_ids = Vec::new();
        let mut deleted_ids = Vec::new();
        let mut undo_entries = Vec::with_capacity(ops.len());

        {
            let tx = inner.conn.transaction()?;
            for op in ops {
                match op {
                    BatchMutationOp::Create {
                        island_id,
                        entity,
                        schema_rev,
                        fields,
                        binding,
                    } => {
                        if island_id.trim().is_empty() || entity.trim().is_empty() {
                            return Err(StorageError::InvalidArgument(
                                "island_id and entity must not be empty".to_string(),
                            ));
                        }
                        let record_id = ulid.next_for_ms(now_ms);
                        let op_id = ulid.next_for_ms(now_ms);
                        let hlc_ts = clock.tick(now_ms);
                        let mut field_hlcs = BTreeMap::new();
                        for key in fields.keys() {
                            field_hlcs.insert(key.clone(), hlc_ts.clone());
                        }
                        let (idx_text_1, idx_num_1, idx_ts_1) = binding.extract(fields);
                        let payload_json = serde_json::to_string(fields)?;
                        let field_hlcs_json = serde_json::to_string(&field_hlcs)?;
                        let oplog_payload = serde_json::to_string(&json!({
                            "entity": entity,
                            "record_id": record_id,
                            "schema_rev": schema_rev,
                            "changed_fields": fields,
                            "field_hlcs": field_hlcs,
                            "hlc_ts": hlc_ts,
                            "created_at": now_ms,
                            "updated_at": now_ms,
                            "is_create": true,
                        }))?;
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
                            params![op_id, island_id, hlc_ts, op_kind::RECORD_UPSERT, oplog_payload],
                        )?;
                        created_ids.push(record_id.clone());
                        undo_entries.push(BatchMutationUndoEntry::RevertCreate {
                            island_id: island_id.clone(),
                            entity: entity.clone(),
                            record_id,
                        });
                    }
                    BatchMutationOp::Update {
                        island_id,
                        entity,
                        record_id,
                        schema_rev,
                        fields,
                        binding,
                    } => {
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
                                island_id: island_id.clone(),
                                entity: entity.clone(),
                                record_id: record_id.clone(),
                            })?;
                        let previous_payload = existing.payload()?;
                        let mut merged_payload = previous_payload.clone();
                        let mut field_hlcs = existing.field_hlcs()?;
                        let op_id = ulid.next_for_ms(now_ms);
                        let hlc_ts = clock.tick(now_ms);
                        let mut changed_fields = BTreeMap::new();
                        let mut changed_field_hlcs = BTreeMap::new();
                        for (key, new_val) in fields {
                            let changed = merged_payload.get(key) != Some(new_val);
                            merged_payload.insert(key.clone(), new_val.clone());
                            if changed {
                                field_hlcs.insert(key.clone(), hlc_ts.clone());
                                changed_fields.insert(key.clone(), new_val.clone());
                                changed_field_hlcs.insert(key.clone(), hlc_ts.clone());
                            }
                        }
                        let (idx_text_1, idx_num_1, idx_ts_1) = binding.extract(&merged_payload);
                        let payload_json = serde_json::to_string(&merged_payload)?;
                        let field_hlcs_json = serde_json::to_string(&field_hlcs)?;
                        tx.execute(
                            "UPDATE records
                             SET schema_rev = ?1, payload_json = ?2, field_hlcs_json = ?3,
                                 idx_text_1 = ?4, idx_num_1 = ?5, idx_ts_1 = ?6,
                                 hlc_ts = ?7, updated_at = ?8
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
                            params![op_id, island_id, hlc_ts, op_kind::RECORD_UPSERT, oplog_payload],
                        )?;
                        updated_ids.push(record_id.clone());
                        undo_entries.push(BatchMutationUndoEntry::RevertUpdate {
                            island_id: island_id.clone(),
                            entity: entity.clone(),
                            record_id: record_id.clone(),
                            schema_rev: existing.schema_rev,
                            previous_payload,
                            binding: binding.clone(),
                        });
                    }
                    BatchMutationOp::Delete {
                        island_id,
                        entity,
                        record_id,
                    } => {
                        let op_id = ulid.next_for_ms(now_ms);
                        let hlc_ts = clock.tick(now_ms);
                        let affected = tx.execute(
                            "UPDATE records
                             SET deleted_at = ?1, updated_at = ?1, hlc_ts = ?2, deleted_hlc = ?2
                             WHERE island_id = ?3 AND entity = ?4 AND record_id = ?5 AND deleted_at IS NULL",
                            params![now_ms, hlc_ts, island_id, entity, record_id],
                        )?;
                        if affected == 0 {
                            return Err(StorageError::RecordNotFound {
                                island_id: island_id.clone(),
                                entity: entity.clone(),
                                record_id: record_id.clone(),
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
                            params![op_id, island_id, hlc_ts, op_kind::RECORD_DELETE, oplog_payload],
                        )?;
                        deleted_ids.push(record_id.clone());
                        undo_entries.push(BatchMutationUndoEntry::RevertDelete {
                            island_id: island_id.clone(),
                            entity: entity.clone(),
                            record_id: record_id.clone(),
                        });
                    }
                }
            }
            tx.commit()?;
        }

        inner.clock = clock;
        inner.ulid = ulid;
        Ok(BatchMutationOutcome {
            created_ids,
            updated_ids,
            deleted_ids,
            undo_entries,
        })
    }

    /// Reverts a batch previously committed by [`HolmStorage::apply_batch_mutations_tx`] in a
    /// single atomic SQLite transaction (in reverse order).
    pub fn undo_batch_mutations_tx(
        &self,
        undo_entries: &[BatchMutationUndoEntry],
        now_ms: i64,
    ) -> Result<usize> {
        if undo_entries.is_empty() {
            return Ok(0);
        }
        let mut inner = self.lock_inner()?;
        let mut clock = inner.clock.clone();
        let mut ulid = inner.ulid.clone();
        let mut reverted = 0usize;

        {
            let tx = inner.conn.transaction()?;
            for entry in undo_entries.iter().rev() {
                match entry {
                    BatchMutationUndoEntry::RevertCreate {
                        island_id,
                        entity,
                        record_id,
                    } => {
                        let op_id = ulid.next_for_ms(now_ms);
                        let hlc_ts = clock.tick(now_ms);
                        let affected = tx.execute(
                            "UPDATE records
                             SET deleted_at = ?1, updated_at = ?1, hlc_ts = ?2, deleted_hlc = ?2
                             WHERE island_id = ?3 AND entity = ?4 AND record_id = ?5 AND deleted_at IS NULL",
                            params![now_ms, hlc_ts, island_id, entity, record_id],
                        )?;
                        if affected > 0 {
                            let oplog_payload = serde_json::to_string(&json!({
                                "entity": entity,
                                "record_id": record_id,
                                "deleted_at": now_ms,
                                "hlc_ts": hlc_ts,
                            }))?;
                            tx.execute(
                                "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
                                 VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                                params![op_id, island_id, hlc_ts, op_kind::RECORD_DELETE, oplog_payload],
                            )?;
                            reverted += 1;
                        }
                    }
                    BatchMutationUndoEntry::RevertUpdate {
                        island_id,
                        entity,
                        record_id,
                        schema_rev,
                        previous_payload,
                        binding,
                    } => {
                        let existing = tx
                            .query_row(
                                "SELECT island_id, entity, record_id, schema_rev,
                                        payload_json, field_hlcs_json,
                                        idx_text_1, idx_num_1, idx_ts_1,
                                        hlc_ts, created_at, updated_at, deleted_at
                                 FROM records
                                 WHERE island_id = ?1 AND entity = ?2 AND record_id = ?3",
                                params![island_id, entity, record_id],
                                read_raw_record_row,
                            )
                            .optional()?;
                        if let Some(existing) = existing {
                            let op_id = ulid.next_for_ms(now_ms);
                            let hlc_ts = clock.tick(now_ms);
                            let mut field_hlcs = BTreeMap::new();
                            for key in previous_payload.keys() {
                                field_hlcs.insert(key.clone(), hlc_ts.clone());
                            }
                            let (idx_text_1, idx_num_1, idx_ts_1) =
                                binding.extract(previous_payload);
                            let payload_json = serde_json::to_string(previous_payload)?;
                            let field_hlcs_json = serde_json::to_string(&field_hlcs)?;
                            tx.execute(
                                "UPDATE records
                                 SET schema_rev = ?1, payload_json = ?2, field_hlcs_json = ?3,
                                     idx_text_1 = ?4, idx_num_1 = ?5, idx_ts_1 = ?6,
                                     hlc_ts = ?7, updated_at = ?8
                                 WHERE island_id = ?9 AND entity = ?10 AND record_id = ?11",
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
                                "changed_fields": previous_payload,
                                "field_hlcs": field_hlcs,
                                "hlc_ts": hlc_ts,
                                "created_at": existing.created_at,
                                "updated_at": now_ms,
                                "is_create": false,
                            }))?;
                            tx.execute(
                                "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
                                 VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                                params![op_id, island_id, hlc_ts, op_kind::RECORD_UPSERT, oplog_payload],
                            )?;
                            reverted += 1;
                        }
                    }
                    BatchMutationUndoEntry::RevertDelete {
                        island_id,
                        entity,
                        record_id,
                    } => {
                        let existing = tx
                            .query_row(
                                "SELECT island_id, entity, record_id, schema_rev,
                                        payload_json, field_hlcs_json,
                                        idx_text_1, idx_num_1, idx_ts_1,
                                        hlc_ts, created_at, updated_at, deleted_at
                                 FROM records
                                 WHERE island_id = ?1 AND entity = ?2 AND record_id = ?3 AND deleted_at IS NOT NULL",
                                params![island_id, entity, record_id],
                                read_raw_record_row,
                            )
                            .optional()?;
                        if let Some(existing) = existing {
                            let op_id = ulid.next_for_ms(now_ms);
                            let hlc_ts = clock.tick(now_ms);
                            let payload = existing.payload()?;
                            let mut field_hlcs = BTreeMap::new();
                            for key in payload.keys() {
                                field_hlcs.insert(key.clone(), hlc_ts.clone());
                            }
                            let field_hlcs_json = serde_json::to_string(&field_hlcs)?;
                            tx.execute(
                                "UPDATE records
                                 SET deleted_at = NULL, deleted_hlc = NULL,
                                     updated_at = ?1, hlc_ts = ?2, field_hlcs_json = ?3
                                 WHERE island_id = ?4 AND entity = ?5 AND record_id = ?6",
                                params![
                                    now_ms,
                                    hlc_ts,
                                    field_hlcs_json,
                                    island_id,
                                    entity,
                                    record_id
                                ],
                            )?;
                            let oplog_payload = serde_json::to_string(&json!({
                                "entity": entity,
                                "record_id": record_id,
                                "schema_rev": existing.schema_rev,
                                "changed_fields": payload,
                                "field_hlcs": field_hlcs,
                                "hlc_ts": hlc_ts,
                                "created_at": existing.created_at,
                                "updated_at": now_ms,
                                "is_create": false,
                            }))?;
                            tx.execute(
                                "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
                                 VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                                params![op_id, island_id, hlc_ts, op_kind::RECORD_UPSERT, oplog_payload],
                            )?;
                            reverted += 1;
                        }
                    }
                }
            }
            tx.commit()?;
        }

        inner.clock = clock;
        inner.ulid = ulid;
        Ok(reverted)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare_hlc;
    use std::cmp::Ordering;

    fn sample_payload(title: &str, amount: f64, ts_ms: i64) -> BTreeMap<String, Value> {
        let mut map = BTreeMap::new();
        map.insert("title".to_string(), json!(title));
        map.insert("amount".to_string(), json!(amount));
        map.insert("occurred_at".to_string(), json!(ts_ms));
        map
    }

    fn ledger_binding() -> IndexSlotBinding {
        IndexSlotBinding {
            ts_1: Some("occurred_at".to_string()),
            num_1: Some("amount".to_string()),
            text_1: Some("title".to_string()),
        }
    }

    #[test]
    fn insert_records_batch_commits_all_rows_with_monotonic_hlc_and_oplog() {
        let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_batch")).unwrap();
        let payloads = vec![
            sample_payload("Coffee", 28.5, 1_766_000_001_000),
            sample_payload("Lunch", 45.0, 1_766_000_002_000),
            sample_payload("Metro", 6.0, 1_766_000_003_000),
        ];

        let inserted = storage
            .insert_records_batch(
                "daily_ledger",
                "expense",
                1,
                payloads,
                &ledger_binding(),
                1_766_000_010_000,
            )
            .unwrap();

        assert_eq!(inserted.len(), 3);
        assert_eq!(inserted[0].idx_text_1.as_deref(), Some("Coffee"));
        assert_eq!(inserted[0].idx_num_1, Some(28.5));
        assert_eq!(inserted[0].idx_ts_1, Some(1_766_000_001_000));
        assert_eq!(
            compare_hlc(&inserted[0].hlc_ts, &inserted[1].hlc_ts),
            Ordering::Less
        );
        assert_eq!(
            compare_hlc(&inserted[1].hlc_ts, &inserted[2].hlc_ts),
            Ordering::Less
        );
        assert_ne!(inserted[0].record_id, inserted[1].record_id);
        assert_ne!(inserted[1].record_id, inserted[2].record_id);

        let stored = storage
            .list_records("daily_ledger", "expense", None)
            .unwrap();
        assert_eq!(stored.len(), 3);

        let oplog = storage.list_oplog("daily_ledger", true).unwrap();
        assert_eq!(oplog.len(), 3);
        assert!(oplog
            .iter()
            .all(|entry| entry.op_kind == op_kind::RECORD_UPSERT));
        assert_eq!(oplog[0].hlc_ts, inserted[0].hlc_ts);
        assert_eq!(oplog[1].hlc_ts, inserted[1].hlc_ts);
        assert_eq!(oplog[2].hlc_ts, inserted[2].hlc_ts);
    }

    #[test]
    fn insert_records_batch_empty_and_invalid_arguments() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let binding = ledger_binding();

        let empty = storage
            .insert_records_batch("daily_ledger", "expense", 1, vec![], &binding, 1000)
            .unwrap();
        assert!(empty.is_empty());
        assert!(storage
            .list_oplog("daily_ledger", false)
            .unwrap()
            .is_empty());

        let err = storage
            .insert_records_batch(
                "   ",
                "expense",
                1,
                vec![sample_payload("Tea", 12.0, 1000)],
                &binding,
                1000,
            )
            .unwrap_err();
        assert!(matches!(err, StorageError::InvalidArgument(_)));

        let err = storage
            .insert_records_batch(
                "daily_ledger",
                "",
                1,
                vec![sample_payload("Tea", 12.0, 1000)],
                &binding,
                1000,
            )
            .unwrap_err();
        assert!(matches!(err, StorageError::InvalidArgument(_)));
    }

    #[test]
    fn insert_records_batch_rolls_back_atomically_on_failure() {
        let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_rollback")).unwrap();
        {
            let inner = storage.lock_inner().unwrap();
            inner
                .conn
                .execute_batch(
                    "CREATE TRIGGER fail_on_poison_row
                     BEFORE INSERT ON records
                     WHEN NEW.idx_text_1 = 'POISON'
                     BEGIN
                         SELECT RAISE(ABORT, 'simulated batch constraint failure');
                     END;",
                )
                .unwrap();
        }

        let payloads = vec![
            sample_payload("Valid1", 10.0, 1_766_000_001_000),
            sample_payload("Valid2", 20.0, 1_766_000_002_000),
            sample_payload("POISON", 30.0, 1_766_000_003_000),
            sample_payload("Valid4", 40.0, 1_766_000_004_000),
        ];

        let err = storage
            .insert_records_batch(
                "daily_ledger",
                "expense",
                1,
                payloads,
                &ledger_binding(),
                1_766_000_010_000,
            )
            .unwrap_err();
        assert!(matches!(err, StorageError::Sqlite(_)));

        // Zero partial rows in both records and oplog.
        let stored = storage
            .list_records("daily_ledger", "expense", None)
            .unwrap();
        assert!(stored.is_empty());
        let oplog = storage.list_oplog("daily_ledger", false).unwrap();
        assert!(oplog.is_empty());
    }
}
