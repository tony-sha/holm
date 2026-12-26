//! Item 130 (R5-F02) real `HolmEngine` FFI end-to-end regression test.
//!
//! Reproduces the exact R5-F02 sequence over the production UniFFI surface:
//! 1. `patch_island` #1 adds `check_wish` + `delete_wish` via `action.upsert` (parks `prev_1`).
//! 2. `patch_island` #2 passes `ui.replace_node` with `list.row_actions` -> rejected with
//!    `INVALID_PATCH` while preserving `prev_1` intact and writing nothing to SQLite.
//! 3. `dry_run_preview` + `patch_island` #2b passes canonical `v_stack([record_row, h_stack([icon_button])])`
//!    + `list.on_delete` -> stacks on `prev_1`, cleans up `prev_1`, returns `stacked_on_preview_id`.
//! 4. `confirm_agent_sandbox_preview` persists BOTH #1 actions and #2b buttons to SQLite,
//!    and real `execute_action` calls for `check_wish` and `delete_wish` mutate SQLite cleanly.

use std::collections::HashMap;

use holm_ffi::{FfiActionRequest, FfiAgentToolContext, FfiHolmValue, HolmEngine};
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_300_000_000;
const TZ_OFFSET_SECS: i32 = 28_800;

fn agent_ctx(active_island_id: Option<&str>) -> FfiAgentToolContext {
    FfiAgentToolContext {
        active_island_id: active_island_id.map(str::to_string),
        focused_node_id: None,
        focused_record_id: None,
        attached_image_ref: None,
        allowed_export_roots: vec![],
        session_id: Some("item130-ffi-r5-f02".to_string()),
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
        locale: "zh-Hans".to_string(),
        run_mutation_count: 0,
        platform_uses_file_picker: false,
        user_turn_text: None,
        user_turn_has_image: false,
    }
}

fn travel_wishlist_seed() -> Value {
    json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "travel_wishlist",
            "name": "旅行愿望单",
            "icon": "airplane",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "wish": {
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "destination": { "field_type": "text", "required": false },
                        "visited": { "field_type": "bool", "required": false, "default": false }
                    }
                }
            }
        },
        "queries": {
            "wish_list": { "entity": "wish" }
        },
        "actions": {
            "add_wish": {
                "name": "添加愿望",
                "steps": [{
                    "op": "insert_record",
                    "entity": "wish",
                    "data": {
                        "title": "form.title",
                        "destination": "form.destination",
                        "visited": "false"
                    }
                }]
            },
            "open_edit": {
                "name": "编辑愿望",
                "steps": [{
                    "op": "navigate",
                    "view_id": "edit_wish_view",
                    "presentation": "sheet",
                    "params": { "record_id": "args.id" }
                }]
            },
            "edit_wish": {
                "name": "保存编辑",
                "steps": [{
                    "op": "update_record",
                    "entity": "wish",
                    "record_id": "params.record_id",
                    "data": {
                        "title": "form.title",
                        "destination": "form.destination"
                    }
                }]
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "旅行愿望单",
                "children": [{
                    "id": "wish_list_view",
                    "type": "list",
                    "data": "queries.wish_list",
                    "item_template": {
                        "id": "wish_row",
                        "type": "record_row",
                        "title": "{{title}}",
                        "subtitle": "{{destination}}",
                        "badge": "{{visited ? '已打卡' : '未打卡'}}",
                        "on_tap": {
                            "action": "open_edit",
                            "params": { "id": "{{item._id}}" }
                        }
                    },
                    "empty_state": {
                        "id": "wish_empty",
                        "type": "empty_state",
                        "title": "暂无旅行愿望",
                        "subtitle": "记下第一个想去的地方"
                    }
                }]
            },
            "new_wish": {
                "id": "new_wish_form",
                "type": "form",
                "entity": "wish",
                "mode": "create",
                "submit_action": "add_wish",
                "children": [
                    { "id": "f_title", "type": "field_input", "field": "title", "label": "愿望" },
                    { "id": "f_dest", "type": "field_input", "field": "destination", "label": "目的地" }
                ]
            },
            "edit_wish_view": {
                "id": "edit_wish_form",
                "type": "form",
                "entity": "wish",
                "mode": "edit",
                "submit_action": "edit_wish",
                "children": [
                    { "id": "ef_title", "type": "field_input", "field": "title", "label": "愿望" },
                    { "id": "ef_dest", "type": "field_input", "field": "destination", "label": "目的地" }
                ]
            }
        }
    })
}

