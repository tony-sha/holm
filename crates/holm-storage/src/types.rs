use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Row in the `islands` table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IslandRow {
    pub island_id: String,
    pub name: String,
    pub head_rev_id: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub archived_at: Option<i64>,
}

/// Immutable row in the `revisions` table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionRow {
    pub rev_id: String,
    pub island_id: String,
    pub parent_rev_id: Option<String>,
    pub schema_rev: i64,
    pub ir_json: String,
    pub patch_json: Option<String>,
    pub summary: String,
    pub created_at: i64,
}

/// Explicit fixed index slot binding per entity (`idx_ts_1`, `idx_num_1`, `idx_text_1`).
/// Only fields explicitly declared here are projected into SQLite index columns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexSlotBinding {
    pub ts_1: Option<String>,
    pub num_1: Option<String>,
    pub text_1: Option<String>,
}

impl IndexSlotBinding {
    pub fn empty() -> Self {
        Self::default()
    }

    /// Extract `(idx_text_1, idx_num_1, idx_ts_1)` from a record payload map.
    pub fn extract(
        &self,
        payload: &BTreeMap<String, Value>,
    ) -> (Option<String>, Option<f64>, Option<i64>) {
        let idx_text_1 = self
            .text_1
            .as_deref()
            .and_then(|field| payload.get(field))
            .and_then(value_to_index_text);

        let idx_num_1 = self
            .num_1
            .as_deref()
            .and_then(|field| payload.get(field))
            .and_then(value_to_index_num);

        let idx_ts_1 = self
            .ts_1
            .as_deref()
            .and_then(|field| payload.get(field))
            .and_then(value_to_index_ts);

        (idx_text_1, idx_num_1, idx_ts_1)
    }
}

fn value_to_index_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn value_to_index_num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        _ => None,
    }
}

fn value_to_index_ts(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite() && *f >= i64::MIN as f64 && *f <= i64::MAX as f64)
                .map(|f| f as i64)
        }),
        _ => None,
    }
}

/// Optional pushdown filter for `list_records` leveraging fixed SQLite index columns.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecordFilter {
    pub ts_1_min: Option<i64>,
    pub ts_1_max: Option<i64>,
    pub num_1_min: Option<f64>,
    pub num_1_max: Option<f64>,
    pub text_1_eq: Option<String>,
    pub text_1_prefix: Option<String>,
    pub include_deleted: bool,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

/// Business record stored in `records`, including row-level and field-level HLC metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredRecord {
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
}

/// Local append-only operation log row (`oplog`) for Phase-2 E2EE sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OplogEntry {
    pub op_id: String,
    pub island_id: String,
    pub hlc_ts: String,
    pub op_kind: String,
    pub payload_json: String,
    pub synced_at: Option<i64>,
}

/// Known `oplog.op_kind` values frozen in v3 design §4.5 and v0.2.0 §3.2.
pub mod op_kind {
    pub const RECORD_UPSERT: &str = "record_upsert";
    pub const RECORD_DELETE: &str = "record_delete";
    pub const REVISION_COMMIT: &str = "revision_commit";
    pub const ISLAND_DELETE: &str = "island_delete";
    pub const MEMORY_UPSERT: &str = "memory_upsert";
    pub const MEMORY_DELETE: &str = "memory_delete";
}

/// Full Day-1 JSON escape hatch payload for an island.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IslandExport {
    pub export_version: u32,
    pub island: IslandRow,
    pub revisions: Vec<RevisionRow>,
    pub records: Vec<StoredRecord>,
}
