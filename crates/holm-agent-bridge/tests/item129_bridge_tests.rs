//! Item 129 Slice A (A1 + A3 + A4) regression tests for `holm-agent-bridge`:
//! - A1: `create_island` passes `Some(storage)` to `validate_candidate` (rejects `bogus_fn` and
//!   missing cross-island targets, accepts `date(spent_at) == today()` cross-island overview);
//!   `EXPRESSIONS_GUIDE` removes `count_all`/`latest`, documents real time functions, `<= 600` tokens.
//! - A3: `get_island_schema` returns compact `queries` summary with `output_columns`;
//!   `ACTIONS_GUIDE` documents `navigate_island`/`insert_cross_island_record`/`dispatch_island_action`;
//!   `CROSS_ISLAND_GUIDE` bound to all aliases (`<= 600` tokens);
//!   `query.upsert` friendly dialect & single-aggregate column name preservation under `base_ir`.
//! - A4: `normalize_field_spec_json` preserves `{value,label}` into `FieldSpec.enum_labels`;
//!   R4 travel-wishlist pattern (missing edit `record_id`, `navigate.params.id`-only, nested
//!   `list` `record_row` missing `on_tap`, `update_record` using `form._id`) closes end-to-end
//!   through `create_island` and executes real SQLite update.

use std::collections::BTreeMap;

use holm_agent_bridge::{
    dispatch_agent_tool, estimate_tokens, get_ir_guide_slice, normalize_output, AgentPendingItem,
    AgentToolContext, AgentToolState, NormalizeContext,
};
use holm_ir::{IslandIr, ViewNodeKind};
use holm_runtime::{execute_action, ActionRequest, EvalClock};
use holm_storage::{HolmStorage, IndexSlotBinding};
use serde_json::{json, Value};

const NOW_MS: i64 = 1_798_194_600_000;
const TZ_PLUS_8: i32 = 8 * 3600;

fn seed_ledger_storage() -> HolmStorage {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let ledger_ir = json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "daily_ledger",
            "name": "极简日常记账",
            "icon": "creditcard.fill",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "transaction": {
                    "label": "账目",
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "amount": { "field_type": "number", "required": true },
                        "kind": { "field_type": "enum", "enum_values": ["expense", "income"], "default": "expense" },
                        "category": { "field_type": "text" },
                        "spent_at": { "field_type": "timestamp", "required": true }
                    }
                }
            }
        },
        "queries": {
            "today_spend": {
                "entity": "transaction",
                "filter": "is_today(spent_at) && kind == 'expense'",
                "aggregate": { "total": "sum(amount)" }
            },
            "tx_list": {
                "entity": "transaction",
                "order_by": { "expr": "spent_at", "direction": "desc" }
            }
        },
        "actions": {
            "open_add": {
                "steps": [
                    { "op": "toast", "message": "ok" }
                ]
            }
        },
        "views": {
            "home": {
                "id": "ledger_home_page",
                "type": "page",
                "title": "极简日常记账",
                "toolbar": [
                    {
                        "id": "btn_add",
                        "type": "button",
                        "label": "记一笔",
                        "action": { "action": "open_add" }
                    }
                ],
                "children": [
                    {
                        "id": "card_today",
                        "type": "metric_card",
                        "label": "今日支出",
                        "value": "¥{{queries.today_spend.total}}"
                    },
                    {
                        "id": "list_tx",
                        "type": "list",
                        "data": "queries.tx_list",
                        "item_template": {
                            "id": "row_tx",
                            "type": "record_row",
                            "title": "{{title}}"
                        },
                        "empty_state": {
                            "id": "empty_tx",
                            "type": "empty_state",
                            "title": "暂无账目"
                        }
                    }
                ]
            }
        }
    });
    storage
        .install_deterministic_seed(
            "daily_ledger",
            "极简日常记账",
            &ledger_ir.to_string(),
            "seed",
            NOW_MS - 10_000,
        )
        .expect("install seed");
    storage
}

