//! FFI parity for the design-v2 model-driven pin flow.
//!
//! The model-facing `prepare_pin_mini_widget` tool parks an
//! `AgentPendingItem::PinMiniWidget`. The generic host confirmation entry point
//! `HolmEngine::confirm_agent_sandbox_preview` must accept that variant and run
//! `pin_lifecycle::commit_pin` (revision + Today Space row + provenance message).
//! Before the phase-c-16 fix it only destructured `SandboxPreview` and returned
//! `NotFound`, so the production iOS model-driven path could never commit.
//!
//! Totals are hand-computed from the fixed seed rows: caffeine 120 + 85 = 205 mg
//! (2 rows); ledger 28.5 + 6.0 + 45.0 = 79.5 元 (3 rows).

use std::collections::BTreeMap;

use holm_agent_bridge::pin_lifecycle::readback_pin;
use holm_ffi::{FfiAgentToolContext, HolmEngine};
use holm_ir::IslandIr;
use holm_runtime::ir_entity_binding;
use holm_storage::HolmStorage;
use serde_json::{json, Value};

const CAFFEINE_SEED: &str = include_str!("../../../seeds/caffeine_tracker.json");
const LEDGER_SEED: &str = include_str!("../../../seeds/daily_ledger.json");

// Fixed clock = 2025-12-22 12:00 +08:00, aligned with the seeded timestamps.
const NOW_MS: i64 = 1_766_376_000_000;
const TZ_OFFSET_SECS: i32 = 28_800;

fn ffi_ctx(session_id: Option<String>) -> FfiAgentToolContext {
    FfiAgentToolContext {
        active_island_id: Some("caffeine_tracker".to_string()),
        focused_node_id: None,
        focused_record_id: None,
        attached_image_ref: None,
        allowed_export_roots: vec![],
        session_id,
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
        locale: "zh-Hans".to_string(),
        run_mutation_count: 0,
        platform_uses_file_picker: true,
        user_turn_text: None,
        user_turn_has_image: false,
    }
}

fn seed_record(
    storage: &HolmStorage,
    island_id: &str,
    entity: &str,
    record_id: &str,
    fields: BTreeMap<String, Value>,
    created_at: i64,
) {
    let head = storage
        .get_head_revision(island_id)
        .expect("head revision for seeding");
    let ir: IslandIr = serde_json::from_str(&head.ir_json).expect("parse seed IR");
    let binding = ir_entity_binding(&ir, entity);
    storage
        .seed_record_with_id(
            island_id,
            entity,
            record_id,
            head.schema_rev,
            fields,
            &binding,
            created_at,
        )
        .expect("seed record");
}

fn canonical_pin_args() -> String {
    json!({
        "target_island_id": "caffeine_tracker",
        "title": "咖啡因与花销对比",
        "tile_span": "2",
        "sort_order": 3,
        "show_live_vector": false,
        "metrics": [
            {"label": "咖啡因总量", "unit": "mg", "island_id": "caffeine_tracker",
             "entity": "entry", "fn": "sum", "field": "mg"},
            {"label": "花销总额", "unit": "元", "island_id": "daily_ledger",
             "entity": "transaction", "fn": "sum", "field": "amount"}
        ]
    })
    .to_string()
}

