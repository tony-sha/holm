//! Round-7 P1-3 lifecycle + mutation-discrimination tests for the real
//! design-v2 pin path (`prepare_pin_mini_widget` -> explicit confirm -> formal
//! SQLite readback).
//!
//! These tests are deliberately strict so they go RED if the implementation:
//!   * commits an EMPTY operation (zero grounded metrics / empty provenance), or
//!   * writes only the source island home-page revision and skips the
//!     `today_space_pins` row (the "only modifies the island home page" defect).
//!
//! The clock is fixed and every expected total is hand-computed from the known
//! mg / amount values below. `taken_at` (caffeine) and `spent_at` (ledger) are
//! the bound `idx_ts_1` columns, so all-time sums are independent of the run
//! wall clock.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use holm_agent_bridge::pin_lifecycle;
use holm_agent_bridge::{dispatch_agent_tool, AgentPendingItem, AgentToolContext, AgentToolState};
use holm_ir::IslandIr;
use holm_runtime::ir_entity_binding;
use holm_storage::HolmStorage;
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_200_000_000; // 2025-12-20 11:06:40 UTC+8 (fixed)
const TZ_OFFSET_SECS: i32 = 28_800;

/// 2025-12 timestamps (the seeded data calendar, distinct from the live eval
/// clock). All-time windows are used for the pin totals so the assertions are
/// wall-clock independent.
const CAF_1: i64 = 1_766_372_400_000; // 120 mg
const CAF_2: i64 = 1_766_286_000_000; // 85 mg
const LED_1: i64 = 1_766_376_000_000; // 28.5
const LED_2: i64 = 1_766_289_600_000; // 6.0
const LED_3: i64 = 1_766_203_200_000; // 45.0

struct TempDb {
    path: PathBuf,
}

impl TempDb {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "holm_r7_pin_{tag}_{pid}_{n}.sqlite",
            pid = std::process::id()
        ));
        for ext in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{ext}", path.display()));
        }
        Self { path }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for ext in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{ext}", self.path.display()));
        }
    }
}

fn ctx() -> AgentToolContext {
    AgentToolContext {
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
        locale: "zh-Hans".to_string(),
        ..AgentToolContext::default()
    }
}

fn seed_island(storage: &HolmStorage, id: &str, file: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../seeds")
        .join(file);
    let raw = fs::read_to_string(&path).expect("read seed");
    let v: Value = serde_json::from_str(&raw).expect("parse seed");
    let name = v["meta"]["name"].as_str().unwrap_or(id);
    storage
        .create_island(id, name, &raw, "r7-pin-seed", NOW_MS - 86_400_000)
        .unwrap_or_else(|e| panic!("create {id}: {e}"));
}

fn seed_row(storage: &HolmStorage, island: &str, entity: &str, fields: Value) {
    let head = storage
        .get_head_revision(island)
        .unwrap_or_else(|e| panic!("head {island}: {e}"));
    let ir: IslandIr = serde_json::from_str(&head.ir_json).expect("parse ir");
    let binding = ir_entity_binding(&ir, entity);
    let payload: std::collections::BTreeMap<String, Value> = fields
        .as_object()
        .expect("fields object")
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    storage
        .insert_record(island, entity, head.schema_rev, payload, &binding, NOW_MS)
        .unwrap_or_else(|e| panic!("insert {island}/{entity}: {e}"));
}

