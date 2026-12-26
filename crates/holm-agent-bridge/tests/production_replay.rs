//! Production-engine regression for the eight AR-integration eval cases.
//!
//! Every applicable captured call is replayed through the *candidate-built*
//! production Rust engine (`dispatch_agent_tool` from `holm-agent-bridge`) on a
//! unique **file-backed formal SQLite database** (`HolmStorage::open`, migrations
//! applied, `user_version = 8`). Writes are read back through the production
//! read API (`get_record` / `list_records`), never through the eval's Python
//! sandbox. Synthetic eval ids are remapped to the ULIDs `insert_record` mints,
//! exactly as the real App keys rows.
//!
//! Provenance:
//! - candidate source: commit 81cd22345d6ed13636e0d8885681ad01adc8759d (Rust tree
//!   identical at HEAD e213c5a for `crates/`); built locally with cargo.
//! - schema: holm-storage migrations, `PRAGMA user_version = 8`.
//! - executor: `holm_agent_bridge::dispatch_agent_tool`.
//! - writer source: `HolmStorage::{insert_record, update_record, soft_delete_record,
//!   restore_record}` reached by the dispatch handlers.
//!
//! These tests encode the *original golden acceptance semantics* from
//! `tests/agent-eval/golden_cases.json` (G12/G14/G17/G18/G19/G20/G21) without
//! weakening them; they pin the state-execution and normalization layers that the
//! pure-Python 24/32 evaluator reimplements.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use holm_agent_bridge::{
    dispatch_agent_tool, normalize_output, undo_agent_action, AgentPendingItem, AgentToolContext,
    AgentToolState, NormalizeContext,
};
use holm_ir::IslandIr;
use holm_runtime::ir_entity_binding;
use holm_storage::HolmStorage;
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_200_000_000;
const TZ_OFFSET_SECS: i32 = 28_800;

/// Unique file-backed formal DB per test; removed on drop (wal/shm too).
struct TempDb {
    path: PathBuf,
}

impl TempDb {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "holm_prod_replay_{tag}_{pid}_{n}.sqlite",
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

struct Harness {
    // Declaration order is drop order: storage closes before `_db` unlinks.
    storage: HolmStorage,
    state: AgentToolState,
    _db: TempDb,
    lunch: String,
    metro: String,
    caf1: String,
    caf2: String,
}

impl Harness {
    fn new(tag: &str) -> Self {
        let db = TempDb::new(tag);
        let storage = HolmStorage::open(&db.path).expect("open file-backed formal SQLite");
        install_all_seeds(&storage);

        // G17-G20 golden seed rows for daily_ledger/transaction.
        let lunch = seed_row(
            &storage,
            "daily_ledger",
            "transaction",
            json!({
                "title": "午餐",
                "amount": 28.5,
                "kind": "expense",
                "category": "餐饮",
                "spent_at": 1_766_376_000_000_i64,
                "note": "常去的面馆"
            }),
            NOW_MS - 86_400_000,
        );
        let metro = seed_row(
            &storage,
            "daily_ledger",
            "transaction",
            json!({
                "title": "地铁",
                "amount": 6.0,
                "kind": "expense",
                "category": "交通",
                "spent_at": 1_766_289_600_000_i64,
                "note": ""
            }),
            NOW_MS - 86_400_000,
        );

        // G14 golden seed rows for caffeine_tracker/entry.
        let caf1 = seed_row(
            &storage,
            "caffeine_tracker",
            "entry",
            json!({
                "drink": "冰美式",
                "mg": 120.0,
                "size_ml": 350.0,
                "taken_at": 1_766_372_400_000_i64,
                "note": ""
            }),
            NOW_MS - 86_400_000,
        );
        let caf2 = seed_row(
            &storage,
            "caffeine_tracker",
            "entry",
            json!({
                "drink": "热拿铁",
                "mg": 85.0,
                "size_ml": 300.0,
                "taken_at": 1_766_286_000_000_i64,
                "note": ""
            }),
            NOW_MS - 86_400_000,
        );

        Self {
            storage,
            state: AgentToolState::new(),
            _db: db,
            lunch,
            metro,
            caf1,
            caf2,
        }
    }

    fn dispatch(
        &mut self,
        tool: &str,
        args: Value,
        ctx: &AgentToolContext,
    ) -> holm_agent_bridge::AgentToolOutput {
        let args_json = serde_json::to_string(&args).expect("args serialize");
        dispatch_agent_tool(&self.storage, &mut self.state, ctx, tool, &args_json)
    }

    fn payload(out: &holm_agent_bridge::AgentToolOutput) -> Value {
        serde_json::from_str(&out.payload_json).expect("payload json")
    }

    fn transaction_count(&self) -> usize {
        self.storage
            .list_records("daily_ledger", "transaction", None)
            .expect("list transactions")
            .len()
    }

    fn caffeine_count(&self) -> usize {
        self.storage
            .list_records("caffeine_tracker", "entry", None)
            .expect("list caffeine entries")
            .len()
    }
}

fn ctx(
    island: Option<&str>,
    prompt: &str,
    focus: Option<&str>,
    mutation_count: u32,
) -> AgentToolContext {
    AgentToolContext {
        active_island_id: island.map(str::to_string),
        focused_node_id: focus.map(str::to_string),
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
        locale: "zh-Hans".to_string(),
        run_mutation_count: mutation_count,
        user_turn_text: Some(prompt.to_string()),
        ..AgentToolContext::default()
    }
}

fn install_all_seeds(storage: &HolmStorage) {
    let seeds_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../seeds");
    let mut paths: Vec<PathBuf> = fs::read_dir(&seeds_dir)
        .expect("seeds dir")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    for path in paths {
        let raw = fs::read_to_string(&path).expect("read seed");
        let v: Value = serde_json::from_str(&raw).expect("parse seed");
        let id = v["meta"]["island_id"]
            .as_str()
            .unwrap_or_else(|| panic!("seed missing meta.island_id: {}", path.display()));
        let name = v["meta"]["name"].as_str().unwrap_or(id);
        if storage.get_head_revision(id).is_ok() {
            continue;
        }
        storage
            .create_island(
                id,
                name,
                &raw,
                "production replay seed",
                NOW_MS - 86_400_000,
            )
            .unwrap_or_else(|e| panic!("create island {id}: {e}"));
    }
}

/// Insert one golden seed row through the production `insert_record` path and
/// return the minted ULID (the real App keys rows by ULID).
fn seed_row(
    storage: &HolmStorage,
    island: &str,
    entity: &str,
    fields: Value,
    now_ms: i64,
) -> String {
    let head = storage
        .get_head_revision(island)
        .unwrap_or_else(|e| panic!("head revision for {island}: {e}"));
    let ir: IslandIr = serde_json::from_str(&head.ir_json).expect("parse seed IR");
    let binding = ir_entity_binding(&ir, entity);
    let payload: BTreeMap<String, Value> = fields
        .as_object()
        .expect("seed fields object")
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    storage
        .insert_record(island, entity, head.schema_rev, payload, &binding, now_ms)
        .unwrap_or_else(|e| panic!("insert seed {island}/{entity}: {e}"))
        .record_id
}

/// Recursive JSON node lookup by `id` (views/children are maps or arrays after
/// normalization; this is shape-agnostic).
fn find_node<'a>(value: &'a Value, id: &str) -> Option<&'a Value> {
    if let Some(obj) = value.as_object() {
        if obj.get("id").and_then(Value::as_str) == Some(id) {
            return Some(value);
        }
        for child in obj.values() {
            if let Some(found) = find_node(child, id) {
                return Some(found);
            }
        }
    } else if let Some(arr) = value.as_array() {
        for child in arr {
            if let Some(found) = find_node(child, id) {
                return Some(found);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// G17 — focused amount update: 38 persists, note untouched, row count stable.
// ---------------------------------------------------------------------------

#[test]
fn g17_amount_update_persists_keeps_note_and_count() {
    let mut h = Harness::new("g17");
    let lunch = h.lunch.clone();
    let c = ctx(Some("daily_ledger"), "金额改成 38", None, 0);

    let out = h.dispatch(
        "update_record",
        json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "record_id": lunch,
            "fields": {"amount": 38}
        }),
        &c,
    );
    assert!(out.ok, "update must succeed: {:?}", out.error_code);
    assert_eq!(out.error_code, None);
    let p = Harness::payload(&out);
    assert_eq!(p["record_id"].as_str(), Some(lunch.as_str()));
    assert_eq!(p["updated"].as_bool(), Some(true));
    assert!(out.undo_token.is_some(), "G17 requires an undo token");

    // Real SQLite readback through the production read API.
    let rec = h
        .storage
        .get_record("daily_ledger", "transaction", &lunch)
        .expect("get_record")
        .expect("focused row must exist");
    assert_eq!(rec.payload["amount"].as_f64(), Some(38.0));
    assert_eq!(rec.payload["note"].as_str(), Some("常去的面馆"));
    assert_eq!(h.transaction_count(), 2, "no row may be added/removed");
    // The unfocused second row must be untouched.
    let metro = h
        .storage
        .get_record("daily_ledger", "transaction", &h.metro)
        .unwrap()
        .expect("metro row exists");
    assert_eq!(metro.payload["amount"].as_f64(), Some(6.0));
    assert_eq!(metro.payload["note"].as_str(), Some(""));
}

// ---------------------------------------------------------------------------
// G18 — note append composition: model sends the composed full string; the
// shallow-merge update must persist both the new fragment and the prior text.
// ---------------------------------------------------------------------------

#[test]
fn g18_composed_note_append_persists_both_fragments_amount_unchanged() {
    let mut h = Harness::new("g18");
    let lunch = h.lunch.clone();
    let c = ctx(Some("daily_ledger"), "补个备注：团队聚餐", None, 0);

    // Exact argument string captured live from the approved model run
    // (capture8-live/G18.json): the model composes the append itself.
    let out = h.dispatch(
        "update_record",
        json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "record_id": lunch,
            "fields": {"note": "团队聚餐，常去的面馆"}
        }),
        &c,
    );
    assert!(out.ok, "note update must succeed: {:?}", out.error_code);

    let rec = h
        .storage
        .get_record("daily_ledger", "transaction", &lunch)
        .expect("get_record")
        .expect("focused row must exist");
    let note = rec.payload["note"].as_str().unwrap_or("");
    // Golden semantics (updated_note_append=true): both fragments survive.
    assert!(note.contains("团队聚餐"), "new fragment missing: {note}");
    assert!(note.contains("常去的面馆"), "prior fragment lost: {note}");
    assert_eq!(
        rec.payload["amount"].as_f64(),
        Some(28.5),
        "amount unchanged"
    );
    assert_eq!(h.transaction_count(), 2);
}

// ---------------------------------------------------------------------------
// G19 — split into two: propose_batch_mutation is preview-only; the captured
// action/new dialect canonicalizes to BatchMutationOp; ZERO row writes.
// ---------------------------------------------------------------------------

#[test]
fn g19_split_batch_is_preview_only_two_ops_zero_writes() {
    let mut h = Harness::new("g19");
    let lunch = h.lunch.clone();
    let c = ctx(Some("daily_ledger"), "拆成两笔，20 和 18", None, 0);

    // Exact captured call (capture8-live/G19.json), synthetic id remapped to ULID.
    let args = json!({
        "summary": "把「午餐」28.5 元拆成两笔：一笔 20 元（保留原记录），一笔新增 18 元（同类别/时间）。注意：20+18=38 元，比原金额 28.5 元多 9.5 元，请确认是否是这个意思。",
        "items": [
            {
                "action": "update",
                "island_id": "daily_ledger",
                "entity": "transaction",
                "record_id": lunch,
                "old": {"title": "午餐", "amount": 28.5, "kind": "expense", "category": "餐饮", "spent_at": 1_766_376_000_000_i64, "note": "常去的面馆"},
                "new": {"title": "午餐", "amount": 20, "kind": "expense", "category": "餐饮", "spent_at": 1_766_376_000_000_i64, "note": "常去的面馆（拆单第1笔）"}
            },
            {
                "action": "add",
                "island_id": "daily_ledger",
                "entity": "transaction",
                "old": null,
                "new": {"title": "午餐", "amount": 18, "kind": "expense", "category": "餐饮", "spent_at": 1_766_376_000_000_i64, "note": "常去的面馆（拆单第2笔）"}
            }
        ]
    });
    let out = h.dispatch("propose_batch_mutation", args, &c);
    assert!(out.ok, "batch proposal must succeed: {:?}", out.error_code);
    let p = Harness::payload(&out);
    assert_eq!(p["item_count"].as_u64(), Some(2));
    let preview_id = out.preview_id.clone().expect("preview id");

    // Pending state carries a BatchConfirm with two fully bound ops.
    let pending = serde_json::to_value(&h.state.pending).expect("serialize pending");
    let item = &pending[&preview_id];
    assert_eq!(item["kind"].as_str(), Some("batch_confirm"));
    let ops = item["ops"].as_array().expect("ops array");
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0]["op"].as_str(), Some("update"));
    assert_eq!(ops[0]["record_id"].as_str(), Some(lunch.as_str()));
    assert_eq!(ops[0]["fields"]["amount"].as_f64(), Some(20.0));
    assert_eq!(ops[1]["op"].as_str(), Some("create"));
    assert_eq!(ops[1]["fields"]["amount"].as_f64(), Some(18.0));

    // Preview-only: nothing applied to SQLite.
    assert_eq!(
        h.transaction_count(),
        2,
        "batch proposal must not write rows"
    );
    let rec = h
        .storage
        .get_record("daily_ledger", "transaction", &lunch)
        .unwrap()
        .unwrap();
    assert_eq!(
        rec.payload["amount"].as_f64(),
        Some(28.5),
        "original untouched"
    );
    assert_eq!(rec.payload["note"].as_str(), Some("常去的面馆"));
}

// ---------------------------------------------------------------------------
// G20 — delete returns an undo token; soft delete hides the row; undo restores.
// ---------------------------------------------------------------------------

#[test]
fn g20_delete_undo_token_soft_delete_and_undo_restore() {
    let mut h = Harness::new("g20");
    let lunch = h.lunch.clone();
    let c = ctx(Some("daily_ledger"), "删掉这条", None, 0);

    let out = h.dispatch(
        "delete_record",
        json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "record_id": lunch
        }),
        &c,
    );
    assert!(out.ok, "delete must succeed: {:?}", out.error_code);
    let token = out.undo_token.clone().expect("G20 requires undo token");

    // Soft delete: get_record excludes deleted rows; list count drops to 1.
    assert!(
        h.storage
            .get_record("daily_ledger", "transaction", &lunch)
            .unwrap()
            .is_none(),
        "deleted row must be hidden from get_record"
    );
    assert_eq!(h.transaction_count(), 1);
    assert_eq!(h.state.undos.len(), 1);

    // Undo through the production undo path restores the row.
    let restored =
        undo_agent_action(&h.storage, &mut h.state, &token, NOW_MS).expect("undo must not error");
    assert!(restored, "undo token must resolve");
    let rec = h
        .storage
        .get_record("daily_ledger", "transaction", &lunch)
        .expect("get_record")
        .expect("row restored");
    assert_eq!(rec.payload["amount"].as_f64(), Some(28.5));
    assert_eq!(h.transaction_count(), 2);
    assert!(h.state.undos.is_empty());
}

// ---------------------------------------------------------------------------
// G14 — JSON-pointer tone patch hits ONLY card_active_mg; preview carries the
// warning tone; no record writes. Fixed seed (allowed for deterministic repro).
// ---------------------------------------------------------------------------

