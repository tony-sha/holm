//! Atomic full-set record reordering persisted via `HolmStorage::apply_batch_mutations_tx` (Item 99 A3).

use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{FieldType, IslandIr, Tone};
use holm_storage::{BatchMutationOp, HolmStorage};
use serde_json::{json, Value};

use crate::action::{ActionOutcome, ToastEffect};
use crate::error::RuntimeError;
use crate::value::entity_index_binding;

/// Atomically persists a full-set record ordering into `sort_field` (`1, 2, ..., N`)
/// inside a single SQLite transaction.
///
/// Safety invariants:
/// - Validates `island_id`, `entity`, and `sort_field` (`FieldType::Number`) against `head_ir`.
/// - Requires `ordered_record_ids` to contain zero duplicates and match the exact live
///   (non-deleted) record set of `(island_id, entity)` — rejects partial subsets or foreign IDs
///   with zero DB writes.
/// - No-op when stored values already match `1..=N` in the requested order.
/// - Refreshes `updated_at` when declared as a `system: true` `Timestamp` field on the entity.
pub fn reorder_records(
    storage: &HolmStorage,
    island_id: &str,
    entity: &str,
    sort_field: &str,
    ordered_record_ids: &[String],
    now_ms: i64,
) -> Result<ActionOutcome, RuntimeError> {
    let head = storage.get_head_revision(island_id)?;
    let ir: IslandIr =
        serde_json::from_str(&head.ir_json).map_err(|e| RuntimeError::ConstraintViolation {
            entity: entity.to_string(),
            field: sort_field.to_string(),
            code: "invalid_head_ir",
            message: format!("invalid head IR JSON: {e}"),
        })?;

    let entity_spec =
        ir.schema
            .entities
            .get(entity)
            .ok_or_else(|| RuntimeError::EntityNotFound {
                entity: entity.to_string(),
            })?;

    let field_spec =
        entity_spec
            .fields
            .get(sort_field)
            .ok_or_else(|| RuntimeError::ConstraintViolation {
                entity: entity.to_string(),
                field: sort_field.to_string(),
                code: "unknown_sort_field",
                message: format!("sort_field `{sort_field}` does not exist on entity `{entity}`"),
            })?;

    if field_spec.field_type != FieldType::Number {
        return Err(RuntimeError::FieldTypeMismatch {
            entity: entity.to_string(),
            field: sort_field.to_string(),
            expected: "number",
            actual_type: match field_spec.field_type {
                FieldType::Text => "text",
                FieldType::Number => "number",
                FieldType::Timestamp => "timestamp",
                FieldType::Enum => "enum",
                FieldType::Bool => "bool",
            },
        });
    }

    let live_records = storage.list_records(island_id, entity, None)?;
    let mut live_by_id: BTreeMap<&str, &holm_storage::StoredRecord> = BTreeMap::new();
    for rec in &live_records {
        live_by_id.insert(rec.record_id.as_str(), rec);
    }

    let mut seen = BTreeSet::new();
    for id in ordered_record_ids {
        if !seen.insert(id.as_str()) {
            return Err(RuntimeError::ConstraintViolation {
                entity: entity.to_string(),
                field: sort_field.to_string(),
                code: "duplicate_record_id",
                message: format!("duplicate record_id `{id}` in reorder_records"),
            });
        }
        if !live_by_id.contains_key(id.as_str()) {
            return Err(RuntimeError::RecordNotFound {
                entity: entity.to_string(),
                record_id: id.clone(),
            });
        }
    }

    if seen.len() != live_by_id.len() {
        return Err(RuntimeError::ConstraintViolation {
            entity: entity.to_string(),
            field: sort_field.to_string(),
            code: "incomplete_record_set",
            message: format!(
                "reorder_records requires the complete live record set (got {}, expected {})",
                seen.len(),
                live_by_id.len()
            ),
        });
    }

    // Check if already ordered 1..=N; avoid unnecessary writes.
    let already_ordered = ordered_record_ids.iter().enumerate().all(|(idx, id)| {
        let target = (idx + 1) as f64;
        live_by_id
            .get(id.as_str())
            .and_then(|rec| rec.payload.get(sort_field))
            .and_then(|v| match v {
                Value::Number(n) => n.as_f64(),
                _ => None,
            })
            .is_some_and(|cur| (cur - target).abs() < 1e-9)
    });

    if already_ordered {
        return Ok(ActionOutcome {
            succeeded: true,
            mutated: false,
            new_state: BTreeMap::new(),
            field_errors: BTreeMap::new(),
            navigation: Vec::new(),
            toasts: Vec::new(),
            haptics: Vec::new(),
            inserted_records: Vec::new(),
            had_delete: false,
            cross_island_nav: None,
            cross_island_outcomes: Vec::new(),
            resolved_arena: None,
        });
    }

    let refresh_updated_at = entity_spec
        .fields
        .get("updated_at")
        .is_some_and(|f| f.system && f.field_type == FieldType::Timestamp);
    let binding = entity_index_binding(entity_spec);

    let mut ops = Vec::with_capacity(ordered_record_ids.len());
    for (idx, rec_id) in ordered_record_ids.iter().enumerate() {
        let mut fields = BTreeMap::new();
        fields.insert(sort_field.to_string(), json!((idx + 1) as i64));
        if refresh_updated_at {
            fields.insert("updated_at".to_string(), json!(now_ms));
        }
        ops.push(BatchMutationOp::Update {
            island_id: island_id.to_string(),
            entity: entity.to_string(),
            record_id: rec_id.clone(),
            schema_rev: head.schema_rev,
            fields,
            binding: binding.clone(),
        });
    }

    storage.apply_batch_mutations_tx(&ops, now_ms)?;

    Ok(ActionOutcome {
        succeeded: true,
        mutated: true,
        new_state: BTreeMap::new(),
        field_errors: BTreeMap::new(),
        navigation: Vec::new(),
        toasts: vec![ToastEffect {
            message: "已更新排序".to_string(),
            tone: Some(Tone::Positive),
        }],
        haptics: Vec::new(),
        inserted_records: Vec::new(),
        had_delete: false,
        cross_island_nav: None,
        cross_island_outcomes: Vec::new(),
        resolved_arena: None,
    })
}