#[test]
fn model_driven_pin_miniywidget_confirms_through_generic_sandbox_confirm() {
    let dir = std::env::temp_dir().join(format!("holm-r7-pin-ffi-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("holm-r7.db");
    let db_str = db_path.to_string_lossy().to_string();

    let engine = HolmEngine::open(db_str.clone()).expect("open engine");
    engine
        .install_seed_if_empty(CAFFEINE_SEED.to_string())
        .expect("install caffeine seed");
    engine
        .install_seed_if_empty(LEDGER_SEED.to_string())
        .expect("install ledger seed");

    // Seed the five fixed rows through a direct storage handle (same proven
    // path as the eval engine), then drop it so the engine connection sees them.
    {
        let storage = HolmStorage::open(&db_path).expect("open seeding storage");

        let mut caf1 = BTreeMap::new();
        caf1.insert("drink".to_string(), json!("冰美式"));
        caf1.insert("mg".to_string(), json!(120.0));
        caf1.insert("size_ml".to_string(), json!(350.0));
        caf1.insert("taken_at".to_string(), json!(1_766_372_400_000_i64));
        caf1.insert("note".to_string(), json!(""));
        seed_record(
            &storage,
            "caffeine_tracker",
            "entry",
            "caf_seed_1",
            caf1,
            1_766_372_400_000,
        );

        let mut caf2 = BTreeMap::new();
        caf2.insert("drink".to_string(), json!("热拿铁"));
        caf2.insert("mg".to_string(), json!(85.0));
        caf2.insert("size_ml".to_string(), json!(300.0));
        caf2.insert("taken_at".to_string(), json!(1_766_286_000_000_i64));
        caf2.insert("note".to_string(), json!(""));
        seed_record(
            &storage,
            "caffeine_tracker",
            "entry",
            "caf_seed_2",
            caf2,
            1_766_286_000_000,
        );

        let mut led1 = BTreeMap::new();
        led1.insert("title".to_string(), json!("午餐"));
        led1.insert("amount".to_string(), json!(28.5));
        led1.insert("kind".to_string(), json!("expense"));
        led1.insert("category".to_string(), json!("餐饮"));
        led1.insert("spent_at".to_string(), json!(1_766_376_000_000_i64));
        led1.insert("note".to_string(), json!("常去的面馆"));
        seed_record(
            &storage,
            "daily_ledger",
            "transaction",
            "rec_seed_1",
            led1,
            1_766_376_000_000,
        );

        let mut led2 = BTreeMap::new();
        led2.insert("title".to_string(), json!("地铁"));
        led2.insert("amount".to_string(), json!(6.0));
        led2.insert("kind".to_string(), json!("expense"));
        led2.insert("category".to_string(), json!("交通"));
        led2.insert("spent_at".to_string(), json!(1_766_289_600_000_000_i64));
        led2.insert("note".to_string(), json!(""));
        seed_record(
            &storage,
            "daily_ledger",
            "transaction",
            "rec_seed_2",
            led2,
            1_766_289_600_000,
        );

        let mut led3 = BTreeMap::new();
        led3.insert("title".to_string(), json!("电影"));
        led3.insert("amount".to_string(), json!(45.0));
        led3.insert("kind".to_string(), json!("expense"));
        led3.insert("category".to_string(), json!("娱乐"));
        led3.insert("spent_at".to_string(), json!(1_766_203_200_000_000_i64));
        led3.insert("note".to_string(), json!(""));
        seed_record(
            &storage,
            "daily_ledger",
            "transaction",
            "rec_seed_3",
            led3,
            1_766_203_200_000,
        );
    }

    // A real host session backs the provenance message (FK satisfied), and the
    // FFI context carries it so the bridge threads it into the commit spec.
    let session = engine
        .create_agent_session(None, "ffi pin parity session".to_string(), NOW_MS)
        .expect("create session");
    let session_id = session.session_id.clone();

    let revs_before = engine
        .list_revisions("caffeine_tracker".to_string())
        .expect("revisions before prepare")
        .len();

    // --- Prepare via the production model tool through the FFI dispatch. ---
    let prepared = engine
        .dispatch_agent_tool(
            ffi_ctx(Some(session_id.clone())),
            "prepare_pin_mini_widget".to_string(),
            canonical_pin_args(),
        )
        .expect("dispatch prepare");
    assert!(
        prepared.ok,
        "prepare must succeed: {:?}",
        prepared.error_code
    );
    let preview_id = prepared.preview_id.expect("preview_id");
    assert_eq!(prepared.tool_name, "prepare_pin_mini_widget");

    // Prepare is strictly read-only: no new revision and no message yet.
    assert_eq!(
        engine
            .list_revisions("caffeine_tracker".to_string())
            .expect("revisions after prepare")
            .len(),
        revs_before,
        "prepare must not write a revision"
    );
    assert_eq!(
        engine
            .list_agent_messages(session_id.clone())
            .expect("messages")
            .len(),
        0,
        "prepare must not write an agent message"
    );

    // --- The phase-c-16 fix: generic confirm accepts PinMiniWidget. ---
    let committed = engine
        .confirm_agent_sandbox_preview(preview_id.clone(), NOW_MS + 1_000)
        .expect("generic confirm must commit PinMiniWidget");
    assert_eq!(committed.island_id, "caffeine_tracker");
    assert!(!committed.is_create);
    assert!(!committed.rev_id.is_empty());

    // The pending item is consumed: confirming the same id again is NotFound.
    let second = engine.confirm_agent_sandbox_preview(preview_id, NOW_MS + 2_000);
    assert!(second.is_err(), "double confirm must fail");

    // Exactly one new revision and one provenance message in the host session.
    assert_eq!(
        engine
            .list_revisions("caffeine_tracker".to_string())
            .expect("revisions after confirm")
            .len(),
        revs_before + 1
    );
    let messages = engine
        .list_agent_messages(session_id.clone())
        .expect("messages after");
    assert_eq!(messages.len(), 1);

    // The Today Space row carries the model/host-supplied layout.
    let pins = engine.list_today_space_pins().expect("list pins");
    let pin = pins
        .iter()
        .find(|p| p.island_id == "caffeine_tracker")
        .expect("caffeine pin row");
    assert_eq!(pin.tile_span, "2");
    assert_eq!(pin.sort_order, 3);
    assert!(!pin.show_live_vector);

    // --- Formal SQLite readback: values + provenance + counts. ---
    let readback = {
        let storage = HolmStorage::open(&db_path).expect("open readback storage");
        readback_pin(&storage, "caffeine_tracker", Some(&session_id)).expect("readback pin")
    };
    assert_eq!(readback.revision_count, revs_before + 1);
    assert_eq!(readback.message_count, 1);
    assert!(readback.ui_meta_message_id.is_some());
    let pin_row = readback.pin_row.expect("formal pin row");
    assert_eq!(pin_row.tile_span, "2");
    assert_eq!(pin_row.sort_order, 3);
    assert!(!pin_row.show_live_vector);

    let caf_card = readback
        .cards
        .iter()
        .find(|c| c.label == "咖啡因总量")
        .expect("caffeine card");
    assert_eq!(caf_card.value, "205", "hand-computed caffeine total");
    let ledger_card = readback
        .cards
        .iter()
        .find(|c| c.label == "花销总额")
        .expect("ledger card");
    assert_eq!(ledger_card.value, "79.5", "hand-computed ledger total");

    assert_eq!(readback.provenance.len(), 2);
    let caf_prov = readback
        .provenance
        .iter()
        .find(|p| p.field.as_deref() == Some("mg"))
        .expect("mg provenance");
    assert_eq!(caf_prov.fn_name, "sum");
    assert_eq!(caf_prov.matched_rows, 2);
    assert_eq!(caf_prov.island_id, "caffeine_tracker");
    let ledger_prov = readback
        .provenance
        .iter()
        .find(|p| p.field.as_deref() == Some("amount"))
        .expect("amount provenance");
    assert_eq!(ledger_prov.fn_name, "sum");
    assert_eq!(ledger_prov.matched_rows, 3);
    assert_eq!(ledger_prov.island_id, "daily_ledger");

    // --- Cancel/discard of a fresh preview writes nothing. ---
    let again = engine
        .dispatch_agent_tool(
            ffi_ctx(Some(session_id.clone())),
            "prepare_pin_mini_widget".into(),
            canonical_pin_args(),
        )
        .expect("second prepare");
    let cancel_id = again.preview_id.expect("second preview id");
    assert!(engine
        .discard_agent_sandbox_preview(cancel_id.clone())
        .expect("discard returns bool"));
    assert!(!engine
        .discard_agent_sandbox_preview(cancel_id)
        .expect("second discard is false, not an error"));

    let after_cancel = {
        let storage = HolmStorage::open(&db_path).expect("open post-cancel storage");
        readback_pin(&storage, "caffeine_tracker", Some(&session_id)).expect("readback")
    };
    assert_eq!(
        after_cancel.revision_count,
        revs_before + 1,
        "cancel adds no revision"
    );
    assert_eq!(after_cancel.message_count, 1, "cancel adds no message");
    assert_eq!(after_cancel.pin_row.as_ref().unwrap().sort_order, 3);

    let _ = std::fs::remove_dir_all(&dir);
}