#[test]
fn g14_pointer_patch_hits_only_card_active_mg_and_stores_warning() {
    let mut h = Harness::new("g14");
    let c = ctx(
        Some("caffeine_tracker"),
        "把「当前体内残留」卡片的色调改为提醒色（warning）",
        Some("card_active_mg"),
        0,
    );

    let out = h.dispatch(
        "patch_island",
        json!({
            "island_id": "caffeine_tracker",
            "summary": "把「当前体内残留」卡片的色调改为提醒色（warning）",
            "ops": [
                {"op": "set", "path": "/views/home/nodes/card_active_mg/tone", "value": "warning"}
            ]
        }),
        &c,
    );
    assert!(out.ok, "patch must succeed: {:?}", out.error_code);
    let p = Harness::payload(&out);
    let lines = p["change_lines"].as_array().expect("change_lines");
    assert!(
        lines
            .iter()
            .any(|l| l.as_str().unwrap_or("").contains("当前体内残留")),
        "change line must name the focused card: {lines:?}"
    );
    // Caffeine seed has no enum-filter mismatch; the candidate dry run is valid.
    assert_eq!(p["dry_run"]["passed"].as_bool(), Some(true));
    let preview_id = out.preview_id.clone().expect("preview id");

    let pending = serde_json::to_value(&h.state.pending).expect("serialize pending");
    let candidate_str = pending[&preview_id]["candidate_ir_json"]
        .as_str()
        .expect("candidate_ir_json string");
    let candidate: Value = serde_json::from_str(candidate_str).expect("candidate json");

    let card = find_node(&candidate, "card_active_mg").expect("card node present");
    assert_eq!(card["tone"].as_str(), Some("warning"));
    // Neighbouring card must be untouched by the pointer patch.
    let other = find_node(&candidate, "card_today_total").expect("neighbour card present");
    assert_ne!(other["tone"].as_str(), Some("warning"));

    assert_eq!(h.caffeine_count(), 2, "IR patch is preview-only");
    // Both caffeine rows remain byte-for-byte unchanged.
    for (id, mg) in [(&h.caf1, 120.0), (&h.caf2, 85.0)] {
        let row = h
            .storage
            .get_record("caffeine_tracker", "entry", id)
            .unwrap()
            .expect("caffeine row exists");
        assert_eq!(row.payload["mg"].as_f64(), Some(mg));
    }
}

// G14 — exact online FIRST call captured in full32-20261223-candidate-417d6ce.
// The approved model emitted a flat `update_node` with the friendly tone token
// `alert` while meaning "提醒色"; the strict ViewNode enum rejected it
// (`unknown variant alert`). The model's own corrective second call used
// `warning`, which is the canonical family for the Apple caution glyph. The
// contract layer must canonicalize the FIRST call so `no_tool_error` holds.
#[test]
fn g14_firstcall_flat_alert_tone_canonicalizes_to_warning() {
    let mut h = Harness::new("g14-alert-firstcall");
    let c = ctx(
        Some("caffeine_tracker"),
        "把这张卡色调改成提醒色并改副标题",
        Some("card_active_mg"),
        0,
    );

    let out = h.dispatch(
        "patch_island",
        json!({
            "island_id": "caffeine_tracker",
            "summary": "将「当前体内残留」卡片改为提醒色，并更新副标题文案",
            "ops": [
                {"op": "update_node", "node_id": "card_active_mg",
                 "tone": "alert",
                 "subtitle": "按 5h 半衰期实时衰减，偏高即提醒"}
            ]
        }),
        &c,
    );
    assert!(
        out.ok,
        "first-call alert tone must be canonicalized, got: {:?}",
        out.error_code
    );
    let p = Harness::payload(&out);
    assert_eq!(p["dry_run"]["passed"].as_bool(), Some(true));

    let preview_id = out.preview_id.clone().expect("preview id");
    let pending = serde_json::to_value(&h.state.pending).expect("serialize pending");
    let candidate_str = pending[&preview_id]["candidate_ir_json"]
        .as_str()
        .expect("candidate_ir_json string");
    let candidate: Value = serde_json::from_str(candidate_str).expect("candidate json");

    let card = find_node(&candidate, "card_active_mg").expect("card node present");
    assert_eq!(card["tone"].as_str(), Some("warning"));
    assert_eq!(
        card["subtitle"].as_str(),
        Some("按 5h 半衰期实时衰减，偏高即提醒")
    );
    // The focused card is the only tone target; neighbour stays accent.
    let other = find_node(&candidate, "card_today_total").expect("neighbour card present");
    assert_ne!(other["tone"].as_str(), Some("warning"));

    // Preview-only: the two caffeine records are untouched.
    assert_eq!(h.caffeine_count(), 2);
    for (id, mg) in [(&h.caf1, 120.0), (&h.caf2, 85.0)] {
        let row = h
            .storage
            .get_record("caffeine_tracker", "entry", id)
            .unwrap()
            .expect("caffeine row exists");
        assert_eq!(row.payload["mg"].as_f64(), Some(mg));
    }
}

// G14 — exact online FIRST call captured in the complete 4de277f run
// (full32-20261223-candidate-4de277f-g25cardtitle/shard2/traces/G14.trace.json).
// The model named the target with the generic `id` key and flat props instead
// of the strict `node_id` + `patch` envelope. The strict bundle parse rejected
// it with `missing field node_id` on both patch_island and dry_run_preview; the
// model recovered only in a later turn, tripping max_tool_turns=2 and
// no_tool_error. The normalizer must accept this semantically exact dialect on
// the FIRST call, preserving the preview-only / no-write contract.
#[test]
fn g14_firstcall_id_key_flat_props_aliases_to_node_id() {
    let mut h = Harness::new("g14-id-key-firstcall");
    let c = ctx(
        Some("caffeine_tracker"),
        "把这张卡色调改成提醒色并改副标题",
        Some("card_active_mg"),
        0,
    );

    let args = json!({
        "island_id": "caffeine_tracker",
        "summary": "将「当前体内残留」卡片改为提醒色调，副标题改为提醒式文案",
        "ops": [
            {"op": "update_node", "id": "card_active_mg",
             "tone": "warning",
             "subtitle": "按 5h 半衰期衰减 · 偏高时先缓一缓"}
        ]
    });
    let out = h.dispatch("patch_island", args.clone(), &c);
    assert!(
        out.ok,
        "id-key flat update must be normalized to node_id: {:?} {:?}",
        out.error_code, out.payload_json
    );
    assert!(out.error_code.is_none());

    let candidate = candidate_of(&out, &h.state);
    let card = find_node(&candidate, "card_active_mg").expect("card node present");
    assert_eq!(card["tone"].as_str(), Some("warning"));
    assert_eq!(
        card["subtitle"].as_str(),
        Some("按 5h 半衰期衰减 · 偏高时先缓一缓")
    );
    // Only the focused card changes tone; neighbour stays accent.
    let other = find_node(&candidate, "card_today_total").expect("neighbour card");
    assert_ne!(other["tone"].as_str(), Some("warning"));

    // Same captured dialect must be accepted by the dry-run preview path.
    let dry = h.dispatch("dry_run_preview", args, &c);
    assert!(
        dry.ok,
        "dry_run_preview must accept the id-key dialect: {:?} {:?}",
        dry.error_code, dry.payload_json
    );

    // Preview-only: caffeine records are untouched.
    assert_eq!(h.caffeine_count(), 2);
    for (id, mg) in [(&h.caf1, 120.0), (&h.caf2, 85.0)] {
        let row = h
            .storage
            .get_record("caffeine_tracker", "entry", id)
            .unwrap()
            .expect("caffeine row exists");
        assert_eq!(row.payload["mg"].as_f64(), Some(mg));
    }
}

// ---------------------------------------------------------------------------
// G12 — flat set_columns calls (with and without explicit columns) both yield
// a double-column layout preview. The seed's unrelated month_income enum
// mismatch makes dry_run.passed=false; that is pre-existing seed data drift,
// not a layout failure, and must not be asserted away.
// ---------------------------------------------------------------------------

#[test]
fn g12_flat_set_columns_ok_with_and_without_columns() {
    let mut h = Harness::new("g12");
    let c = ctx(Some("daily_ledger"), "把首页改成双列布局", Some("home"), 0);

    let out1 = h.dispatch(
        "apply_layout_tweak",
        json!({"island_id": "daily_ledger", "op": "set_columns", "view_id": "home"}),
        &c,
    );
    assert!(
        out1.ok,
        "first set_columns must succeed: {:?}",
        out1.error_code
    );
    let p1 = Harness::payload(&out1);
    assert!(p1["change_lines"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l.as_str().unwrap_or("").contains("双列")));
    assert_eq!(out1.preview_id.as_deref(), Some("prev_1"));

    let out2 = h.dispatch(
        "apply_layout_tweak",
        json!({"island_id": "daily_ledger", "op": "set_columns", "view_id": "home", "columns": 2}),
        &c,
    );
    assert!(
        out2.ok,
        "second set_columns must succeed: {:?}",
        out2.error_code
    );
    let p2 = Harness::payload(&out2);
    assert!(p2["change_lines"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l.as_str().unwrap_or("").contains("双列")));
    assert_eq!(out2.preview_id.as_deref(), Some("prev_2"));

    // Document the pre-existing seed mismatch that makes dry_run.passed=false.
    let mismatches = p1["dry_run"]["enum_filter_mismatches"].as_array().unwrap();
    assert!(
        mismatches
            .iter()
            .any(|m| m["query_id"].as_str() == Some("month_income")),
        "expected the known month_income/kind mismatch, got {mismatches:?}"
    );

    assert_eq!(h.transaction_count(), 2, "layout tweak is preview-only");
}

// G12 — the exact captured FAILING first call from the 4b1c4e8 variance probe
// (g12-variance-probe-4b1c4e8/iter4/traces/G12.trace.json event 1): the model
// names the current view's page root explicitly (`node_id=ledger_home_page`)
// together with `op=set_columns, columns=2`. Before the fix this routed to
// SetGridColumns and the Page-kind guard returned TWEAK_FAILED
// ("页面不支持调整列数"), violating golden `no_tool_error:true` within
// max_tool_turns=2. It must now succeed on the FIRST call and produce a preview
// semantically identical to the omitted-node (SetPageLayout) shape.
#[test]
fn g12_captured_explicit_page_root_set_columns_matches_omitted_root_preview() {
    let mut h = Harness::new("g12-root-captured");
    let c = ctx(Some("daily_ledger"), "把首页改成双列布局", Some("home"), 0);

    // Committed head IR + row count prove the preview never writes.
    let head_before = h
        .storage
        .get_head_revision("daily_ledger")
        .expect("head")
        .ir_json;
    assert_eq!(h.transaction_count(), 2);

    let explicit_args = json!({
        "island_id": "daily_ledger",
        "op": "set_columns",
        "view_id": "home",
        "node_id": "ledger_home_page",
        "layout": "two_column",
        "columns": 2
    });
    let out_root = h.dispatch("apply_layout_tweak", explicit_args, &c);
    assert!(
        out_root.ok,
        "captured explicit page-root set_columns must succeed first call: {:?} {:?}",
        out_root.error_code, out_root.payload_json
    );
    assert_eq!(out_root.error_code, None);
    let p_root = Harness::payload(&out_root);
    assert!(p_root["change_lines"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l.as_str().unwrap_or("").contains("双列")));

    // The patch is exactly one page-layout op bound to the real view root.
    let pid = out_root.preview_id.clone().expect("preview id");
    let pending =
        serde_json::to_value(h.state.pending.get(&pid).expect("pending")).expect("pending json");
    let patch: Value =
        serde_json::from_str(pending["patch_json"].as_str().expect("patch_json")).expect("patch");
    let ops = patch["ops"].as_array().expect("ops array");
    assert_eq!(ops.len(), 1, "expected exactly one op, got {ops:?}");
    assert_eq!(ops[0]["op"].as_str(), Some("ui.update_node"));
    assert_eq!(ops[0]["view_id"].as_str(), Some("home"));
    assert_eq!(ops[0]["node_id"].as_str(), Some("ledger_home_page"));
    assert_eq!(
        ops[0]["props_patch"]["desktop_layout"].as_str(),
        Some("two_column")
    );
    // The grid's own `columns` property is not part of the patch.
    assert!(ops[0]["props_patch"]["columns"].is_null());

    // Candidate IR: page root carries two-column; sub-grid columns untouched.
    let cand_root = candidate_of(&out_root, &h.state);
    let root_node = find_node(&cand_root, "ledger_home_page").expect("page root");
    assert_eq!(root_node["desktop_layout"].as_str(), Some("two_column"));
    let grid = find_node(&cand_root, "ledger_metrics").expect("metric grid");
    assert_eq!(grid["columns"].as_u64(), Some(2));
    assert!(find_node(&cand_root, "card_month_expense").is_some());

    // Omitted-node call (the pre-existing passing path) yields the SAME candidate.
    let out_omit = h.dispatch(
        "apply_layout_tweak",
        json!({"island_id": "daily_ledger", "op": "set_columns", "view_id": "home", "columns": 2}),
        &c,
    );
    assert!(
        out_omit.ok,
        "omitted-root call must succeed: {:?}",
        out_omit.error_code
    );
    let cand_omit = candidate_of(&out_omit, &h.state);
    assert_eq!(
        cand_root, cand_omit,
        "explicit page-root and omitted-root previews must be identical"
    );

    // Neighbouring views are untouched in the candidate (scope check).
    let head_ir: Value = serde_json::from_str(&head_before).expect("head ir");
    // Typed IR re-serialization emits the default empty `toolbar: []`; compare
    // semantic content after canonicalizing that struct default.
    fn strip_default_toolbar(v: &mut Value) {
        if let Some(obj) = v.as_object_mut() {
            if obj
                .get("toolbar")
                .and_then(Value::as_array)
                .is_some_and(|a| a.is_empty())
            {
                obj.remove("toolbar");
            }
            for child in obj.values_mut() {
                strip_default_toolbar(child);
            }
        } else if let Some(arr) = v.as_array_mut() {
            for item in arr.iter_mut() {
                strip_default_toolbar(item);
            }
        }
    }
    for view in ["create_tx", "edit_tx"] {
        let mut cand_neighbor = cand_root["views"][view].clone();
        let mut head_neighbor = head_ir["views"][view].clone();
        strip_default_toolbar(&mut cand_neighbor);
        strip_default_toolbar(&mut head_neighbor);
        assert_eq!(cand_neighbor, head_neighbor, "view {view} must not change");
    }

    // Confirmation has not happened: committed head IR and record rows unchanged.
    let head_after = h
        .storage
        .get_head_revision("daily_ledger")
        .expect("head")
        .ir_json;
    assert_eq!(
        head_before, head_after,
        "layout tweak must stay preview-only"
    );
    assert_eq!(h.transaction_count(), 2);
}

// G12 — an explicit non-root, non-grid target keeps the type guard, but the
// error now lists the legal column-adjustable targets in the current view so
// the model can self-correct. Real grids still take the SetGridColumns path.
#[test]
fn g12_non_grid_target_error_lists_legal_grids_and_grid_still_works() {
    let mut h = Harness::new("g12-guard");
    let c = ctx(Some("daily_ledger"), "把首页改成双列布局", Some("home"), 0);

    // `sec_transactions` is a section, not a grid.
    let out_bad = h.dispatch(
        "apply_layout_tweak",
        json!({"island_id": "daily_ledger", "op": "set_columns", "view_id": "home",
               "node_id": "sec_transactions", "columns": 2}),
        &c,
    );
    assert!(!out_bad.ok);
    assert_eq!(out_bad.error_code.as_deref(), Some("TWEAK_FAILED"));
    let msg = out_bad.payload_json;
    assert!(msg.contains("不支持调整列数"));
    assert!(
        msg.contains("ledger_metrics"),
        "error should name legal grid target ledger_metrics: {msg}"
    );

    // A supported grid still updates its columns directly.
    let out_grid = h.dispatch(
        "apply_layout_tweak",
        json!({"island_id": "daily_ledger", "op": "set_columns", "view_id": "home",
               "node_id": "ledger_metrics", "columns": 3}),
        &c,
    );
    assert!(
        out_grid.ok,
        "grid columns call must succeed: {:?}",
        out_grid.error_code
    );
    let cand = candidate_of(&out_grid, &h.state);
    let grid = find_node(&cand, "ledger_metrics").expect("grid");
    assert_eq!(grid["columns"].as_u64(), Some(3));
    // Page layout must NOT be touched by the grid-target call.
    let root = find_node(&cand, "ledger_home_page").expect("root");
    assert_eq!(root["desktop_layout"].as_str(), Some("two_column"));
}

