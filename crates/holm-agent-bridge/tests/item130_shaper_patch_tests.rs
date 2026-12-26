//! Item 130 (R5-F02): consecutive `patch_island` preview stacking, `list.row_actions`/
//! `item_actions` rejection before serde stripping, and canonical `VIEWS_GUIDE` /
//! `PATCH_OPS_GUIDE` contracts (`A1`–`A3`).

use holm_agent_bridge::{
    dispatch_agent_tool, estimate_tokens, get_ir_guide_slice, AgentPendingItem, AgentToolContext,
    AgentToolState,
};
use holm_ir::{IslandIr, ViewNode, ViewNodeKind};
use holm_storage::HolmStorage;
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_300_000_000;
const TZ_OFFSET_SECS: i32 = 28_800;

fn travel_wishlist_ir() -> Value {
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

fn tool_ctx(island_id: &str) -> AgentToolContext {
    AgentToolContext {
        active_island_id: Some(island_id.to_string()),
        focused_node_id: None,
        focused_record_id: None,
        attached_image_ref: None,
        attachments_root: None,
        allowed_export_roots: Vec::new(),
        session_id: Some("item130-test-session".to_string()),
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
        locale: "zh-Hans".to_string(),
        run_mutation_count: 0,
        platform_uses_file_picker: false,
        user_turn_text: None,
        user_turn_has_image: false,
    }
}

fn seed_travel_island() -> (HolmStorage, String) {
    let storage = HolmStorage::open_in_memory().expect("open in-memory storage");
    let ir_json = serde_json::to_string(&travel_wishlist_ir()).unwrap();
    storage
        .create_island("travel_wishlist", "旅行愿望单", &ir_json, "seed", NOW_MS)
        .expect("seed travel_wishlist");
    let head = storage
        .get_head_revision("travel_wishlist")
        .expect("head rev");
    (storage, head.rev_id)
}

fn patch_add_actions_ops() -> Value {
    json!([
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
    ])
}

fn canonical_replace_list_ops() -> Value {
    json!([{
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
                        "id": "wish_row_actions",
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
                "subtitle": "点右上角记下第一个心愿"
            },
            "on_delete": {
                "action": "delete_wish",
                "params": { "id": "{{item._id}}" }
            }
        }
    }])
}