fn tool_ctx(active: Option<&str>) -> AgentToolContext {
    AgentToolContext {
        now_ms: NOW_MS,
        tz_offset_secs: TZ_PLUS_8,
        active_island_id: active.map(str::to_string),
        locale: "zh-Hans".to_string(),
        ..Default::default()
    }
}

#[test]
fn a1_a3_guides_meet_content_and_600_token_ratchet() {
    let expr_guide = get_ir_guide_slice("expressions");
    assert!(estimate_tokens(expr_guide) <= 600);
    assert!(
        !expr_guide.contains("count_all"),
        "EXPRESSIONS_GUIDE must not mention nonexistent count_all"
    );
    assert!(
        !expr_guide.contains("latest("),
        "EXPRESSIONS_GUIDE must not mention nonexistent latest()"
    );
    for fn_name in [
        "is_today",
        "in_month",
        "date(",
        "today()",
        "day(",
        "month(",
        "year(",
        "days_since",
        "hours_since",
    ] {
        assert!(
            expr_guide.contains(fn_name),
            "EXPRESSIONS_GUIDE missing `{fn_name}`: {expr_guide}"
        );
    }

    let actions_guide = get_ir_guide_slice("actions");
    assert!(estimate_tokens(actions_guide) <= 600);
    for step in [
        "navigate_island",
        "insert_cross_island_record",
        "dispatch_island_action",
    ] {
        assert!(
            actions_guide.contains(step),
            "ACTIONS_GUIDE missing `{step}`: {actions_guide}"
        );
    }

    for alias in [
        "cross_island",
        "cross-island",
        "crossisland",
        "navigate_island",
        "navigate-island",
        "archipelago",
        "overview",
        "cross_island_query",
    ] {
        let guide = get_ir_guide_slice(alias);
        assert!(
            !guide.contains("Island IR sections:"),
            "alias `{alias}` fell back to default stub"
        );
        assert!(
            estimate_tokens(guide) <= 600,
            "CROSS_ISLAND_GUIDE exceeded 600 tokens"
        );
        assert!(guide.contains("navigate_island"));
        assert!(guide.contains("source_island_id"));
        assert!(guide.contains("schema.entities"));
    }
}

#[test]
fn a1_create_island_validates_with_storage_blocking_bogus_fn_and_accepting_date_today() {
    let storage = seed_ledger_storage();
    let mut state = AgentToolState::new();
    let ctx = tool_ctx(None);

    let make_overview = |filter: &str| {
        json!({
            "ir_version": "1.0",
            "meta": {
                "island_id": "today_overview",
                "name": "今日总览",
                "icon": "sparkles",
                "accent": "indigo"
            },
            "schema": { "entities": {} },
            "queries": {
                "today_tx": {
                    "source_island_id": "daily_ledger",
                    "entity": "transaction",
                    "filter": filter,
                    "aggregate": { "total": "sum(amount)" }
                },
                "today_list": {
                    "source_island_id": "daily_ledger",
                    "entity": "transaction",
                    "filter": filter
                }
            },
            "actions": {
                "open_ledger": {
                    "steps": [
                        { "op": "navigate_island", "target_island_id": "daily_ledger", "view_id": "home" }
                    ]
                }
            },
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "今日总览",
                    "children": [
                        {
                            "id": "m_spend",
                            "type": "metric_card",
                            "label": "今日支出",
                            "value": "¥{{queries.today_tx.total}}"
                        },
                        {
                            "id": "l_today",
                            "type": "list",
                            "data": "queries.today_list",
                            "item_template": {
                                "id": "r_tx",
                                "type": "record_row",
                                "title": "{{title}}",
                                "subtitle": "{{category}} · {{spent_at}}",
                                "trailing": "¥{{amount}}"
                            },
                            "empty_state": { "id": "e_today", "type": "empty_state", "title": "今日暂无记录" }
                        }
                    ]
                }
            }
        })
    };

    // Invalid function is blocked before parking preview.
    let bad = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "create_island",
        &json!({ "summary": "bad", "ir_json": make_overview("bogus_fn(spent_at) == today()") })
            .to_string(),
    );
    assert!(!bad.ok, "bogus_fn must fail create_island");
    assert_eq!(bad.error_code.as_deref(), Some("VALIDATION_FAILED"));
    assert!(bad.payload_json.contains("unknown_function"));

    // Valid date(spent_at) == today() on pure cross-island overview passes Gate 2+3 and parks preview.
    let good = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "create_island",
        &json!({ "summary": "今日总览", "ir_json": make_overview("date(spent_at) == today()") })
            .to_string(),
    );
    assert!(
        good.ok,
        "valid cross-island overview with date(spent_at) == today() must succeed: {}",
        good.payload_json
    );
}

