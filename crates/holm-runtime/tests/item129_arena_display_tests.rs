//! Item 129 Slice A (A5: R4-F08 + R4-F02 + R4-F03) regression tests for `holm-runtime` arena display:
//! - `RecordRow` templates (bare field & `{{...}}`) format `TimestampMs` in local tz with 0 raw 13-digit ms.
//! - `FieldType::Enum` display resolves `FieldSpec.enum_labels` first, then CJK-island English->Chinese
//!   fallback (`expense/income`, `any/medium/spring/...`), while keeping canonical DB values and expressions
//!   like `kind == 'expense'` 100% intact.
//! - Pure English islands without `enum_labels` do not get Chinese fallback.
//! - Cross-island `List` `RecordRow` resolves source island `EntitySpec` for both timestamps and enums.

use std::collections::BTreeMap;

use holm_ir::IslandIr;
use holm_runtime::{build_resolved_arena, EvalClock, FlatNodeKind};
use holm_storage::{HolmStorage, IndexSlotBinding};
use serde_json::json;

// 2026-12-25 18:30:00 +08:00
const TS_2026_12_25_1830: i64 = 1_798_194_600_000;
// 2026-12-25 00:00:00 +08:00
const TS_2026_12_25_MIDNIGHT: i64 = 1_798_128_000_000;
const TZ_PLUS_8: i32 = 8 * 3600;

fn render_first_record_row(
    storage: &HolmStorage,
    ir: &IslandIr,
) -> (String, Option<String>, Option<String>, Option<String>) {
    let arena = build_resolved_arena(
        ir,
        storage,
        &ir.meta.island_id,
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(TS_2026_12_25_1830, TZ_PLUS_8),
        1,
        None,
    )
    .expect("build arena");
    arena
        .nodes
        .iter()
        .find_map(|n| match &n.kind {
            FlatNodeKind::RecordRow {
                title,
                subtitle,
                trailing,
                badge,
                ..
            } => Some((
                title.clone(),
                subtitle.clone(),
                trailing.clone(),
                badge.clone(),
            )),
            _ => None,
        })
        .expect("expected a rendered RecordRow")
}

#[test]
fn a5_record_row_formats_timestamps_and_maps_enum_labels_without_breaking_canonical_logic() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let ir_val = json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "travel_wish",
            "name": "旅行愿望清单",
            "icon": "airplane",
            "accent": "teal"
        },
        "schema": {
            "entities": {
                "wish": {
                    "label": "心愿",
                    "fields": {
                        "destination": { "field_type": "text", "required": true },
                        "season": {
                            "field_type": "enum",
                            "enum_values": ["spring", "summer", "autumn", "winter", "any"],
                            "enum_labels": { "any": "随时出发" }
                        },
                        "priority": {
                            "field_type": "enum",
                            "enum_values": ["high", "medium", "low"]
                        },
                        "planned_at": { "field_type": "timestamp" },
                        "created_day": { "field_type": "timestamp" }
                    }
                }
            }
        },
        "queries": {
            "wishes": {
                "entity": "wish",
                "filter": "priority == 'medium' && season == 'any'"
            }
        },
        "actions": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "旅行愿望清单",
                "children": [
                    {
                        "id": "wish_list",
                        "type": "list",
                        "data": "queries.wishes",
                        "item_template": {
                            "id": "wish_row",
                            "type": "record_row",
                            "title": "{{destination}}",
                            "subtitle": "{{season}} · {{priority}} · {{planned_at}} · {{created_day}}",
                            "trailing": "planned_at",
                            "badge": "{{if(priority == 'medium', '中优先', '其他')}}"
                        },
                        "empty_state": {
                            "id": "wish_empty",
                            "type": "empty_state",
                            "title": "暂无心愿"
                        }
                    }
                ]
            }
        }
    });
    let ir: IslandIr = serde_json::from_value(ir_val).unwrap();
    storage
        .install_deterministic_seed(
            "travel_wish",
            "旅行愿望清单",
            &serde_json::to_string(&ir).unwrap(),
            "seed",
            TS_2026_12_25_1830 - 10_000,
        )
        .unwrap();
    storage
        .insert_record(
            "travel_wish",
            "wish",
            1,
            BTreeMap::from([
                ("destination".to_string(), json!("京都")),
                ("season".to_string(), json!("any")),
                ("priority".to_string(), json!("medium")),
                ("planned_at".to_string(), json!(TS_2026_12_25_1830)),
                ("created_day".to_string(), json!(TS_2026_12_25_MIDNIGHT)),
            ]),
            &IndexSlotBinding::empty(),
            TS_2026_12_25_1830,
        )
        .unwrap();

    let (title, subtitle, trailing, badge) = render_first_record_row(&storage, &ir);
    assert_eq!(title, "京都");
    // Explicit enum_labels ("随时出发") wins for season; CJK fallback ("中") maps priority;
    // timestamps format cleanly as local datetime / midnight date with 0 raw 13-digit ms.
    let sub = subtitle.expect("subtitle");
    assert_eq!(sub, "随时出发 · 中 · 2026-12-25 18:30 · 2026-12-25");
    assert!(!sub.contains("any"));
    assert!(!sub.contains("medium"));
    assert!(!sub.contains("1798194600000"));
    // Bare field fast-path also formats TimestampMs in local tz.
    assert_eq!(trailing.as_deref(), Some("2026-12-25 18:30"));
    // Canonical expression `priority == 'medium'` still saw canonical "medium".
    assert_eq!(badge.as_deref(), Some("中优先"));
}