fn find_view_node<'a>(node: &'a ViewNode, target_id: &str) -> Option<&'a ViewNode> {
    if node.id == target_id {
        return Some(node);
    }
    for (_, child) in node.all_child_nodes() {
        if let Some(found) = find_view_node(child, target_id) {
            return Some(found);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// A1: Consecutive patch_island stacking + dry_run_preview consistency + stale
// preview pruning on head_rev change
// ---------------------------------------------------------------------------

#[test]
fn a1_consecutive_patch_island_stacks_and_dry_run_matches() {
    let (storage, head_rev_1) = seed_travel_island();
    let mut state = AgentToolState::new();
    let ctx = tool_ctx("travel_wishlist");

    // 1. First patch_island: add `check_wish` and `delete_wish` actions.
    let args1 = json!({
        "island_id": "travel_wishlist",
        "summary": "新增打卡与删除动作",
        "ops": patch_add_actions_ops()
    })
    .to_string();
    let out1 = dispatch_agent_tool(&storage, &mut state, &ctx, "patch_island", &args1);
    assert!(out1.ok, "patch #1 failed: {}", out1.payload_json);
    let prev1 = out1.preview_id.clone().expect("prev1 id");
    let p1: Value = serde_json::from_str(&out1.payload_json).unwrap();
    assert!(
        p1.get("stacked_on_preview_id").is_none(),
        "first patch on committed head must not report stacked_on_preview_id: {p1}"
    );
    assert_eq!(state.pending.len(), 1);
    match state.pending.get(&prev1) {
        Some(AgentPendingItem::SandboxPreview {
            base_rev_id,
            is_create,
            ..
        }) => {
            assert!(!is_create);
            assert_eq!(base_rev_id.as_deref(), Some(head_rev_1.as_str()));
        }
        other => panic!("expected SandboxPreview for prev1, got {other:?}"),
    }

    // 2. dry_run_preview referencing `check_wish` & `delete_wish` (which only exist in prev1!)
    //    must stack on prev1 without mutating state.pending.
    let dry_args = json!({
        "island_id": "travel_wishlist",
        "ops": canonical_replace_list_ops()
    })
    .to_string();
    let dry = dispatch_agent_tool(&storage, &mut state, &ctx, "dry_run_preview", &dry_args);
    assert!(
        dry.ok,
        "dry_run_preview must stack on prev1 so check_wish/delete_wish resolve: {}",
        dry.payload_json
    );
    let dry_payload: Value = serde_json::from_str(&dry.payload_json).unwrap();
    assert_eq!(
        dry_payload["stacked_on_preview_id"].as_str(),
        Some(prev1.as_str()),
        "dry_run_preview should report stacked_on_preview_id"
    );
    assert_eq!(
        state.pending.len(),
        1,
        "dry_run_preview must not write to state.pending"
    );
    assert!(state.pending.contains_key(&prev1));

    // 3. Second patch_island with ONLY `ui.replace_node` (no action.upsert repeated)
    //    must stack on prev1, retain prev1's actions, remove superseded prev1, and report
    //    `stacked_on_preview_id`.
    let args2 = json!({
        "island_id": "travel_wishlist",
        "summary": "列表行加入打卡/删除按钮与新空态",
        "ops": canonical_replace_list_ops()
    })
    .to_string();
    let out2 = dispatch_agent_tool(&storage, &mut state, &ctx, "patch_island", &args2);
    assert!(out2.ok, "patch #2 failed: {}", out2.payload_json);
    let prev2 = out2.preview_id.clone().expect("prev2 id");
    assert_ne!(prev2, prev1);
    let p2: Value = serde_json::from_str(&out2.payload_json).unwrap();
    assert_eq!(
        p2["stacked_on_preview_id"].as_str(),
        Some(prev1.as_str()),
        "patch #2 must report stacked_on_preview_id == prev1: {p2}"
    );
    assert!(
        !p2["change_lines"]
            .as_array()
            .is_none_or(|arr| arr.is_empty()),
        "change_lines relative to committed head must be populated"
    );

    // Only one latest edit preview remains for this island; old prev1 is cleaned up.
    assert_eq!(state.pending.len(), 1);
    assert!(!state.pending.contains_key(&prev1));
    let candidate_ir: IslandIr = match state.pending.get(&prev2) {
        Some(AgentPendingItem::SandboxPreview {
            candidate_ir_json,
            base_rev_id,
            ..
        }) => {
            assert_eq!(base_rev_id.as_deref(), Some(head_rev_1.as_str()));
            serde_json::from_str(candidate_ir_json).expect("valid candidate IR")
        }
        other => panic!("expected SandboxPreview for prev2, got {other:?}"),
    };

    // Both patch #1 actions and patch #2 UI edits exist in the stacked candidate IR.
    assert!(
        candidate_ir.actions.contains_key("check_wish"),
        "stacked candidate must preserve check_wish from patch #1"
    );
    assert!(
        candidate_ir.actions.contains_key("delete_wish"),
        "stacked candidate must preserve delete_wish from patch #1"
    );
    let home = candidate_ir.views.get("home").expect("home view");
    assert!(
        find_view_node(home, "btn_check_wish").is_some(),
        "stacked candidate must include btn_check_wish from patch #2"
    );
    assert!(
        find_view_node(home, "btn_delete_wish").is_some(),
        "stacked candidate must include btn_delete_wish from patch #2"
    );
    let list_node = find_view_node(home, "wish_list_view").expect("list node");
    match &list_node.kind {
        ViewNodeKind::List { on_delete, .. } => {
            assert_eq!(
                on_delete.as_ref().map(|b| b.action.as_str()),
                Some("delete_wish")
            );
        }
        other => panic!("expected List node, got {other:?}"),
    }

    // Zero DB writes before explicit confirmation.
    let head_after = storage
        .get_head_revision("travel_wishlist")
        .expect("head after");
    assert_eq!(head_after.rev_id, head_rev_1);
}

#[test]
fn a1_head_rev_change_prunes_stale_preview_and_rebases_on_new_head() {
    let (storage, head_rev_1) = seed_travel_island();
    let mut state = AgentToolState::new();
    let ctx = tool_ctx("travel_wishlist");

    // 1. Park prev1 on head_rev_1 adding `check_wish` + `delete_wish`.
    let args1 = json!({
        "island_id": "travel_wishlist",
        "summary": "新增打卡与删除动作",
        "ops": patch_add_actions_ops()
    })
    .to_string();
    let out1 = dispatch_agent_tool(&storage, &mut state, &ctx, "patch_island", &args1);
    assert!(out1.ok, "patch #1 failed: {}", out1.payload_json);
    let prev1 = out1.preview_id.clone().expect("prev1");

    // 2. External commit advances head to rev2 (with a renamed page title and NO check_wish).
    let mut rev2_ir: IslandIr = serde_json::from_value(travel_wishlist_ir()).unwrap();
    rev2_ir.meta.name = "外部已提交的新标题".to_string();
    let rev2_json = serde_json::to_string(&rev2_ir).unwrap();
    let rev2 = storage
        .commit_revision(
            "travel_wishlist",
            None,
            &rev2_json,
            None,
            "external commit",
            false,
            NOW_MS + 1_000,
        )
        .expect("commit rev2");
    assert_ne!(rev2.rev_id, head_rev_1);

    // 3. dry_run_preview referencing stale prev1's `check_wish` must NOT stack on stale prev1.
    let dry_stale = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "dry_run_preview",
        &json!({
            "island_id": "travel_wishlist",
            "ops": canonical_replace_list_ops()
        })
        .to_string(),
    );
    assert!(
        !dry_stale.ok,
        "dry_run_preview must not stack on stale prev1 after head changed"
    );
    assert_eq!(dry_stale.error_code.as_deref(), Some("VALIDATION_FAILED"));

    // 4. patch_island on new head prunes stale prev1 and bases cleanly on rev2.
    let out2 = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "patch_island",
        &json!({
            "island_id": "travel_wishlist",
            "summary": "基于新 head 改首页标题",
            "ops": [{
                "op": "ui.update_node",
                "view_id": "home",
                "node_id": "home_page",
                "props_patch": { "title": "基于 rev2 的标题" }
            }]
        })
        .to_string(),
    );
    assert!(
        out2.ok,
        "patch #2 on new head failed: {}",
        out2.payload_json
    );
    let prev2 = out2.preview_id.clone().expect("prev2");
    let p2: Value = serde_json::from_str(&out2.payload_json).unwrap();
    assert!(
        p2.get("stacked_on_preview_id").is_none(),
        "patch after head change must not report stacked_on_preview_id: {p2}"
    );
    assert!(
        !state.pending.contains_key(&prev1),
        "stale prev1 must be pruned"
    );
    assert_eq!(state.pending.len(), 1);

    let ir2: IslandIr = match state.pending.get(&prev2) {
        Some(AgentPendingItem::SandboxPreview {
            candidate_ir_json,
            base_rev_id,
            ..
        }) => {
            assert_eq!(base_rev_id.as_deref(), Some(rev2.rev_id.as_str()));
            serde_json::from_str(candidate_ir_json).unwrap()
        }
        other => panic!("expected SandboxPreview for prev2, got {other:?}"),
    };
    assert_eq!(ir2.meta.name, "外部已提交的新标题");
    assert!(
        !ir2.actions.contains_key("check_wish"),
        "stale prev1's check_wish must not leak into new-head preview"
    );
}