#[test]
fn a3_get_island_schema_includes_queries_summary_and_query_upsert_preserves_agg_col() {
    let storage = seed_ledger_storage();
    let mut state = AgentToolState::new();
    let ctx = tool_ctx(Some("daily_ledger"));

    let schema_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "get_island_schema",
        &json!({ "island_id": "daily_ledger" }).to_string(),
    );
    assert!(
        schema_out.ok,
        "get_island_schema failed: {}",
        schema_out.payload_json
    );
    let payload: Value = serde_json::from_str(&schema_out.payload_json).unwrap();
    let today_q = &payload["queries"]["today_spend"];
    assert_eq!(today_q["entity"], "transaction");
    assert_eq!(today_q["aggregate"]["total"], "sum(amount)");
    let cols = today_q["output_columns"]
        .as_array()
        .expect("output_columns array");
    assert!(
        cols.iter().any(|c| c == "total"),
        "output_columns must list `total`: {cols:?}"
    );

    // Friendly query.upsert with `id` + flat keys + anonymous `{op,field}` descriptor
    // preserves existing single aggregate column `total` so `{{queries.today_spend.total}}` stays valid!
    let preview_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "dry_run_preview",
        &json!({
            "island_id": "daily_ledger",
            "ops": [
                {
                    "op": "query.upsert",
                    "id": "today_spend",
                    "entity": "transaction",
                    "filter": "date(spent_at) == today()",
                    "aggregate": { "op": "sum", "field": "amount" }
                }
            ]
        })
        .to_string(),
    );
    assert!(
        preview_out.ok,
        "friendly query.upsert preserving existing agg col `total` must pass dry_run_preview: {}",
        preview_out.payload_json
    );

    // Same friendly query.upsert via patch_island also succeeds and keeps `total` intact.
    let patch_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "patch_island",
        &json!({
            "island_id": "daily_ledger",
            "summary": "改用 date()==today() 过滤今日支出",
            "ops": [
                {
                    "op": "query.upsert",
                    "id": "today_spend",
                    "entity": "transaction",
                    "filter": "date(spent_at) == today()",
                    "aggregate": { "op": "sum", "field": "amount" }
                }
            ]
        })
        .to_string(),
    );
    assert!(
        patch_out.ok,
        "friendly query.upsert preserving existing agg col `total` must pass patch_island: {}",
        patch_out.payload_json
    );
    let patch_prev_id = patch_out.preview_id.as_deref().expect("patch preview_id");
    let patched_ir: IslandIr = match state.pending.get(patch_prev_id) {
        Some(AgentPendingItem::SandboxPreview {
            candidate_ir_json, ..
        }) => serde_json::from_str(candidate_ir_json).expect("parse patched IR"),
        other => panic!("expected SandboxPreview, got {other:?}"),
    };
    assert_eq!(
        patched_ir.queries["today_spend"]
            .aggregate
            .get("total")
            .map(String::as_str),
        Some("sum(amount)"),
        "existing single aggregate column `total` must be preserved"
    );
}