#[test]
fn a5_daily_ledger_expense_badge_and_cross_island_record_row_display() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let ledger_ir_val = json!({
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
                        "spent_at": { "field_type": "timestamp", "required": true }
                    }
                }
            }
        },
        "queries": {
            "txs": { "entity": "transaction" }
        },
        "actions": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "极简日常记账",
                "children": [
                    {
                        "id": "tx_list",
                        "type": "list",
                        "data": "queries.txs",
                        "item_template": {
                            "id": "tx_row",
                            "type": "record_row",
                            "title": "{{title}}",
                            "subtitle": "{{spent_at}}",
                            "trailing": "{{if(kind == 'expense', '-', '+')}}¥{{amount}}",
                            "badge": "{{kind}}"
                        },
                        "empty_state": { "id": "tx_empty", "type": "empty_state", "title": "暂无" }
                    }
                ]
            }
        }
    });
    let ledger_ir: IslandIr = serde_json::from_value(ledger_ir_val).unwrap();
    storage
        .install_deterministic_seed(
            "daily_ledger",
            "极简日常记账",
            &serde_json::to_string(&ledger_ir).unwrap(),
            "seed",
            TS_2026_12_25_1830 - 10_000,
        )
        .unwrap();
    storage
        .insert_record(
            "daily_ledger",
            "transaction",
            1,
            BTreeMap::from([
                ("title".to_string(), json!("午餐拉面")),
                ("amount".to_string(), json!(38)),
                ("kind".to_string(), json!("expense")),
                ("spent_at".to_string(), json!(TS_2026_12_25_1830)),
            ]),
            &IndexSlotBinding::empty(),
            TS_2026_12_25_1830,
        )
        .unwrap();

    // Local daily_ledger row: badge maps "expense" -> "支出" while trailing `kind == 'expense'` emits "-¥38".
    let (title, subtitle, trailing, badge) = render_first_record_row(&storage, &ledger_ir);
    assert_eq!(title, "午餐拉面");
    assert_eq!(subtitle.as_deref(), Some("2026-12-25 18:30"));
    assert_eq!(trailing.as_deref(), Some("-¥38"));
    assert_eq!(badge.as_deref(), Some("支出"));

    // Cross-island read-only overview reading daily_ledger also resolves source EntitySpec enum & timestamp!
    let overview_ir: IslandIr = serde_json::from_value(json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "today_overview",
            "name": "今日总览",
            "icon": "sparkles",
            "accent": "indigo"
        },
        "schema": { "entities": {} },
        "queries": {
            "today_txs": {
                "source_island_id": "daily_ledger",
                "entity": "transaction",
                "filter": "date(spent_at) == today()"
            }
        },
        "actions": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "今日总览",
                "children": [
                    {
                        "id": "ov_list",
                        "type": "list",
                        "data": "queries.today_txs",
                        "item_template": {
                            "id": "ov_row",
                            "type": "record_row",
                            "title": "{{title}}",
                            "subtitle": "{{spent_at}}",
                            "badge": "kind"
                        },
                        "empty_state": { "id": "ov_empty", "type": "empty_state", "title": "暂无" }
                    }
                ]
            }
        }
    }))
    .unwrap();
    let (ov_title, ov_sub, _, ov_badge) = render_first_record_row(&storage, &overview_ir);
    assert_eq!(ov_title, "午餐拉面");
    assert_eq!(ov_sub.as_deref(), Some("2026-12-25 18:30"));
    assert_eq!(ov_badge.as_deref(), Some("支出"));
}