// ---------------------------------------------------------------------------
// A2: Reject `row_actions` / `item_actions` on top-level & nested `list` /
// `record_list` nodes in both `patch_island` and `dry_run_preview` without
// corrupting prior valid preview or writing to SQLite
// ---------------------------------------------------------------------------

#[test]
fn a2_rejects_list_row_actions_and_item_actions_and_preserves_prior_preview() {
    let (storage, head_rev_1) = seed_travel_island();
    let mut state = AgentToolState::new();
    let ctx = tool_ctx("travel_wishlist");

    // Seed a valid prior preview (prev1) so we prove A2 rejections never clear or overwrite it.
    let out1 = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "patch_island",
        &json!({
            "island_id": "travel_wishlist",
            "summary": "新增打卡与删除动作",
            "ops": patch_add_actions_ops()
        })
        .to_string(),
    );
    assert!(out1.ok, "seed prev1 failed: {}", out1.payload_json);
    let prev1 = out1.preview_id.clone().expect("prev1");
    let prev1_json_before = match state.pending.get(&prev1) {
        Some(AgentPendingItem::SandboxPreview {
            candidate_ir_json, ..
        }) => candidate_ir_json.clone(),
        other => panic!("expected SandboxPreview, got {other:?}"),
    };

    let bad_cases: Vec<(&str, Value)> = vec![
        (
            "replace_node top-level list row_actions",
            json!([{
                "op": "ui.replace_node",
                "view_id": "home",
                "node_id": "wish_list_view",
                "new_node": {
                    "id": "wish_list_view",
                    "type": "list",
                    "data": "queries.wish_list",
                    "item_template": { "id": "wish_row", "type": "record_row", "title": "{{title}}" },
                    "empty_state": { "id": "wish_empty", "type": "empty_state", "title": "空" },
                    "row_actions": ["check_wish", "delete_wish"]
                }
            }]),
        ),
        (
            "replace_node top-level list item_actions",
            json!([{
                "op": "ui.replace_node",
                "view_id": "home",
                "node_id": "wish_list_view",
                "new_node": {
                    "id": "wish_list_view",
                    "type": "list",
                    "data": "queries.wish_list",
                    "item_template": { "id": "wish_row", "type": "record_row", "title": "{{title}}" },
                    "empty_state": { "id": "wish_empty", "type": "empty_state", "title": "空" },
                    "item_actions": [{"label": "打卡", "action": "check_wish"}]
                }
            }]),
        ),
        (
            "replace_node nested section -> list row_actions",
            json!([{
                "op": "ui.replace_node",
                "view_id": "home",
                "node_id": "wish_list_view",
                "new_node": {
                    "id": "wish_sec",
                    "type": "section",
                    "title": "愿望列表",
                    "children": [{
                        "id": "wish_list_nested",
                        "type": "list",
                        "data": "queries.wish_list",
                        "item_template": { "id": "wish_row", "type": "record_row", "title": "{{title}}" },
                        "empty_state": { "id": "wish_empty", "type": "empty_state", "title": "空" },
                        "row_actions": ["check_wish"]
                    }]
                }
            }]),
        ),
        (
            "insert_node top-level list row_actions",
            json!([{
                "op": "ui.insert_node",
                "view_id": "home",
                "parent_id": "home_page",
                "anchor": { "position": "append" },
                "node": {
                    "id": "wish_list_extra",
                    "type": "list",
                    "data": "queries.wish_list",
                    "item_template": { "id": "wish_row_2", "type": "record_row", "title": "{{title}}" },
                    "empty_state": { "id": "wish_empty_2", "type": "empty_state", "title": "空" },
                    "row_actions": ["check_wish"]
                }
            }]),
        ),
        (
            "insert_node nested v_stack -> record_list item_actions",
            json!([{
                "op": "ui.insert_node",
                "view_id": "home",
                "parent_id": "home_page",
                "anchor": { "position": "append" },
                "node": {
                    "id": "wrap_extra",
                    "type": "v_stack",
                    "children": [{
                        "id": "wish_rec_list",
                        "type": "record_list",
                        "data": "queries.wish_list",
                        "item_template": { "id": "wish_row_3", "type": "record_row", "title": "{{title}}" },
                        "empty_state": { "id": "wish_empty_3", "type": "empty_state", "title": "空" },
                        "item_actions": ["delete_wish"]
                    }]
                }
            }]),
        ),
    ];

    for (label, ops) in &bad_cases {
        for tool in ["patch_island", "dry_run_preview"] {
            let args = json!({
                "island_id": "travel_wishlist",
                "summary": format!("bad case: {label}"),
                "ops": ops
            })
            .to_string();
            let out = dispatch_agent_tool(&storage, &mut state, &ctx, tool, &args);
            assert!(
                !out.ok,
                "{tool} [{label}] must reject unknown list action key; got ok: {}",
                out.payload_json
            );
            assert_eq!(
                out.error_code.as_deref(),
                Some("INVALID_PATCH"),
                "{tool} [{label}] must return INVALID_PATCH: {}",
                out.payload_json
            );
            assert!(
                out.preview_id.is_none(),
                "{tool} [{label}] must not issue a preview_id"
            );
            let payload: Value = serde_json::from_str(&out.payload_json).unwrap();
            let err = payload["error"].as_str().unwrap_or("");
            assert!(
                err.contains("v_stack") && err.contains("icon_button") && err.contains("on_delete"),
                "{tool} [{label}] error must guide canonical v_stack/icon_button/on_delete: {err}"
            );

            // Prior valid preview must remain completely untouched.
            assert_eq!(
                state.pending.len(),
                1,
                "{tool} [{label}] altered pending len"
            );
            match state.pending.get(&prev1) {
                Some(AgentPendingItem::SandboxPreview {
                    candidate_ir_json, ..
                }) => assert_eq!(
                    candidate_ir_json, &prev1_json_before,
                    "{tool} [{label}] mutated prior preview candidate"
                ),
                other => panic!("{tool} [{label}] clobbered prev1: {other:?}"),
            }
            // Zero DB writes.
            assert_eq!(
                storage.get_head_revision("travel_wishlist").unwrap().rev_id,
                head_rev_1
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A3: Guide slices (VIEWS_GUIDE + PATCH_OPS_GUIDE) canonical & <= 600 tokens
// ---------------------------------------------------------------------------

#[test]
fn a3_guides_canonical_row_buttons_and_all_topics_within_600_token_cap() {
    let views = get_ir_guide_slice("views");
    assert!(
        !views.contains("\"row_actions\":"),
        "VIEWS_GUIDE must not present row_actions as a canonical list field: {views}"
    );
    assert!(views.contains("v_stack"));
    assert!(views.contains("record_row"));
    assert!(views.contains("h_stack"));
    assert!(views.contains("icon_button"));
    assert!(views.contains("on_delete"));
    assert!(views.contains("NO row_actions/item_actions"));
    assert!(views.contains("canonical empty_state helper key is subtitle"));
    assert!(views.contains("tolerated description input alias is moved to subtitle"));

    let patch = get_ir_guide_slice("patch");
    assert!(patch.contains("ui.replace_node"));
    assert!(patch.contains("action.upsert"));
    assert!(patch.contains("v_stack"));
    assert!(patch.contains("icon_button"));
    assert!(patch.contains("on_delete"));

    let all_topics = [
        "themes",
        "patch",
        "patch_ops",
        "views",
        "actions",
        "nodes",
        "form",
        "create_island",
        "queries",
        "charts",
        "components",
        "layout",
        "expressions",
        "cross_island",
        "primitives_creative",
        "primitives_media",
        "archetypes",
        "node_style",
        "layout_v1",
        "micro_atoms",
        "visual_plot",
        "living_primitives",
    ];
    for topic in all_topics {
        let slice = get_ir_guide_slice(topic);
        assert!(!slice.trim().is_empty(), "{topic} guide must not be empty");
        assert!(
            !slice.contains("Island IR sections:"),
            "{topic} guide fell back to default stub"
        );
        let tokens = estimate_tokens(slice);
        assert!(
            tokens <= 600,
            "get_ir_guide({topic}) exceeded 600 est tokens: {tokens}"
        );
    }
}