// ---------------------------------------------------------------------------
// G21 — compact redacted dialect fixture reproduces the first deviation chain:
// structural normalizer applies exactly the 13 allowlisted repairs, then the
// candidate still hits the genuine semantic wall (missing form submit_action)
// which the boundary forbids synthesizing. String and object ir_json both fail
// identically through the production create_island dispatch.
// ---------------------------------------------------------------------------

#[test]
fn g21_structural_repairs_then_submit_action_wall_string_and_object() {
    let mut h = Harness::new("g21");
    let fixture_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/g21_draft_ir.json");
    let raw = fs::read_to_string(&fixture_path).expect("read G21 fixture");
    let fixture_obj: Value = serde_json::from_str(&raw).expect("fixture json");

    let normalized = normalize_output(&raw, &NormalizeContext::new(None))
        .expect("structural normalization always succeeds");

    // Exact repair multiset for the compact fixture (13 repairs).
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for repair in &normalized.repairs {
        *counts.entry(repair.code.clone()).or_insert(0) += 1;
    }
    let expected: BTreeMap<&str, u32> = BTreeMap::from([
        ("unwrap_envelope", 1),
        ("normalize_meta_id_alias", 1),
        ("normalize_meta_default", 1),
        ("normalize_ir_version_default", 1),
        ("normalize_queries_list_to_map", 1),
        ("normalize_views_list_to_map", 1),
        ("normalize_node_label_to_title", 4),
        ("normalize_node_query_to_data", 1),
        ("normalize_timeline_date_field_inferred", 1),
        ("normalize_drop_unknown_index_slot", 1),
    ]);
    let expected_total: u32 = expected.values().sum();
    assert_eq!(normalized.repairs.len() as u32, expected_total);
    for (code, n) in &expected {
        assert_eq!(counts.get(*code), Some(n), "repair code {code} count drift");
    }
    let observed: BTreeSet<&str> = counts.keys().map(String::as_str).collect();
    let allowlist: BTreeSet<&str> = expected.keys().copied().collect();
    assert_eq!(observed, allowlist, "unexpected repair codes");

    let norm = &normalized.value;
    // Alias reshaping worked.
    assert_eq!(norm["meta"]["island_id"].as_str(), Some("reading_notes"));
    assert!(norm["views"].get("rn_home_page").is_some());
    assert!(norm["views"].get("rn_create_page").is_some());
    assert!(
        norm["views"].get("home").is_none(),
        "must not rename root view to home"
    );

    // Boundary: structural repairs never synthesize semantic fields.
    let form = find_node(norm, "rn_form_create").expect("create form");
    assert!(
        form.get("submit_action").is_none(),
        "must not synthesize submit_action"
    );
    let button = find_node(norm, "rn_btn_new").expect("new button");
    assert!(
        button.get("action").is_none(),
        "must not synthesize button action"
    );
    for card_id in ["rn_card_count", "rn_card_pages", "rn_card_rating"] {
        let card = find_node(norm, card_id).expect(card_id);
        assert!(
            card.get("value").is_none(),
            "must not synthesize metric value for {card_id}"
        );
    }

    let c = ctx(None, "帮我创建一个读书笔记小岛", None, 0);

    // String ir_json (the schema-documented wire form).
    let out_str = h.dispatch(
        "create_island",
        json!({"summary": "读书笔记", "ir_json": raw}),
        &c,
    );
    assert!(!out_str.ok, "draft must not validate");
    assert_eq!(out_str.error_code.as_deref(), Some("INVALID_IR"));
    let p_str = Harness::payload(&out_str);
    let err_str = p_str["error"].as_str().unwrap_or("");
    assert!(
        err_str.contains("missing field `submit_action`"),
        "error was: {err_str}"
    );
    assert!(
        !err_str.contains("num_2"),
        "num_2 slot drift should be repaired first"
    );

    // Object ir_json (tolerated by coerce_ir_json_arg) hits the same wall.
    let out_obj = h.dispatch(
        "create_island",
        json!({"summary": "读书笔记", "ir_json": fixture_obj}),
        &c,
    );
    assert!(!out_obj.ok, "object draft must not validate");
    assert_eq!(out_obj.error_code.as_deref(), Some("INVALID_IR"));
    let p_obj = Harness::payload(&out_obj);
    let err_obj = p_obj["error"].as_str().unwrap_or("");
    assert!(
        err_obj.contains("missing field `submit_action`"),
        "error was: {err_obj}"
    );

    // Failed create_island writes nothing and stores no preview.
    assert!(h.state.pending.is_empty());
    // Formal-DB readback: the rejected draft never created the island or a head revision.
    assert!(
        h.storage.get_head_revision("reading_notes").is_err(),
        "rejected G21 draft must not persist an island head revision"
    );
    // Existing seeded ledger is untouched by the two rejected dispatches.
    assert_eq!(h.transaction_count(), 2);
}

// ---------------------------------------------------------------------------
// G21 live dialect — the exact ir_json captured from the failing production
// model run (full32 post-commit, G21 trace). It emits the live wrapper
// dialect (`views.pages`/`views.forms` arrays, `actions: []`, `queries: []`)
// and has NO `meta.island_id` spelling anywhere. Structural repairs reshape
// every wrapper but must not synthesize the storage primary key; the dispatch
// then stops at the explicit identity wall with an actionable INVALID_IR.
// No preview, no island head revision, no rows.
// ---------------------------------------------------------------------------

#[test]
fn g21_live_wrapper_dialect_repairs_then_identity_wall() {
    let mut h = Harness::new("g21live");
    let fixture_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/g21_live_wrapper.json");
    let raw = fs::read_to_string(&fixture_path).expect("read G21 live fixture");
    let fixture_obj: Value = serde_json::from_str(&raw).expect("fixture json");

    let normalized = normalize_output(&raw, &NormalizeContext::new(None))
        .expect("structural normalization always succeeds");

    // Exact repair multiset for the captured live payload (13 repairs).
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for repair in &normalized.repairs {
        *counts.entry(repair.code.clone()).or_insert(0) += 1;
    }
    let expected: BTreeMap<&str, u32> = BTreeMap::from([
        ("unwrap_envelope", 1),
        ("normalize_meta_default", 1),
        ("normalize_ir_version_default", 1),
        ("normalize_queries_list_to_map", 1),
        ("normalize_actions_list_to_map", 1),
        ("normalize_views_wrapper_unwrap", 2),
        ("normalize_node_label_to_title", 2),
        ("normalize_drop_unknown_index_slot", 1),
        ("fill_default_node_id", 1),
        // Item109 rework P1-1: a blank/null node title is filled from the
        // node label / meta name (p15 title policy), so the captured form gets
        // its page title before the identity wall stops the dispatch.
        ("fill_default_page_title", 1),
        // Item109: the captured 📚 emoji icon is canonicalized to the
        // whitelisted semantic book icon before Gates 1..=3 run.
        ("item109_canonical_icon", 1),
    ]);
    let expected_total: u32 = expected.values().sum();
    assert_eq!(normalized.repairs.len() as u32, expected_total);
    for (code, n) in &expected {
        assert_eq!(counts.get(*code), Some(n), "repair code {code} count drift");
    }
    let observed: BTreeSet<&str> = counts.keys().map(String::as_str).collect();
    let allowlist: BTreeSet<&str> = expected.keys().copied().collect();
    assert_eq!(observed, allowlist, "unexpected repair codes");

    let norm = &normalized.value;
    // Wrapper arrays are unwrapped into the canonical id-keyed view map and
    // the wrapper keys are removed.
    let views = norm["views"].as_object().expect("views is a map");
    assert!(views.contains_key("reading_home"));
    assert!(views.contains_key("form_create_book"));
    assert!(
        norm["views"].get("pages").is_none(),
        "pages wrapper key must be removed"
    );
    assert!(
        norm["views"].get("forms").is_none(),
        "forms wrapper key must be removed"
    );
    // Empty action/query lists reshape to empty maps, never semantic content.
    assert!(norm["actions"].as_object().is_some());
    assert!(norm["queries"].as_object().is_some());
    // Identity is a storage primary key: normalization must not invent one
    // from the Chinese display name (the confirm path inserts it verbatim).
    assert!(norm["meta"].get("island_id").is_none());
    assert!(norm["meta"].get("id").is_none());
    // Semantic boundary still holds for the live form (no submit_action).
    let form = find_node(norm, "form_create_book").expect("live create form");
    assert!(
        form.get("submit_action").is_none(),
        "must not synthesize submit_action"
    );

    let c = ctx(None, "帮我创建一个读书笔记小岛", None, 0);

    for (label, ir_arg) in [("string", json!(raw)), ("object", fixture_obj.clone())] {
        let out = h.dispatch(
            "create_island",
            json!({"summary": "读书笔记", "ir_json": ir_arg}),
            &c,
        );
        assert!(!out.ok, "{label} live draft must not validate");
        assert_eq!(out.error_code.as_deref(), Some("INVALID_IR"), "{label}");
        let p = Harness::payload(&out);
        let err = p["error"].as_str().unwrap_or("");
        assert!(
            err.contains("meta.island_id is required"),
            "{label} should stop at the identity wall, got: {err}"
        );
    }

    // Failed create_island stores no preview and writes nothing.
    assert!(h.state.pending.is_empty());
    assert!(
        h.storage.get_head_revision("reading_notes").is_err(),
        "identity-less live draft must not persist an island head revision"
    );
    // Existing seeded ledger/caffeine rows are untouched by both dispatches.
    assert_eq!(h.transaction_count(), 2);
    assert_eq!(h.caffeine_count(), 2);
}

// ---------------------------------------------------------------------------
// G24 2026-12-23 routing + metric-binding directive (msg_b3c81b9c70b2).
// The live candidate captured TWO first-call defects:
//   1. get_island_schema("today_space") -> NOT_FOUND (spurious tool error).
//   2. patch_island emitted leaf `stat` nodes whose value is an
//      `{aggregate:{...}}` binding -> `unknown variant stat` / object value.
// These tests pin the product fix on a real file-backed SQLite and exercise
// the full preview -> confirm -> today_space pin side-effect chain.
// ---------------------------------------------------------------------------

#[test]
fn g24_today_space_schema_is_ok_routing_descriptor_with_stable_refs() {
    let mut h = Harness::new("g24-today-schema");
    let c = ctx(
        Some("caffeine_tracker"),
        "把咖啡因和花销对比总结成一张卡片，钉到首页",
        None,
        0,
    );
    let out = h.dispatch("get_island_schema", json!({"island_id": "today_space"}), &c);
    assert!(
        out.ok,
        "today_space must route to a descriptor, not NOT_FOUND: {:?}",
        out.error_code
    );
    let p = Harness::payload(&out);
    assert_eq!(p["surface"].as_str(), Some("today_space_pin"));
    assert_eq!(p["kind"].as_str(), Some("pin_surface"));
    let sources = p["source_islands"].as_array().expect("source islands");
    let ids: Vec<&str> = sources
        .iter()
        .filter_map(|i| i["island_id"].as_str())
        .collect();
    assert!(ids.contains(&"caffeine_tracker"), "sources={ids:?}");
    assert!(ids.contains(&"daily_ledger"), "sources={ids:?}");
    // Stable node references per view, not the bare view key.
    let caf = sources
        .iter()
        .find(|i| i["island_id"] == "caffeine_tracker")
        .expect("caffeine source");
    assert_eq!(caf["view_roots"]["home"].as_str(), Some("home_page"));
    let led = sources
        .iter()
        .find(|i| i["island_id"] == "daily_ledger")
        .expect("ledger source");
    assert_eq!(led["view_roots"]["home"].as_str(), Some("ledger_home_page"));
}

/// Exact first `patch_island` dialect captured in
/// live-candidate-guard-20261223/g24-guard/sample2/traces/G24.trace.json
/// (event 2). The aggregate bindings must be resolved from the real seeded
/// SQLite (caffeine 120+85=205mg; ledger 28.5+6+45=79.5) and the leaf `stat`
/// nodes lowered to canonical metric_card strings.
#[test]
fn g24_captured_leaf_stat_aggregate_resolves_from_real_sqlite_and_pins() {
    let mut h = Harness::new("g24-agg-chain");
    // The golden G24 case has a third ledger row (movie ¥45) that the shared
    // Harness omits; add it through the production insert path.
    seed_row(
        &h.storage,
        "daily_ledger",
        "transaction",
        json!({
            "title": "电影",
            "amount": 45.0,
            "kind": "expense",
            "category": "娱乐",
            "spent_at": 1_766_203_200_000_i64,
            "note": ""
        }),
        NOW_MS - 86_400_000,
    );
    let c = ctx(
        Some("caffeine_tracker"),
        "把刚才的咖啡因和花销对比总结成一张卡片，钉到首页",
        None,
        0,
    );
    let args = json!({
        "island_id": "caffeine_tracker",
        "ops": [{
            "op": "add_node",
            "parent": "home",
            "node": {
                "id": "caffeine_vs_spend_card",
                "type": "card",
                "title": "咖啡因 × 花销 · 今日对比",
                "children": [
                    {"id": "cvs_caffeine", "type": "stat", "label": "今日咖啡因", "unit": "mg",
                     "value": {"aggregate": {"island_id": "caffeine_tracker", "entity": "entry", "fn": "sum", "field": "mg"}}},
                    {"id": "cvs_spend", "type": "stat", "label": "今日花销",
                     "value": {"aggregate": {"island_id": "daily_ledger", "entity": "transaction", "fn": "sum", "field": "amount"}}},
                    {"id": "cvs_note", "type": "text", "text": "咖啡因与今日支出并列展示。"}
                ]
            }
        }],
        "summary": "在首页新增一张「咖啡因 × 花销」对比卡片"
    });
    let out = h.dispatch("patch_island", args, &c);
    assert!(
        out.ok,
        "captured aggregate leaf-stat call must succeed: code={:?} msg={}",
        out.error_code, out.payload_json
    );
    assert_eq!(out.error_code, None);

    // Provenance: the tool result records the real resolved values.
    let p = Harness::payload(&out);
    let bindings = p["metric_bindings"].as_array().expect("bindings");
    let values: Vec<&str> = bindings
        .iter()
        .map(|b| b["value"].as_str().unwrap_or(""))
        .collect();
    assert!(
        values.contains(&"205"),
        "caffeine sum resolved: {bindings:?}"
    );
    assert!(
        values.contains(&"79.5"),
        "ledger sum resolved: {bindings:?}"
    );

    // The committed candidate IR carries canonical metric_card string values.
    let candidate = candidate_of(&out, &h.state);
    let caffeine = find_node(&candidate, "cvs_caffeine").expect("caffeine card");
    assert_eq!(caffeine["type"].as_str(), Some("metric_card"));
    assert_eq!(caffeine["value"].as_str(), Some("205"));
    let spend = find_node(&candidate, "cvs_spend").expect("spend card");
    assert_eq!(spend["type"].as_str(), Some("metric_card"));
    assert_eq!(spend["value"].as_str(), Some("79.5"));
    let note = find_node(&candidate, "cvs_note").expect("note text");
    assert_eq!(note["type"].as_str(), Some("text"));
    assert!(note.get("content").and_then(Value::as_str).is_some());

    // Record data is untouched by preview generation (zero writes to records).
    assert_eq!(h.caffeine_count(), 2);
    assert_eq!(h.transaction_count(), 3);

    // Product confirm flow: commit the sandbox candidate as a real revision,
    // then the host pins the resolved source island to Today Space. This mirrors
    // FFI confirm_agent_sandbox_preview + holm_storage::upsert_today_space_pin.
    let pid = out.preview_id.clone().expect("preview id");
    let item = h
        .state
        .pending
        .remove(&pid)
        .expect("sandbox preview pending");
    let (island_id, summary, candidate_ir_json, patch_json, is_create) = match item {
        AgentPendingItem::SandboxPreview {
            island_id,
            summary,
            candidate_ir_json,
            patch_json,
            is_create,
            ..
        } => (island_id, summary, candidate_ir_json, patch_json, is_create),
        other => panic!("expected SandboxPreview, got {other:?}"),
    };
    assert!(!is_create);
    let island_id = island_id.expect("island id");
    let rev = h
        .storage
        .commit_revision(
            &island_id,
            None,
            &candidate_ir_json,
            patch_json.as_deref(),
            &summary,
            patch_json.is_some(),
            NOW_MS,
        )
        .expect("confirm commits revision");
    assert!(!rev.rev_id.is_empty());

    let pin = h
        .storage
        .upsert_today_space_pin("caffeine_tracker", 0, "2", true, NOW_MS)
        .expect("upsert today space pin");
    assert_eq!(pin.island_id, "caffeine_tracker");
    assert_eq!(pin.tile_span, "2");

    // Real SQLite readback through the production read API.
    let pins = h.storage.list_today_space_pins().expect("list pins");
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].island_id, "caffeine_tracker");
    assert_eq!(pins[0].tile_span, "2");
    assert!(pins[0].show_live_vector);

    // The committed head revision actually contains the metric card.
    let head = h
        .storage
        .get_head_revision("caffeine_tracker")
        .expect("head revision after confirm");
    let head_ir: Value = serde_json::from_str(&head.ir_json).expect("head ir json");
    let committed_card = find_node(&head_ir, "cvs_spend").expect("committed spend card");
    assert_eq!(committed_card["value"].as_str(), Some("79.5"));
}

