//! Deterministic built-in seed island installation (design v2 §2.4.2).
//!
//! Every device installing the same built-in seed derives the *same* `rev_id`, `op_id` and a fixed
//! zero-baseline HLC, so a freshly installed device never forks away from one that already evolved.

use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::error::{Result, StorageError};
use crate::hlc::SEED_HLC;
use crate::types::{op_kind, RevisionRow};
use crate::HolmStorage;

/// Local-only `sync_meta` marker indicating the one-time starter island seeding has run.
pub const STARTER_ISLANDS_SEEDED_META_KEY: &str = "v1_starter_islands_seeded";

/// Crockford Base32 alphabet used by ULIDs.
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Deterministic identifiers derived from a seed island.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeedIds {
    pub rev_id: String,
    pub op_id: String,
    pub canonical_ir_json: String,
}

/// Encode the first 80 bits of `digest` as a 26-char ULID-shaped id: `"0000000000"` + 16 chars.
pub(crate) fn ulid_shaped_from_digest(digest: &[u8]) -> String {
    let mut out = String::from("0000000000");
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for byte in digest.iter().take(10) {
        acc = (acc << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(CROCKFORD[((acc >> bits) & 0x1F) as usize] as char);
        }
        acc &= (1 << bits) - 1;
    }
    out
}

fn canonical_json(ir_json: &str) -> Result<String> {
    let value: Value = serde_json::from_str(ir_json)?;
    Ok(serde_json::to_string(&value)?)
}

/// Compute the deterministic `rev_id` / `op_id` of a built-in seed island.
pub fn deterministic_seed_ids(island_id: &str, ir_json: &str) -> Result<SeedIds> {
    let canonical = canonical_json(ir_json)?;
    let rev_digest = Sha256::new()
        .chain_update(b"holm:seed:v1:")
        .chain_update(island_id.as_bytes())
        .chain_update([0u8])
        .chain_update(canonical.as_bytes())
        .finalize();
    let op_digest = Sha256::new()
        .chain_update(b"holm:seed-op:v1:")
        .chain_update(island_id.as_bytes())
        .chain_update([0u8])
        .chain_update(canonical.as_bytes())
        .finalize();
    Ok(SeedIds {
        rev_id: ulid_shaped_from_digest(&rev_digest),
        op_id: ulid_shaped_from_digest(&op_digest),
        canonical_ir_json: canonical,
    })
}

impl HolmStorage {
    /// Local-only `sync_meta` marker indicating the one-time starter island seeding has run.
    pub const STARTER_ISLANDS_SEEDED_META_KEY: &'static str = STARTER_ISLANDS_SEEDED_META_KEY;