/// Formal file-backed DB with the two source islands and the hand-known rows.
fn pin_db(tag: &str) -> (TempDb, HolmStorage) {
    let db = TempDb::new(tag);
    let storage = HolmStorage::open(&db.path).expect("open formal sqlite");
    seed_island(&storage, "caffeine_tracker", "caffeine_tracker.json");
    seed_island(&storage, "daily_ledger", "daily_ledger.json");

    seed_row(
        &storage,
        "caffeine_tracker",
        "entry",
        json!({"drink":"latte","mg":120.0,"taken_at":CAF_1,"note":""}),
    );
    seed_row(
        &storage,
        "caffeine_tracker",
        "entry",
        json!({"drink":"espresso","mg":85.0,"taken_at":CAF_2,"note":""}),
    );
    seed_row(
        &storage,
        "daily_ledger",
        "transaction",
        json!({"title":"lunch","amount":28.5,"kind":"expense","category":"餐饮","spent_at":LED_1,"note":""}),
    );
    seed_row(
        &storage,
        "daily_ledger",
        "transaction",
        json!({"title":"metro","amount":6.0,"kind":"expense","category":"交通","spent_at":LED_2,"note":""}),
    );
    seed_row(
        &storage,
        "daily_ledger",
        "transaction",
        json!({"title":"game","amount":45.0,"kind":"expense","category":"娱乐","spent_at":LED_3,"note":""}),
    );
    (db, storage)
}

fn comparison_args(session_id: &str) -> Value {
    json!({
        "target_island_id": "caffeine_tracker",
        "title": "咖啡因与花销对比",
        "session_id": session_id,
        "tile_span": "2",
        "sort_order": 3,
        "metrics": [
            {"label": "咖啡因总量", "unit": "mg",
             "island_id": "caffeine_tracker", "entity": "entry",
             "fn": "sum", "field": "mg"},
            {"label": "花销总额", "unit": "元",
             "island_id": "daily_ledger", "entity": "transaction",
             "fn": "sum", "field": "amount"}
        ]
    })
}

fn prepare(
    storage: &HolmStorage,
    state: &mut AgentToolState,
    args: Value,
) -> holm_agent_bridge::AgentToolOutput {
    dispatch_agent_tool(
        storage,
        state,
        &ctx(),
        "prepare_pin_mini_widget",
        &args.to_string(),
    )
}

fn pending_spec(state: &mut AgentToolState, preview_id: &str) -> pin_lifecycle::PinCommitSpec {
    match state
        .pending
        .remove(preview_id)
        .expect("pending preview exists")
    {
        AgentPendingItem::PinMiniWidget { spec } => spec,
        other => panic!("expected PinMiniWidget, got {other:?}"),
    }
}

#[test]
fn r7_pin_prepare_passes_gates_with_real_hand_computed_values() {
    let (_db, storage) = pin_db("prepare");
    let session = storage
        .create_agent_session(Some("caffeine_tracker"), "pin test", NOW_MS)
        .unwrap();
    let mut state = AgentToolState::new();

    let out = prepare(&storage, &mut state, comparison_args(&session.session_id));
    assert!(
        out.ok,
        "prepare must succeed: code={:?} payload={}",
        out.error_code, out.payload_json
    );
    assert_eq!(out.error_code, None);
    let pid = out.preview_id.clone().expect("preview_id");
    assert!(pid.starts_with("prev_"));

    let p: Value = serde_json::from_str(&out.payload_json).expect("payload json");
    assert_eq!(p["pin_preview_gate"].as_str(), Some("pass"));
    assert_eq!(p["gates"]["gate_1_4"].as_str(), Some("pass"));

    // Real values computed from the known rows, never placeholders.
    let prov = p["provenance"].as_array().expect("provenance array");
    assert_eq!(prov.len(), 2);
    assert_eq!(prov[0]["label"].as_str(), Some("咖啡因总量"));
    assert_eq!(prov[0]["value"].as_str(), Some("205")); // 120 + 85
    assert_eq!(prov[0]["unit"].as_str(), Some("mg"));
    assert_eq!(prov[0]["island_id"].as_str(), Some("caffeine_tracker"));
    assert_eq!(prov[0]["entity"].as_str(), Some("entry"));
    assert_eq!(prov[0]["fn_name"].as_str(), Some("sum"));
    assert_eq!(prov[0]["field"].as_str(), Some("mg"));
    assert_eq!(prov[0]["window"].as_str(), Some("all"));
    assert_eq!(prov[0]["matched_rows"].as_u64(), Some(2));
    assert_eq!(prov[1]["label"].as_str(), Some("花销总额"));
    assert_eq!(prov[1]["value"].as_str(), Some("79.5")); // 28.5 + 6 + 45
    assert_eq!(prov[1]["island_id"].as_str(), Some("daily_ledger"));
    assert_eq!(prov[1]["entity"].as_str(), Some("transaction"));
    assert_eq!(prov[1]["field"].as_str(), Some("amount"));
    assert_eq!(prov[1]["matched_rows"].as_u64(), Some(3));

    // The parked pending item carries the same spec.
    let spec = pending_spec(&mut state, &pid);
    assert_eq!(spec.target_island_id, "caffeine_tracker");
    let spec_payload: Value = serde_json::from_str(&spec.payload_json).unwrap();
    assert_eq!(spec_payload["provenance"].as_array().unwrap().len(), 2);
}