fn find_json_node_by_id<'a>(val: &'a Value, id: &str) -> Option<&'a Value> {
    match val {
        Value::Object(map) => {
            if map.get("id").and_then(Value::as_str) == Some(id) {
                return Some(val);
            }
            for child in map.values() {
                if let Some(found) = find_json_node_by_id(child, id) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => {
            for item in items {
                if let Some(found) = find_json_node_by_id(item, id) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

#[test]
fn r5_f02_ffi_e2e_patch1_reject_row_actions_stack_patch2b_confirm_and_execute() {
    let engine = HolmEngine::open_in_memory().expect("open isolated in-memory engine");

    // 0. Create and confirm the travel_wishlist island, then seed one wish record.
    let create_out = engine
        .dispatch_agent_tool(
            agent_ctx(None),
            "create_island".to_string(),
            json!({
                "summary": "创建旅行愿望单",
                "ir_json": travel_wishlist_seed()
            })
            .to_string(),
        )
        .expect("dispatch create_island");
    assert!(
        create_out.ok,
        "create_island failed: {}",
        create_out.payload_json
    );
    let create_preview = create_out.preview_id.expect("create preview_id");
    let created = engine
        .confirm_agent_sandbox_preview(create_preview, NOW_MS)
        .expect("confirm create_island");
    assert_eq!(created.island_id, "travel_wishlist");
    let rev_before = created.rev_id.clone();

    let add_rec = engine
        .dispatch_agent_tool(
            agent_ctx(Some("travel_wishlist")),
            "add_record".to_string(),
            json!({
                "island_id": "travel_wishlist",
                "entity": "wish",
                "fields": {
                    "title": "京都赏枫",
                    "destination": "日本京都",
                    "visited": false
                }
            })
            .to_string(),
        )
        .expect("dispatch add_record");
    assert!(add_rec.ok, "add_record failed: {}", add_rec.payload_json);
    let rec_payload: Value = serde_json::from_str(&add_rec.payload_json).unwrap();
    let wish_record_id = rec_payload["record_id"]
        .as_str()
        .expect("record_id")
        .to_string();

    // 1. patch_island #1: add `check_wish` + `delete_wish` via `action.upsert`.
    let patch1 = engine
        .dispatch_agent_tool(
            agent_ctx(Some("travel_wishlist")),
            "patch_island".to_string(),
            json!({
                "island_id": "travel_wishlist",
                "summary": "新增打卡与删除动作",
                "ops": [
                    {
                        "op": "action.upsert",
                        "action_id": "check_wish",
                        "def": {
                            "name": "打卡",
                            "steps": [{
                                "op": "update_record",
                                "entity": "wish",
                                "record_id": "args.id",
                                "data": { "visited": "true" }
                            }]
                        }
                    },
                    {
                        "op": "action.upsert",
                        "action_id": "delete_wish",
                        "def": {
                            "name": "删除",
                            "steps": [{
                                "op": "delete_record",
                                "entity": "wish",
                                "record_id": "args.id"
                            }]
                        }
                    }
                ]
            })
            .to_string(),
        )
        .expect("dispatch patch #1");
    assert!(patch1.ok, "patch #1 failed: {}", patch1.payload_json);
    let prev1 = patch1.preview_id.clone().expect("prev1");

    // 2. patch_island #2 (R5-F02 hallucination): `list` carrying `row_actions` must be rejected
    //    with INVALID_PATCH, write nothing to SQLite, and keep prev1 renderable & intact.
    let bad_replace_ops = json!([{
        "op": "ui.replace_node",
        "view_id": "home",
        "node_id": "wish_list_view",
        "new_node": {
            "id": "wish_list_view",
            "type": "list",
            "data": "queries.wish_list",
            "item_template": {
                "id": "wish_row",
                "type": "record_row",
                "title": "{{title}}",
                "subtitle": "{{destination}}",
                "badge": "{{visited ? '已打卡' : '未打卡'}}",
                "on_tap": {
                    "action": "open_edit",
                    "params": { "id": "{{item._id}}" }
                }
            },
            "empty_state": {
                "id": "wish_empty",
                "type": "empty_state",
                "title": "暂无愿望"
            },
            "row_actions": ["check_wish", "open_edit", "delete_wish"]
        }
    }]);

    let patch2_bad = engine
        .dispatch_agent_tool(
            agent_ctx(Some("travel_wishlist")),
            "patch_island".to_string(),
            json!({
                "island_id": "travel_wishlist",
                "summary": "错误使用 row_actions",
                "ops": bad_replace_ops
            })
            .to_string(),
        )
        .expect("dispatch patch #2 bad");
    assert!(!patch2_bad.ok, "patch #2 with row_actions must be rejected");
    assert_eq!(patch2_bad.error_code.as_deref(), Some("INVALID_PATCH"));
    assert!(patch2_bad.preview_id.is_none());
    let bad_err: Value = serde_json::from_str(&patch2_bad.payload_json).unwrap();
    let bad_msg = bad_err["error"].as_str().unwrap_or("");
    assert!(
        bad_msg.contains("v_stack")
            && bad_msg.contains("icon_button")
            && bad_msg.contains("on_delete"),
        "rejection must explain canonical fix: {bad_msg}"
    );

    // prev1 must STILL exist and render cleanly after patch #2 failed!
    let arena_prev1 = engine
        .render_agent_sandbox_preview(prev1.clone(), NOW_MS, TZ_OFFSET_SECS)
        .expect("prev1 must still be intact after rejected patch #2");
    assert!(!arena_prev1.nodes.is_empty());

    // Zero revisions committed so far.
    assert_eq!(
        engine
            .list_revisions("travel_wishlist".to_string())
            .unwrap()
            .len(),
        1
    );

    // 3. patch_island #2b (canonical fix): `v_stack([record_row, h_stack([icon_button])])` +
    //    `list.on_delete`, without repeating `action.upsert`, stacks cleanly on prev1.
    let good_replace_ops = json!([{
        "op": "ui.replace_node",
        "view_id": "home",
        "node_id": "wish_list_view",
        "new_node": {
            "id": "wish_list_view",
            "type": "list",
            "data": "queries.wish_list",
            "item_template": {
                "id": "wish_row_wrap",
                "type": "v_stack",
                "children": [
                    {
                        "id": "wish_row",
                        "type": "record_row",
                        "title": "{{title}}",
                        "subtitle": "{{destination}}",
                        "badge": "{{visited ? '已打卡' : '未打卡'}}",
                        "on_tap": {
                            "action": "open_edit",
                            "params": { "id": "{{item._id}}" }
                        }
                    },
                    {
                        "id": "wish_row_btns",
                        "type": "h_stack",
                        "children": [
                            {
                                "id": "btn_check_wish",
                                "type": "icon_button",
                                "icon": "checkmark.circle",
                                "label": "打卡",
                                "action": {
                                    "action": "check_wish",
                                    "params": { "id": "{{item._id}}" }
                                }
                            },
                            {
                                "id": "btn_delete_wish",
                                "type": "icon_button",
                                "icon": "trash",
                                "label": "删除",
                                "action": {
                                    "action": "delete_wish",
                                    "params": { "id": "{{item._id}}" }
                                }
                            }
                        ]
                    }
                ]
            },
            "empty_state": {
                "id": "wish_empty",
                "type": "empty_state",
                "title": "还没有想去的地方",
                "subtitle": "添加一个旅行愿望吧"
            },
            "on_delete": {
                "action": "delete_wish",
                "params": { "id": "{{item._id}}" }
            }
        }
    }]);

    let dry2b = engine
        .dispatch_agent_tool(
            agent_ctx(Some("travel_wishlist")),
            "dry_run_preview".to_string(),
            json!({
                "island_id": "travel_wishlist",
                "ops": good_replace_ops
            })
            .to_string(),
        )
        .expect("dispatch dry_run_preview #2b");
    assert!(
        dry2b.ok,
        "dry_run_preview #2b failed: {}",
        dry2b.payload_json
    );
    let dry2b_json: Value = serde_json::from_str(&dry2b.payload_json).unwrap();
    assert_eq!(
        dry2b_json["stacked_on_preview_id"].as_str(),
        Some(prev1.as_str())
    );

    let patch2b = engine
        .dispatch_agent_tool(
            agent_ctx(Some("travel_wishlist")),
            "patch_island".to_string(),
            json!({
                "island_id": "travel_wishlist",
                "summary": "为列表行加入打卡与删除按钮",
                "ops": good_replace_ops
            })
            .to_string(),
        )
        .expect("dispatch patch #2b");
    assert!(patch2b.ok, "patch #2b failed: {}", patch2b.payload_json);
    let prev2b = patch2b.preview_id.clone().expect("prev2b");
    assert_ne!(prev2b, prev1);
    let patch2b_json: Value = serde_json::from_str(&patch2b.payload_json).unwrap();
    assert_eq!(
        patch2b_json["stacked_on_preview_id"].as_str(),
        Some(prev1.as_str()),
        "patch #2b must stack on prev1: {patch2b_json}"
    );

    // Superseded prev1 was removed; prev2b renders cleanly.
    assert!(
        engine
            .render_agent_sandbox_preview(prev1.clone(), NOW_MS, TZ_OFFSET_SECS)
            .is_err(),
        "superseded prev1 must have been cleaned up"
    );
    let arena_prev2b = engine
        .render_agent_sandbox_preview(prev2b.clone(), NOW_MS, TZ_OFFSET_SECS)
        .expect("render prev2b");
    assert!(!arena_prev2b.nodes.is_empty());

    // 4. Confirm prev2b -> commits BOTH #1 actions AND #2b buttons to SQLite!
    let committed = engine
        .confirm_agent_sandbox_preview(prev2b, NOW_MS + 5_000)
        .expect("confirm prev2b");
    assert!(!committed.is_create);
    assert_eq!(committed.island_id, "travel_wishlist");
    assert_ne!(committed.rev_id, rev_before);

    let export_raw = engine
        .export_island_json("travel_wishlist".to_string())
        .expect("export island JSON");
    let export_val: Value = serde_json::from_str(&export_raw).unwrap();
    let head_rev_obj = export_val["revisions"]
        .as_array()
        .expect("revisions array")
        .iter()
        .find(|r| r["rev_id"].as_str() == Some(committed.rev_id.as_str()))
        .expect("committed rev present in export");
    let persisted: Value =
        serde_json::from_str(head_rev_obj["ir_json"].as_str().expect("ir_json string")).unwrap();
    assert!(
        persisted["actions"].get("check_wish").is_some(),
        "committed IR must persist check_wish from patch #1"
    );
    assert!(
        persisted["actions"].get("delete_wish").is_some(),
        "committed IR must persist delete_wish from patch #1"
    );
    let home = &persisted["views"]["home"];
    assert!(
        find_json_node_by_id(home, "btn_check_wish").is_some(),
        "committed IR must persist btn_check_wish from patch #2b"
    );
    assert!(
        find_json_node_by_id(home, "btn_delete_wish").is_some(),
        "committed IR must persist btn_delete_wish from patch #2b"
    );
    let list_json = find_json_node_by_id(home, "wish_list_view").expect("wish_list_view");
    assert_eq!(
        list_json["on_delete"]["action"].as_str(),
        Some("delete_wish"),
        "committed IR must persist list.on_delete"
    );

    // 5. Execute the persisted `check_wish` and `delete_wish` actions through real FFI runtime.
    let check_outcome = engine
        .execute_action(FfiActionRequest {
            island_id: "travel_wishlist".to_string(),
            action_id: "check_wish".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::from([(
                "id".to_string(),
                FfiHolmValue::Text {
                    value: wish_record_id.clone(),
                },
            )]),
            form_draft: HashMap::new(),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 1,
            now_ms: NOW_MS + 6_000,
            tz_offset_secs: TZ_OFFSET_SECS,
        })
        .expect("execute check_wish");
    assert!(
        check_outcome.succeeded && check_outcome.mutated,
        "check_wish must succeed and mutate wish record"
    );

    let queried = engine
        .dispatch_agent_tool(
            agent_ctx(Some("travel_wishlist")),
            "query_records".to_string(),
            json!({"island_id": "travel_wishlist", "entity": "wish"}).to_string(),
        )
        .expect("query after check_wish");
    let q_json: Value = serde_json::from_str(&queried.payload_json).unwrap();
    assert_eq!(
        q_json["records"][0]["fields"]["visited"].as_bool(),
        Some(true),
        "check_wish must persist visited=true in SQLite"
    );

    let del_outcome = engine
        .execute_action(FfiActionRequest {
            island_id: "travel_wishlist".to_string(),
            action_id: "delete_wish".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::from([(
                "id".to_string(),
                FfiHolmValue::Text {
                    value: wish_record_id,
                },
            )]),
            form_draft: HashMap::new(),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 2,
            now_ms: NOW_MS + 7_000,
            tz_offset_secs: TZ_OFFSET_SECS,
        })
        .expect("execute delete_wish");
    assert!(
        del_outcome.succeeded && del_outcome.mutated,
        "delete_wish must succeed and delete wish record"
    );

    let queried_after_del = engine
        .dispatch_agent_tool(
            agent_ctx(Some("travel_wishlist")),
            "query_records".to_string(),
            json!({"island_id": "travel_wishlist", "entity": "wish"}).to_string(),
        )
        .expect("query after delete_wish");
    let q_del: Value = serde_json::from_str(&queried_after_del.payload_json).unwrap();
    assert_eq!(
        q_del["records"].as_array().map(Vec::len),
        Some(0),
        "delete_wish must remove the wish record from SQLite"
    );
}