#[test]
fn a5_english_island_does_not_apply_cjk_fallback_without_enum_labels() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let ir: IslandIr = serde_json::from_value(json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "en_tasks",
            "name": "Task Board",
            "icon": "checklist",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "task": {
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "priority": { "field_type": "enum", "enum_values": ["high", "medium", "low"] }
                    }
                }
            }
        },
        "queries": { "tasks": { "entity": "task" } },
        "actions": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "Task Board",
                "children": [
                    {
                        "id": "t_list",
                        "type": "list",
                        "data": "queries.tasks",
                        "item_template": {
                            "id": "t_row",
                            "type": "record_row",
                            "title": "{{title}}",
                            "badge": "{{priority}}"
                        },
                        "empty_state": { "id": "t_empty", "type": "empty_state", "title": "No tasks" }
                    }
                ]
            }
        }
    }))
    .unwrap();
    storage
        .install_deterministic_seed(
            "en_tasks",
            "Task Board",
            &serde_json::to_string(&ir).unwrap(),
            "seed",
            TS_2026_12_25_1830 - 10_000,
        )
        .unwrap();
    storage
        .insert_record(
            "en_tasks",
            "task",
            1,
            BTreeMap::from([
                ("title".to_string(), json!("Ship release")),
                ("priority".to_string(), json!("high")),
            ]),
            &IndexSlotBinding::empty(),
            TS_2026_12_25_1830,
        )
        .unwrap();

    let (_, _, _, badge) = render_first_record_row(&storage, &ir);
    assert_eq!(badge.as_deref(), Some("high"));
}