    /// Runs at most once per local DB: installs missing starter islands (skipping any island
    /// currently present, previously tombstoned locally via `oplog.op_kind = 'island_delete'`,
    /// or absent from `islands` while already referenced in `sync_applied_ops`), then persists
    /// local-only `sync_meta[marker_key] = "1"` (strictly 0 `oplog` writes for the marker).
    pub fn seed_missing_starter_islands_once(
        &self,
        marker_key: &str,
        seeds: &[(&str, &str, &str, &str)],
        now_ms: i64,
    ) -> Result<Vec<String>> {
        if marker_key.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "marker_key must not be empty".to_string(),
            ));
        }
        if self.get_sync_meta(marker_key)?.as_deref() == Some("1") {
            return Ok(Vec::new());
        }

        let mut installed = Vec::new();
        for &(island_id, name, ir_json, summary) in seeds {
            let skip = {
                let inner = self.lock_inner()?;
                let in_islands = inner
                    .conn
                    .query_row(
                        "SELECT 1 FROM islands WHERE island_id = ?1 LIMIT 1",
                        params![island_id],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some();
                if in_islands {
                    true
                } else {
                    let locally_deleted = inner
                        .conn
                        .query_row(
                            "SELECT 1 FROM oplog WHERE island_id = ?1 AND op_kind = ?2 LIMIT 1",
                            params![island_id, op_kind::ISLAND_DELETE],
                            |_| Ok(()),
                        )
                        .optional()?
                        .is_some();
                    if locally_deleted {
                        true
                    } else {
                        // `sync_applied_ops` has no `op_kind` column: if an island is absent from
                        // `islands` yet already appears in `sync_applied_ops`, it was previously
                        // synced and deleted remotely, so skip re-seeding it.
                        inner
                            .conn
                            .query_row(
                                "SELECT 1 FROM sync_applied_ops WHERE island_id = ?1 LIMIT 1",
                                params![island_id],
                                |_| Ok(()),
                            )
                            .optional()?
                            .is_some()
                    }
                }
            };
            if skip {
                continue;
            }
            if self
                .install_deterministic_seed(island_id, name, ir_json, summary, now_ms)?
                .is_some()
            {
                installed.push(island_id.to_string());
            }
        }

        self.set_sync_meta(marker_key, "1")?;
        Ok(installed)
    }

    /// Install a built-in seed island with a fully deterministic revision (`rev_id`, `op_id`,
    /// `hlc_ts = SEED_HLC`, `created_at = 0`). Idempotent: returns `Ok(None)` when the island exists.
    /// The local `islands` row timestamps use `now_ms` (local metadata, never replicated).
    pub fn install_deterministic_seed(
        &self,
        island_id: &str,
        name: &str,
        ir_json: &str,
        summary: &str,
        now_ms: i64,
    ) -> Result<Option<RevisionRow>> {
        if island_id.trim().is_empty() || name.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "island_id and name must not be empty".to_string(),
            ));
        }
        let ids = deterministic_seed_ids(island_id, ir_json)?;

        let mut inner = self.lock_inner()?;
        let tx = inner.conn.transaction()?;
        let exists = tx
            .query_row(
                "SELECT 1 FROM islands WHERE island_id = ?1",
                params![island_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if exists {
            return Ok(None);
        }

        let schema_rev: i64 = 1;
        let next_sort_order: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM islands",
            [],
            |row| row.get(0),
        )?;
        tx.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?4, NULL, ?5)",
            params![island_id, name, ids.rev_id, now_ms, next_sort_order],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO revisions
                (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at, hlc_ts, device_id)
             VALUES (?1, ?2, NULL, ?3, ?4, NULL, ?5, 0, ?6, 'seed')",
            params![
                ids.rev_id,
                island_id,
                schema_rev,
                ids.canonical_ir_json,
                summary,
                SEED_HLC
            ],
        )?;
        let payload = serde_json::to_string(&json!({
            "rev_id": ids.rev_id,
            "parent_rev_id": Value::Null,
            "schema_rev": schema_rev,
            "name": name,
            "summary": summary,
            "ir_json": ids.canonical_ir_json,
            "patch_json": Value::Null,
            "created_at": 0,
        }))?;
        tx.execute(
            "INSERT OR IGNORE INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                ids.op_id,
                island_id,
                SEED_HLC,
                op_kind::REVISION_COMMIT,
                payload
            ],
        )?;
        tx.commit()?;

        Ok(Some(RevisionRow {
            rev_id: ids.rev_id,
            island_id: island_id.to_string(),
            parent_rev_id: None,
            schema_rev,
            ir_json: ids.canonical_ir_json,
            patch_json: None,
            summary: summary.to_string(),
            created_at: 0,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ulid_shape_is_valid_and_deterministic() {
        let a = ulid_shaped_from_digest(&[0xFF; 32]);
        assert_eq!(a.len(), 26);
        assert!(a.starts_with("0000000000"));
        assert!(a.parse::<ulid::Ulid>().is_ok());
        assert_eq!(a, ulid_shaped_from_digest(&[0xFF; 32]));
        assert_ne!(a, ulid_shaped_from_digest(&[0x01; 32]));
    }
}