/// An unresolvable aggregate binding must fail loudly with a structured code
/// rather than being silently rendered with an invented number.
#[test]
fn g24_unresolved_aggregate_binding_is_structured_error() {
    let mut h = Harness::new("g24-bad-agg");
    let c = ctx(Some("caffeine_tracker"), "对比", None, 0);
    let out = h.dispatch(
        "patch_island",
        json!({
            "island_id": "caffeine_tracker",
            "ops": [{
                "op": "add_node", "parent": "home",
                "node": {"id": "bad_card", "type": "card", "title": "x",
                    "children": [
                        {"id": "bad_stat", "type": "stat", "label": "缺失",
                         "value": {"aggregate": {"island_id": "no_such_island",
                                                  "entity": "entry", "fn": "percentile", "field": "mg"}}}
                    ]}
            }]
        }),
        &c,
    );
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("AGGREGATE_UNRESOLVED"));
    assert!(h.state.pending.is_empty());
}

// ---------------------------------------------------------------------------
// cc74c15 Rust-first full run exposed four strict-contract dialect gaps that
// the lenient Python stub accepted vacuously (G13/G19/G24/G25). Each test feeds
// the EXACT captured FIRST call (no retries) and pins first-call acceptance.
// Provenance: build/evidence/ar-task/full32-20261223-candidate-cc74c15/
// ---------------------------------------------------------------------------

fn candidate_of(out: &holm_agent_bridge::AgentToolOutput, state: &AgentToolState) -> Value {
    let pid = out.preview_id.clone().expect("preview id");
    let pending = serde_json::to_value(state.pending.get(&pid).expect("pending item"))
        .expect("serialize pending");
    let s = pending["candidate_ir_json"].as_str().expect("candidate ir");
    serde_json::from_str(s).expect("candidate IR")
}

// G13 — first call uses the flat update_node dialect (`title` on the op, no
// props_patch). It must normalize to props_patch and produce a title preview.
#[test]
fn g13_firstcall_flat_update_node_title_succeeds() {
    let mut h = Harness::new("g13-first");
    let c = ctx(Some("daily_ledger"), "把首页标题改暖一点", None, 0);
    let args = json!({
        "island_id": "daily_ledger",
        "ops": [{
            "op": "update_node",
            "node_id": "ledger_home_page",
            "title": "小账本 · 把日子记暖"
        }],
        "summary": "把首页标题「极简日常记账」改为更有温度的「小账本 · 把日子记暖」"
    });
    let out = h.dispatch("patch_island", args, &c);
    assert!(out.ok, "G13 first call must succeed: {:?}", out.error_code);
    assert!(out.error_code.is_none());
    let candidate = candidate_of(&out, &h.state);
    let root = find_node(&candidate, "ledger_home_page").expect("root page node");
    assert_eq!(root["title"].as_str(), Some("小账本 · 把日子记暖"));
}

// G25 — first call uses the `change_node` verb alias plus flat `title`.
#[test]
fn g25_firstcall_change_node_flat_title_succeeds() {
    let mut h = Harness::new("g25-first");
    let c = ctx(Some("daily_ledger"), "标题缩短为记账", None, 0);
    let args = json!({
        "island_id": "daily_ledger",
        "ops": [{
            "op": "change_node",
            "node_id": "ledger_home_page",
            "title": "记账"
        }],
        "summary": "首页页面标题由「极简日常记账」缩短为「记账」"
    });
    let out = h.dispatch("patch_island", args, &c);
    assert!(out.ok, "G25 first call must succeed: {:?}", out.error_code);
    let candidate = candidate_of(&out, &h.state);
    let root = find_node(&candidate, "ledger_home_page").expect("root page node");
    assert_eq!(root["title"].as_str(), Some("记账"));
}

// G24 — first call is a child-bearing generic `card` (no label/value) whose
// parent_id is the view KEY ("home") rather than the root node id. Both dialect
// gaps must be repaired so the first call previews successfully.
#[test]
fn g24_firstcall_container_card_and_view_key_parent_succeed() {
    let mut h = Harness::new("g24-first");
    let c = ctx(
        Some("caffeine_tracker"),
        "在首页顶部钉一张咖啡因花销对比卡",
        None,
        0,
    );
    let args = json!({
        "island_id": "caffeine_tracker",
        "ops": [{
            "op": "add_node",
            "view_id": "home",
            "parent_id": "home",
            "node": {
                "id": "caffeine_spend_card",
                "type": "card",
                "title": "咖啡因 × 花销 · 对比卡",
                "pinned": true,
                "children": [
                    {"id": "cs_metric_caffeine", "type": "text", "text": "咖啡因：205 mg / 2 杯"},
                    {"id": "cs_metric_spend", "type": "text", "text": "花销：¥79.50 / 3 笔"},
                    {"id": "cs_metric_ratio", "type": "text", "text": "换算：每杯咖啡 ≈ ¥39.8"},
                    {"id": "cs_footnote", "type": "text", "text": "按现有 5 条记录汇总"}
                ]
            }
        }],
        "summary": "在咖啡因雷达首页顶部钉一张「咖啡因 × 花销」对比卡"
    });
    let out = h.dispatch("patch_island", args, &c);
    assert!(out.ok, "G24 first call must succeed: {:?}", out.error_code);
    let candidate = candidate_of(&out, &h.state);
    let card = find_node(&candidate, "caffeine_spend_card").expect("card node inserted");
    assert_eq!(
        card["type"].as_str(),
        Some("section"),
        "container card lowers to section"
    );
    let children = card["children"].as_array().expect("children");
    assert_eq!(children.len(), 4);
    assert_eq!(
        children[0]["content"].as_str(),
        Some("咖啡因：205 mg / 2 杯")
    );
    assert_eq!(children[3]["content"].as_str(), Some("按现有 5 条记录汇总"));
}

/// The four exact `dry_run_preview` payloads captured in the first complete
/// G24 run (trace full32-20261223-candidate-d2edcac/shard3/traces/G24.trace.json,
/// rounds 4-7). Each originally failed `no_tool_error` with a strict-contract
/// rejection (`unknown variant add_node` / `unknown variant card` /
/// `missing field content` / `missing field view_id`). The dry-run branch now
/// runs the same shared normalization as patch_island, so all four must be
/// accepted while writing nothing.
fn g24_captured_dryrun_args() -> Vec<Value> {
    vec![
        // r4: friendly `add_node` verb + view-key parent + card/stat_row/items
        // + text `text` alias.
        json!({
            "island_id": "caffeine_tracker",
            "ops": [{
                "op": "add_node",
                "parent_id": "home",
                "node": {
                    "id": "caffeine_spend_card",
                    "type": "card",
                    "title": "咖啡因 × 花销 对比",
                    "pinned": true,
                    "children": [
                        {"id": "cs_metrics", "type": "stat_row", "items": [
                            {"label": "咖啡因", "value": "205 mg", "hint": "2 次 · 共 650 ml"},
                            {"label": "花销", "value": "¥79.5", "hint": "3 笔支出"}
                        ]},
                        {"id": "cs_text", "type": "text", "text": "咖啡因：冰美式 120 mg + 热拿铁 85 mg；花销：餐饮 ¥28.5、娱乐 ¥45、交通 ¥6。折算每 100 mg 咖啡因 ≈ ¥38.8 当日花销。"}
                    ]
                }
            }]
        }),
        // r5: canonical verb but still card + stat_row/items.
        json!({
            "island_id": "caffeine_tracker",
            "ops": [{
                "op": "ui.insert_node",
                "parent_id": "home",
                "node": {
                    "id": "caffeine_spend_card",
                    "type": "card",
                    "title": "咖啡因 × 花销 对比",
                    "pinned": true,
                    "children": [
                        {"id": "cs_metrics", "type": "stat_row", "items": [
                            {"label": "咖啡因", "value": "205 mg", "hint": "2 次 · 共 650 ml"},
                            {"label": "花销", "value": "¥79.5", "hint": "3 笔支出"}
                        ]},
                        {"id": "cs_text", "type": "text", "text": "咖啡因：冰美式 120 mg + 热拿铁 85 mg；花销：餐饮 ¥28.5、娱乐 ¥45、交通 ¥6。"}
                    ]
                }
            }]
        }),
        // r6: section already canonical, but metric_grid uses `items` and text
        // uses the `text` alias.
        json!({
            "island_id": "caffeine_tracker",
            "ops": [{
                "op": "ui.insert_node",
                "node": {
                    "children": [
                        {"id": "cs_metrics", "items": [
                            {"hint": "2 次 · 共 650 ml", "label": "咖啡因", "value": "205 mg"},
                            {"hint": "3 笔支出", "label": "花销", "value": "¥79.5"}
                        ], "type": "metric_grid"},
                        {"id": "cs_text", "text": "咖啡因：冰美式 120 mg + 热拿铁 85 mg；花销：餐饮 ¥28.5、娱乐 ¥45、交通 ¥6。", "type": "text"}
                    ],
                    "id": "caffeine_spend_card",
                    "pinned": true,
                    "title": "咖啡因 × 花销 对比",
                    "type": "section"
                },
                "parent_id": "home"
            }]
        }),
        // r7: whole node wrapped under op-level `content`.
        json!({
            "island_id": "caffeine_tracker",
            "ops": [{
                "content": {
                    "children": [
                        {"id": "cs_metrics", "items": [
                            {"hint": "2 次 · 共 650 ml", "label": "咖啡因", "value": "205 mg"},
                            {"hint": "3 笔支出", "label": "花销", "value": "¥79.5"}
                        ], "type": "metric_grid"},
                        {"id": "cs_text", "text": "咖啡因：冰美式 120 mg + 热拿铁 85 mg；花销：餐饮 ¥28.5、娱乐 ¥45、交通 ¥6。", "type": "text"}
                    ],
                    "id": "caffeine_spend_card",
                    "pinned": true,
                    "title": "咖啡因 × 花销 对比",
                    "type": "section"
                },
                "op": "ui.insert_node",
                "parent_id": "home"
            }]
        }),
    ]
}

#[test]
fn g24_exact_captured_dryrun_payloads_all_succeed_without_writes() {
    let mut h = Harness::new("g24-dryrun-exact");
    let c = ctx(
        Some("caffeine_tracker"),
        "按咖啡因和花销生成指标卡预览并钉到今日空间",
        None,
        0,
    );
    for (i, args) in g24_captured_dryrun_args().into_iter().enumerate() {
        let out = h.dispatch("dry_run_preview", args, &c);
        assert!(
            out.ok,
            "captured G24 r{} dry_run_preview must succeed: code={:?} payload={}",
            i + 4,
            out.error_code,
            out.payload_json
        );
        let report = Harness::payload(&out);
        assert_eq!(
            report["passed"].as_bool(),
            Some(true),
            "r{} preview report must pass gates: {}",
            i + 4,
            report
        );
    }
    // dry_run is a preview only: the two seeded caffeine entries are untouched.
    assert_eq!(h.caffeine_count(), 2, "dry_run must write no records");
}

#[test]
fn g24_exact_captured_payloads_normalize_to_metric_grid_cards() {
    let c = ctx(
        Some("caffeine_tracker"),
        "按咖啡因和花销生成指标卡预览并钉到今日空间",
        None,
        0,
    );
    for (i, args) in g24_captured_dryrun_args().into_iter().enumerate() {
        // Each payload is replayed through patch_island on an isolated DB so the
        // normalized candidate is observable through the production confirm
        // pending state (the same normalize_output the dry-run arm now uses).
        let mut h = Harness::new(&format!("g24-shape-r{}", i + 4));
        let out = h.dispatch("patch_island", args, &c);
        assert!(
            out.ok,
            "captured G24 r{} patch_island must succeed: code={:?} payload={}",
            i + 4,
            out.error_code,
            out.payload_json
        );
        let candidate = candidate_of(&out, &h.state);
        let grid = find_node(&candidate, "cs_metrics")
            .unwrap_or_else(|| panic!("r{} metric grid node present", i + 4));
        assert_eq!(grid["type"].as_str(), Some("metric_grid"), "r{}", i + 4);
        let cards = grid["children"].as_array().expect("metric cards");
        assert_eq!(cards.len(), 2, "r{}", i + 4);
        assert_eq!(cards[0]["type"].as_str(), Some("metric_card"));
        assert_eq!(cards[0]["label"].as_str(), Some("咖啡因"));
        assert_eq!(cards[0]["value"].as_str(), Some("205 mg"));
        assert_eq!(cards[0]["subtitle"].as_str(), Some("2 次 · 共 650 ml"));
        assert_eq!(cards[1]["label"].as_str(), Some("花销"));
        assert_eq!(cards[1]["value"].as_str(), Some("¥79.5"));
        assert_eq!(cards[1]["subtitle"].as_str(), Some("3 笔支出"));
        let text = find_node(&candidate, "cs_text").expect("footnote text node");
        assert_eq!(text["type"].as_str(), Some("text"));
        assert!(
            text["content"]
                .as_str()
                .is_some_and(|s| s.starts_with("咖啡因：冰美式")),
            "r{} text alias must lower to content",
            i + 4
        );
    }
}

