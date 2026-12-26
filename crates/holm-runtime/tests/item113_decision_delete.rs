//! Item113 / E-DELETE-01 regression for the 决策日志 (decision_journal) delete chain.
//!
//! The QA defect was that tapping "删除这条选择" showed the confirm dialog but confirming
//! never deleted the row (`deleted_at` stayed NULL, zero `record_delete` oplog entries). The
//! Apple root cause was a SwiftUI dismiss-binding race (see ArenaRootView), but this suite
//! pins the cross-seed / Action-param / runtime half of the chain so a backend regression
//! cannot be hidden behind the UI fix:
//!
//! 1. The `dj_btn_delete` button in `edit_decision` must evaluate
//!    `params.record_id` (`{{params.record_id}}`) to the concrete route record id and carry
//!    the declarative `confirm` spec.
//! 2. Feeding those resolved binding params back as `args` to `delete_decision` (exactly what
//!    the FFI/Swift binding does) must soft-delete the row and append one `record_delete`
//!    oplog entry — all against an isolated in-memory SQLite DB.

use std::collections::BTreeMap;

use holm_ir::HolmValue;
use holm_runtime::{build_resolved_arena, execute_action, ActionRequest, EvalClock, FlatNodeKind};
use holm_storage::{op_kind, HolmStorage, IndexSlotBinding, RecordFilter};
use serde_json::{json, Value};

const SEED: &str = include_str!("../../../seeds/decision_journal.json");
const ISLAND_ID: &str = "decision_journal";
const ENTITY: &str = "decision_entry";
const RECORD_ID: &str = "rec_item113_delete_001";

// 2026-12-17T12:00:00+08:00 (UTC 04:00:00) — matches runtime_seeds_tests harness clock.
const NOW_MS: i64 = 1_797_480_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

fn parse_ir() -> holm_ir::IslandIr {
    serde_json::from_str(SEED).expect("decision_journal.json is valid IR")
}

/// Opens an isolated in-memory store, creates the island from the seed, and inserts one
/// decision row with a stable caller-chosen id (mirrors the QA record being edited).
fn storage_with_one_decision() -> HolmStorage {
    let ir = parse_ir();
    let storage = HolmStorage::open_in_memory().expect("open in-memory storage");
    storage
        .create_island(ISLAND_ID, &ir.meta.name, SEED, "item113 seed", NOW_MS)
        .expect("create island");

    let mut payload: BTreeMap<String, Value> = BTreeMap::new();
    payload.insert(
        "title".to_string(),
        Value::String("QA验证-选择周末集中复盘而非每日记录".to_string()),
    );
    payload.insert("status".to_string(), Value::String("pending".to_string()));
    payload.insert("certainty".to_string(), json!(72));
    payload.insert("impact".to_string(), json!(80));
    payload.insert("decided_at".to_string(), json!(NOW_MS));
    payload.insert("review_due_at".to_string(), json!(NOW_MS + 90 * 86_400_000));
    payload.insert(
        "initial_thesis".to_string(),
        Value::String("集中复盘更省注意力".to_string()),
    );
    payload.insert("actual_outcome".to_string(), Value::String("".to_string()));
    payload.insert("reflection".to_string(), Value::String("".to_string()));

    storage
        .seed_record_with_id(
            ISLAND_ID,
            ENTITY,
            RECORD_ID,
            1,
            payload,
            &IndexSlotBinding::empty(),
            NOW_MS,
        )
        .expect("seed decision record");
    storage
}

/// Resolves the `edit_decision` arena with `route_params.record_id = RECORD_ID` and returns
/// the resolved `dj_btn_delete` action binding.
fn resolve_delete_binding(
    ir: &holm_ir::IslandIr,
    storage: &HolmStorage,
) -> holm_runtime::ResolvedActionBinding {
    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);
    let mut route_params = BTreeMap::new();
    route_params.insert(
        "record_id".to_string(),
        HolmValue::Text(RECORD_ID.to_string()),
    );

    let arena = build_resolved_arena(
        ir,
        storage,
        ISLAND_ID,
        "edit_decision",
        &BTreeMap::new(),
        &route_params,
        clock,
        1,
        None,
    )
    .expect("resolve edit_decision arena");

    arena
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            FlatNodeKind::Button { action, .. } if node.ir_node_id == "dj_btn_delete" => {
                Some(action.clone())
            }
            _ => None,
        })
        .expect("dj_btn_delete button resolved in edit_decision")
}

