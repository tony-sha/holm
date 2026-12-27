use std::collections::BTreeMap;

use holm_ir::HolmValue;
use holm_runtime::compat_item114::project_legacy_ir_json;
use holm_runtime::{
    build_resolved_arena, execute_action, ActionRequest, EvalClock, FlatNodeKind,
    NavigationInstruction,
};
use holm_storage::{HolmStorage, RecordFilter};

const TRAVEL_IR: &str = include_str!("fixtures/item114_travel_wishlist.json");
const B09_IR: &str = include_str!("fixtures/item119_b09_applied_ir.json");
const R4_TRAVEL_IR: &str = include_str!("fixtures/r4_qa5_travel_wishlist.json");
const R5_E3_TRAVEL_IR: &str = include_str!("fixtures/r5_e3_travel_wishlist_on_tap.json");
const LEDGER_IR: &str = include_str!("../../../seeds/daily_ledger.json");

const NOW_MS: i64 = 1_797_480_000_000;
const TZ: i32 = 8 * 3600;

fn projected() -> String {
    project_legacy_ir_json(TRAVEL_IR).expect("project travel IR")
}

fn parse_projected() -> holm_ir::IslandIr {
    serde_json::from_str(&projected()).expect("projected IR parses")
}

fn storage_with(json: &str, island_id: &str, name: &str) -> HolmStorage {
    let storage = HolmStorage::open_in_memory().expect("memory storage");
    storage
        .create_island(island_id, name, json, "item114 test", NOW_MS)
        .expect("create island");
    storage
}

fn request<'a>(
    action_id: &'a str,
    active_view: &'a str,
    args: BTreeMap<String, HolmValue>,
    form_draft: BTreeMap<String, HolmValue>,
    route_params: BTreeMap<String, HolmValue>,
) -> ActionRequest<'a> {
    ActionRequest {
        island_id: "travel_wishlist",
        action_id,
        active_view_id: active_view,
        args,
        form_draft,
        view_state: BTreeMap::new(),
        route_params,
        clock: EvalClock::new(NOW_MS, TZ),
        snapshot_seq: 1,
        dry_run: false,
        cross_island_depth: 0,
    }
}

fn find_nodes<'a>(
    arena: &'a holm_runtime::ResolvedArena,
    ir_node_id: &str,
) -> Vec<&'a holm_runtime::FlatResolvedNode> {
    arena
        .nodes
        .iter()
        .filter(|n| n.ir_node_id == ir_node_id)
        .collect()
}

#[test]
fn projection_is_idempotent_and_keeps_contract_seed_untouched() {
    let once = projected();
    let twice = project_legacy_ir_json(&once).expect("second projection");
    assert_eq!(once, twice, "projection must be idempotent");

    // A curated contract seed has no legacy dialect: projection is a byte no-op.
    let ledger_projected = project_legacy_ir_json(LEDGER_IR).expect("ledger projects");
    assert_eq!(
        ledger_projected, LEDGER_IR,
        "contract IR must pass through unchanged"
    );
}

#[test]
fn projection_relabels_fields_and_rewrites_bool_and_scale() {
    let json = projected();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();

    let labels: Vec<&str> = value
        .pointer("/views/add/children")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, vec!["名称", "地点", "想去程度（1–5）"]);

    let placeholders: Vec<&str> = value
        .pointer("/views/add/children")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["placeholder"].as_str().unwrap())
        .collect();
    assert_eq!(placeholders[0], "请输入名称");
    assert_eq!(placeholders[2], "1–5");

    // Item114 P1 layout: the cluster is a vertical stack so the record row owns
    // the full card width; the action buttons live in a second horizontal row.
    let template = &value["views"]["home"]["item_template"];
    assert_eq!(template["type"], "v_stack");
    let cluster_children = template["children"].as_array().unwrap();
    assert_eq!(cluster_children.len(), 2);

    // The original record row is the first child of the vertical cluster.
    let row_node = &cluster_children[0];
    assert_eq!(row_node["type"], "record_row");
    let subtitle = row_node["subtitle"].as_str().unwrap();
    assert!(subtitle.contains("if(item.visited"), "subtitle: {subtitle}");
    assert!(subtitle.contains("已打卡"));
    assert!(subtitle.contains("未打卡"));
    assert!(subtitle.contains("concat(\"想去程度 "));

    // Check-in + delete are in the dedicated action row, never squeezed beside
    // the text column (the P1 clipping root cause).
    let action_row = &cluster_children[1];
    assert_eq!(action_row["type"], "h_stack");
    let buttons = action_row["children"].as_array().unwrap();
    assert_eq!(buttons.len(), 2);
    assert_eq!(buttons[0]["type"], "icon_button");
    assert_eq!(buttons[1]["type"], "icon_button");
    assert_eq!(buttons[1]["id"], "it114_delete_btn_destination");
    assert_eq!(buttons[0]["label"], "打卡");
    assert_eq!(buttons[1]["label"], "删除");

    // Raw item.id must be migrated to item._id in the legacy binding.
    let raw_actions = value["actions"]["check_in"]["steps"].as_array().unwrap();
    assert!(raw_actions.iter().any(|s| s["record_id"] == "args.id"));
}