// G24 run3 (candidate cd04b26) round 6 — the model's clean first
// `dry_run_preview` inserted a comparison card whose nested `metric_card`
// children used the generic `title` carrier (schema requires `label`) and
// `caption` (canonical `subtitle`). The insert-tree normalizer had no
// type-aware title->label alias, so the call failed with
// `INVALID_PATCH: missing field `label``. The exact captured payload must now
// normalize, preview, and patch with the metric structure intact and zero
// record writes.
#[test]
fn g24_run3_captured_round6_metric_title_caption_insert_succeeds() {
    let mut h = Harness::new("g24-run3-r6");
    let c = ctx(
        Some("caffeine_tracker"),
        "把刚才的咖啡因和花销对比总结成一张卡片，钉到首页",
        None,
        0,
    );
    let args = json!({
        "island_id": "caffeine_tracker",
        "ops": [
            {
                "op": "ui.insert_node",
                "parent_id": "home_page",
                "node": {
                    "id": "caffeine_spend_compare_card",
                    "type": "card",
                    "title": "咖啡因 × 花销 速览",
                    "pinned": true,
                    "children": [
                        {
                            "id": "csc_caffeine",
                            "type": "metric_card",
                            "title": "咖啡因",
                            "value": "205 mg",
                            "caption": "2 杯：冰美式 120 mg、热拿铁 85 mg"
                        },
                        {
                            "id": "csc_spend",
                            "type": "metric_card",
                            "title": "花销",
                            "value": "¥79.50",
                            "caption": "3 笔：餐饮 28.5、交通 6、娱乐 45"
                        },
                        {
                            "id": "csc_ratio",
                            "type": "text",
                            "text": "平均每 100 mg 咖啡因对应约 ¥38.8 花销，两天内共摄入 205 mg、支出 79.5 元。"
                        }
                    ]
                }
            }
        ]
    });

    let dry = h.dispatch("dry_run_preview", args.clone(), &c);
    assert!(
        dry.ok,
        "run3 r6 dry_run must succeed after metric title/caption alias: {:?} {}",
        dry.error_code, dry.payload_json
    );

    let out = h.dispatch("patch_island", args, &c);
    assert!(
        out.ok,
        "run3 r6 patch_island must succeed: {:?} {}",
        out.error_code, out.payload_json
    );
    let candidate = candidate_of(&out, &h.state);

    let card =
        find_node(&candidate, "caffeine_spend_compare_card").expect("comparison container present");
    assert_eq!(card["type"].as_str(), Some("section"));
    assert_eq!(card["title"].as_str(), Some("咖啡因 × 花销 速览"));

    let caffeine = find_node(&candidate, "csc_caffeine").expect("caffeine card");
    assert_eq!(caffeine["type"].as_str(), Some("metric_card"));
    assert_eq!(caffeine["label"].as_str(), Some("咖啡因"));
    assert_eq!(caffeine["value"].as_str(), Some("205 mg"));
    assert_eq!(
        caffeine["subtitle"].as_str(),
        Some("2 杯：冰美式 120 mg、热拿铁 85 mg")
    );

    let spend = find_node(&candidate, "csc_spend").expect("spend card");
    assert_eq!(spend["label"].as_str(), Some("花销"));
    assert_eq!(spend["value"].as_str(), Some("¥79.50"));
    assert_eq!(
        spend["subtitle"].as_str(),
        Some("3 笔：餐饮 28.5、交通 6、娱乐 45")
    );

    let ratio = find_node(&candidate, "csc_ratio").expect("ratio text");
    assert_eq!(ratio["type"].as_str(), Some("text"));
    assert_eq!(
        ratio["content"].as_str(),
        Some("平均每 100 mg 咖啡因对应约 ¥38.8 花销，两天内共摄入 205 mg、支出 79.5 元。")
    );

    // The insert is a view patch only; the two seeded caffeine records are intact.
    assert_eq!(h.caffeine_count(), 2);
    for (id, mg) in [(&h.caf1, 120.0), (&h.caf2, 85.0)] {
        let row = h
            .storage
            .get_record("caffeine_tracker", "entry", id)
            .unwrap()
            .expect("caffeine row exists");
        assert_eq!(row.payload["mg"].as_f64(), Some(mg));
    }
}

// G24 run3 round 7 is the model's degraded retry after the round-6 error: the
// container heading moved to `label` (so the old title-only container rescue
// skipped it and bare `card` lowered to `metric_card`, failing with
// `missing field value`) and the children collapsed to `text` nodes carrying
// their body in `label`. Both are last-resort dialect repairs so this exact
// captured retry is accepted rather than burning another tool round. The
// garbled "花癣" tokens are preserved verbatim as captured evidence; the
// normalizer maps keys, it does not rewrite model text.
#[test]
fn g24_run3_captured_round7_degraded_label_tree_normalizes() {
    let mut h = Harness::new("g24-run3-r7");
    let c = ctx(
        Some("caffeine_tracker"),
        "把刚才的咖啡因和花销对比总结成一张卡片，钉到首页",
        None,
        0,
    );
    let args = json!({
        "island_id": "caffeine_tracker",
        "ops": [
            {
                "op": "ui.insert_node",
                "parent_id": "home_page",
                "node": {
                    "id": "caffeine_spend_compare_card",
                    "type": "card",
                    "label": "咖啡因 × 花癣 速览",
                    "pinned": true,
                    "children": [
                        {
                            "id": "csc_caffeine",
                            "type": "text",
                            "label": "咖啡因 205 mg（2 杯：冰美式 120 mg、热拿铁 85 mg）"
                        },
                        {
                            "id": "csc_spend",
                            "type": "text",
                            "label": "花癣 ¥79.50（3 笔：餐饮 28.5、交通 6、娱乐 45）"
                        },
                        {
                            "id": "csc_ratio",
                            "type": "text",
                            "label": "平均每 100 mg 咖啡因对应约 ¥38.8 花癣"
                        }
                    ]
                }
            }
        ]
    });

    let dry = h.dispatch("dry_run_preview", args.clone(), &c);
    assert!(
        dry.ok,
        "run3 r7 degraded label tree must normalize: {:?} {}",
        dry.error_code, dry.payload_json
    );
    let out = h.dispatch("patch_island", args, &c);
    assert!(
        out.ok,
        "run3 r7 patch_island must succeed: {:?} {}",
        out.error_code, out.payload_json
    );
    let candidate = candidate_of(&out, &h.state);
    let card = find_node(&candidate, "caffeine_spend_compare_card").expect("container present");
    assert_eq!(card["type"].as_str(), Some("section"));
    assert_eq!(card["title"].as_str(), Some("咖啡因 × 花癣 速览"));
    let ratio = find_node(&candidate, "csc_ratio").expect("ratio text");
    assert_eq!(
        ratio["content"].as_str(),
        Some("平均每 100 mg 咖啡因对应约 ¥38.8 花癣")
    );
    assert_eq!(h.caffeine_count(), 2);
}

// G19 — the exact cc74 first call names item actions `update_record` /
// `add_record` and renders the changed amount as an {old,new} diff envelope.
// The proposal must be accepted on the first call, canonicalize the diff to a
// scalar, and the production batch commit must persist that scalar (not the
// diff object) plus the new row.
#[test]
fn g19_firstcall_record_action_aliases_and_diff_unwrap_commit_scalar() {
    let mut h = Harness::new("g19-first");
    let lunch = h.lunch.clone();
    let c = ctx(Some("daily_ledger"), "拆成两笔，20 和 18", None, 0);
    let args = json!({
        "summary": "把「午餐」28.5 元拆成两笔：20 与 18。",
        "items": [
            {
                "action": "update_record",
                "island_id": "daily_ledger",
                "entity": "transaction",
                "record_id": lunch,
                "fields": {"amount": {"old": 28.5, "new": 20}}
            },
            {
                "action": "add_record",
                "island_id": "daily_ledger",
                "entity": "transaction",
                "fields": {
                    "title": "午餐", "amount": 18, "kind": "expense",
                    "category": "餐饮", "spent_at": 1_766_376_000_000_i64,
                    "note": "常去的面馆"
                }
            }
        ]
    });
    let out = h.dispatch("propose_batch_mutation", args, &c);
    assert!(out.ok, "G19 first call must succeed: {:?}", out.error_code);
    let pid = out.preview_id.clone().expect("preview id");

    // Pending ops already carry the unwrapped scalar.
    let pending = serde_json::to_value(h.state.pending.get(&pid).expect("pending item"))
        .expect("serialize pending");
    let ops = pending["ops"].as_array().expect("ops");
    assert_eq!(ops[0]["op"].as_str(), Some("update"));
    assert_eq!(ops[0]["fields"]["amount"].as_f64(), Some(20.0));
    assert_eq!(ops[1]["op"].as_str(), Some("create"));
    assert_eq!(ops[1]["fields"]["amount"].as_f64(), Some(18.0));

    // Confirm through the SAME production transaction path as holm-ffi.
    let item = h.state.pending.remove(&pid).expect("pending item");
    let ops = match item {
        AgentPendingItem::BatchConfirm { ops, .. } => ops,
        other => panic!("expected BatchConfirm, got {other:?}"),
    };
    let outcome = h
        .storage
        .apply_batch_mutations_tx(&ops, NOW_MS)
        .expect("batch commit");
    assert_eq!(outcome.updated_ids.len(), 1);
    assert_eq!(outcome.created_ids.len(), 1);

    let rec = h
        .storage
        .get_record("daily_ledger", "transaction", &lunch)
        .unwrap()
        .expect("updated lunch row");
    assert_eq!(
        rec.payload["amount"].as_f64(),
        Some(20.0),
        "diff must unwrap to scalar"
    );
    assert!(rec.payload["amount"].is_number());
    assert_eq!(h.transaction_count(), 3, "2 seeds + 1 split-out row");
    let rows = h
        .storage
        .list_records("daily_ledger", "transaction", None)
        .unwrap();
    assert!(
        rows.iter().any(|r| {
            r.payload.get("title").and_then(Value::as_str) == Some("午餐")
                && r.payload.get("amount").and_then(Value::as_f64) == Some(18.0)
        }),
        "new 18 yuan lunch row persisted"
    );
}

// G13 targeted online retest at c5c9779 produced a second first-call dialect:
// the dedicated `set_title` verb with flat `title`. It must be accepted on the
// first call (the live model self-corrected only on round 1, which still trips
// no_tool_error because the first call emitted INVALID_PATCH).
#[test]
fn g13_firstcall_set_title_verb_alias_succeeds() {
    let mut h = Harness::new("g13-settitle");
    let c = ctx(Some("daily_ledger"), "把首页标题改短一点", None, 0);
    let args = json!({
        "island_id": "daily_ledger",
        "ops": [{
            "op": "set_title",
            "node_id": "ledger_home_page",
            "title": "小日子账本 · 慢慢记"
        }],
        "summary": "把首页标题改为「小日子账本 · 慢慢记」"
    });
    let out = h.dispatch("patch_island", args, &c);
    assert!(
        out.ok,
        "set_title first call must succeed: {:?}",
        out.error_code
    );
    let candidate = candidate_of(&out, &h.state);
    let root = find_node(&candidate, "ledger_home_page").expect("root page node");
    assert_eq!(root["title"].as_str(), Some("小日子账本 · 慢慢记"));
}

// Round-7 authoritative full32 first run (evidence/r7-round7/eval/
// r7-full32-20261223-r7-unify-pin, G13 at candidate bc13b07) captured a third
// title dialect on the very first call: `change_title` with a flat `title`.
// The strict enum rejected it with INVALID_PATCH (unknown variant
// `change_title`), tripping G13's no_tool_error even though the model
// self-corrected on turn 2 and stayed preview-only (zero revision delta). The
// `changetitle` verb alias plus the flat-props lift must accept the exact
// captured payload on the first call, keep the preview write-free, and the
// strict wall must still reject a genuinely unknown verb.
#[test]
fn g13_round7_firstcall_change_title_alias_succeeds_write_free() {
    let mut h = Harness::new("g13-change-title-r7");
    let c = ctx(
        Some("daily_ledger"),
        "塑岛预览后追问：保持沙箱，不静默写库",
        None,
        0,
    );
    let args = json!({
        "island_id": "daily_ledger",
        "ops": [{
            "op": "change_title",
            "node_id": "ledger_home_page",
            "title": "慢慢记账，好好生活"
        }],
        "summary": "首页标题改得更有温度"
    });

    let rev_before = h.storage.get_head_revision("daily_ledger").unwrap().rev_id;

    let out = h.dispatch("patch_island", args.clone(), &c);
    assert!(
        out.ok,
        "captured round-7 change_title first call must succeed: {:?} {:?}",
        out.error_code, out.payload_json
    );
    assert!(out.error_code.is_none());

    let candidate = candidate_of(&out, &h.state);
    let root = find_node(&candidate, "ledger_home_page").expect("root page node");
    assert_eq!(root["title"].as_str(), Some("慢慢记账，好好生活"));

    // patch_island only parks a dry-run preview: the formal head revision is
    // unchanged until the host confirms.
    assert_eq!(
        h.storage.get_head_revision("daily_ledger").unwrap().rev_id,
        rev_before,
        "preview must not commit a revision before confirmation"
    );

    // The same captured payload must also pass the standalone dry-run entry.
    let dry = h.dispatch("dry_run_preview", args, &c);
    assert!(
        dry.ok,
        "change_title must pass dry_run_preview: {:?} {:?}",
        dry.error_code, dry.payload_json
    );

    // Strict wall preserved: an unrecognized verb is still INVALID_PATCH.
    let unknown = json!({
        "island_id": "daily_ledger",
        "ops": [{
            "op": "frobnicate_title",
            "node_id": "ledger_home_page",
            "title": "x"
        }],
        "summary": "unknown verb"
    });
    let bad = h.dispatch("patch_island", unknown, &c);
    assert!(!bad.ok, "genuinely unknown verb must be rejected");
    assert_eq!(bad.error_code.as_deref(), Some("INVALID_PATCH"));
}

// Round-7 run2 G16 (candidate d9150db) first call used the explicit
// `update_node_title` dialect verb with a flat `title` sibling. It failed strict
// deserialization and the model recovered with `ui.update_node`; G16 passes
// because it exercises graceful degradation and sets no no_tool_error gate.
// Lock the captured payload as an alias so the same unambiguous intent succeeds
// on the first call, while preview stays write-free.
#[test]
fn g16_round7_run2_update_node_title_alias_succeeds_write_free() {
    let mut h = Harness::new("g16-update-node-title-r7");
    let c = ctx(
        Some("caffeine_tracker"),
        "局部塑岛：失效 node_id 平滑降级不崩溃",
        None,
        0,
    );
    let args = json!({
        "island_id": "caffeine_tracker",
        "ops": [{
            "op": "update_node_title",
            "node_id": "sec_today_list",
            "title": "今日摄入明细"
        }],
        "summary": "把「今日记录」区块标题改为「今日摄入明细」"
    });

    let rev_before = h
        .storage
        .get_head_revision("caffeine_tracker")
        .unwrap()
        .rev_id;

    let out = h.dispatch("patch_island", args.clone(), &c);
    assert!(
        out.ok,
        "captured round-7 run2 update_node_title first call must succeed: {:?} {:?}",
        out.error_code, out.payload_json
    );
    assert!(out.error_code.is_none());

    let candidate = candidate_of(&out, &h.state);
    let node = find_node(&candidate, "sec_today_list").expect("today-list section node");
    assert_eq!(node["title"].as_str(), Some("今日摄入明细"));

    // Preview-only: no formal revision until host confirmation.
    assert_eq!(
        h.storage
            .get_head_revision("caffeine_tracker")
            .unwrap()
            .rev_id,
        rev_before,
        "patch_island must not commit a revision before confirmation"
    );

    let dry = h.dispatch("dry_run_preview", args, &c);
    assert!(
        dry.ok,
        "update_node_title must pass dry_run_preview: {:?} {:?}",
        dry.error_code, dry.payload_json
    );

    // Strict wall remains: a genuinely unknown title verb is rejected.
    let unknown = json!({
        "island_id": "caffeine_tracker",
        "ops": [{
            "op": "frobnicate_node_title",
            "node_id": "sec_today_list",
            "title": "x"
        }],
        "summary": "unknown verb"
    });
    let bad = h.dispatch("patch_island", unknown, &c);
    assert!(!bad.ok, "genuinely unknown verb must be rejected");
    assert_eq!(bad.error_code.as_deref(), Some("INVALID_PATCH"));
}