#[test]
fn r7_pin_preview_and_cancel_write_zero_revisions_pins_or_messages() {
    let (_db, storage) = pin_db("cancel");
    let session = storage
        .create_agent_session(Some("caffeine_tracker"), "pin cancel", NOW_MS)
        .unwrap();
    let mut state = AgentToolState::new();

    let base_revs = storage.list_revisions("caffeine_tracker").unwrap().len();
    assert_eq!(storage.list_today_space_pins().unwrap().len(), 0);
    assert_eq!(
        storage
            .list_agent_messages(&session.session_id)
            .unwrap()
            .len(),
        0
    );

    let out = prepare(&storage, &mut state, comparison_args(&session.session_id));
    assert!(out.ok, "prepare: {:?} {}", out.error_code, out.payload_json);
    let pid = out.preview_id.clone().unwrap();

    // Preparation is read-only against formal SQLite.
    assert_eq!(
        storage.list_revisions("caffeine_tracker").unwrap().len(),
        base_revs
    );
    assert_eq!(storage.list_today_space_pins().unwrap().len(), 0);
    assert_eq!(
        storage
            .list_agent_messages(&session.session_id)
            .unwrap()
            .len(),
        0
    );
    let rb = pin_lifecycle::readback_pin(&storage, "caffeine_tracker", Some(&session.session_id))
        .unwrap();
    assert!(rb.pin_row.is_none(), "no pin row before confirm");
    assert_eq!(rb.revision_count, base_revs);
    let pin_cards_before: Vec<&str> = rb
        .cards
        .iter()
        .filter(|c| c.id.starts_with("pin_metric"))
        .map(|c| c.id.as_str())
        .collect();
    assert!(
        pin_cards_before.is_empty(),
        "no pin-managed card committed before confirm: {pin_cards_before:?}"
    );

    // Cancel/discard removes only the in-memory pending item.
    let removed = state.pending.remove(&pid).is_some();
    assert!(removed);
    assert!(!state.pending.contains_key(&pid));

    // Still zero writes after cancel.
    assert_eq!(
        storage.list_revisions("caffeine_tracker").unwrap().len(),
        base_revs
    );
    assert_eq!(storage.list_today_space_pins().unwrap().len(), 0);
    assert_eq!(
        storage
            .list_agent_messages(&session.session_id)
            .unwrap()
            .len(),
        0
    );

    // The cancelled id can never be confirmed.
    assert!(state.pending.remove(&pid).is_none());
}