#[test]
fn arena_shows_chinese_labels_and_no_literal_bool() {
    let ir = parse_projected();
    let storage = storage_with(&projected(), "travel_wishlist", "旅行愿望清单");

    // Seed one row through the (feedback-augmented) create action.
    let mut draft = BTreeMap::new();
    draft.insert("name".to_string(), HolmValue::Text("京都岚山".into()));
    draft.insert("location".to_string(), HolmValue::Text("日本京都".into()));
    draft.insert("desire".to_string(), HolmValue::Int(5));
    let created = execute_action(
        &ir,
        &storage,
        request(
            "add_destination",
            "add",
            BTreeMap::new(),
            draft,
            BTreeMap::new(),
        ),
    )
    .expect("create");
    assert!(created.succeeded, "create should succeed");
    assert_eq!(created.toasts[0].message, "已添加旅行愿望");
    // Requirement 4: a successful create must close the form so the draft cannot
    // linger (Android remembers the form draft; Apple keeps the store draft).
    assert!(
        created
            .navigation
            .iter()
            .any(|n| matches!(n, NavigationInstruction::Dismiss)),
        "create should emit Dismiss, got {:?}",
        created.navigation
    );
    // Step order must be write -> feedback -> close.
    let projected_value: serde_json::Value = serde_json::from_str(&projected()).unwrap();
    let create_steps = projected_value["actions"]["add_destination"]["steps"]
        .as_array()
        .unwrap();
    let ops: Vec<&str> = create_steps
        .iter()
        .filter_map(|s| s.get("op").and_then(|o| o.as_str()))
        .collect();
    assert_eq!(ops, vec!["insert_record", "haptic", "toast", "dismiss"]);

    // Add form labels reach the flat arena.
    let add_arena = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "add",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        2,
        None,
    )
    .expect("add arena");
    let name_field = find_nodes(&add_arena, "input_name")[0];
    match &name_field.kind {
        FlatNodeKind::FieldInput {
            label, placeholder, ..
        } => {
            assert_eq!(label, "名称");
            assert_eq!(placeholder.as_deref(), Some("请输入名称"));
        }
        other => panic!("expected field_input, got {other:?}"),
    }
    let desire_field = find_nodes(&add_arena, "input_desire")[0];
    match &desire_field.kind {
        FlatNodeKind::FieldInput {
            label, placeholder, ..
        } => {
            assert_eq!(label, "想去程度（1–5）");
            assert_eq!(placeholder.as_deref(), Some("1–5"));
        }
        other => panic!("expected field_input, got {other:?}"),
    }

    // Home row renders localized status, never literal true/false.
    let home = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        3,
        None,
    )
    .expect("home arena");
    assert!(home.error_placeholders().is_empty());
    let row = find_nodes(&home, "list_row")[0];
    let subtitle = match &row.kind {
        FlatNodeKind::RecordRow { subtitle, .. } => subtitle.clone().unwrap_or_default(),
        other => panic!("expected record row, got {other:?}"),
    };
    assert!(subtitle.contains("日本京都"), "subtitle={subtitle}");
    assert!(subtitle.contains("想去程度 5/5"), "subtitle={subtitle}");
    assert!(subtitle.contains("未打卡"), "subtitle={subtitle}");
    assert!(
        !subtitle.contains("false"),
        "literal bool leaked: {subtitle}"
    );
    assert!(
        !subtitle.contains("true"),
        "literal bool leaked: {subtitle}"
    );

    // Tap binding lands on the synthesized edit action with the real _id.
    let record_id = match &row.kind {
        FlatNodeKind::RecordRow {
            on_tap: Some(binding),
            ..
        } => {
            assert_eq!(binding.action, "it114_open_edit_destination");
            binding
                .params
                .get("record_id")
                .and_then(HolmValue::as_str)
                .expect("record_id")
                .to_string()
        }
        other => panic!("row missing on_tap: {other:?}"),
    };
    assert!(record_id.starts_with("01"), "real ulid id: {record_id}");

    // Legacy check-in icon button is present with the real id and Chinese label.
    let checkin = find_nodes(&home, "it114_btn_destination_check_in_0");
    assert_eq!(checkin.len(), 1, "check-in button must render");
    match &checkin[0].kind {
        FlatNodeKind::IconButton {
            label,
            action,
            icon,
            ..
        } => {
            assert_eq!(label, "打卡");
            assert_eq!(icon, "checkmark.circle");
            assert_eq!(action.action, "check_in");
            assert_eq!(
                action.params.get("id").and_then(HolmValue::as_str),
                Some(record_id.as_str())
            );
        }
        other => panic!("expected icon button, got {other:?}"),
    }

    // Delete icon button carries the contract confirm gate.
    let delete_btn = find_nodes(&home, "it114_delete_btn_destination");
    assert_eq!(delete_btn.len(), 1);
    match &delete_btn[0].kind {
        FlatNodeKind::IconButton { action, .. } => {
            assert_eq!(action.action, "it114_delete_destination");
            assert_eq!(
                action.params.get("record_id").and_then(HolmValue::as_str),
                Some(record_id.as_str())
            );
            let confirm = action.confirm.as_ref().expect("delete confirm propagated");
            assert!(confirm.destructive);
        }
        other => panic!("expected delete icon button, got {other:?}"),
    }

    // Empty state now exposes a contract create binding.
    let empty = find_nodes(&home, "list_empty");
    // Empty state node is only built when the list has no rows; with one row it
    // is absent from the flat tree. Verify the IR contract instead below.
    let _ = empty;

    // --- check-in flips visited and the row now shows 已打卡 ---
    let mut check_args = BTreeMap::new();
    check_args.insert("id".to_string(), HolmValue::Text(record_id.clone()));
    let checked = execute_action(
        &ir,
        &storage,
        request(
            "check_in",
            "home",
            check_args,
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("check_in");
    assert!(checked.succeeded);
    assert_eq!(checked.toasts[0].message, "已打卡");

    let home2 = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        4,
        None,
    )
    .expect("home arena 2");
    let row2 = &find_nodes(&home2, "list_row")[0];
    let subtitle2 = match &row2.kind {
        FlatNodeKind::RecordRow { subtitle, .. } => subtitle.clone().unwrap_or_default(),
        _ => panic!("row"),
    };
    assert!(subtitle2.contains("已打卡"), "after check-in: {subtitle2}");
    assert!(!subtitle2.contains("未打卡"));

    // --- open_edit navigates to the synthesized edit sheet ---
    let mut open_args = BTreeMap::new();
    open_args.insert("record_id".to_string(), HolmValue::Text(record_id.clone()));
    let opened = execute_action(
        &ir,
        &storage,
        request(
            "it114_open_edit_destination",
            "home",
            open_args,
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("open edit");
    let nav = opened
        .navigation
        .iter()
        .find(|n| matches!(n, NavigationInstruction::Navigate { .. }))
        .expect("navigate instruction");
    match nav {
        NavigationInstruction::Navigate { view_id, .. } => {
            assert_eq!(view_id, "it114_edit_destination");
        }
        _ => unreachable!(),
    }

    // Edit form hydrates the existing record via params.record_id.
    let mut edit_params = BTreeMap::new();
    edit_params.insert("record_id".to_string(), HolmValue::Text(record_id.clone()));
    let edit_arena = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "it114_edit_destination",
        &BTreeMap::new(),
        &edit_params,
        EvalClock::new(NOW_MS, TZ),
        5,
        None,
    )
    .expect("edit arena");
    let form = find_nodes(&edit_arena, "it114_edit_form_destination")[0];
    match &form.kind {
        FlatNodeKind::Form {
            record_id: form_record_id,
            initial_values,
            ..
        } => {
            assert_eq!(form_record_id.as_deref(), Some(record_id.as_str()));
            assert_eq!(
                initial_values.get("name").and_then(HolmValue::as_str),
                Some("京都岚山")
            );
        }
        other => panic!("expected form, got {other:?}"),
    }

    // --- save edit updates desire ---
    let mut edit_draft = BTreeMap::new();
    edit_draft.insert("name".to_string(), HolmValue::Text("京都岚山".into()));
    edit_draft.insert("location".to_string(), HolmValue::Text("日本京都".into()));
    edit_draft.insert("desire".to_string(), HolmValue::Int(4));
    let saved = execute_action(
        &ir,
        &storage,
        request(
            "it114_save_edit_destination",
            "it114_edit_destination",
            BTreeMap::new(),
            edit_draft,
            edit_params.clone(),
        ),
    )
    .expect("save edit");
    assert!(saved.succeeded);
    assert_eq!(saved.toasts[0].message, "已保存修改");

    // --- synthesized delete removes the row and reports feedback ---
    let mut del_args = BTreeMap::new();
    del_args.insert("record_id".to_string(), HolmValue::Text(record_id.clone()));
    let deleted = execute_action(
        &ir,
        &storage,
        request(
            "it114_delete_destination",
            "it114_edit_destination",
            del_args,
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("delete");
    assert!(deleted.succeeded);
    assert!(deleted.had_delete);
    assert_eq!(deleted.toasts[0].message, "已删除旅行愿望");

    let home3 = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        6,
        None,
    )
    .expect("home arena 3");
    assert!(find_nodes(&home3, "list_row").is_empty(), "row deleted");

    // Empty state contract binding + label are present in the IR.
    let value: serde_json::Value = serde_json::from_str(&projected()).unwrap();
    let empty = &value["views"]["home"]["empty_state"];
    assert_eq!(empty["action"]["action"], "it114_open_create_destination");
    assert_eq!(empty["action_label"], "添加旅行愿望");
    assert!(empty.get("action_view").is_none());
}

#[test]
fn project_without_legacy_markers_is_noop() {
    // A minimal contract IR whose list already defines `on_delete` (or an interactive
    // button cluster) passes through byte-for-byte untouched.
    let contract = serde_json::json!({
        "ir_version": "1.0",
        "meta": {"island_id": "t", "name": "T"},
        "schema": {"entities": {"thing": {"name": "事物", "fields": {
            "title": {"field_type": "text", "label": "标题"}
        }}}},
        "queries": {"q": {"entity": "thing"}},
        "views": {"home": {"id": "home", "type": "list", "data": "queries.q",
            "on_delete": {"action": "del_thing", "params": {"record_id": "{{item._id}}"}},
            "item_template": {"id": "r", "type": "record_row", "title": "{{item.title}}",
                "on_tap": {"action": "open_thing", "params": {"record_id": "{{item._id}}"}}}}},
        "actions": {
            "open_thing": {"steps": [{"op": "toast", "message": "ok"}]},
            "del_thing": {"steps": [{"op": "delete_record", "entity": "thing", "record_id": "args.record_id"}]}
        }
    })
    .to_string();
    let out = project_legacy_ir_json(&contract).unwrap();
    assert_eq!(out, contract);
}

#[test]
fn create_feedback_appends_dismiss_only_when_no_close_step() {
    // Legacy create action with only insert_record gains haptic+toast+dismiss.
    let legacy = serde_json::json!({
        "ir_version": "1.0",
        "meta": {"island_id": "t", "name": "T"},
        "schema": {"entities": {"thing": {"name": "事物", "fields": {
            "title": {"field_type": "text", "label": "标题"}
        }}}},
        "views": {"add": {"id": "add", "type": "form", "mode": "create",
            "entity": "thing", "submit_action": "create_thing",
            "children": [{"id": "f", "type": "field_input", "field": "title",
                "label": "title"}]}},
        "actions": {"create_thing": {"steps": [
            {"op": "insert_record", "entity": "thing",
             "data": {"title": "form.title"}}]}}
    })
    .to_string();
    let out: serde_json::Value =
        serde_json::from_str(&project_legacy_ir_json(&legacy).unwrap()).unwrap();
    let ops: Vec<&str> = out["actions"]["create_thing"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s.get("op").and_then(|o| o.as_str()))
        .collect();
    assert_eq!(ops, vec!["insert_record", "haptic", "toast", "dismiss"]);

    // An explicit navigate is already a close/navigation intent: no dismiss.
    let navigated = serde_json::json!({
        "ir_version": "1.0",
        "meta": {"island_id": "t", "name": "T"},
        "schema": {"entities": {"thing": {"name": "事物", "fields": {
            "title": {"field_type": "text", "label": "标题"}
        }}}},
        "views": {"add": {"id": "add", "type": "form", "mode": "create",
            "entity": "thing", "submit_action": "create_thing",
            "children": [{"id": "f", "type": "field_input", "field": "title",
                "label": "title"}]}},
        "actions": {"create_thing": {"steps": [
            {"op": "insert_record", "entity": "thing",
             "data": {"title": "form.title"}},
            {"op": "toast", "message": "done"},
            {"op": "navigate", "view_id": "home", "presentation": "replace"}]}}
    })
    .to_string();
    let out2: serde_json::Value =
        serde_json::from_str(&project_legacy_ir_json(&navigated).unwrap()).unwrap();
    let ops2: Vec<&str> = out2["actions"]["create_thing"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s.get("op").and_then(|o| o.as_str()))
        .collect();
    assert_eq!(ops2, vec!["insert_record", "toast", "navigate"]);
}

// ---------------------------------------------------------------------------
// Item119: B09 applied AI IR (bare labels, no item_actions/action_view).
// ---------------------------------------------------------------------------

fn b09_projected() -> String {
    project_legacy_ir_json(B09_IR).expect("project B09 IR")
}

fn b09_storage_with(json: &str) -> HolmStorage {
    storage_with(json, "travel_wishlist", "旅行愿望清单")
}

#[test]
fn all_contract_seeds_are_byte_noop_and_idempotent() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../seeds");
    let mut seen_ids = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let raw = std::fs::read_to_string(&path).unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let island_id = val["meta"]["island_id"].as_str().unwrap().to_string();
        let once = project_legacy_ir_json(&raw).expect("seed projects");
        assert_eq!(
            once,
            raw,
            "curated seed must be byte-no-op: {}",
            path.display()
        );
        let twice = project_legacy_ir_json(&once).expect("seed re-projects");
        assert_eq!(
            twice,
            once,
            "projection must be idempotent: {}",
            path.display()
        );
        seen_ids.insert(island_id);
    }
    let expected: std::collections::BTreeSet<String> = [
        "agent_approvals",
        "agent_task_inbox",
        "caffeine_tracker",
        "daily_ledger",
        "decision_journal",
        "eval_cockpit",
        "habit_pulse",
        "life_lab",
        "local_knowledge_cards",
        "object_afterlife",
        "temp_rule_lab",
        "user_manual",
        "weekend_handoff",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    assert_eq!(seen_ids, expected, "all 13 curated seeds must be verified");
}

#[test]
fn b09_bare_labels_and_placeholders_project_to_chinese() {
    let json = b09_projected();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();

    let children = value["views"]["add_form"]["children"].as_array().unwrap();
    let labels: Vec<&str> = children
        .iter()
        .map(|c| c["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, vec!["名称", "地点", "想去程度"]);

    let placeholders: Vec<&str> = children
        .iter()
        .map(|c| c["placeholder"].as_str().unwrap())
        .collect();
    assert_eq!(placeholders, vec!["请输入名称", "请输入地点", "1–5"]);

    // Entity display name falls back to schema `label` ("旅行愿望"), never the key.
    assert_eq!(
        value["actions"]["it114_delete_wish"]["steps"][2]["message"],
        "已删除旅行愿望"
    );
    assert_eq!(value["views"]["it114_edit_wish"]["title"], "编辑旅行愿望");
    assert_eq!(
        value["views"]["home"]["empty_state"]["action_label"],
        "添加旅行愿望"
    );

    // The bare row is upgraded to the Item114 v_stack cluster.
    let template = &value["views"]["home"]["item_template"];
    assert_eq!(template["type"], "v_stack");
    let cluster = template["children"].as_array().unwrap();
    assert_eq!(cluster.len(), 2);
    let row = &cluster[0];
    assert_eq!(row["type"], "record_row");
    assert_eq!(
        row["on_tap"]["action"], "it114_open_edit_wish",
        "row tap opens edit"
    );
    assert_eq!(row["on_tap"]["params"]["record_id"], "{{item._id}}");

    // Degree + check-in tokens are supplemented even though the source
    // template referenced only title/place, and are fully Sinicized.
    let subtitle = row["subtitle"].as_str().unwrap();
    assert!(
        subtitle.contains("{{item.place}}"),
        "base subtitle kept: {subtitle}"
    );
    assert!(
        subtitle.contains("concat(\"想去程度 \", item.desire, \"/5\")"),
        "{subtitle}"
    );
    assert!(
        subtitle.contains("if(item.done, \"已打卡\", \"未打卡\")"),
        "{subtitle}"
    );

    // Action row: check-in (bound to the existing check_in action) + edit + delete.
    let buttons = cluster[1]["children"].as_array().unwrap();
    assert_eq!(buttons.len(), 3);
    assert_eq!(buttons[0]["id"], "it114_checkin_btn_wish");
    assert_eq!(buttons[0]["label"], "打卡");
    assert_eq!(buttons[0]["icon"], "checkmark.circle");
    assert_eq!(buttons[0]["action"]["action"], "check_in");
    assert_eq!(buttons[0]["action"]["params"]["id"], "{{item._id}}");
    assert_eq!(buttons[1]["id"], "it114_edit_btn_wish");
    assert_eq!(buttons[1]["label"], "编辑");
    assert_eq!(buttons[1]["action"]["action"], "it114_open_edit_wish");
    assert_eq!(buttons[2]["id"], "it114_delete_btn_wish");
    assert_eq!(buttons[2]["action"]["action"], "it114_delete_wish");

    // The pre-existing check_in write gained haptic + Chinese toast feedback.
    let checkin_ops: Vec<&str> = value["actions"]["check_in"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s.get("op").and_then(|o| o.as_str()))
        .collect();
    assert_eq!(checkin_ops, vec!["update_record", "haptic", "toast"]);
    assert_eq!(
        value["actions"]["check_in"]["steps"][2]["message"],
        "已打卡"
    );

    // Empty state had no action: create CTA is synthesized.
    let empty = &value["views"]["home"]["empty_state"];
    assert_eq!(empty["action"]["action"], "it114_open_create_wish");

    // Create action got feedback + dismiss.
    let create_ops: Vec<&str> = value["actions"]["add_wish"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s.get("op").and_then(|o| o.as_str()))
        .collect();
    assert_eq!(
        create_ops,
        vec!["insert_record", "haptic", "toast", "dismiss"]
    );

    // Idempotent.
    let again = project_legacy_ir_json(&json).unwrap();
    assert_eq!(again, json);
}

#[test]
fn b09_unknown_field_uses_chinese_type_fallback_without_english_key() {
    let raw = serde_json::json!({
        "ir_version": "1.0",
        "meta": {"island_id": "mystery", "name": "M"},
        "schema": {"entities": {"thing": {"label": "事物", "fields": {
            "zz_mystery": {"field_type": "text"}
        }}}},
        "queries": {"q": {"entity": "thing"}},
        "views": {
            "add": {"type": "form", "entity": "thing", "mode": "create",
                "submit_action": "c", "children": [
                    {"id": "f", "type": "field_input", "field": "zz_mystery",
                     "label": "zz_mystery"}]},
            "home": {"type": "list", "data": "queries.q",
                "item_template": {"id": "r", "type": "record_row", "title": "{{item.zz_mystery}}"}}
        },
        "actions": {"c": {"steps": [
            {"op": "insert_record", "entity": "thing", "data": {"zz_mystery": "form.zz_mystery"}}]}}
    })
    .to_string();
    let out = project_legacy_ir_json(&raw).unwrap();
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    let label = value["views"]["add"]["children"][0]["label"]
        .as_str()
        .unwrap();
    let placeholder = value["views"]["add"]["children"][0]["placeholder"]
        .as_str()
        .unwrap();
    assert!(
        !label.contains("mystery"),
        "bare key leaked into label: {label}"
    );
    assert!(
        !placeholder.contains("mystery"),
        "bare key leaked: {placeholder}"
    );
    assert!(label
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)));
}

#[test]
fn b09_real_storage_checkin_edit_and_soft_delete() {
    let projected = b09_projected();
    let ir: holm_ir::IslandIr = serde_json::from_str(&projected).expect("B09 IR parses");
    let storage = b09_storage_with(&projected);

    // Create a wish through the projected action.
    let mut draft = BTreeMap::new();
    draft.insert("title".to_string(), HolmValue::Text("冲绳海边".into()));
    draft.insert("place".to_string(), HolmValue::Text("日本冲绳".into()));
    draft.insert("desire".to_string(), HolmValue::Int(4));
    let created = execute_action(
        &ir,
        &storage,
        request(
            "add_wish",
            "add_form",
            BTreeMap::new(),
            draft,
            BTreeMap::new(),
        ),
    )
    .expect("create wish");
    assert!(created.succeeded);
    assert_eq!(created.toasts[0].message, "已添加旅行愿望");

    let records = storage
        .list_records("travel_wishlist", "wish", None)
        .expect("list");
    assert_eq!(records.len(), 1);
    let record_id = records[0].record_id.clone();
    assert!(record_id.starts_with("01"), "ulid: {record_id}");
    assert_eq!(records[0].payload["done"], serde_json::json!(false));

    // Form arena is fully Chinese.
    let add_arena = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "add_form",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        10,
        None,
    )
    .expect("add arena");
    let title_field = find_nodes(&add_arena, "input_title")[0];
    match &title_field.kind {
        FlatNodeKind::FieldInput {
            label, placeholder, ..
        } => {
            assert_eq!(label, "名称");
            assert_eq!(placeholder.as_deref(), Some("请输入名称"));
        }
        other => panic!("field: {other:?}"),
    }

    // Home row shows supplemented degree + status, no literal bool/key leaks.
    let home = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        11,
        None,
    )
    .expect("home arena");
    assert!(home.error_placeholders().is_empty());
    let row = find_nodes(&home, "wish_list_row")[0];
    let subtitle = match &row.kind {
        FlatNodeKind::RecordRow { subtitle, .. } => subtitle.clone().unwrap_or_default(),
        other => panic!("row: {other:?}"),
    };
    assert!(
        subtitle.contains("冲绳海边") || subtitle.contains("日本冲绳"),
        "{subtitle}"
    );
    assert!(subtitle.contains("想去程度 4/5"), "{subtitle}");
    assert!(subtitle.contains("未打卡"), "{subtitle}");
    assert!(!subtitle.contains("true"), "{subtitle}");
    assert!(!subtitle.contains("false"), "{subtitle}");

    // Check-in button binds the existing action with the real id under `id`.
    let checkin_btn = find_nodes(&home, "it114_checkin_btn_wish")[0];
    match &checkin_btn.kind {
        FlatNodeKind::IconButton { action, .. } => {
            assert_eq!(action.action, "check_in");
            assert_eq!(
                action.params.get("id").and_then(HolmValue::as_str),
                Some(record_id.as_str())
            );
        }
        other => panic!("btn: {other:?}"),
    }

    // Execute check-in: real update_record persists done=true.
    let mut check_args = BTreeMap::new();
    check_args.insert("id".to_string(), HolmValue::Text(record_id.clone()));
    let checked = execute_action(
        &ir,
        &storage,
        request(
            "check_in",
            "home",
            check_args,
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("check_in");
    assert!(checked.succeeded);
    assert_eq!(checked.toasts[0].message, "已打卡");
    let after_check = storage
        .get_record("travel_wishlist", "wish", &record_id)
        .expect("get")
        .expect("record exists");
    assert_eq!(after_check.payload["done"], serde_json::json!(true));

    let home2 = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        12,
        None,
    )
    .expect("home2");
    let subtitle2 = match &find_nodes(&home2, "wish_list_row")[0].kind {
        FlatNodeKind::RecordRow { subtitle, .. } => subtitle.clone().unwrap_or_default(),
        _ => panic!("row"),
    };
    assert!(subtitle2.contains("已打卡"), "{subtitle2}");
    assert!(!subtitle2.contains("未打卡"));

    // Edit sheet hydrates and save persists the new values.
    let mut route = BTreeMap::new();
    route.insert("record_id".to_string(), HolmValue::Text(record_id.clone()));
    let edit_arena = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "it114_edit_wish",
        &BTreeMap::new(),
        &route,
        EvalClock::new(NOW_MS, TZ),
        13,
        None,
    )
    .expect("edit arena");
    let form = find_nodes(&edit_arena, "it114_edit_form_wish")[0];
    match &form.kind {
        FlatNodeKind::Form {
            record_id: rid,
            initial_values,
            ..
        } => {
            assert_eq!(rid.as_deref(), Some(record_id.as_str()));
            assert_eq!(
                initial_values.get("title").and_then(HolmValue::as_str),
                Some("冲绳海边")
            );
        }
        other => panic!("form: {other:?}"),
    }
    let mut edit_draft = BTreeMap::new();
    edit_draft.insert("title".to_string(), HolmValue::Text("冲绳那霸".into()));
    edit_draft.insert("place".to_string(), HolmValue::Text("日本冲绳那霸".into()));
    edit_draft.insert("desire".to_string(), HolmValue::Int(5));
    let saved = execute_action(
        &ir,
        &storage,
        request(
            "it114_save_edit_wish",
            "it114_edit_wish",
            BTreeMap::new(),
            edit_draft,
            route.clone(),
        ),
    )
    .expect("save edit");
    assert!(saved.succeeded);
    assert_eq!(saved.toasts[0].message, "已保存修改");
    let edited = storage
        .get_record("travel_wishlist", "wish", &record_id)
        .unwrap()
        .unwrap();
    assert_eq!(edited.payload["title"], serde_json::json!("冲绳那霸"));
    assert_eq!(edited.payload["desire"], serde_json::json!(5));
    assert_eq!(
        edited.payload["done"],
        serde_json::json!(true),
        "edit must not clobber done"
    );

    // Delete goes through the confirm-gated action and soft-deletes.
    let delete_btn = find_nodes(&home2, "it114_delete_btn_wish");
    let _ = delete_btn;
    let mut del_args = BTreeMap::new();
    del_args.insert("record_id".to_string(), HolmValue::Text(record_id.clone()));
    let deleted = execute_action(
        &ir,
        &storage,
        request(
            "it114_delete_wish",
            "home",
            del_args,
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("delete");
    assert!(deleted.succeeded);
    assert!(deleted.had_delete);
    assert_eq!(deleted.toasts[0].message, "已删除旅行愿望");
    assert!(storage
        .get_record("travel_wishlist", "wish", &record_id)
        .unwrap()
        .is_none());
    let all = storage
        .list_records(
            "travel_wishlist",
            "wish",
            Some(&RecordFilter {
                include_deleted: true,
                ..RecordFilter::default()
            }),
        )
        .expect("list incl deleted");
    assert_eq!(all.len(), 1);
    assert!(all[0].deleted_at.is_some(), "soft delete sets deleted_at");
}

// ---------------------------------------------------------------------------
// Item129 Slice B (R4-F04): nested list + Chinese-labeled AI card projection,
// bare `{{field}}` / enum localization, broken edit-form repair, and cross-island
// read-only list safety.
// ---------------------------------------------------------------------------

fn r4_travel_projected() -> String {
    project_legacy_ir_json(R4_TRAVEL_IR).expect("project R4 travel IR")
}

#[test]
fn r4_travel_nested_chinese_ai_list_projects_card_and_is_idempotent() {
    let once = r4_travel_projected();
    let twice = project_legacy_ir_json(&once).expect("re-project R4 travel IR");
    assert_eq!(once, twice, "R4 travel projection must be idempotent");

    // Even if the x_item114_compat marker is stripped (e.g. after typed IslandIr round-trip),
    // re-projecting the structurally upgraded IR must produce no duplicate clusters or steps.
    let parsed_ir: holm_ir::IslandIr = serde_json::from_str(&once).expect("valid IslandIr");
    let roundtrip_raw = serde_json::to_string(&parsed_ir).unwrap();
    let after_roundtrip = project_legacy_ir_json(&roundtrip_raw).unwrap();
    assert_eq!(
        after_roundtrip, roundtrip_raw,
        "typed IslandIr round-trip must also be structurally idempotent"
    );

    let value: serde_json::Value = serde_json::from_str(&once).unwrap();

    // Authored Chinese labels and placeholders in create_wish stay untouched.
    let create_children = value["views"]["create_wish"]["children"]
        .as_array()
        .unwrap();
    assert_eq!(create_children[0]["label"], "目的地");
    assert_eq!(create_children[0]["placeholder"], "例如：京都");
    assert_eq!(create_children[3]["label"], "最佳季节");

    // Pre-existing broken edit_wish form gained record_id and closed action loop.
    assert_eq!(
        value["views"]["edit_wish"]["record_id"],
        "{{params.record_id}}"
    );
    assert_eq!(
        value["actions"]["edit_wish"]["steps"][0]["params"]["record_id"],
        "coalesce(args.record_id, args.id)"
    );
    assert_eq!(
        value["actions"]["update_wish"]["steps"][0]["record_id"],
        "coalesce(form._id, params.record_id, args.record_id)"
    );

    // Nested list inside page -> section -> list is projected to 360dp v_stack card.
    let list_node = value
        .pointer("/views/home/children/1/children/0")
        .expect("nested wish_list_node");
    assert_eq!(list_node["id"], "wish_list_node");
    let cluster = &list_node["item_template"];
    assert_eq!(cluster["id"], "it114_cluster_wish");
    assert_eq!(cluster["type"], "v_stack");
    assert_eq!(cluster["spacing"], 8);

    let row = &cluster["children"][0];
    assert_eq!(row["id"], "auto_record_row_15");
    assert_eq!(row["type"], "record_row");
    assert_eq!(row["on_tap"]["action"], "it114_open_edit_wish");
    assert_eq!(row["on_tap"]["params"]["record_id"], "{{item._id}}");

    // Bare `{{season}}` was localized to Chinese expression and missing `visited` status added.
    let subtitle = row["subtitle"].as_str().unwrap();
    assert!(subtitle.contains("春季"), "season localized: {subtitle}");
    assert!(subtitle.contains("不限"), "any localized: {subtitle}");
    assert!(
        subtitle.contains("if(item.visited, \"已打卡\", \"未打卡\")"),
        "visited status supplemented: {subtitle}"
    );

    let actions_row = &cluster["children"][1];
    assert_eq!(actions_row["id"], "it114_actions_wish");
    assert_eq!(actions_row["type"], "h_stack");
    assert_eq!(actions_row["spacing"], 8);
    let buttons = actions_row["children"].as_array().unwrap();
    assert_eq!(buttons.len(), 3);
    assert_eq!(buttons[0]["id"], "it114_checkin_btn_wish");
    assert_eq!(buttons[0]["action"]["action"], "it114_checkin_wish");
    assert_eq!(buttons[1]["id"], "it114_edit_btn_wish");
    assert_eq!(buttons[1]["action"]["action"], "it114_open_edit_wish");
    assert_eq!(buttons[2]["id"], "it114_delete_btn_wish");
    assert_eq!(buttons[2]["action"]["action"], "it114_delete_wish");

    // Authored empty-state CTA is preserved.
    assert_eq!(
        list_node["empty_state"]["action"]["action"],
        "item109_nav_create_wish"
    );
    assert_eq!(list_node["empty_state"]["action_label"], "新增心愿");
}

#[test]
fn r4_travel_real_storage_checkin_edit_and_soft_delete() {
    let projected = r4_travel_projected();
    let ir: holm_ir::IslandIr = serde_json::from_str(&projected).expect("R4 IR parses");
    let storage = storage_with(&projected, "travel_wishlist", "旅行愿望清单");

    // 1. Create a wish (leaving season="any", priority="medium", visited=false defaults).
    let mut draft = BTreeMap::new();
    draft.insert("destination".to_string(), HolmValue::Text("京都".into()));
    draft.insert("country".to_string(), HolmValue::Text("日本".into()));
    draft.insert("budget".to_string(), HolmValue::Int(8000));
    draft.insert("note".to_string(), HolmValue::Text("赏枫与抹茶".into()));
    let created = execute_action(
        &ir,
        &storage,
        request(
            "add_wish",
            "create_wish",
            BTreeMap::new(),
            draft,
            BTreeMap::new(),
        ),
    )
    .expect("create wish");
    assert!(created.succeeded);
    assert_eq!(created.toasts[0].message, "已添加旅行心愿");
    assert!(created
        .navigation
        .iter()
        .any(|n| matches!(n, NavigationInstruction::Dismiss)));

    let records = storage
        .list_records("travel_wishlist", "wish", None)
        .expect("list records");
    assert_eq!(records.len(), 1);
    let record_id = records[0].record_id.clone();
    assert_eq!(records[0].payload["visited"], serde_json::json!(false));
    assert_eq!(records[0].payload["season"], serde_json::json!("any"));
    assert_eq!(records[0].payload["priority"], serde_json::json!("medium"));

    // 2. Build home arena: nested wish_list_node renders localized enum + check-in status.
    let home = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        2,
        None,
    )
    .expect("home arena");
    assert!(home.error_placeholders().is_empty());

    let row = find_nodes(&home, "auto_record_row_15")[0];
    match &row.kind {
        FlatNodeKind::RecordRow {
            title,
            subtitle,
            on_tap,
            ..
        } => {
            assert_eq!(title, "京都");
            let sub = subtitle.as_deref().expect("subtitle");
            assert_eq!(sub, "日本 · 不限 · 预算 8000 · 未打卡");
            assert!(!sub.contains("any"));
            assert!(!sub.contains("false"));
            let tap = on_tap.as_ref().expect("row on_tap");
            assert_eq!(tap.action, "it114_open_edit_wish");
            assert_eq!(
                tap.params.get("record_id").and_then(HolmValue::as_str),
                Some(record_id.as_str())
            );
        }
        other => panic!("expected RecordRow, got {other:?}"),
    }

    // 3. Execute synthesized check-in action -> visited flips to true in SQLite.
    let mut checkin_args = BTreeMap::new();
    checkin_args.insert("record_id".to_string(), HolmValue::Text(record_id.clone()));
    let checked = execute_action(
        &ir,
        &storage,
        request(
            "it114_checkin_wish",
            "home",
            checkin_args,
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("check-in wish");
    assert!(checked.succeeded);
    assert_eq!(checked.toasts[0].message, "已打卡");
    let after_check = storage
        .get_record("travel_wishlist", "wish", &record_id)
        .unwrap()
        .unwrap();
    assert_eq!(after_check.payload["visited"], serde_json::json!(true));

    // 4. Open synthesized edit page & save updated destination/season/budget.
    let mut edit_route = BTreeMap::new();
    edit_route.insert("record_id".to_string(), HolmValue::Text(record_id.clone()));
    let edit_arena = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "it114_edit_wish",
        &BTreeMap::new(),
        &edit_route,
        EvalClock::new(NOW_MS, TZ),
        3,
        None,
    )
    .expect("synthesized edit arena");
    let edit_form = find_nodes(&edit_arena, "it114_edit_form_wish")[0];
    match &edit_form.kind {
        FlatNodeKind::Form {
            record_id: rid,
            initial_values,
            ..
        } => {
            assert_eq!(rid.as_deref(), Some(record_id.as_str()));
            assert_eq!(
                initial_values
                    .get("destination")
                    .and_then(HolmValue::as_str),
                Some("京都")
            );
            assert_eq!(initial_values.get("visited"), Some(&HolmValue::Bool(true)));
        }
        other => panic!("expected Form, got {other:?}"),
    }

    let mut edit_draft = BTreeMap::new();
    edit_draft.insert(
        "destination".to_string(),
        HolmValue::Text("京都岚山".into()),
    );
    edit_draft.insert("country".to_string(), HolmValue::Text("日本".into()));
    edit_draft.insert("budget".to_string(), HolmValue::Int(9600));
    edit_draft.insert("season".to_string(), HolmValue::Text("autumn".into()));
    edit_draft.insert("priority".to_string(), HolmValue::Text("high".into()));
    edit_draft.insert("visited".to_string(), HolmValue::Bool(true));
    edit_draft.insert("note".to_string(), HolmValue::Text("红叶季".into()));
    let saved = execute_action(
        &ir,
        &storage,
        request(
            "it114_save_edit_wish",
            "it114_edit_wish",
            BTreeMap::new(),
            edit_draft.clone(),
            edit_route.clone(),
        ),
    )
    .expect("save edit");
    assert!(saved.succeeded);
    assert_eq!(saved.toasts[0].message, "已保存修改");

    // Also verify the repaired original `edit_wish` -> `update_wish` loop works end-to-end!
    let orig_edit_arena = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "edit_wish",
        &BTreeMap::new(),
        &edit_route,
        EvalClock::new(NOW_MS, TZ),
        4,
        None,
    )
    .expect("repaired edit_wish arena");
    match &find_nodes(&orig_edit_arena, "edit_wish_page")[0].kind {
        FlatNodeKind::Form {
            record_id: rid,
            initial_values,
            ..
        } => {
            assert_eq!(rid.as_deref(), Some(record_id.as_str()));
            assert_eq!(
                initial_values
                    .get("destination")
                    .and_then(HolmValue::as_str),
                Some("京都岚山")
            );
        }
        other => panic!("expected repaired Form, got {other:?}"),
    }
    edit_draft.insert("budget".to_string(), HolmValue::Int(9800));
    let orig_saved = execute_action(
        &ir,
        &storage,
        request(
            "update_wish",
            "edit_wish",
            BTreeMap::new(),
            edit_draft,
            edit_route,
        ),
    )
    .expect("update_wish save");
    assert!(orig_saved.succeeded);
    assert_eq!(orig_saved.toasts[0].message, "已保存修改");

    let updated = storage
        .get_record("travel_wishlist", "wish", &record_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        updated.payload["destination"],
        serde_json::json!("京都岚山")
    );
    assert_eq!(updated.payload["season"], serde_json::json!("autumn"));
    assert_eq!(updated.payload["budget"], serde_json::json!(9800));

    let home_after_edit = build_resolved_arena(
        &ir,
        &storage,
        "travel_wishlist",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        5,
        None,
    )
    .expect("home after edit");
    match &find_nodes(&home_after_edit, "auto_record_row_15")[0].kind {
        FlatNodeKind::RecordRow {
            title, subtitle, ..
        } => {
            assert_eq!(title, "京都岚山");
            assert_eq!(
                subtitle.as_deref(),
                Some("日本 · 秋季 · 预算 9800 · 已打卡")
            );
        }
        other => panic!("expected RecordRow, got {other:?}"),
    }

    // 5. Delete button carries destructive confirm gate and soft-deletes on execution.
    let delete_btn = find_nodes(&home_after_edit, "it114_delete_btn_wish")[0];
    match &delete_btn.kind {
        FlatNodeKind::IconButton { action, .. } => {
            let confirm = action.confirm.as_ref().expect("destructive confirm gate");
            assert!(confirm.destructive);
            assert_eq!(confirm.title, "确认删除旅行心愿？");
        }
        other => panic!("expected IconButton, got {other:?}"),
    }
    let mut del_args = BTreeMap::new();
    del_args.insert("record_id".to_string(), HolmValue::Text(record_id.clone()));
    let deleted = execute_action(
        &ir,
        &storage,
        request(
            "it114_delete_wish",
            "home",
            del_args,
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("delete wish");
    assert!(deleted.succeeded);
    assert!(deleted.had_delete);
    assert_eq!(deleted.toasts[0].message, "已删除旅行心愿");
    assert!(storage
        .get_record("travel_wishlist", "wish", &record_id)
        .unwrap()
        .is_none());
    let all = storage
        .list_records(
            "travel_wishlist",
            "wish",
            Some(&RecordFilter {
                include_deleted: true,
                ..RecordFilter::default()
            }),
        )
        .unwrap();
    assert_eq!(all.len(), 1);
    assert!(all[0].deleted_at.is_some());
}

#[test]
fn cross_island_and_aggregated_lists_stay_readonly_without_crud_buttons() {
    // 1. Pure cross-island read-only dashboard: strict byte-level no-op.
    let cross_only = serde_json::json!({
        "ir_version": "1.0",
        "meta": { "island_id": "ledger_dashboard", "name": "收支跨岛看板" },
        "schema": {
            "entities": {
                "transaction": {
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "amount": { "field_type": "number", "required": true }
                    }
                }
            }
        },
        "queries": {
            "flow_list": {
                "source_island_id": "daily_ledger",
                "entity": "transaction",
                "aggregate": {},
                "compute": {}
            }
        },
        "views": {
            "home": {
                "id": "home",
                "type": "page",
                "title": "收支看板",
                "children": [
                    {
                        "id": "flow_section",
                        "type": "section",
                        "title": "收支流水",
                        "children": [
                            {
                                "id": "flow_list",
                                "type": "list",
                                "data": "queries.flow_list",
                                "item_template": {
                                    "id": "flow_row",
                                    "type": "record_row",
                                    "title": "{{title}}",
                                    "trailing": "{{amount}}"
                                },
                                "empty_state": {
                                    "id": "flow_empty",
                                    "type": "empty_state",
                                    "title": "暂无流水"
                                }
                            }
                        ]
                    }
                ]
            }
        },
        "actions": {}
    })
    .to_string();
    let projected_cross = project_legacy_ir_json(&cross_only).unwrap();
    assert_eq!(
        projected_cross, cross_only,
        "cross-island read-only list must never receive edit/delete projection"
    );

    // 2. Mixed island: local entity list + cross-island list + local group_by summary list.
    let mixed = serde_json::json!({
        "ir_version": "1.0",
        "meta": { "island_id": "mixed_hub", "name": "混合看板" },
        "schema": {
            "entities": {
                "note": {
                    "label": "笔记",
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "tag": { "field_type": "text", "required": false }
                    }
                }
            }
        },
        "queries": {
            "local_notes": { "entity": "note", "aggregate": {}, "compute": {} },
            "by_tag": {
                "entity": "note",
                "group_by": "tag",
                "group_alias": "tag_name",
                "aggregate": { "n": "count()" },
                "compute": {}
            },
            "remote_tx": {
                "source_island_id": "daily_ledger",
                "entity": "transaction",
                "aggregate": {},
                "compute": {}
            }
        },
        "views": {
            "home": {
                "id": "home",
                "type": "page",
                "title": "混合看板",
                "children": [
                    {
                        "id": "local_list",
                        "type": "list",
                        "data": "queries.local_notes",
                        "item_template": {
                            "id": "local_row",
                            "type": "record_row",
                            "title": "{{title}}"
                        },
                        "empty_state": { "id": "e1", "type": "empty_state", "title": "空" }
                    },
                    {
                        "id": "agg_list",
                        "type": "list",
                        "data": "queries.by_tag",
                        "item_template": {
                            "id": "agg_row",
                            "type": "record_row",
                            "title": "{{tag_name}}",
                            "trailing": "{{n}}"
                        },
                        "empty_state": { "id": "e2", "type": "empty_state", "title": "空" }
                    },
                    {
                        "id": "remote_list",
                        "type": "list",
                        "data": "queries.remote_tx",
                        "item_template": {
                            "id": "remote_row",
                            "type": "record_row",
                            "title": "{{title}}"
                        },
                        "empty_state": { "id": "e3", "type": "empty_state", "title": "空" }
                    }
                ]
            }
        },
        "actions": {}
    })
    .to_string();

    let out: serde_json::Value =
        serde_json::from_str(&project_legacy_ir_json(&mixed).unwrap()).unwrap();
    // Local list is upgraded to interactive v_stack card:
    assert_eq!(
        out["views"]["home"]["children"][0]["item_template"]["type"],
        "v_stack"
    );
    // Aggregated summary list stays static record_row without on_tap:
    let agg_tpl = &out["views"]["home"]["children"][1]["item_template"];
    assert_eq!(agg_tpl["type"], "record_row");
    assert!(agg_tpl.get("on_tap").is_none());
    // Cross-island read-only list stays static record_row without on_tap:
    let remote_tpl = &out["views"]["home"]["children"][2]["item_template"];
    assert_eq!(remote_tpl["type"], "record_row");
    assert!(remote_tpl.get("on_tap").is_none());
}