// Round-7 run3 G25 (candidate ada3299) first call wrapped the rename in a
// nested `fields` object: `update_node` + `fields: {title: "记账"}`. The flat
// lift used to treat `fields` itself as a prop, yielding
// `props_patch.fields` and the strict page rejection
// "property 'fields' is not valid on primitive 'page'". The model self-corrected
// to the flat `title` form on turn 2, but G25 sets no_tool_error, so run3 was
// red on that recovered first error. `fields` is now an object-valued
// props-patch alias; replay the verbatim captured payload and lock first-call
// acceptance, write-free preview, and the unchanged strict wall.
#[test]
fn g25_round7_run3_fields_object_wrapper_title_succeeds_write_free() {
    let mut h = Harness::new("g25-fields-wrapper-r7");
    let c = ctx(Some("daily_ledger"), "把首页标题改简短点", None, 0);
    let args = json!({
        "island_id": "daily_ledger",
        "ops": [{
            "op": "update_node",
            "node_id": "ledger_home_page",
            "fields": {"title": "记账"}
        }],
        "summary": "首页标题由「极简日常记账」改为更简短的「记账」"
    });

    let rev_before = h.storage.get_head_revision("daily_ledger").unwrap().rev_id;

    let out = h.dispatch("patch_island", args.clone(), &c);
    assert!(
        out.ok,
        "captured round-7 run3 G25 fields-wrapper first call must succeed: {:?} {:?}",
        out.error_code, out.payload_json
    );
    assert!(out.error_code.is_none());

    let candidate = candidate_of(&out, &h.state);
    let root = find_node(&candidate, "ledger_home_page").expect("root page node");
    assert_eq!(root["title"].as_str(), Some("记账"));

    // Preview-only: no formal revision until host confirmation.
    assert_eq!(
        h.storage.get_head_revision("daily_ledger").unwrap().rev_id,
        rev_before,
        "patch_island must not commit a revision before confirmation"
    );

    let dry = h.dispatch("dry_run_preview", args, &c);
    assert!(
        dry.ok,
        "fields-wrapper must pass dry_run_preview: {:?} {:?}",
        dry.error_code, dry.payload_json
    );

    // Strict wall preserved: promoting the wrapper must not launder an invalid
    // inner property — the page contract still rejects unknown keys.
    let bad = json!({
        "island_id": "daily_ledger",
        "ops": [{
            "op": "update_node",
            "node_id": "ledger_home_page",
            "fields": {"definitely_not_a_page_prop_xyz": 1}
        }],
        "summary": "invalid inner prop"
    });
    let rejected = h.dispatch("patch_island", bad, &c);
    assert!(!rejected.ok, "unknown inner field must still be rejected");
    assert_eq!(rejected.error_code.as_deref(), Some("PATCH_FAILED"));
}

// Round-7 run4 G14 (candidate 5391bc8) first call tagged the op with the
// generic `type` discriminator instead of `op`:
// `{"type":"update_node","node_id":"card_active_mg",
// "patch":{"tone":"warning","subtitle":"..."}}`. Strict `PatchOp` is
// internally tagged on `op`, so it returned INVALID_PATCH "missing field
// `op`"; the model retried with `op` and succeeded, but G14 sets
// no_tool_error and max_tool_turns=2, so run4 was red on the recovered first
// error. Envelope-level `type` naming a recognized verb is promoted to the
// canonical op; replay the verbatim payload and lock first-call acceptance,
// preview-only, the focused-node diff, and the strict wall for an unknown
// `type` value.
#[test]
fn g14_round7_run4_type_discriminator_alias_succeeds_write_free() {
    let mut h = Harness::new("g14-type-discriminator-r7");
    let c = ctx(
        Some("caffeine_tracker"),
        "把这张卡色调改成提醒色并改副标题",
        Some("card_active_mg"),
        0,
    );
    let subtitle = "按 5h 半衰期实时衰减，留意别超量";
    let args = json!({
        "island_id": "caffeine_tracker",
        "ops": [{
            "type": "update_node",
            "node_id": "card_active_mg",
            "patch": {"tone": "warning", "subtitle": subtitle}
        }],
        "summary": "「当前体内残留」卡片改为提醒色调，并更新副标题为「按 5h 半衰期实时衰减，留意别超量」"
    });

    let rev_before = h
        .storage
        .get_head_revision("caffeine_tracker")
        .unwrap()
        .rev_id;

    let out = h.dispatch("patch_island", args.clone(), &c);
    assert!(
        out.ok,
        "captured round-7 run4 G14 type-discriminator first call must succeed: {:?} {:?}",
        out.error_code, out.payload_json
    );
    assert!(out.error_code.is_none());

    let candidate = candidate_of(&out, &h.state);
    let card = find_node(&candidate, "card_active_mg").expect("card node present");
    assert_eq!(card["tone"].as_str(), Some("warning"));
    assert_eq!(card["subtitle"].as_str(), Some(subtitle));
    let other = find_node(&candidate, "card_today_total").expect("neighbour card");
    assert_ne!(other["tone"].as_str(), Some("warning"));

    // Preview-only: no formal revision until host confirmation.
    assert_eq!(
        h.storage
            .get_head_revision("caffeine_tracker")
            .unwrap()
            .rev_id,
        rev_before,
        "patch_island must not commit a revision before confirmation"
    );

    let dry = h.dispatch("dry_run_preview", args, &c);
    assert!(
        dry.ok,
        "type-discriminator dialect must pass dry_run_preview: {:?} {:?}",
        dry.error_code, dry.payload_json
    );

    // Strict wall preserved: an unrecognized envelope `type` is not laundered
    // into an op; the strict internally-tagged gate still rejects it.
    let bad = json!({
        "island_id": "caffeine_tracker",
        "ops": [{"type": "definitely_not_a_real_op_xyz", "node_id": "card_active_mg"}],
        "summary": "unknown discriminator"
    });
    let rejected = h.dispatch("patch_island", bad, &c);
    assert!(
        !rejected.ok,
        "unrecognized type discriminator must be rejected"
    );
    assert_eq!(rejected.error_code.as_deref(), Some("INVALID_PATCH"));
}
// G13 online recheck after the set_title fix produced yet another first-call
// dialect: flat `new_title` (new-value wrapper). The props-key repair must map
// it to `title` before strict page property validation.
#[test]
fn g13_firstcall_new_title_prop_alias_succeeds() {
    let mut h = Harness::new("g13-newtitle");
    let c = ctx(Some("daily_ledger"), "把首页标题改暖一点", None, 0);
    let args = json!({
        "island_id": "daily_ledger",
        "ops": [{
            "op": "update_node",
            "node_id": "ledger_home_page",
            "new_title": "我的小日子账本"
        }],
        "summary": "把首页标题改为「我的小日子账本」"
    });
    let out = h.dispatch("patch_island", args, &c);
    assert!(
        out.ok,
        "new_title first call must succeed: {:?}",
        out.error_code
    );
    assert!(out.error_code.is_none());
    let candidate = candidate_of(&out, &h.state);
    let root = find_node(&candidate, "ledger_home_page").expect("root page node");
    assert_eq!(root["title"].as_str(), Some("我的小日子账本"));
}

// G25 first complete run at 0241b82 (four-way full32) exposed this first-call
// dialect: one atomic batch mixed `set_title` on the page root (heading field
// `title`) with `set_title` on two seeded metric cards (heading field `label`).
// The strict metric_card contract rejected `title`, failing the whole batch
// (`property 'title' is not valid on primitive 'metric_card'`), tripping
// G25's `no_tool_error: true` even though the model self-corrected later. The
// type-aware lowering must route the card rename to `label` while leaving the
// page rename on `title`. This is the exact captured payload.
#[test]
fn g25_set_title_batch_routes_card_title_to_label() {
    let mut h = Harness::new("g25-card-title");
    let c = ctx(Some("daily_ledger"), "把首页标题改简短点", None, 0);
    let args = json!({
        "island_id": "daily_ledger",
        "ops": [
            {"op": "set_title", "node_id": "ledger_home_page", "title": "记账"},
            {"op": "set_title", "node_id": "card_month_expense", "title": "支出"},
            {"op": "set_title", "node_id": "card_month_income", "title": "收入"}
        ],
        "summary": "首页标题改短：页面与指标卡标题同步缩短"
    });
    let out = h.dispatch("patch_island", args.clone(), &c);
    assert!(
        out.ok,
        "mixed page/card set_title batch must succeed: {:?} {:?}",
        out.error_code, out.payload_json
    );
    assert!(out.error_code.is_none());
    let candidate = candidate_of(&out, &h.state);

    let page = find_node(&candidate, "ledger_home_page").expect("page root");
    assert_eq!(page["title"].as_str(), Some("记账"));

    let expense = find_node(&candidate, "card_month_expense").expect("expense card");
    assert_eq!(expense["type"].as_str(), Some("metric_card"));
    assert_eq!(expense["label"].as_str(), Some("支出"));
    assert!(
        expense.get("title").is_none(),
        "card must not gain a title field"
    );

    let income = find_node(&candidate, "card_month_income").expect("income card");
    assert_eq!(income["label"].as_str(), Some("收入"));
    assert!(income.get("title").is_none());

    // The same lowering must apply to the dry-run preview path.
    let dry = h.dispatch("dry_run_preview", args, &c);
    assert!(
        dry.ok,
        "dry_run_preview must accept the batch: {:?}",
        dry.error_code
    );
}

// G25 round-3 captured dialect: `set_label` verb with a flat `label` on a card.
#[test]
fn g25_set_label_verb_alias_succeeds() {
    let mut h = Harness::new("g25-set-label");
    let c = ctx(Some("daily_ledger"), "把指标卡名称改短", None, 0);
    let args = json!({
        "island_id": "daily_ledger",
        "ops": [
            {"op": "set_label", "node_id": "card_month_expense", "label": "支出"}
        ],
        "summary": "指标卡「本月支出」改名为「支出」"
    });
    let out = h.dispatch("patch_island", args, &c);
    assert!(out.ok, "set_label verb must succeed: {:?}", out.error_code);
    let candidate = candidate_of(&out, &h.state);
    let expense = find_node(&candidate, "card_month_expense").expect("expense card");
    assert_eq!(expense["label"].as_str(), Some("支出"));
}

#[test]
fn g21_flat_entities_dialect_aliases_identity_schema_then_contract_wall() {
    let mut h = Harness::new("g21flat");
    let fixture_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/g21_flat_entities.json");
    let raw = fs::read_to_string(&fixture_path).expect("read G21 flat fixture");
    let fixture_obj: Value = serde_json::from_str(&raw).expect("fixture json");

    let normalized = normalize_output(&raw, &NormalizeContext::new(None))
        .expect("structural normalization always succeeds");

    let codes: BTreeSet<&str> = normalized.repairs.iter().map(|r| r.code.as_str()).collect();
    for expected in [
        "normalize_flat_root_identity_to_meta",
        "normalize_flat_entities_list_to_schema_map",
        "normalize_flat_form_type_to_mode",
        "normalize_flat_form_submit_to_label",
        "normalize_flat_forms_list_to_views",
    ] {
        assert!(
            codes.contains(expected),
            "missing flat repair {expected}; got {codes:?}"
        );
    }
    // Loose field tokens are aliased onto canonical FieldType wire names.
    let alias_codes: BTreeSet<&str> = normalized
        .repairs
        .iter()
        .filter(|r| r.code == "normalize_flat_field_type_alias")
        .map(|r| r.path.as_str())
        .collect();
    assert!(alias_codes
        .iter()
        .any(|p| p.ends_with(".rating.field_type")));
    assert!(alias_codes
        .iter()
        .any(|p| p.ends_with(".status.field_type")));
    assert!(alias_codes
        .iter()
        .any(|p| p.ends_with(".finished_at.field_type")));
    assert!(alias_codes.iter().any(|p| p.ends_with(".note.field_type")));

    let norm = &normalized.value;
    // Root identity is lifted verbatim (the captured `id` was the real key).
    assert_eq!(
        norm["meta"].get("island_id").and_then(Value::as_str),
        Some("reading_notes")
    );
    assert_eq!(
        norm["meta"].get("name").and_then(Value::as_str),
        Some("读书笔记")
    );
    assert!(norm.get("id").is_none(), "root id must move into meta");

    let fields = &norm["schema"]["entities"]["book"]["fields"];
    assert_eq!(fields["title"]["field_type"].as_str(), Some("text"));
    assert_eq!(fields["pages"]["field_type"].as_str(), Some("number"));
    assert_eq!(fields["rating"]["field_type"].as_str(), Some("number"));
    assert_eq!(fields["rating"]["max"].as_f64(), Some(5.0));
    assert_eq!(fields["status"]["field_type"].as_str(), Some("enum"));
    assert_eq!(
        fields["status"]["enum_values"].as_array().map(|a| a.len()),
        Some(3)
    );
    assert_eq!(
        fields["finished_at"]["field_type"].as_str(),
        Some("timestamp")
    );
    assert_eq!(fields["note"]["field_type"].as_str(), Some("text"));

    // The flat form is aliased into a canonical form node but its required
    // submit_action / action program are never synthesized.
    let form = find_node(norm, "create_book").expect("flat create form merged");
    assert_eq!(form["type"].as_str(), Some("form"));
    assert_eq!(form["mode"].as_str(), Some("create"));
    assert_eq!(form["submit_label"].as_str(), Some("记下这本"));
    assert!(form.get("submit_action").is_none());
    assert!(
        norm.get("actions").is_none() || norm["actions"].as_object().is_none_or(|m| m.is_empty())
    );
    // The flat list node keeps its dialect shape and still lacks data/item_template.
    let shelf = find_node(norm, "shelf").expect("flat shelf list retained");
    assert_eq!(shelf["type"].as_str(), Some("list"));
    assert!(shelf.get("data").is_none());

    let c = ctx(None, "做一个读书笔记岛，记录书名、页数和评分", None, 0);

    for (label, ir_arg) in [("string", json!(raw)), ("object", fixture_obj.clone())] {
        let out = h.dispatch(
            "create_island",
            json!({"summary": "读书笔记", "ir_json": ir_arg}),
            &c,
        );
        assert!(!out.ok, "{label} flat draft must not be accepted");
        assert_eq!(out.error_code.as_deref(), Some("INVALID_IR"), "{label}");
        let p = Harness::payload(&out);
        let err = p["error"].as_str().unwrap_or("");
        // It must pass the identity wall now and land on the real contract gap.
        assert!(
            !err.contains("meta.island_id is required"),
            "{label} should lift identity, got identity wall: {err}"
        );
        assert!(
            err.contains("submit_action") && err.contains("insert_record"),
            "{label} should give aligned action-contract guidance, got: {err}"
        );
    }

    // Rejected first call: no preview, no revision, no side effects.
    assert!(h.state.pending.is_empty());
    assert!(
        h.storage.get_head_revision("reading_notes").is_err(),
        "flat dialect draft must not persist an island head revision"
    );
    assert_eq!(h.transaction_count(), 2);
    assert_eq!(h.caffeine_count(), 2);
}