#[test]
fn r7_pin_confirm_writes_revision_pin_message_and_readback_matches() {
    let (_db, storage) = pin_db("confirm");
    let session = storage
        .create_agent_session(Some("caffeine_tracker"), "pin confirm", NOW_MS)
        .unwrap();
    let mut state = AgentToolState::new();

    let base_revs = storage.list_revisions("caffeine_tracker").unwrap().len();

    let out = prepare(&storage, &mut state, comparison_args(&session.session_id));
    assert!(out.ok, "prepare: {:?} {}", out.error_code, out.payload_json);
    let pid = out.preview_id.clone().unwrap();
    let spec = pending_spec(&mut state, &pid);

    // Explicit confirmation performs the three domain writes.
    let receipt = pin_lifecycle::commit_pin(&storage, &spec, NOW_MS).expect("commit pin");
    assert_eq!(receipt.write_counts.revision_rows, 1);
    assert_eq!(receipt.write_counts.today_space_pin_rows, 1);
    assert_eq!(receipt.write_counts.agent_message_rows, 1);
    assert_eq!(receipt.write_counts.agent_session_rows, 0); // session pre-created
    assert_eq!(receipt.pin.island_id, "caffeine_tracker");
    assert_eq!(receipt.pin.tile_span, "2");
    assert_eq!(receipt.pin.sort_order, 3);
    assert_eq!(receipt.pin.pinned_at, NOW_MS);

    // Independent formal-SQLite counts.
    let revs = storage.list_revisions("caffeine_tracker").unwrap();
    assert_eq!(revs.len(), base_revs + 1, "exactly one new revision");
    let pins = storage.list_today_space_pins().unwrap();
    assert_eq!(pins.len(), 1, "exactly one Today Space pin row");
    assert_eq!(pins[0].island_id, "caffeine_tracker");
    let msgs = storage.list_agent_messages(&session.session_id).unwrap();
    assert_eq!(msgs.len(), 1, "exactly one provenance message");
    assert_eq!(
        msgs[0].tool_name.as_deref(),
        Some("prepare_pin_mini_widget")
    );

    // Read back the card source + values from the committed head IR.
    let rb = pin_lifecycle::readback_pin(&storage, "caffeine_tracker", Some(&session.session_id))
        .expect("readback");
    assert!(rb.pin_row.is_some());
    assert_eq!(rb.revision_count, base_revs + 1);
    assert_eq!(rb.message_count, 1);
    assert_eq!(
        rb.ui_meta_message_id.as_deref(),
        Some(msgs[0].message_id.as_str())
    );

    let labels: Vec<&str> = rb.cards.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.contains(&"咖啡因总量"), "cards: {labels:?}");
    assert!(labels.contains(&"花销总额"), "cards: {labels:?}");
    let caf_card = rb.cards.iter().find(|c| c.label == "咖啡因总量").unwrap();
    assert_eq!(caf_card.value, "205");
    let spend_card = rb.cards.iter().find(|c| c.label == "花销总额").unwrap();
    assert_eq!(spend_card.value, "79.5");

    // Provenance round-trips through ui_meta_json with source mapping.
    assert_eq!(rb.provenance.len(), 2);
    assert_eq!(rb.provenance[0].island_id, "caffeine_tracker");
    assert_eq!(rb.provenance[0].entity, "entry");
    assert_eq!(rb.provenance[0].field.as_deref(), Some("mg"));
    assert_eq!(rb.provenance[0].matched_rows, 2);
    assert_eq!(rb.provenance[1].island_id, "daily_ledger");
    assert_eq!(rb.provenance[1].entity, "transaction");
    assert_eq!(rb.provenance[1].matched_rows, 3);
}