#[test]
fn delete_button_resolves_concrete_record_id_and_confirm_spec() {
    let ir = parse_ir();
    let storage = storage_with_one_decision();
    let binding = resolve_delete_binding(&ir, &storage);

    assert_eq!(binding.action, "delete_decision");
    assert_eq!(
        binding.params.get("record_id"),
        Some(&HolmValue::Text(RECORD_ID.to_string())),
        "button params.record_id must evaluate to the route record id, not the raw template"
    );

    let confirm = binding
        .confirm
        .as_ref()
        .expect("delete_decision must carry its declarative confirm spec to the UI");
    assert_eq!(confirm.title, "删除这条选择记录？");
    assert_eq!(confirm.confirm_label.as_deref(), Some("删除"));
    assert_eq!(confirm.cancel_label.as_deref(), Some("保留"));
    assert!(confirm.destructive, "delete is destructive");
}

#[test]
fn delete_decision_with_resolved_params_soft_deletes_and_writes_oplog() {
    let ir = parse_ir();
    let storage = storage_with_one_decision();
    let binding = resolve_delete_binding(&ir, &storage);

    // The FFI/Swift layer maps resolved `binding.params` into `ActionInvocation.args`.
    // Mirror that exactly: args are the concrete evaluated values from the button.
    let args = binding.params.clone();
    assert_eq!(
        args.get("record_id"),
        Some(&HolmValue::Text(RECORD_ID.to_string()))
    );

    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);
    let outcome = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: ISLAND_ID,
            action_id: "delete_decision",
            active_view_id: "edit_decision",
            args,
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("delete_decision executes");

    assert!(outcome.succeeded);
    assert!(outcome.mutated);
    assert!(
        outcome.had_delete,
        "delete_record step must flag had_delete"
    );
    assert!(
        outcome.toasts.iter().any(|t| t.message == "已删除记录"),
        "delete must surface the seed toast, got {:?}",
        outcome.toasts
    );

    // The live list query path must no longer return the row (deleted_at IS NULL filter).
    assert!(
        storage
            .get_record(ISLAND_ID, ENTITY, RECORD_ID)
            .expect("get_record query ok")
            .is_none(),
        "soft-deleted row must be hidden from the live record lookup"
    );

    // The tombstone must actually be persisted with deleted_at set.
    let include_deleted = RecordFilter {
        include_deleted: true,
        ..Default::default()
    };
    let rows = storage
        .list_records(ISLAND_ID, ENTITY, Some(&include_deleted))
        .expect("list records ok");
    let row = rows
        .iter()
        .find(|r| r.record_id == RECORD_ID)
        .expect("row still physically present after soft delete");
    assert_eq!(
        row.deleted_at,
        Some(NOW_MS),
        "deleted_at tombstone must be set"
    );

    // Exactly one record_delete oplog entry for this record (QA saw zero).
    let oplog = storage.list_oplog(ISLAND_ID, false).expect("oplog read ok");
    let deletes: Vec<_> = oplog
        .iter()
        .filter(|e| e.op_kind == op_kind::RECORD_DELETE)
        .collect();
    assert_eq!(
        deletes.len(),
        1,
        "expected exactly one record_delete oplog entry, got {deletes:?}"
    );
    assert!(
        deletes[0].payload_json.contains(RECORD_ID),
        "oplog payload must name the deleted record id: {}",
        deletes[0].payload_json
    );
}

#[test]
fn delete_decision_without_record_id_fails_instead_of_silently_noop() {
    let ir = parse_ir();
    let storage = storage_with_one_decision();
    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);

    // Guard against a regression where a missing/blank args.record_id silently does nothing
    // (the QA symptom at the storage layer). The runtime must surface RecordNotFound.
    let result = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: ISLAND_ID,
            action_id: "delete_decision",
            active_view_id: "edit_decision",
            args: BTreeMap::new(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    );
    assert!(
        result.is_err(),
        "missing record_id must error, not silently succeed"
    );

    // The row must still be present (cancel/abort preserves data).
    assert!(storage.get_record(ISLAND_ID, ENTITY, RECORD_ID).is_ok());
    assert!(storage
        .get_record(ISLAND_ID, ENTITY, RECORD_ID)
        .expect("row present")
        .is_some());
}