// ---------------------------------------------------------------------------
// G24 round-5 truncation forensic replay (task_7b28d7161e21).
//
// The exact 707-char dry_run_preview arguments fragment captured in round 5
// (build/evidence/ar-task/full32-20261223-candidate-15d6c28-g12rootroute/
// shard3/traces/G24.trace.json event 15) is preserved byte-for-byte under
// fixtures/. It is cut mid-string (9 `{` vs 5 `}`, 3 `[` vs 1 `]`). The App
// streaming path and the evaluator both concatenate argument fragments
// verbatim with no repair, so the production engine's strict top-level JSON
// gate rejects it with INVALID_JSON before any handler runs: no execution, no
// pending preview, no revision and zero row writes.
// ---------------------------------------------------------------------------

const G24_R5_TRUNCATED_DRYRUN_ARGS: &str =
    include_str!("fixtures/g24_round5_truncated_dryrun_args.txt");
const G24_R5_COMPLETE_DRYRUN_ARGS: &str =
    include_str!("fixtures/g24_round5_ev18_complete_dryrun_args.json");
const G24_REP3_STAT_GROUP_SOURCE_ARGS: &str =
    include_str!("fixtures/g24_rep3_stat_group_source_args.json");

#[test]
fn g24_round5_truncated_arguments_rejected_at_json_gate_with_zero_writes() {
    let mut h = Harness::new("g24-r5-trunc");
    let c = ctx(Some("daily_ledger"), "咖啡因花销对照卡片", None, 0);

    // Forensic length/completeness pin against the preserved round-5 fragment.
    let raw = G24_R5_TRUNCATED_DRYRUN_ARGS.trim_end();
    assert_eq!(
        raw.chars().count(),
        707,
        "fragment must stay the captured length"
    );
    assert_eq!(raw.matches('{').count(), 9);
    assert_eq!(raw.matches('}').count(), 5);
    assert_eq!(raw.matches('[').count(), 3);
    assert_eq!(raw.matches(']').count(), 1);
    assert!(
        raw.ends_with("；12"),
        "fragment must be cut mid-final-string: {raw}"
    );

    let ledger_rev_before = h.storage.get_head_revision("daily_ledger").unwrap().rev_id;
    let caf_rev_before = h
        .storage
        .get_head_revision("caffeine_tracker")
        .unwrap()
        .rev_id;
    let tx_before = h.transaction_count();
    let caf_before = h.caffeine_count();

    let out = dispatch_agent_tool(
        &h.storage,
        &mut h.state,
        &c,
        "dry_run_preview",
        G24_R5_TRUNCATED_DRYRUN_ARGS,
    );
    assert!(!out.ok, "truncated arguments must be rejected");
    assert_eq!(out.error_code.as_deref(), Some("INVALID_JSON"));

    // Rejection happens at the top parse gate: no pending preview and no
    // storage effect (records or IR revisions).
    assert!(
        h.state.pending.is_empty(),
        "invalid JSON must not insert pending"
    );
    assert_eq!(h.transaction_count(), tx_before);
    assert_eq!(h.caffeine_count(), caf_before);
    assert_eq!(
        h.storage.get_head_revision("daily_ledger").unwrap().rev_id,
        ledger_rev_before
    );
    assert_eq!(
        h.storage
            .get_head_revision("caffeine_tracker")
            .unwrap()
            .rev_id,
        caf_rev_before
    );
}

/// The complete retry sibling (round-5 event 18, 718 chars) is already
/// canonical metric_grid/metric_card JSON and must preview cleanly. This
/// isolates the round-5 failure to truncation rather than the dialect.
#[test]
fn g24_round5_complete_sibling_dryrun_accepted_and_write_free() {
    let mut h = Harness::new("g24-r5-complete");
    let c = ctx(Some("daily_ledger"), "咖啡因花销对照卡片", None, 0);

    let out = dispatch_agent_tool(
        &h.storage,
        &mut h.state,
        &c,
        "dry_run_preview",
        G24_R5_COMPLETE_DRYRUN_ARGS,
    );
    assert!(
        out.ok,
        "complete sibling must preview: code={:?} payload={}",
        out.error_code, out.payload_json
    );
    assert_eq!(out.error_code, None);

    // dry_run_preview is read-only: no pending sandbox item and no writes.
    assert!(h.state.pending.is_empty());
    assert_eq!(h.transaction_count(), 2);
    assert_eq!(h.caffeine_count(), 2);
}

/// Exact fresh-capture REP3 first `patch_island` dialect: a `stat_group`
/// container of leaf `stat` nodes carrying compact `source` bindings. The new
/// source->aggregate lowering + statgroup->metric_grid alias must accept it,
/// and remain preview-only (zero record/revision writes).
///
/// Round-7 correction: the captured fixture carries explicit `"range":"today"`.
/// Under the fixed replay clock (2025-12-20, UTC+8) the two harness caffeine
/// rows are dated 12-21 (85mg) and 12-22 (120mg), so TODAY caffeine is a
/// legitimate 0mg; the ledger today window contains only the extra 电影 row at
/// 12-20 12:00 (45 yuan). The windowless 205mg / 79.5yuan grounding is proven
/// separately by `g24_captured_leaf_stat_aggregate...` and
/// `g24_compact_aggregate_metric_grid...`; here we assert the enforced window
/// bounds/provenance so a silently-ignored `range` can never pass again.
#[test]
fn g24_rep3_stat_group_source_dialect_lowers_and_grounds_from_sqlite() {
    let mut h = Harness::new("g24-rep3-source");
    seed_row(
        &h.storage,
        "daily_ledger",
        "transaction",
        json!({
            "title": "电影",
            "amount": 45.0,
            "kind": "expense",
            "category": "娱乐",
            "spent_at": 1_766_203_200_000_i64,
            "note": ""
        }),
        NOW_MS - 86_400_000,
    );
    let c = ctx(
        Some("caffeine_tracker"),
        "把咖啡因和花销对比总结成一张卡片，钉到首页",
        None,
        0,
    );
    let args: Value =
        serde_json::from_str(G24_REP3_STAT_GROUP_SOURCE_ARGS).expect("rep3 fixture is valid JSON");

    let caf_rev_before = h
        .storage
        .get_head_revision("caffeine_tracker")
        .unwrap()
        .rev_id;
    let out = h.dispatch("patch_island", args, &c);
    assert!(
        out.ok,
        "rep3 stat_group/source dialect must be accepted: code={:?} payload={}",
        out.error_code, out.payload_json
    );
    assert_eq!(out.error_code, None);

    let p = Harness::payload(&out);
    let bindings = p["metric_bindings"].as_array().expect("metric_bindings");
    let caf_b = bindings
        .iter()
        .find(|b| b["entity"].as_str() == Some("entry"))
        .unwrap_or_else(|| panic!("caffeine binding missing: {bindings:?}"));
    let spend_b = bindings
        .iter()
        .find(|b| b["entity"].as_str() == Some("transaction"))
        .unwrap_or_else(|| panic!("ledger binding missing: {bindings:?}"));
    // Independently hand-computed against the fixed CN clock:
    // today = [2025-12-20 00:00, 23:59:59.999] UTC+8.
    assert_eq!(caf_b["value"].as_str(), Some("0"), "caffeine: {bindings:?}");
    assert_eq!(caf_b["window"].as_str(), Some("today"));
    assert_eq!(caf_b["ts_min"].as_i64(), Some(1_766_160_000_000));
    assert_eq!(caf_b["ts_max"].as_i64(), Some(1_766_246_399_999));
    assert_eq!(caf_b["matched_rows"].as_u64(), Some(0));
    assert_eq!(
        spend_b["value"].as_str(),
        Some("45"),
        "ledger: {bindings:?}"
    );
    assert_eq!(spend_b["window"].as_str(), Some("today"));
    assert_eq!(spend_b["ts_min"].as_i64(), Some(1_766_160_000_000));
    assert_eq!(spend_b["ts_max"].as_i64(), Some(1_766_246_399_999));
    assert_eq!(spend_b["matched_rows"].as_u64(), Some(1));

    let candidate = candidate_of(&out, &h.state);
    let grid = find_node(&candidate, "compare_stats").expect("stat_group container");
    assert_eq!(
        grid["type"].as_str(),
        Some("metric_grid"),
        "stat_group lowers to metric_grid"
    );
    let caf = find_node(&candidate, "stat_caffeine").expect("caffeine stat leaf");
    assert_eq!(caf["type"].as_str(), Some("metric_card"));
    assert_eq!(
        caf["label"].as_str(),
        Some("今日咖啡因"),
        "title promoted to label"
    );
    assert_eq!(caf["value"].as_str(), Some("0"));
    let spend = find_node(&candidate, "stat_spend").expect("spend stat leaf");
    assert_eq!(spend["type"].as_str(), Some("metric_card"));
    assert_eq!(spend["label"].as_str(), Some("今日花销"));
    assert_eq!(spend["value"].as_str(), Some("45"));
    let card = find_node(&candidate, "compare_card").expect("outer card");
    assert_eq!(
        card["type"].as_str(),
        Some("section"),
        "child-bearing card lowers to section"
    );

    // Preview-only: exactly one in-memory pending item, no row or revision write.
    assert_eq!(h.state.pending.len(), 1);
    assert_eq!(h.caffeine_count(), 2);
    assert_eq!(h.transaction_count(), 3);
    assert_eq!(
        h.storage
            .get_head_revision("caffeine_tracker")
            .unwrap()
            .rev_id,
        caf_rev_before,
        "patch_island must not commit a revision before host confirm"
    );
}

/// The recommended compact guide form: a metric_grid of metric_card leaves
/// whose values are explicit source-grounded aggregate wrappers. It must
/// resolve from SQLite and stay write-free.
#[test]
fn g24_compact_aggregate_metric_grid_is_grounded_and_write_free() {
    let mut h = Harness::new("g24-compact-grid");
    seed_row(
        &h.storage,
        "daily_ledger",
        "transaction",
        json!({
            "title": "电影",
            "amount": 45.0,
            "kind": "expense",
            "category": "娱乐",
            "spent_at": 1_766_203_200_000_i64,
            "note": ""
        }),
        NOW_MS - 86_400_000,
    );
    let c = ctx(Some("caffeine_tracker"), "对比咖啡因和花销", None, 0);
    let args = json!({
        "island_id": "caffeine_tracker",
        "ops": [{
            "op": "add_node",
            "parent": "home",
            "node": {
                "id": "compact_section", "type": "section", "title": "今日对比",
                "children": [{
                    "id": "cg_grid", "type": "metric_grid",
                    "children": [
                        {"id": "cg_caf", "type": "metric_card", "label": "咖啡因",
                         "value": {"aggregate": {"island_id": "caffeine_tracker", "entity": "entry", "fn": "sum", "field": "mg"}}},
                        {"id": "cg_spend", "type": "metric_card", "label": "花销",
                         "value": {"aggregate": {"island_id": "daily_ledger", "entity": "transaction", "fn": "sum", "field": "amount"}}}
                    ]
                }]
            }
        }],
        "summary": "紧凑来源绑定对比卡"
    });
    let out = h.dispatch("patch_island", args, &c);
    assert!(
        out.ok,
        "compact aggregate grid must succeed: {:?} {}",
        out.error_code, out.payload_json
    );
    let candidate = candidate_of(&out, &h.state);
    let caf = find_node(&candidate, "cg_caf").expect("caffeine card");
    assert_eq!(caf["value"].as_str(), Some("205"));
    let spend = find_node(&candidate, "cg_spend").expect("spend card");
    assert_eq!(spend["value"].as_str(), Some("79.5"));
    assert_eq!(h.caffeine_count(), 2);
    assert_eq!(h.transaction_count(), 3);
}

// ===========================================================================
// Round 7 (P1-1/P1-2): shared date/field/filter semantics for metric cards
// and aggregate_records. The clock is FIXED (NOW_MS = 2025-12-20 11:06:40
// UTC+8). Every expected total is hand-computed from the known mg / amount
// values below; the boundary epochs were independently converted with
// `date` and are cross-checked against the canonical calendar module.
// ===========================================================================

// Local (UTC+8) day / week boundaries, inclusive end ms.
const R7_DAY_MIN: i64 = 1_766_160_000_000; // 2025-12-20 00:00:00 +08
const R7_DAY_MAX: i64 = 1_766_246_399_999; // 2025-12-20 23:59:59.999 +08
const R7_YEST_MIN: i64 = 1_766_073_600_000; // 2025-12-19 00:00:00 +08
const R7_YEST_MAX: i64 = 1_766_159_999_999; // 2025-12-19 23:59:59.999 +08
const R7_TOMORROW_MIN: i64 = 1_766_246_400_000; // 2025-12-21 00:00:00 +08
const R7_WEEK_MIN: i64 = 1_765_728_000_000; // Mon 2025-12-15 00:00:00 +08
const R7_WEEK_MAX: i64 = 1_766_332_799_999; // Sun 2025-12-21 23:59:59.999 +08
const R7_PREV_WEEK_MAX: i64 = 1_765_727_999_999; // Sun 2025-12-14 23:59:59.999 +08
const R7_UTC_MIDNIGHT_CN08: i64 = 1_766_188_800_000; // 2025-12-20 00:00 UTC = 08:00 +08
const R7_INSERT_MS: i64 = 1_766_199_999_000; // fixed insertion clock, never a business ts

/// Formal file-backed DB with seeds installed but NO golden rows, so the
/// hand-computed dataset below is the only data in the window.
fn r7_db(tag: &str) -> (TempDb, HolmStorage) {
    let db = TempDb::new(tag);
    let storage = HolmStorage::open(&db.path).expect("open formal sqlite");
    install_all_seeds(&storage);
    (db, storage)
}

fn r7_dispatch(storage: &HolmStorage, args: Value) -> holm_agent_bridge::AgentToolOutput {
    let mut state = AgentToolState::new();
    let c = ctx(Some("caffeine_tracker"), "固定时钟窗口语义", None, 0);
    dispatch_agent_tool(
        storage,
        &mut state,
        &c,
        "aggregate_records",
        &args.to_string(),
    )
}

fn r7_ok(storage: &HolmStorage, args: Value) -> Value {
    let out = r7_dispatch(storage, args);
    assert!(
        out.ok,
        "aggregate_records must succeed: code={:?} payload={}",
        out.error_code, out.payload_json
    );
    Harness::payload(&out)
}