#[test]
fn a4_enum_labels_preserved_and_travel_wishlist_edit_flow_closes_end_to_end() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let mut state = AgentToolState::new();
    let ctx = tool_ctx(None);

    // Mirrors the sanitized R4 travel-wishlist IR:
    // - enum options with `{value, label}`
    // - `views.edit_wish` Form(mode: "edit") missing `record_id`
    // - `actions.edit_wish` Navigate with `params: {"id": "args.id"}` only
    // - nested `views.home -> section -> list` whose `record_row` has no `on_tap`
    // - `actions.update_wish` UpdateRecord referencing `form._id`
    let raw_ir = json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "travel_wishlist",
            "name": "旅行愿望清单",
            "icon": "airplane",
            "accent": "teal"
        },
        "schema": {
            "entities": {
                "wish": {
                    "label": "旅行心愿",
                    "fields": {
                        "destination": { "type": "text", "required": true },
                        "season": {
                            "type": "enum",
                            "default": "any",
                            "options": [
                                { "value": "spring", "label": "春季" },
                                { "value": "any", "label": "随时出发" }
                            ]
                        },
                        "priority": {
                            "type": "enum",
                            "default": "medium",
                            "enum_values": ["high", "medium", "low"],
                            "enum_labels": { "high": "高", "medium": "中", "low": "低" }
                        }
                    }
                }
            }
        },
        "queries": {
            "wish_list": { "entity": "wish" }
        },
        "actions": {
            "add_wish": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "wish",
                        "data": {
                            "destination": "form.destination",
                            "season": "form.season",
                            "priority": "form.priority"
                        }
                    }
                ]
            },
            "edit_wish": {
                "steps": [
                    {
                        "op": "navigate",
                        "view_id": "edit_wish",
                        "presentation": "sheet",
                        "params": { "id": "args.id" }
                    }
                ]
            },
            "update_wish": {
                "steps": [
                    {
                        "op": "update_record",
                        "entity": "wish",
                        "record_id": "form._id",
                        "data": {
                            "destination": "form.destination",
                            "season": "form.season",
                            "priority": "form.priority"
                        }
                    }
                ]
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "旅行愿望清单",
                "children": [
                    {
                        "id": "wish_sec",
                        "type": "section",
                        "title": "心愿列表",
                        "children": [
                            {
                                "id": "wish_list_node",
                                "type": "list",
                                "data": "queries.wish_list",
                                "item_template": {
                                    "id": "wish_row",
                                    "type": "record_row",
                                    "title": "{{destination}}",
                                    "subtitle": "{{season}} · {{priority}}"
                                },
                                "empty_state": {
                                    "id": "wish_empty",
                                    "type": "empty_state",
                                    "title": "暂无心愿"
                                }
                            }
                        ]
                    }
                ]
            },
            "edit_wish": {
                "id": "edit_wish_form",
                "type": "form",
                "entity": "wish",
                "mode": "edit",
                "submit_action": "update_wish",
                "children": [
                    { "id": "f_dest", "type": "field_input", "field": "destination", "label": "目的地" },
                    { "id": "f_season", "type": "field_input", "field": "season", "label": "最佳季节" },
                    { "id": "f_priority", "type": "field_input", "field": "priority", "label": "优先级" }
                ]
            }
        }
    });

    // Verify normalize_output preserves enum_labels before strict parse.
    let norm = normalize_output(&raw_ir.to_string(), &NormalizeContext::new(None))
        .expect("normalize succeeds");
    assert_eq!(
        norm.value["schema"]["entities"]["wish"]["fields"]["season"]["enum_labels"]["any"],
        "随时出发"
    );

    // Full create_island pipeline must succeed!
    let out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "create_island",
        &json!({ "summary": "旅行愿望清单", "ir_json": raw_ir }).to_string(),
    );
    assert!(out.ok, "create_island must succeed: {}", out.payload_json);
    let prev_id = out.preview_id.as_deref().expect("preview_id");
    let parked_ir: IslandIr = match state.pending.get(prev_id) {
        Some(AgentPendingItem::SandboxPreview {
            candidate_ir_json, ..
        }) => serde_json::from_str(candidate_ir_json).expect("parse parked IR"),
        other => panic!("expected SandboxPreview, got {other:?}"),
    };

    // 1. FieldSpec.enum_labels preserved on both `season` (from options) and `priority` (explicit).
    let wish_fields = &parked_ir.schema.entities["wish"].fields;
    assert_eq!(
        wish_fields["season"]
            .enum_labels
            .as_ref()
            .and_then(|m| m.get("any"))
            .map(String::as_str),
        Some("随时出发")
    );
    assert_eq!(
        wish_fields["priority"]
            .enum_labels
            .as_ref()
            .and_then(|m| m.get("medium"))
            .map(String::as_str),
        Some("中")
    );

    // 2. Edit form auto-filled `record_id = "{{params.record_id}}"`.
    match &parked_ir.views["edit_wish"].kind {
        ViewNodeKind::Form { record_id, .. } => {
            assert_eq!(record_id.as_deref(), Some("{{params.record_id}}"));
        }
        other => panic!("expected Form, got {other:?}"),
    }

    // 3. Nested list record_row auto-bound `on_tap` to `edit_wish` with `record_id: "{{item._id}}"`.
    let on_tap_binding = match &parked_ir.views["home"].kind {
        ViewNodeKind::Page { children, .. } => match &children[0].kind {
            ViewNodeKind::Section { children, .. } => match &children[0].kind {
                ViewNodeKind::List { item_template, .. } => match &item_template.kind {
                    ViewNodeKind::RecordRow { on_tap, .. } => on_tap.clone(),
                    other => panic!("expected RecordRow, got {other:?}"),
                },
                other => panic!("expected List, got {other:?}"),
            },
            other => panic!("expected Section, got {other:?}"),
        },
        other => panic!("expected Page, got {other:?}"),
    }
    .expect("on_tap must be auto-bound");
    assert_eq!(on_tap_binding.action, "edit_wish");
    assert_eq!(
        on_tap_binding.params.get("record_id").map(String::as_str),
        Some("{{item._id}}")
    );
    assert_eq!(
        on_tap_binding.params.get("id").map(String::as_str),
        Some("{{item._id}}")
    );

    // 4. End-to-end runtime update_wish executes real SQLite UPDATE via `form._id`.
    storage
        .install_deterministic_seed(
            "travel_wishlist",
            "旅行愿望清单",
            &serde_json::to_string(&parked_ir).unwrap(),
            "seed",
            NOW_MS - 1000,
        )
        .unwrap();
    let rec = storage
        .insert_record(
            "travel_wishlist",
            "wish",
            1,
            BTreeMap::from([
                ("destination".to_string(), json!("京都")),
                ("season".to_string(), json!("any")),
                ("priority".to_string(), json!("medium")),
            ]),
            &IndexSlotBinding::empty(),
            NOW_MS,
        )
        .unwrap();

    let mut form_values = BTreeMap::new();
    form_values.insert(
        "_id".to_string(),
        holm_ir::HolmValue::Text(rec.record_id.clone()),
    );
    form_values.insert(
        "destination".to_string(),
        holm_ir::HolmValue::Text("札幌".to_string()),
    );
    form_values.insert(
        "season".to_string(),
        holm_ir::HolmValue::Text("spring".to_string()),
    );
    form_values.insert(
        "priority".to_string(),
        holm_ir::HolmValue::Text("high".to_string()),
    );

    let outcome = execute_action(
        &parked_ir,
        &storage,
        ActionRequest {
            island_id: "travel_wishlist",
            action_id: "update_wish",
            active_view_id: "edit_wish",
            args: BTreeMap::new(),
            form_draft: form_values,
            view_state: BTreeMap::new(),
            route_params: BTreeMap::from([(
                "record_id".to_string(),
                holm_ir::HolmValue::Text(rec.record_id.clone()),
            )]),
            clock: EvalClock::new(NOW_MS + 1000, TZ_PLUS_8),
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("update_wish must succeed");
    assert!(outcome.succeeded);

    let updated = storage
        .get_record("travel_wishlist", "wish", &rec.record_id)
        .unwrap()
        .expect("record exists");
    assert_eq!(updated.payload["destination"], json!("札幌"));
    assert_eq!(updated.payload["priority"], json!("high"));
}