#[test]
fn r7_pin_empty_metrics_and_empty_commit_are_rejected() {
    let (_db, storage) = pin_db("empty");
    let mut state = AgentToolState::new();

    // Zero metrics -> explicit error, no pending preview.
    let out = prepare(
        &storage,
        &mut state,
        json!({"target_island_id":"caffeine_tracker","title":"空卡","metrics":[]}),
    );
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("METRICS_REQUIRED"));
    assert!(state.pending.is_empty());

    // Missing target -> MISSING_ARG.
    let out = prepare(&storage, &mut state, json!({"metrics":[]}));
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("MISSING_ARG"));

    // A hand-built spec with empty provenance must never commit (the "empty
    // operation" mutation is rejected at the commit boundary).
    let empty_spec = pin_lifecycle::PinCommitSpec {
        target_island_id: "caffeine_tracker".to_string(),
        summary: "empty".to_string(),
        payload_json: "{\"widget_kind\":\"metric_card\",\"target_island_id\":\"caffeine_tracker\",\
            \"title\":\"空\",\"preview_node\":{\"id\":\"p\",\"type\":\"metric_card\",\"label\":\"\",\"value\":\"0\"},\
            \"pin_node\":{\"id\":\"n\",\"type\":\"metric_card\",\"label\":\"\",\"value\":\"0\"},\
            \"provenance\":[]}"
            .to_string(),
        candidate_ir_json: "{\"meta\":{\"island_id\":\"caffeine_tracker\"},\"views\":{}}".to_string(),
        patch_json: "{\"summary\":\"empty\",\"ops\":[]}".to_string(),
        session_id: None,
        sort_order: 0,
        tile_span: "1".to_string(),
        show_live_vector: false,
    };
    let err = pin_lifecycle::commit_pin(&storage, &empty_spec, NOW_MS)
        .expect_err("empty provenance commit must be rejected");
    assert_eq!(err.code, "EMPTY_PIN_OPERATION");
    // Nothing written by the rejected empty commit.
    assert_eq!(storage.list_today_space_pins().unwrap().len(), 0);
}

#[test]
fn r7_pin_unknown_filter_and_missing_field_return_stable_codes() {
    let (_db, storage) = pin_db("errors");
    let mut state = AgentToolState::new();

    // Unknown filter key is never silently dropped.
    let bad_key = json!({
        "target_island_id":"caffeine_tracker",
        "title":"bad filter",
        "metrics":[{"label":"x","island_id":"caffeine_tracker","entity":"entry",
                    "fn":"sum","field":"mg","where":{"mg":1}}]
    });
    let out = prepare(&storage, &mut state, bad_key);
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("UNKNOWN_FILTER_KEY"));
    assert!(state.pending.is_empty());

    // Numeric fn without field -> FIELD_REQUIRED, never a fabricated zero.
    let no_field = json!({
        "target_island_id":"caffeine_tracker",
        "title":"no field",
        "metrics":[{"label":"x","island_id":"caffeine_tracker","entity":"entry","fn":"sum"}]
    });
    let out = prepare(&storage, &mut state, no_field);
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("FIELD_REQUIRED"));
    assert!(state.pending.is_empty());

    // Unparseable window -> INVALID_WINDOW.
    let bad_window = json!({
        "target_island_id":"caffeine_tracker",
        "title":"bad window",
        "metrics":[{"label":"x","island_id":"caffeine_tracker","entity":"entry",
                    "fn":"count","window":"next_fortnight"}]
    });
    let out = prepare(&storage, &mut state, bad_window);
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("INVALID_WINDOW"));
    assert!(state.pending.is_empty());
}

#[test]
fn r7_pin_home_revision_alone_does_not_satisfy_today_space_contract() {
    // Characterizes the "only modifies the island home page" mutation: a bare
    // revision commit leaves NO Today Space row, so readback must report no pin.
    let (_db, storage) = pin_db("home-only");
    let base = storage.list_revisions("caffeine_tracker").unwrap().len();
    let ir = storage
        .get_head_revision("caffeine_tracker")
        .unwrap()
        .ir_json;
    storage
        .commit_revision(
            "caffeine_tracker",
            None,
            &ir,
            Some("{\"summary\":\"home only\",\"ops\":[]}"),
            "home-only mutation",
            true,
            NOW_MS,
        )
        .unwrap();
    assert_eq!(
        storage.list_revisions("caffeine_tracker").unwrap().len(),
        base + 1
    );

    let rb = pin_lifecycle::readback_pin(&storage, "caffeine_tracker", None).unwrap();
    assert!(
        rb.pin_row.is_none(),
        "a home-page revision without upsert_today_space_pin must NOT count as a pin"
    );
}