#[test]
fn bare_fields_and_explicit_enum_labels_render_without_duplicating_badge_bool() {
    let raw = serde_json::json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "trip_styles",
            "name": "出行计划",
            "icon": "airplane",
            "accent": "teal"
        },
        "schema": {
            "entities": {
                "plan": {
                    "label": "计划",
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "travel_mode": {
                            "field_type": "enum",
                            "default": "solo",
                            "enum_values": ["solo", "couple"],
                            "enum_labels": { "solo": "独自出行", "couple": "双人同行" }
                        },
                        "rating": {
                            "field_type": "number",
                            "default": 4,
                            "min": 1.0,
                            "max": 5.0,
                            "label": "期待度"
                        },
                        "completed": {
                            "field_type": "bool",
                            "default": false
                        }
                    }
                }
            }
        },
        "queries": {
            "plans": { "entity": "plan", "aggregate": {}, "compute": {} }
        },
        "views": {
            "home": {
                "id": "home",
                "type": "page",
                "title": "出行计划",
                "children": [
                    {
                        "id": "plan_list",
                        "type": "list",
                        "data": "queries.plans",
                        "item_template": {
                            "id": "plan_row",
                            "type": "record_row",
                            "title": "{{title}}",
                            "subtitle": "{{travel_mode}} · {{rating}}",
                            "badge": "{{if(completed, '已完成', '待出发')}}"
                        },
                        "empty_state": { "id": "plan_empty", "type": "empty_state", "title": "空" }
                    }
                ]
            }
        },
        "actions": {
            "seed_plan": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "plan",
                        "data": {
                            "title": "\"川西环线\"",
                            "travel_mode": "\"solo\"",
                            "rating": "4",
                            "completed": "false"
                        }
                    }
                ]
            }
        }
    })
    .to_string();

    let projected = project_legacy_ir_json(&raw).unwrap();
    let ir: holm_ir::IslandIr = serde_json::from_str(&projected).expect("valid IR");
    let storage = storage_with(&projected, "trip_styles", "出行计划");

    execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: "trip_styles",
            action_id: "seed_plan",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock: EvalClock::new(NOW_MS, TZ),
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("seed_plan");

    let home = build_resolved_arena(
        &ir,
        &storage,
        "trip_styles",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ),
        2,
        None,
    )
    .expect("home arena");
    let row = find_nodes(&home, "plan_row")[0];
    match &row.kind {
        FlatNodeKind::RecordRow {
            subtitle, badge, ..
        } => {
            // `completed` is already displayed in `badge`, so subtitle must NOT append `未打卡`.
            assert_eq!(subtitle.as_deref(), Some("独自出行 · 期待度 4/5"));
            assert_eq!(badge.as_deref(), Some("待出发"));
        }
        other => panic!("expected RecordRow, got {other:?}"),
    }
}