#[test]
fn r1_cjk_island_row_action_binding_params_stay_canonical_while_display_is_localized() {
    use holm_ir::HolmValue;
    use holm_runtime::{execute_action, ActionRequest};

    let storage = HolmStorage::open_in_memory().expect("open memory");
    let ir: IslandIr = serde_json::from_value(json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "todo_list_cn",
            "name": "待办清单",
            "icon": "checklist",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "task": {
                    "label": "任务",
                    "fields": {
                        "status": {
                            "field_type": "enum",
                            "required": true,
                            "enum_values": ["todo", "done"],
                            "default": "todo"
                        },
                        "due_at": {
                            "field_type": "timestamp",
                            "required": true
                        }
                    }
                }
            }
        },
        "queries": {
            "tasks": { "entity": "task" }
        },
        "actions": {
            "toggle_status": {
                "steps": [
                    {
                        "op": "update_record",
                        "entity": "task",
                        "record_id": "args.record_id",
                        "data": {
                            "status": "if(args.status == 'done', 'todo', 'done')"
                        }
                    }
                ]
            },
            "duplicate_task": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "task",
                        "data": {
                            "status": "args.status",
                            "due_at": "args.due_at"
                        }
                    }
                ]
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "待办清单",
                "children": [
                    {
                        "id": "task_list",
                        "type": "list",
                        "data": "queries.tasks",
                        "item_template": {
                            "id": "task_row",
                            "type": "record_row",
                            "title": "{{item.status}}",
                            "subtitle": "{{item.due_at}}",
                            "on_tap": {
                                "action": "toggle_status",
                                "params": {
                                    "record_id": "{{item._id}}",
                                    "status": "{{item.status}}",
                                    "due_at": "{{item.due_at}}"
                                }
                            }
                        },
                        "empty_state": {
                            "id": "task_empty",
                            "type": "empty_state",
                            "title": "暂无任务"
                        }
                    }
                ]
            }
        }
    }))
    .expect("parse todo_list_cn IR");

    storage
        .install_deterministic_seed(
            "todo_list_cn",
            "待办清单",
            &serde_json::to_string(&ir).unwrap(),
            "seed",
            TS_2026_12_25_1830 - 10_000,
        )
        .unwrap();
    let inserted = storage
        .insert_record(
            "todo_list_cn",
            "task",
            1,
            BTreeMap::from([
                ("status".to_string(), json!("done")),
                ("due_at".to_string(), json!(TS_2026_12_25_1830)),
            ]),
            &IndexSlotBinding::empty(),
            TS_2026_12_25_1830,
        )
        .unwrap();

    let arena = build_resolved_arena(
        &ir,
        &storage,
        "todo_list_cn",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(TS_2026_12_25_1830, TZ_PLUS_8),
        1,
        None,
    )
    .expect("build arena");

    let (title, subtitle, on_tap) = arena
        .nodes
        .iter()
        .find_map(|n| match &n.kind {
            FlatNodeKind::RecordRow {
                title,
                subtitle,
                on_tap,
                ..
            } => Some((title.clone(), subtitle.clone(), on_tap.clone())),
            _ => None,
        })
        .expect("rendered RecordRow");

    // 1. Visible display slots are localized/formatted.
    assert_eq!(title, "已完成");
    assert_eq!(subtitle.as_deref(), Some("2026-12-25 18:30"));

    // 2. Action binding params stay strictly canonical (`done` & raw ms string).
    let binding = on_tap.expect("resolved on_tap");
    assert_eq!(binding.action, "toggle_status");
    assert_eq!(
        binding.params.get("record_id"),
        Some(&HolmValue::Text(inserted.record_id.clone()))
    );
    assert_eq!(
        binding.params.get("status"),
        Some(&HolmValue::Text("done".to_string()))
    );
    assert_eq!(
        binding.params.get("due_at"),
        Some(&HolmValue::Text(TS_2026_12_25_1830.to_string()))
    );

    // 3. Running `toggle_status` with the resolved params flips DB status "done" -> "todo".
    let toggle_outcome = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: "todo_list_cn",
            action_id: "toggle_status",
            active_view_id: "home",
            args: binding.params.clone(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock: EvalClock::new(TS_2026_12_25_1830 + 1000, TZ_PLUS_8),
            snapshot_seq: 2,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("execute toggle_status");
    assert!(
        toggle_outcome.succeeded,
        "toggle_status failed: {:?}",
        toggle_outcome.field_errors
    );
    let toggled = storage
        .get_record("todo_list_cn", "task", &inserted.record_id)
        .unwrap()
        .expect("toggled row");
    assert_eq!(toggled.payload["status"], json!("todo"));

    // 4. Running `duplicate_task` with the same resolved canonical params inserts a second row
    //    with canonical status "done" and due_at == 1798194600000.
    let dup_outcome = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: "todo_list_cn",
            action_id: "duplicate_task",
            active_view_id: "home",
            args: binding.params.clone(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock: EvalClock::new(TS_2026_12_25_1830 + 2000, TZ_PLUS_8),
            snapshot_seq: 3,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("execute duplicate_task");
    assert!(
        dup_outcome.succeeded,
        "duplicate_task failed: {:?}",
        dup_outcome.field_errors
    );
    let all_rows = storage.list_records("todo_list_cn", "task", None).unwrap();
    assert_eq!(all_rows.len(), 2, "duplicate_task must insert a second row");
    let dup_row = all_rows
        .iter()
        .find(|r| r.record_id != inserted.record_id)
        .expect("duplicated row");
    assert_eq!(dup_row.payload["status"], json!("done"));
    assert_eq!(dup_row.payload["due_at"], json!(TS_2026_12_25_1830));
}
