//! Unified engine-managed `FieldSpec.system == true` auto-fill and protection helpers (Item 99 A3).
//!
//! Single source of truth called by every record-insertion path (`InsertRecord`,
//! `InsertCrossIslandRecord`, `add_record`, `BatchMutationOp::Create`, batch import,
//! and Markdown sync) so system fields (`order_idx`, `sort_order`, `created_at`, `updated_at`)
//! are consistently populated without exposing them in forms.

use std::collections::BTreeMap;

use holm_ir::{EntitySpec, FieldType, HolmValue};
use holm_storage::HolmStorage;
use serde_json::Value;

use crate::error::RuntimeError;
use crate::value::holm_to_storage_json;

/// Fills missing or null `system: true` fields on a [`HolmValue`] map for insertion.
pub fn fill_system_fields_for_insert(
    storage: &HolmStorage,
    island_id: &str,
    entity_name: &str,
    entity_spec: &EntitySpec,
    data: &mut BTreeMap<String, HolmValue>,
    now_ms: i64,
) -> Result<(), RuntimeError> {
    let mut counters = BTreeMap::new();
    fill_system_fields_for_insert_with_counters(
        storage,
        island_id,
        entity_name,
        entity_spec,
        data,
        now_ms,
        &mut counters,
    )
}

/// Batch-aware variant of [`fill_system_fields_for_insert`] that maintains per-`(island, entity, field)`
/// monotonic numeric counters across multiple inserts in the same batch so consecutive rows get
/// distinct `max + 1, max + 2, ...` values before commit.
pub fn fill_system_fields_for_insert_with_counters(
    storage: &HolmStorage,
    island_id: &str,
    entity_name: &str,
    entity_spec: &EntitySpec,
    data: &mut BTreeMap<String, HolmValue>,
    now_ms: i64,
    numeric_counters: &mut BTreeMap<(String, String, String), f64>,
) -> Result<(), RuntimeError> {
    for (field_name, field_spec) in &entity_spec.fields {
        if !field_spec.system {
            continue;
        }
        let is_missing_or_null = matches!(data.get(field_name), None | Some(HolmValue::Null));
        if !is_missing_or_null {
            continue;
        }
        if let Some(val) = compute_system_field_value(
            storage,
            island_id,
            entity_name,
            field_name,
            field_spec,
            now_ms,
            numeric_counters,
        )? {
            data.insert(field_name.clone(), val);
        }
    }
    Ok(())
}

/// JSON-payload companion to [`fill_system_fields_for_insert_with_counters`] for callers that write
/// directly to `HolmStorage::insert_record` / `BatchMutationOp::Create`.
pub fn fill_system_fields_json_for_insert(
    storage: &HolmStorage,
    island_id: &str,
    entity_name: &str,
    entity_spec: &EntitySpec,
    payload: &mut BTreeMap<String, Value>,
    now_ms: i64,
    numeric_counters: &mut BTreeMap<(String, String, String), f64>,
) -> Result<(), RuntimeError> {
    for (field_name, field_spec) in &entity_spec.fields {
        if !field_spec.system {
            continue;
        }
        let is_missing_or_null = match payload.get(field_name) {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) if s.trim().is_empty() => true,
            _ => false,
        };
        if !is_missing_or_null {
            continue;
        }
        if let Some(val) = compute_system_field_value(
            storage,
            island_id,
            entity_name,
            field_name,
            field_spec,
            now_ms,
            numeric_counters,
        )? {
            payload.insert(field_name.clone(), holm_to_storage_json(&val)?);
        }
    }
    Ok(())
}

fn compute_system_field_value(
    storage: &HolmStorage,
    island_id: &str,
    entity_name: &str,
    field_name: &str,
    field_spec: &holm_ir::FieldSpec,
    now_ms: i64,
    numeric_counters: &mut BTreeMap<(String, String, String), f64>,
) -> Result<Option<HolmValue>, RuntimeError> {
    match field_spec.field_type {
        FieldType::Timestamp => Ok(Some(HolmValue::TimestampMs(now_ms))),
        FieldType::Number => {
            let counter_key = (
                island_id.to_string(),
                entity_name.to_string(),
                field_name.to_string(),
            );
            let floor_min = field_spec.min.unwrap_or(1.0);
            let base = if let Some(&prev) = numeric_counters.get(&counter_key) {
                prev
            } else {
                let records = storage.list_records(island_id, entity_name, None)?;
                let mut max_val = 0.0_f64;
                for rec in &records {
                    if let Some(n) = rec.payload.get(field_name).and_then(json_as_finite_f64) {
                        if n > max_val {
                            max_val = n;
                        }
                    }
                }
                max_val
            };
            let next = floor_min.max(base + 1.0);
            numeric_counters.insert(counter_key, next);
            let holm_num = if (next - next.round()).abs() < 1e-9
                && next >= (i64::MIN as f64)
                && next <= (i64::MAX as f64)
            {
                HolmValue::Int(next.round() as i64)
            } else {
                HolmValue::Float(next)
            };
            Ok(Some(holm_num))
        }
        _ => Ok(field_spec.default.clone()),
    }
}

fn json_as_finite_f64(val: &Value) -> Option<f64> {
    match val {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}