#[test]
fn r5_f01_explicit_on_tap_nested_list_preserves_on_tap_and_synthesizes_action_bar() {
    let once = project_legacy_ir_json(R5_E3_TRAVEL_IR).expect("project R5 E3 travel IR");
    let twice = project_legacy_ir_json(&once).expect("re-project R5 E3 travel IR");
    assert_eq!(once, twice, "R5-F01 projection must be idempotent");

    // Typed IslandIr round-trip (stripping x_item114_compat) must also be strictly idempotent.
    let parsed_ir: holm_ir::IslandIr = serde_json::from_str(&once).expect("valid IslandIr");
    let roundtrip_raw = serde_json::to_string(&parsed_ir).unwrap();
    let after_roundtrip = project_legacy_ir_json(&roundtrip_raw).unwrap();
    assert_eq!(
        after_roundtrip, roundtrip_raw,
        "marker-stripped IslandIr round-trip must be idempotent"
    );

    let value: serde_json::Value = serde_json::from_str(&once).unwrap();
    let list_node = value
        .pointer("/views/home/children/1/children/0")
        .expect("nested wish_list_view");
    assert_eq!(list_node["id"], "wish_list_view");

    // Wrapped into 360dp v_stack(spacing=8): [original record_row, it114_actions_wish].
    let cluster = &list_node["item_template"];
    assert_eq!(cluster["id"], "it114_cluster_wish");
    assert_eq!(cluster["type"], "v_stack");
    assert_eq!(cluster["spacing"], 8);

    // Top record_row keeps original `on_tap` (`open_edit`) and display templates verbatim.
    let row = &cluster["children"][0];
    assert_eq!(row["id"], "auto_record_row_8");
    assert_eq!(row["type"], "record_row");
    assert_eq!(row["title"], "{{destination}}");
    assert_eq!(
        row["subtitle"],
        "{{region}} · 最佳季节 {{season}} · 预算 {{budget}} 元"
    );
    assert_eq!(row["on_tap"]["action"], "open_edit");
    assert_eq!(row["on_tap"]["params"]["_id"], "{{item._id}}");
    assert_eq!(row["on_tap"]["params"]["record_id"], "{{item._id}}");

    // Bottom action bar carries check-in, edit (reusing `open_edit`), and delete buttons.
    let actions_row = &cluster["children"][1];
    assert_eq!(actions_row["id"], "it114_actions_wish");
    assert_eq!(actions_row["type"], "h_stack");
    assert_eq!(actions_row["spacing"], 8);
    let buttons = actions_row["children"].as_array().unwrap();
    assert_eq!(buttons.len(), 3);
    assert_eq!(buttons[0]["id"], "it114_checkin_btn_wish");
    assert_eq!(buttons[0]["label"], "打卡");
    assert_eq!(buttons[0]["action"]["action"], "it114_checkin_wish");
    assert_eq!(buttons[1]["id"], "it114_edit_btn_wish");
    assert_eq!(buttons[1]["label"], "编辑");
    assert_eq!(buttons[1]["action"]["action"], "open_edit");
    assert_eq!(buttons[1]["action"]["params"]["_id"], "{{item._id}}");
    assert_eq!(buttons[1]["action"]["params"]["record_id"], "{{item._id}}");
    assert_eq!(buttons[2]["id"], "it114_delete_btn_wish");
    assert_eq!(buttons[2]["label"], "删除");
    assert_eq!(buttons[2]["action"]["action"], "it114_delete_wish");

    // Real HolmStorage execution: create -> check-in -> edit via open_edit/edit_wish -> soft-delete.
    let storage = storage_with(&once, "travel_wishlist", "旅行愿望清单");
    let mut draft = BTreeMap::new();
    draft.insert("destination".to_string(), HolmValue::Text("京都".into()));
    draft.insert("region".to_string(), HolmValue::Text("日本".into()));
    draft.insert("budget".to_string(), HolmValue::Int(12000));
    draft.insert("season".to_string(), HolmValue::Text("全年".into()));
    draft.insert("priority".to_string(), HolmValue::Text("中".into()));
    draft.insert("visited".to_string(), HolmValue::Bool(false));
    draft.insert("note".to_string(), HolmValue::Text("清水寺".into()));
    let created = execute_action(
        &parsed_ir,
        &storage,
        request(
            "add_wish",
            "new_wish",
            BTreeMap::new(),
            draft,
            BTreeMap::new(),
        ),
    )
    .expect("add_wish");
    assert!(created.succeeded);

    let record_id = storage
        .list_records("travel_wishlist", "wish", None)
        .unwrap()[0]
        .record_id
        .clone();

    // Check-in flips `visited` to `true`.
    let checked = execute_action(
        &parsed_ir,
        &storage,
        request(
            "it114_checkin_wish",
            "home",
            BTreeMap::from([("record_id".to_string(), HolmValue::Text(record_id.clone()))]),
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("it114_checkin_wish");
    assert!(checked.succeeded);
    assert_eq!(
        storage
            .get_record("travel_wishlist", "wish", &record_id)
            .unwrap()
            .unwrap()
            .payload["visited"],
        serde_json::json!(true)
    );

    // Edit via `open_edit` -> `edit_wish` persists updated budget and dismisses.
    let opened = execute_action(
        &parsed_ir,
        &storage,
        request(
            "open_edit",
            "home",
            BTreeMap::from([
                ("_id".to_string(), HolmValue::Text(record_id.clone())),
                ("record_id".to_string(), HolmValue::Text(record_id.clone())),
            ]),
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("open_edit");
    assert!(opened.succeeded);

    let mut edit_draft = BTreeMap::new();
    edit_draft.insert(
        "destination".to_string(),
        HolmValue::Text("京都岚山".into()),
    );
    edit_draft.insert("region".to_string(), HolmValue::Text("日本".into()));
    edit_draft.insert("budget".to_string(), HolmValue::Int(15000));
    edit_draft.insert("season".to_string(), HolmValue::Text("秋".into()));
    edit_draft.insert("priority".to_string(), HolmValue::Text("高".into()));
    edit_draft.insert("visited".to_string(), HolmValue::Bool(true));
    edit_draft.insert("note".to_string(), HolmValue::Text("红叶季".into()));
    let saved = execute_action(
        &parsed_ir,
        &storage,
        request(
            "edit_wish",
            "edit_wish",
            BTreeMap::new(),
            edit_draft,
            BTreeMap::from([("record_id".to_string(), HolmValue::Text(record_id.clone()))]),
        ),
    )
    .expect("edit_wish submit");
    assert!(saved.succeeded);
    assert_eq!(saved.toasts[0].message, "已保存修改");
    assert!(saved
        .navigation
        .iter()
        .any(|n| matches!(n, NavigationInstruction::Dismiss)));
    let updated = storage
        .get_record("travel_wishlist", "wish", &record_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        updated.payload["destination"],
        serde_json::json!("京都岚山")
    );
    assert_eq!(updated.payload["budget"], serde_json::json!(15000));

    // Delete carries destructive confirm gate and soft-deletes.
    let deleted = execute_action(
        &parsed_ir,
        &storage,
        request(
            "it114_delete_wish",
            "home",
            BTreeMap::from([("record_id".to_string(), HolmValue::Text(record_id.clone()))]),
            BTreeMap::new(),
            BTreeMap::new(),
        ),
    )
    .expect("it114_delete_wish");
    assert!(deleted.succeeded);
    assert!(deleted.had_delete);
    assert!(storage
        .get_record("travel_wishlist", "wish", &record_id)
        .unwrap()
        .is_none());
}