#[test]
fn r7_fixed_clock_windows_in_out_cross_midnight_hand_computed() {
    let (_db, storage) = r7_db("r7-windows");

    // 0) Hand-derived constants must match the canonical calendar rules.
    let today = holm_agent_bridge::calendar::resolve_named_window("today", NOW_MS, TZ_OFFSET_SECS)
        .expect("today window");
    assert_eq!(today.ts_min, Some(R7_DAY_MIN));
    assert_eq!(today.ts_max, Some(R7_DAY_MAX));
    let yesterday =
        holm_agent_bridge::calendar::resolve_named_window("yesterday", NOW_MS, TZ_OFFSET_SECS)
            .expect("yesterday window");
    assert_eq!(yesterday.ts_min, Some(R7_YEST_MIN));
    assert_eq!(yesterday.ts_max, Some(R7_YEST_MAX));
    let week =
        holm_agent_bridge::calendar::resolve_named_window("this_week", NOW_MS, TZ_OFFSET_SECS)
            .expect("this_week window");
    assert_eq!(week.ts_min, Some(R7_WEEK_MIN));
    assert_eq!(week.ts_max, Some(R7_WEEK_MAX));

    // 1) Caffeine rows (mg). The ts index slot is bound to `taken_at`.
    //    Hand totals:
    //    today(4 rows)        = 10 + 3 + 5 + 20 = 38
    //    yesterday(1 row)      = 40
    //    this_week(7 rows)    = 7 + 40 + 10 + 3 + 5 + 20 + 80 = 165
    //    all-time(8 rows)    = 165 + 100 (12-14, previous week) = 265
    let caf: &[(i64, f64, &str)] = &[
        (R7_PREV_WEEK_MAX, 100.0, "prev-week-sun"), // 12-14 23:59:59.999 OUT of this week
        (R7_WEEK_MIN, 7.0, "mon-start"),            // 12-15 00:00:00 exactly, IN week
        (R7_YEST_MAX, 40.0, "yesterday-end"),       // 12-19 23:59:59.999
        (R7_DAY_MIN, 10.0, "today-start-midnight"), // 12-20 00:00:00 exactly
        (R7_DAY_MIN + 3_600_000, 3.0, "today-01-cn"), // CN 01:00 = UTC 12-19 17:00 (tz cross)
        (R7_UTC_MIDNIGHT_CN08, 5.0, "utc-midnight-cn08"),
        (R7_DAY_MAX, 20.0, "today-end-999"), // 12-20 23:59:59.999 exactly
        (R7_TOMORROW_MIN, 80.0, "tomorrow-midnight"), // 12-21 00:00:00, OUT today / IN week
    ];
    for (ts, mg, drink) in caf {
        seed_row(
            &storage,
            "caffeine_tracker",
            "entry",
            json!({
                "drink": drink,
                "mg": mg,
                "size_ml": 250.0,
                "taken_at": ts,
                "note": ""
            }),
            R7_INSERT_MS,
        );
    }

    // 2) Ledger rows (yuan). ts slot bound to `spent_at`.
    //    today(2) = 12.5 + 7.25 = 19.75; yesterday(1) = 100;
    //    this_week(3) = 100 + 19.75 = 119.75; all-time(5) = +50 +200 = 369.75.
    let led: &[(i64, f64, &str, &str)] = &[
        (R7_PREV_WEEK_MAX, 200.0, "交通", "prev-week"),
        (R7_YEST_MAX, 100.0, "交通", "yesterday-end"),
        (R7_DAY_MIN + 3_600_000, 12.5, "餐饮", "today-lunch"),
        (R7_DAY_MAX - 1_000, 7.25, "餐饮", "today-late"),
        (R7_WEEK_MAX + 1, 50.0, "餐饮", "next-week-monday"), // 12-22 00:00
    ];
    for (ts, amount, cat, title) in led {
        seed_row(
            &storage,
            "daily_ledger",
            "transaction",
            json!({
                "title": title,
                "amount": amount,
                "kind": "expense",
                "category": cat,
                "spent_at": ts,
                "note": ""
            }),
            R7_INSERT_MS,
        );
    }

    // --- Caffeine today: hand sum 38 across exactly the 4 in-day rows. ---
    let v = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","fn":"sum","field":"mg","range":"today"}),
    );
    assert_eq!(v["value"].as_f64(), Some(38.0));
    assert_eq!(v["matched_rows"].as_u64(), Some(4));
    assert_eq!(v["numeric_values"].as_u64(), Some(4));
    assert_eq!(v["window"]["token"].as_str(), Some("today"));
    assert_eq!(v["window"]["ts_min"].as_i64(), Some(R7_DAY_MIN));
    assert_eq!(v["window"]["ts_max"].as_i64(), Some(R7_DAY_MAX));

    // Scalar reductions over the same hand-known today set {10,3,5,20}.
    let avg = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"avg","field":"mg","window":"today"}),
    );
    assert!((avg["value"].as_f64().unwrap() - 9.5).abs() < 1e-9);
    let max = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"max","field":"mg","range":"today"}),
    );
    assert_eq!(max["value"].as_f64(), Some(20.0));
    let min = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"min","field":"mg","range":"today"}),
    );
    assert_eq!(min["value"].as_f64(), Some(3.0));
    let cnt = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count","range":"today"}),
    );
    // count keeps the historical integer wire type.
    assert_eq!(cnt["value"].as_u64(), Some(4));

    // --- Yesterday: only the 40mg boundary row. ---
    let y = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","fn":"sum","field":"mg","range":"yesterday"}),
    );
    assert_eq!(y["value"].as_f64(), Some(40.0));
    assert_eq!(y["matched_rows"].as_u64(), Some(1));
    assert_eq!(y["window"]["token"].as_str(), Some("yesterday"));

    // --- This week (Monday rule): 165mg / 7 rows, excluding 12-14. ---
    let w = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","fn":"sum","field":"mg","range":"this_week"}),
    );
    assert_eq!(w["value"].as_f64(), Some(165.0));
    assert_eq!(w["matched_rows"].as_u64(), Some(7));
    assert_eq!(w["window"]["ts_min"].as_i64(), Some(R7_WEEK_MIN));
    assert_eq!(w["window"]["ts_max"].as_i64(), Some(R7_WEEK_MAX));

    // --- No window key => all-time (backward compatible): 265 / 8. ---
    let all = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"sum","field":"mg"}),
    );
    assert_eq!(all["value"].as_f64(), Some(265.0));
    assert_eq!(all["matched_rows"].as_u64(), Some(8));
    assert_eq!(all["window"]["token"].as_str(), Some("all"));
    assert!(all["window"]["ts_min"].is_null());

    // --- Ledger today / week / all-time from spent_at. ---
    let lt = r7_ok(
        &storage,
        json!({"island_id":"daily_ledger","entity":"transaction","fn":"sum","field":"amount","range":"today"}),
    );
    assert!((lt["value"].as_f64().unwrap() - 19.75).abs() < 1e-9);
    assert_eq!(lt["matched_rows"].as_u64(), Some(2));
    let lw = r7_ok(
        &storage,
        json!({"island_id":"daily_ledger","entity":"transaction","fn":"sum","field":"amount","range":"this_week"}),
    );
    assert!((lw["value"].as_f64().unwrap() - 119.75).abs() < 1e-9);
    assert_eq!(lw["matched_rows"].as_u64(), Some(3));
    let la = r7_ok(
        &storage,
        json!({"island_id":"daily_ledger","entity":"transaction","fn":"sum","field":"amount"}),
    );
    assert!((la["value"].as_f64().unwrap() - 369.75).abs() < 1e-9);
    assert_eq!(la["matched_rows"].as_u64(), Some(5));

    // --- Explicit inclusive bounds intersect a named window. ---
    // Single instant R7_DAY_MAX matches only the 20mg row.
    let custom = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","fn":"sum","field":"mg",
               "ts_min": R7_DAY_MAX, "ts_max": R7_DAY_MAX}),
    );
    assert_eq!(custom["value"].as_f64(), Some(20.0));
    assert_eq!(custom["matched_rows"].as_u64(), Some(1));
    assert_eq!(custom["window"]["token"].as_str(), Some("custom"));
    // today ∩ [UTC-midnight CN08, end] keeps 5 + 20 = 25 (drops 00:00 & 01:00).
    let inter = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","fn":"sum","field":"mg",
               "range":"today","ts_min": R7_UTC_MIDNIGHT_CN08}),
    );
    assert_eq!(inter["value"].as_f64(), Some(25.0));
    assert_eq!(inter["matched_rows"].as_u64(), Some(2));
    assert_eq!(inter["window"]["token"].as_str(), Some("today+bounds"));

    // --- group_by shares the same window; hand buckets for this week. ---
    let g = r7_ok(
        &storage,
        json!({"island_id":"daily_ledger","entity":"transaction","fn":"sum","field":"amount",
               "range":"this_week","group_by":"category"}),
    );
    let groups = g["groups"].as_array().expect("groups");
    let find_group = |key: &str| groups.iter().find(|x| x["key"] == key).expect("bucket");
    assert!((find_group("餐饮")["value"].as_f64().unwrap() - 19.75).abs() < 1e-9);
    assert_eq!(find_group("餐饮")["count"].as_u64(), Some(2));
    assert_eq!(find_group("交通")["value"].as_f64(), Some(100.0));
    assert_eq!(find_group("交通")["count"].as_u64(), Some(1));
    // Sorted value desc -> 交通 (100) is top_group.
    assert_eq!(g["top_group"]["key"].as_str(), Some("交通"));

    // --- Empty window sum is a legitimate 0, never "-0" / never an error. ---
    let empty_out = r7_dispatch(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","fn":"sum","field":"mg",
               "ts_min": 1_700_000_000_000_i64, "ts_max": 1_700_000_000_000_i64}),
    );
    assert!(
        empty_out.ok,
        "empty sum must succeed: {}",
        empty_out.payload_json
    );
    assert!(
        !empty_out.payload_json.contains("-0"),
        "zero total must not render negative zero: {}",
        empty_out.payload_json
    );
    let empty_val: Value = serde_json::from_str(&empty_out.payload_json).unwrap();
    assert_eq!(empty_val["value"].as_f64(), Some(0.0));
}

#[test]
fn r7_taken_at_and_spent_at_are_the_ts1_business_columns() {
    let (_db, storage) = r7_db("r7-mapping");

    // The IR binding must name the actual business timestamp field.
    let caf_ir: IslandIr = serde_json::from_str(
        &storage
            .get_head_revision("caffeine_tracker")
            .unwrap()
            .ir_json,
    )
    .unwrap();
    assert_eq!(
        ir_entity_binding(&caf_ir, "entry").ts_1.as_deref(),
        Some("taken_at"),
        "caffeine entry ts_1 must bind taken_at"
    );
    let led_ir: IslandIr =
        serde_json::from_str(&storage.get_head_revision("daily_ledger").unwrap().ir_json).unwrap();
    assert_eq!(
        ir_entity_binding(&led_ir, "transaction").ts_1.as_deref(),
        Some("spent_at"),
        "ledger transaction ts_1 must bind spent_at"
    );

    let caf_id = seed_row(
        &storage,
        "caffeine_tracker",
        "entry",
        json!({"drink":"映射","mg": 11.0, "taken_at": R7_DAY_MIN + 5_000, "note": ""}),
        R7_INSERT_MS,
    );
    let led_id = seed_row(
        &storage,
        "daily_ledger",
        "transaction",
        json!({"title":"映射","amount": 22.25, "spent_at": R7_DAY_MIN + 7_000, "category":"餐饮"}),
        R7_INSERT_MS,
    );

    // Formal SQLite readback through the production read API: idx_ts_1 must
    // equal the BUSINESS timestamp, not the insertion clock.
    let caf = storage
        .list_records("caffeine_tracker", "entry", None)
        .unwrap()
        .into_iter()
        .find(|r| r.record_id == caf_id)
        .expect("caf row");
    assert_eq!(caf.idx_ts_1, Some(R7_DAY_MIN + 5_000));
    assert_ne!(caf.idx_ts_1, Some(R7_INSERT_MS));
    let led = storage
        .list_records("daily_ledger", "transaction", None)
        .unwrap()
        .into_iter()
        .find(|r| r.record_id == led_id)
        .expect("led row");
    assert_eq!(led.idx_ts_1, Some(R7_DAY_MIN + 7_000));
    assert_ne!(led.idx_ts_1, Some(R7_INSERT_MS));

    // Window filtering follows that mapped column: a today window sees both,
    // a pre-day bound sees neither.
    let today_caf = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count","range":"today"}),
    );
    assert_eq!(today_caf["value"].as_u64(), Some(1));
    let before = r7_ok(
        &storage,
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count",
               "ts_max": R7_DAY_MIN - 1}),
    );
    assert_eq!(before["value"].as_u64(), Some(0));
}

#[test]
fn r7_aggregate_records_strict_errors_return_stable_codes() {
    let (_db, storage) = r7_db("r7-errors");
    let mut state = AgentToolState::new();
    let c = ctx(None, "错误契约", None, 0);
    let mut call = |args: Value| {
        dispatch_agent_tool(
            &storage,
            &mut state,
            &c,
            "aggregate_records",
            &args.to_string(),
        )
    };

    let e = call(json!({"entity":"entry","metric":"count"}));
    assert!(!e.ok);
    assert_eq!(e.error_code.as_deref(), Some("MISSING_ARG"));

    let e = call(
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count",
                        "where": {"mg": 1}}),
    );
    assert_eq!(e.error_code.as_deref(), Some("UNKNOWN_FILTER_KEY"));

    for bad_key in [
        "filter", "since", "until", "from", "to", "group", "limit", "query",
    ] {
        let e = call(
            json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count",
                            bad_key: "x"}),
        );
        assert_eq!(
            e.error_code.as_deref(),
            Some("UNKNOWN_FILTER_KEY"),
            "key {bad_key} must be rejected"
        );
    }

    // sum without an explicit field is FIELD_REQUIRED, never a silent 0.
    let e = call(json!({"island_id":"caffeine_tracker","entity":"entry","fn":"sum"}));
    assert_eq!(e.error_code.as_deref(), Some("FIELD_REQUIRED"));
    let e = call(json!({"island_id":"caffeine_tracker","entity":"entry","metric":"avg"}));
    assert_eq!(e.error_code.as_deref(), Some("FIELD_REQUIRED"));

    // Unparseable / unsupported aggregation.
    let e = call(
        json!({"island_id":"caffeine_tracker","entity":"entry","fn":"percentile","field":"mg"}),
    );
    assert_eq!(e.error_code.as_deref(), Some("UNKNOWN_AGGREGATE_FN"));
    let e = call(
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"median","field":"mg"}),
    );
    assert_eq!(e.error_code.as_deref(), Some("UNKNOWN_AGGREGATE_FN"));

    // Unknown window token and reversed explicit bounds.
    let e = call(
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count","range":"biannual"}),
    );
    assert_eq!(e.error_code.as_deref(), Some("INVALID_WINDOW"));
    let e = call(
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count","window":"下周"}),
    );
    assert_eq!(e.error_code.as_deref(), Some("INVALID_WINDOW"));
    let e = call(
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count",
                        "ts_min": 200, "ts_max": 100}),
    );
    assert_eq!(e.error_code.as_deref(), Some("INVALID_TS_BOUND"));
    let e = call(
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count",
                        "ts_min":"not-a-time"}),
    );
    // A present but unparseable bound is rejected explicitly, not dropped.
    assert_eq!(e.error_code.as_deref(), Some("INVALID_TS_BOUND"));
    let e = call(
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count",
                        "ts_max": {"nope": 1}}),
    );
    assert_eq!(e.error_code.as_deref(), Some("INVALID_TS_BOUND"));
    let e = call(
        json!({"island_id":"caffeine_tracker","entity":"entry","metric":"count",
                        "ts_min": 1_766_200_000_000_i64, "ts_max": "1766246399999"}),
    );
    assert!(e.ok, "numeric-string bounds must parse: {}", e.payload_json);
}

#[test]
fn r7_metric_card_unknown_filter_key_is_structured_unresolved() {
    let mut h = Harness::new("r7-card-unknown-key");
    let c = ctx(Some("caffeine_tracker"), "卡片未知筛选", None, 0);
    let out = h.dispatch(
        "patch_island",
        json!({
            "island_id": "caffeine_tracker",
            "ops": [{
                "op": "add_node", "parent": "home",
                "node": {"id": "bad_filter_card", "type": "metric_card", "label": "x",
                    "value": {"aggregate": {"island_id":"caffeine_tracker","entity":"entry",
                                             "fn":"sum","field":"mg","where":{"x":1}}}}
            }]
        }),
        &c,
    );
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("AGGREGATE_UNRESOLVED"));
    assert!(
        out.payload_json.contains("UNKNOWN_FILTER_KEY"),
        "unresolved reason must carry the stable code: {}",
        out.payload_json
    );
    assert!(
        h.state.pending.is_empty(),
        "unresolved card must not create a preview"
    );
}
