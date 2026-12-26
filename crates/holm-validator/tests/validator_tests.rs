use std::collections::BTreeMap;

use holm_ir::{
    ActionBinding, FieldSpec, FieldType, FormMode, HolmValue, IndexSlot, IslandIr, QuerySpec,
    ViewNode, ViewNodeKind,
};
use holm_storage::{HolmStorage, IndexSlotBinding};
use holm_validator::{validate_candidate, validate_rollback, DiagnosticError};

const CAFFEINE_SEED: &str = include_str!("../../../seeds/caffeine_tracker.json");
const LEDGER_SEED: &str = include_str!("../../../seeds/daily_ledger.json");
const HABIT_SEED: &str = include_str!("../../../seeds/habit_pulse.json");

const NOW_MS: i64 = 1_797_480_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

fn parse_seed(raw: &str) -> IslandIr {
    serde_json::from_str(raw).expect("valid seed JSON")
}

#[test]
fn all_three_seeds_pass_gates_1_to_4_with_shadow_dry_run() {
    for (name, raw) in [
        ("caffeine_tracker", CAFFEINE_SEED),
        ("daily_ledger", LEDGER_SEED),
        ("habit_pulse", HABIT_SEED),
    ] {
        let ir = parse_seed(raw);

        // Static validation without storage
        let report_static = validate_candidate(None, &ir, None, NOW_MS, TZ_OFFSET_SECS);
        assert!(
            report_static.is_valid(),
            "seed `{name}` failed static validation: {:?}",
            report_static.errors
        );

        // Full validation with live storage & Backup Shadow Dry-Run
        let storage = HolmStorage::open_in_memory().expect("open storage");
        storage
            .create_island(&ir.meta.island_id, &ir.meta.name, raw, "init", NOW_MS)
            .expect("create island");
        let report_shadow = validate_candidate(None, &ir, Some(&storage), NOW_MS, TZ_OFFSET_SECS);
        assert!(
            report_shadow.is_valid(),
            "seed `{name}` failed shadow validation: {:?}",
            report_shadow.errors
        );
    }

    // Version "1.0" is also accepted
    let mut v1_ir = parse_seed(CAFFEINE_SEED);
    v1_ir.ir_version = "1.0".to_string();
    assert!(validate_candidate(None, &v1_ir, None, NOW_MS, TZ_OFFSET_SECS).is_valid());
}

#[test]
fn gate1_rejects_syntax_whitelist_bounds_enum_and_index_slot_violations() {
    let mut ir = parse_seed(CAFFEINE_SEED);
    ir.ir_version = "0.2".to_string();
    ir.meta.icon = "not_a_real_icon!".to_string();
    ir.meta.accent = "neon_pink".to_string();
    ir.views.remove("home");

    // Duplicate index_slot in same entity + min > max + empty enum_values
    let entity = ir.schema.entities.get_mut("entry").unwrap();
    entity.fields.get_mut("mg").unwrap().min = Some(500.0);
    entity.fields.get_mut("mg").unwrap().max = Some(100.0);
    entity.fields.insert(
        "extra_ts".to_string(),
        FieldSpec {
            field_type: FieldType::Timestamp,
            required: false,
            default: None,
            min: None,
            max: None,
            enum_values: None,
            enum_labels: None,
            index_slot: Some(IndexSlot::Ts1), // conflicts with taken_at!
            deprecated_at: None,
            system: false,
        },
    );
    entity.fields.insert(
        "bad_enum".to_string(),
        FieldSpec {
            field_type: FieldType::Enum,
            required: false,
            default: None,
            min: None,
            max: None,
            enum_values: Some(vec![]),
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );

    let report = validate_candidate(None, &ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(!report.is_valid());
    let codes: Vec<&str> = report.errors.iter().map(|e| e.code.as_str()).collect();
    assert!(codes.contains(&"unsupported_ir_version"));
    assert!(codes.contains(&"unknown_icon"));
    assert!(codes.contains(&"unknown_accent"));
    assert!(codes.contains(&"missing_home_view"));
    assert!(codes.contains(&"invalid_numeric_range"));
    assert!(codes.contains(&"duplicate_index_slot"));
    assert!(codes.contains(&"empty_enum_values"));

    // Also test duplicate node_id and invalid node_id regex
    let mut dup_ir = parse_seed(CAFFEINE_SEED);
    if let ViewNodeKind::Page { children, .. } = &mut dup_ir.views.get_mut("home").unwrap().kind {
        children.push(ViewNode {
            id: "BadNodeId!".to_string(),
            column: None,
            kind: ViewNodeKind::Text {
                content: "hi".to_string(),
                style: None,
                tone: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
        children.push(ViewNode {
            id: "card_active_mg".to_string(), // duplicates card inside MetricGrid!
            column: None,
            kind: ViewNodeKind::Text {
                content: "dup".to_string(),
                style: None,
                tone: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
    }
    let dup_report = validate_candidate(None, &dup_ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(!dup_report.is_valid());
    let dup_codes: Vec<&str> = dup_report.errors.iter().map(|e| e.code.as_str()).collect();
    assert!(dup_codes.contains(&"invalid_node_id"));
    assert!(dup_codes.contains(&"duplicate_node_id"));
}

#[test]
fn gate2_rejects_cyclic_query_dag_and_bad_args_and_missing_default_on_required_add() {
    let base_ir = parse_seed(CAFFEINE_SEED);

    // 1. Cyclic Query DAG
    let mut cycle_ir = base_ir.clone();
    cycle_ir.queries.insert(
        "q_a".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "entry".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::from([("v".to_string(), "count()".to_string())]),
            compute: BTreeMap::from([("a".to_string(), "queries.q_b.b + 1".to_string())]),
            order_by: None,
            limit: None,
        },
    );
    cycle_ir.queries.insert(
        "q_b".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "entry".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::from([("v".to_string(), "count()".to_string())]),
            compute: BTreeMap::from([("b".to_string(), "queries.q_a.a + 1".to_string())]),
            order_by: None,
            limit: None,
        },
    );
    let r_cycle = validate_candidate(Some(&base_ir), &cycle_ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(!r_cycle.is_valid());
    assert!(r_cycle
        .errors
        .iter()
        .any(|e| e.gate == 2 && e.code == "query_cycle"));

    // 2. Adding required field without `default` to existing entity
    let mut add_req_ir = base_ir.clone();
    add_req_ir
        .schema
        .entities
        .get_mut("entry")
        .unwrap()
        .fields
        .insert(
            "source".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
    let r_req = validate_candidate(Some(&base_ir), &add_req_ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(!r_req.is_valid());
    assert!(r_req
        .errors
        .iter()
        .any(|e| e.gate == 2 && e.code == "required_field_missing_default"));

    // Providing `default` passes Gate 2
    add_req_ir
        .schema
        .entities
        .get_mut("entry")
        .unwrap()
        .fields
        .get_mut("source")
        .unwrap()
        .default = Some(HolmValue::Text("manual".to_string()));
    let r_req_ok = validate_candidate(Some(&base_ir), &add_req_ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(r_req_ok
        .errors
        .iter()
        .all(|e| e.code != "required_field_missing_default"));

    // 3. Action binding missing required `args.*`
    let mut missing_arg_ir = base_ir.clone();
    if let ViewNodeKind::Page { children, .. } =
        &mut missing_arg_ir.views.get_mut("home").unwrap().kind
    {
        if let ViewNodeKind::Section { children: sec, .. } = &mut children[1].kind {
            if let ViewNodeKind::ActionChips {
                children: chips, ..
            } = &mut sec[0].kind
            {
                if let ViewNodeKind::ChipItem {
                    action: ActionBinding { params, .. },
                    ..
                } = &mut chips[0].kind
                {
                    params.remove("mg");
                }
            }
        }
    }
    let r_arg = validate_candidate(
        Some(&base_ir),
        &missing_arg_ir,
        None,
        NOW_MS,
        TZ_OFFSET_SECS,
    );
    assert!(!r_arg.is_valid());
    assert!(r_arg
        .errors
        .iter()
        .any(|e| e.gate == 2 && e.code == "missing_action_arg"));

    // 4. Two-level context errors: row field outside aggregate, nested aggregate, aggregate in view
    let mut ctx_ir = base_ir.clone();
    ctx_ir
        .queries
        .get_mut("today_summary")
        .unwrap()
        .aggregate
        .insert("bad_row".to_string(), "sum(mg) + mg".to_string());
    ctx_ir
        .queries
        .get_mut("today_summary")
        .unwrap()
        .aggregate
        .insert("bad_nest".to_string(), "sum(max(mg))".to_string());
    if let ViewNodeKind::Page { children, .. } = &mut ctx_ir.views.get_mut("home").unwrap().kind {
        if let ViewNodeKind::MetricGrid {
            children: cards, ..
        } = &mut children[0].kind
        {
            if let ViewNodeKind::MetricCard { value, .. } = &mut cards[0].kind {
                *value = "{{sum(mg)}}".to_string();
            }
        }
    }
    let r_ctx = validate_candidate(Some(&base_ir), &ctx_ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(!r_ctx.is_valid());
    let ctx_codes: Vec<&str> = r_ctx.errors.iter().map(|e| e.code.as_str()).collect();
    assert!(ctx_codes.contains(&"expr_row_field_outside_aggregate"));
    assert!(ctx_codes.contains(&"expr_nested_aggregate"));
    assert!(ctx_codes.contains(&"expr_aggregate_in_row_context"));
}

#[test]
fn gate3_shadow_dry_run_and_rollback_intercept_type_conflicts_with_zero_privacy_leak() {
    let ir = parse_seed(CAFFEINE_SEED);
    let storage = HolmStorage::open_in_memory().expect("open storage");
    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            CAFFEINE_SEED,
            "v1",
            NOW_MS,
        )
        .expect("create island");

    let secret_drink = "SUPER_SECRET_USER_DRINK_VALUE_987654";
    let secret_note = "PRIVATE_DIARY_NOTE_CONFIDENTIAL_XYZ";
    let mut payload = BTreeMap::new();
    payload.insert("drink".to_string(), serde_json::json!(secret_drink));
    payload.insert("mg".to_string(), serde_json::json!(120));
    payload.insert("taken_at".to_string(), serde_json::json!(NOW_MS));
    payload.insert("note".to_string(), serde_json::json!(secret_note));
    storage
        .insert_record(
            &ir.meta.island_id,
            "entry",
            1,
            payload,
            &IndexSlotBinding {
                ts_1: Some("taken_at".to_string()),
                num_1: Some("mg".to_string()),
                text_1: Some("drink".to_string()),
            },
            NOW_MS,
        )
        .expect("insert sensitive record");

    // 1. Candidate IR changes `drink` from `text` -> `number`, incompatible with stored records
    let mut conflict_ir = ir.clone();
    conflict_ir
        .schema
        .entities
        .get_mut("entry")
        .unwrap()
        .fields
        .get_mut("drink")
        .unwrap()
        .field_type = FieldType::Number;
    conflict_ir
        .schema
        .entities
        .get_mut("entry")
        .unwrap()
        .fields
        .get_mut("drink")
        .unwrap()
        .index_slot = None;

    let report = validate_candidate(
        Some(&ir),
        &conflict_ir,
        Some(&storage),
        NOW_MS,
        TZ_OFFSET_SECS,
    );
    assert!(!report.is_valid());
    assert!(report
        .errors
        .iter()
        .any(|e| e.gate == 3 && e.code == "record_field_type_conflict"));

    // Assert zero leakage of raw record values or raw SQL text in ALL diagnostics
    for err in &report.errors {
        let serialized = serde_json::to_string(err).unwrap();
        assert!(!serialized.contains(secret_drink), "leaked secret_drink!");
        assert!(!serialized.contains(secret_note), "leaked secret_note!");
        assert!(!serialized.contains("SQLITE_"));
        assert!(!serialized.contains("payload_json"));
    }

    // 2. Time Machine rollback check: `validate_rollback` rejects incompatible target IR
    let rollback_fail = validate_rollback(&conflict_ir, &storage, NOW_MS, TZ_OFFSET_SECS);
    assert!(!rollback_fail.is_valid());
    assert!(rollback_fail
        .errors
        .iter()
        .any(|e| e.gate == 3 && e.code == "record_field_type_conflict"));
    for err in &rollback_fail.errors {
        let serialized = serde_json::to_string(err).unwrap();
        assert!(!serialized.contains(secret_drink));
        assert!(!serialized.contains(secret_note));
    }

    // Compatible rollback succeeds (e.g. target v1 didn't know about an extra field on record)
    let rollback_ok = validate_rollback(&ir, &storage, NOW_MS, TZ_OFFSET_SECS);
    assert!(rollback_ok.is_valid(), "{:?}", rollback_ok.errors);

    // Also verify DiagnosticError::sanitized actively redacts SQL fragments
    let redacted = DiagnosticError::sanitized(
        3,
        "test",
        "ERR",
        "expected",
        "SQLITE_ERROR: near \"SELECT * FROM records\": syntax error",
        "hint",
    );
    assert_eq!(redacted.actual, "[redacted_internal_detail]");
}

#[test]
fn gate4_rejects_nested_list_missing_empty_state_deep_tree_incomplete_form_and_empty_ux() {
    let base_ir = parse_seed(CAFFEINE_SEED);

    // 1. Nested List + blank empty_state title
    let mut nested_ir = base_ir.clone();
    if let ViewNodeKind::Page { children, .. } = &mut nested_ir.views.get_mut("home").unwrap().kind
    {
        let list_section = children
            .iter_mut()
            .find(|node| node.id == "sec_today_list")
            .expect("caffeine_tracker home must contain sec_today_list");
        if let ViewNodeKind::Section { children: sec, .. } = &mut list_section.kind {
            if let ViewNodeKind::List {
                item_template,
                empty_state,
                ..
            } = &mut sec[0].kind
            {
                if let ViewNodeKind::EmptyState { title, .. } = &mut empty_state.kind {
                    *title = "   ".to_string();
                }
                **item_template = ViewNode {
                    id: "inner_nested_list".to_string(),
                    column: None,
                    kind: ViewNodeKind::List {
                        data: "queries.today_entries".to_string(),
                        item_template: Box::new(ViewNode {
                            id: "inner_row".to_string(),
                            column: None,
                            kind: ViewNodeKind::RecordRow {
                                title: "{{item.drink}}".to_string(),
                                subtitle: None,
                                trailing: None,
                                badge: None,
                                tone: None,
                                progress: None,
                                on_tap: None,
                                card_layout: None,
                                variant: None,
                            },
                            cross_filter: None,
                            node_style: None,
                            tone_expr: None,
                        }),
                        empty_state: Box::new(ViewNode {
                            id: "inner_empty".to_string(),
                            column: None,
                            kind: ViewNodeKind::EmptyState {
                                icon: None,
                                title: "无记录".to_string(),
                                subtitle: None,
                                action: None,
                                action_label: None,
                                starter_prompts: None,
                            },
                            cross_filter: None,
                            node_style: None,
                            tone_expr: None,
                        }),
                        on_delete: None,
                        card_layout: None,
                        sortable: false,
                        sort_field: None,
                        sortable_filter_state_key: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                };
            }
        }
    }
    let r_nested = validate_candidate(Some(&base_ir), &nested_ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(!r_nested.is_valid());
    let codes: Vec<&str> = r_nested.errors.iter().map(|e| e.code.as_str()).collect();
    assert!(codes.contains(&"nested_list"));
    assert!(codes.contains(&"missing_list_empty_state"));

    // 2. Create Form missing a required field without default or non-null action expression (`mg`)
    let mut bad_form_ir = base_ir.clone();
    if let ViewNodeKind::Page { children, .. } =
        &mut bad_form_ir.views.get_mut("create_entry").unwrap().kind
    {
        if let ViewNodeKind::Form {
            mode,
            children: fields,
            ..
        } = &mut children[0].kind
        {
            assert_eq!(*mode, FormMode::Create);
            fields.retain(
                |f| !matches!(&f.kind, ViewNodeKind::FieldInput { field, .. } if field == "mg"),
            );
        }
    }
    let r_form = validate_candidate(Some(&base_ir), &bad_form_ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(!r_form.is_valid());
    assert!(r_form
        .errors
        .iter()
        .any(|e| e.gate == 4 && e.code == "create_form_missing_required_field"));

    // 3. UI tree depth > 12
    let mut deep_ir = base_ir.clone();
    let mut inner = ViewNode {
        id: "deep_leaf_text".to_string(),
        column: None,
        kind: ViewNodeKind::Text {
            content: "leaf".to_string(),
            style: None,
            tone: None,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    };
    for i in (0..13).rev() {
        inner = ViewNode {
            id: format!("deep_wrap_{i}"),
            column: None,
            kind: ViewNodeKind::VStack {
                spacing: None,
                alignment: None,
                children: vec![inner],
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        };
    }
    if let ViewNodeKind::Page { children, .. } = &mut deep_ir.views.get_mut("home").unwrap().kind {
        children.push(inner);
    }
    let r_deep = validate_candidate(Some(&base_ir), &deep_ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(!r_deep.is_valid());
    assert!(r_deep
        .errors
        .iter()
        .any(|e| e.gate == 4 && e.code == "ui_tree_too_deep"));

    // 4. Non-L3 stripping all data display & entry points
    let mut empty_ux_ir = base_ir.clone();
    empty_ux_ir.views.retain(|k, _| k == "home");
    if let ViewNodeKind::Page {
        toolbar, children, ..
    } = &mut empty_ux_ir.views.get_mut("home").unwrap().kind
    {
        toolbar.clear();
        children.clear();
        children.push(ViewNode {
            id: "only_text".to_string(),
            column: None,
            kind: ViewNodeKind::Text {
                content: "blank".to_string(),
                style: None,
                tone: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
    }
    let r_empty_ux = validate_candidate(Some(&base_ir), &empty_ux_ir, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(!r_empty_ux.is_valid());
    assert!(r_empty_ux
        .errors
        .iter()
        .any(|e| e.gate == 4 && e.code == "empty_island_ux"));
}

#[test]
fn gate3_empty_new_finance_island_with_edit_form_seeds_shadow_record_and_passes() {
    let finance_ir: IslandIr = serde_json::from_value(serde_json::json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "finance_cockpit",
            "name": "Finance Cockpit",
            "icon": "creditcard.fill",
            "accent": "emerald",
            "summary": "Track income and expenses"
        },
        "schema": {
            "entities": {
                "tx": {
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "amount": { "field_type": "number", "required": true, "min": 0.01 },
                        "flow_type": {
                            "field_type": "enum",
                            "required": true,
                            "enum_values": ["expense", "income"],
                            "default": "expense"
                        },
                        "occurred_at": { "field_type": "timestamp", "required": true }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "all_tx": {
                "entity": "tx",
                "order_by": { "expr": "item.occurred_at", "dir": "desc" },
                "limit": 20
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "Finance",
                "children": [
                    {
                        "id": "tx_list",
                        "type": "list",
                        "data": "queries.all_tx",
                        "item_template": {
                            "id": "tx_row",
                            "type": "record_row",
                            "title": "{{item.title}}",
                            "value": "{{item.amount}}",
                            "on_tap": {
                                "action": "open_edit",
                                "params": { "tx_id": "item._id" }
                            }
                        },
                        "empty_state": {
                            "id": "empty_tx",
                            "type": "empty_state",
                            "title": "No transactions",
                            "subtitle": "Add your first transaction"
                        }
                    }
                ]
            },
            "edit_tx": {
                "id": "edit_tx_page",
                "type": "page",
                "title": "Edit Transaction",
                "children": [
                    {
                        "id": "edit_form",
                        "type": "form",
                        "entity": "tx",
                        "mode": "edit",
                        "record_id": "{{params.tx_id}}",
                        "submit_action": "update_tx",
                        "children": [
                            { "id": "input_title", "type": "field_input", "field": "title", "label": "Title" },
                            { "id": "input_amount", "type": "field_input", "field": "amount", "label": "Amount" }
                        ]
                    }
                ]
            }
        },
        "actions": {
            "open_edit": {
                "steps": [
                    {
                        "op": "navigate",
                        "view_id": "edit_tx",
                        "presentation": "sheet",
                        "params": { "tx_id": "params.tx_id" }
                    }
                ]
            },
            "update_tx": {
                "steps": [
                    {
                        "op": "update_record",
                        "entity": "tx",
                        "record_id": "params.tx_id",
                        "data": {
                            "title": "form.title",
                            "amount": "form.amount"
                        }
                    },
                    { "op": "dismiss" }
                ]
            }
        }
    }))
    .expect("valid finance IR");

    let storage = holm_storage::HolmStorage::open_in_memory().expect("in-memory storage");
    let report = validate_candidate(None, &finance_ir, Some(&storage), NOW_MS, TZ_OFFSET_SECS);
    assert!(
        report.is_valid(),
        "empty new finance island with views.edit_tx.edit_form should pass Gate 3 without form_record_not_found; got: {:?}",
        report.errors
    );
    // Original storage must remain untouched (0 synthetic records persisted outside shadow clone).
    let stored = storage
        .list_records("finance_cockpit", "tx", None)
        .expect("list records");
    assert!(
        stored.is_empty(),
        "Gate 3 must never pollute caller storage"
    );
}

#[test]
fn gate3_edit_form_handles_coalesce_state_and_custom_param_keys() {
    for record_id_expr in [
        "{{params.book_id}}",
        "{{coalesce(params.book_id, '')}}",
        "{{state.editing_book_id}}",
        "{{coalesce(state.editing_book_id, '')}}",
    ] {
        let ir: IslandIr = serde_json::from_value(serde_json::json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "book_shelf_shadow",
                "name": "书架",
                "icon": "book.fill",
                "accent": "indigo"
            },
            "schema": {
                "entities": {
                    "book": {
                        "label": "书籍",
                        "fields": {
                            "title": { "field_type": "text", "required": true },
                            "status": { "field_type": "enum", "required": true, "enum_values": ["reading", "done"] },
                            "progress": { "field_type": "number", "required": true, "min": 0, "max": 100 }
                        }
                    }
                }
            },
            "state": {
                "editing_book_id": { "field_type": "text", "default": "" }
            },
            "queries": {},
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "书架",
                    "children": []
                },
                "book_edit": {
                    "id": "book_edit_page",
                    "type": "page",
                    "title": "编辑书籍",
                    "children": [
                        {
                            "id": "edit_form",
                            "type": "form",
                            "entity": "book",
                            "mode": "edit",
                            "record_id": record_id_expr,
                            "submit_action": "save_book",
                            "children": [
                                { "id": "in_title", "type": "field_input", "field": "title", "label": "书名" }
                            ]
                        }
                    ]
                }
            },
            "actions": {
                "open_edit": {
                    "steps": [
                        {
                            "op": "navigate",
                            "view_id": "book_edit",
                            "presentation": "sheet",
                            "params": { "book_id": "params.book_id" }
                        }
                    ]
                },
                "save_book": {
                    "steps": [
                        { "op": "dismiss" }
                    ]
                }
            }
        }))
        .expect("valid book IR");

        let storage = holm_storage::HolmStorage::open_in_memory().expect("in-memory storage");
        let report = validate_candidate(None, &ir, Some(&storage), NOW_MS, TZ_OFFSET_SECS);
        assert!(
            report.is_valid(),
            "record_id={record_id_expr} should pass Gate 3 without form_record_not_found; got: {:?}",
            report.errors
        );
    }
}

#[test]
fn gate2_rejects_unrepaired_action_bare_identifier_with_precise_scope_hints() {
    let ir: IslandIr = serde_json::from_value(serde_json::json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "bare_action_test",
            "name": "测试岛",
            "icon": "book.fill",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "book": {
                    "fields": {
                        "title": { "field_type": "text", "required": true, "default": "" },
                        "pages": { "field_type": "number", "required": true, "min": 1, "default": 1 }
                    }
                }
            }
        },
        "state": {
            "filter_mode": { "field_type": "text", "default": "all" }
        },
        "queries": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "主页",
                "children": [
                    {
                        "id": "create_form",
                        "type": "form",
                        "entity": "book",
                        "mode": "create",
                        "submit_action": "add_book",
                        "children": [
                            { "id": "in_title", "type": "field_input", "field": "title", "label": "书名" },
                            { "id": "in_pages", "type": "field_input", "field": "pages", "label": "页数" }
                        ]
                    }
                ]
            }
        },
        "actions": {
            "add_book": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "book",
                        "data": {
                            "title": "title",
                            "pages": "form.pages"
                        }
                    }
                ]
            }
        }
    }))
    .expect("valid IR");

    let storage = holm_storage::HolmStorage::open_in_memory().expect("in-memory storage");
    let report = validate_candidate(None, &ir, Some(&storage), NOW_MS, TZ_OFFSET_SECS);
    assert!(
        !report.is_valid(),
        "bare `title` in insert_record must fail Gate 2"
    );
    let diag = report
        .errors
        .iter()
        .find(|e| e.gate == 2 && e.code == "unbound_field_ref")
        .expect("expected Gate 2 unbound_field_ref diagnostic");
    assert!(
        diag.hint.contains("form.title") && diag.hint.contains("args.title"),
        "hint must guide exact scope prefixes, got: {}",
        diag.hint
    );
}

#[test]
fn gate3_dry_run_catches_failing_create_and_edit_forms_and_accepts_valid_forms() {
    // 1. Failing create form: validate rejects every valid sample because condition is always false.
    let bad_create: IslandIr = serde_json::from_value(serde_json::json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "bad_create_island",
            "name": "坏表单",
            "icon": "book.fill",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "item": {
                    "fields": {
                        "title": { "field_type": "text", "required": true, "default": "" },
                        "amount": { "field_type": "number", "required": true, "min": 1, "default": 1 },
                        "note": { "field_type": "text", "required": false, "default": "" }
                    }
                }
            }
        },
        "state": {},
        "queries": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "主页",
                "children": [
                    {
                        "id": "create_form",
                        "type": "form",
                        "entity": "item",
                        "mode": "create",
                        "submit_action": "save_item",
                        "children": [
                            { "id": "in_title", "type": "field_input", "field": "title", "label": "标题" },
                            { "id": "in_amount", "type": "field_input", "field": "amount", "label": "金额" },
                            { "id": "in_note", "type": "field_input", "field": "note", "label": "备注" }
                        ]
                    }
                ]
            }
        },
        "actions": {
            "save_item": {
                "steps": [
                    {
                        "op": "validate",
                        "condition": "form.amount < 0",
                        "field": "amount",
                        "message": "金额必须小于零"
                    },
                    {
                        "op": "insert_record",
                        "entity": "item",
                        "data": {
                            "title": "form.title",
                            "amount": "form.amount",
                            "note": "coalesce(form.note, '')"
                        }
                    }
                ]
            }
        }
    }))
    .expect("valid bad_create IR");

    let storage = holm_storage::HolmStorage::open_in_memory().expect("in-memory storage");
    let bad_report = validate_candidate(None, &bad_create, Some(&storage), NOW_MS, TZ_OFFSET_SECS);
    assert!(
        bad_report
            .errors
            .iter()
            .any(|e| e.gate == 3 && e.code == "shadow_form_create_dry_run_failed"),
        "expected shadow_form_create_dry_run_failed, got: {:?}",
        bad_report.errors
    );

    // 2. Failing edit form: update_record targets wrong param key so shadow record is never updated.
    let bad_edit: IslandIr = serde_json::from_value(serde_json::json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "bad_edit_island",
            "name": "坏编辑表单",
            "icon": "book.fill",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "item": {
                    "fields": {
                        "title": { "field_type": "text", "required": true, "default": "" }
                    }
                }
            }
        },
        "state": {},
        "queries": {},
        "views": {
            "home": { "id": "home_page", "type": "page", "title": "主页", "children": [] },
            "edit": {
                "id": "edit_page",
                "type": "page",
                "title": "编辑",
                "children": [
                    {
                        "id": "edit_form",
                        "type": "form",
                        "entity": "item",
                        "mode": "edit",
                        "record_id": "{{params.record_id}}",
                        "submit_action": "update_item",
                        "children": [
                            { "id": "in_title", "type": "field_input", "field": "title", "label": "标题" }
                        ]
                    }
                ]
            }
        },
        "actions": {
            "open_edit": {
                "steps": [
                    {
                        "op": "navigate",
                        "view_id": "edit",
                        "presentation": "sheet",
                        "params": { "record_id": "args.record_id" }
                    }
                ]
            },
            "update_item": {
                "steps": [
                    {
                        "op": "update_record",
                        "entity": "item",
                        "record_id": "params.wrong_key",
                        "data": { "title": "form.title" }
                    }
                ]
            }
        }
    }))
    .expect("valid bad_edit IR");

    let bad_edit_report =
        validate_candidate(None, &bad_edit, Some(&storage), NOW_MS, TZ_OFFSET_SECS);
    assert!(
        bad_edit_report.errors.iter().any(|e| {
            e.gate == 3
                && e.path == "views.edit.edit_form"
                && (e.code == "shadow_form_edit_dry_run_failed" || e.code == "record_not_found")
        }),
        "expected Gate 3 edit form dry-run failure on views.edit.edit_form, got: {:?}",
        bad_edit_report.errors
    );

    // 3. Valid create + edit forms (with optional field omitted and stringified number) pass Gate 3.
    let good: IslandIr = serde_json::from_value(serde_json::json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "good_forms_island",
            "name": "好表单",
            "icon": "book.fill",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "item": {
                    "fields": {
                        "title": { "field_type": "text", "required": true, "default": "" },
                        "amount": { "field_type": "number", "required": true, "min": 1, "default": 1 },
                        "note": { "field_type": "text", "required": false, "default": "" }
                    }
                }
            }
        },
        "state": {},
        "queries": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "主页",
                "children": [
                    {
                        "id": "create_form",
                        "type": "form",
                        "entity": "item",
                        "mode": "create",
                        "submit_action": "save_item",
                        "children": [
                            { "id": "in_title", "type": "field_input", "field": "title", "label": "标题" },
                            { "id": "in_amount", "type": "field_input", "field": "amount", "label": "金额" },
                            { "id": "in_note", "type": "field_input", "field": "note", "label": "备注" }
                        ]
                    }
                ]
            },
            "edit": {
                "id": "edit_page",
                "type": "page",
                "title": "编辑",
                "children": [
                    {
                        "id": "edit_form",
                        "type": "form",
                        "entity": "item",
                        "mode": "edit",
                        "record_id": "{{params.record_id}}",
                        "submit_action": "update_item",
                        "children": [
                            { "id": "ed_title", "type": "field_input", "field": "title", "label": "标题" }
                        ]
                    }
                ]
            }
        },
        "actions": {
            "open_edit": {
                "steps": [
                    {
                        "op": "navigate",
                        "view_id": "edit",
                        "presentation": "sheet",
                        "params": { "record_id": "args.record_id" }
                    }
                ]
            },
            "save_item": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "item",
                        "data": {
                            "title": "form.title",
                            "amount": "form.amount",
                            "note": "coalesce(form.note, '')"
                        }
                    }
                ]
            },
            "update_item": {
                "steps": [
                    {
                        "op": "update_record",
                        "entity": "item",
                        "record_id": "params.record_id",
                        "data": { "title": "form.title" }
                    }
                ]
            }
        }
    }))
    .expect("valid good IR");

    let good_report = validate_candidate(None, &good, Some(&storage), NOW_MS, TZ_OFFSET_SECS);
    assert!(
        good_report.is_valid(),
        "valid create/edit forms must pass Gates 1-4, got: {:?}",
        good_report.errors
    );
}

#[test]
fn gate3_static_args_skip_dynamic_calls_and_edit_form_receives_record_id_across_scopes() {
    let storage = holm_storage::HolmStorage::open_in_memory().expect("in-memory storage");

    // 1. Edit form referencing `args.record_id` and `form._id` both pass Gate 3 dry-run.
    for expr in ["args.record_id", "params.record_id", "form._id"] {
        let ir: IslandIr = serde_json::from_value(serde_json::json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "edit_scope_parity",
                "name": "编辑作用域",
                "icon": "pencil",
                "accent": "indigo"
            },
            "schema": {
                "entities": {
                    "note": {
                        "fields": {
                            "title": { "field_type": "text", "required": true, "default": "" },
                            "ts": { "field_type": "timestamp", "required": true, "default": 0 }
                        }
                    }
                }
            },
            "state": {},
            "queries": {},
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "主页",
                    "children": [
                        {
                            "id": "btn_dyn_add",
                            "type": "button",
                            "label": "快记",
                            "action": {
                                "action": "quick_note",
                                "params": {
                                    "title": "'动态标题'",
                                    "ts": "{{now()}}"
                                }
                            }
                        },
                        {
                            "id": "btn_expr_add",
                            "type": "button",
                            "label": "计算快记",
                            "action": {
                                "action": "quick_note",
                                "params": {
                                    "title": "'计算'",
                                    "ts": "{{10 + 5}}"
                                }
                            }
                        }
                    ]
                },
                "edit": {
                    "id": "edit_page",
                    "type": "page",
                    "title": "编辑",
                    "children": [
                        {
                            "id": "edit_form",
                            "type": "form",
                            "entity": "note",
                            "mode": "edit",
                            "record_id": "{{params.record_id}}",
                            "submit_action": "save_note",
                            "children": [
                                { "id": "in_title", "type": "field_input", "field": "title", "label": "标题" }
                            ]
                        }
                    ]
                }
            },
            "actions": {
                "open_edit": {
                    "steps": [
                        {
                            "op": "navigate",
                            "view_id": "edit",
                            "presentation": "sheet",
                            "params": { "record_id": "args.record_id" }
                        }
                    ]
                },
                "quick_note": {
                    "steps": [
                        {
                            "op": "insert_record",
                            "entity": "note",
                            "data": {
                                "title": "args.title",
                                "ts": "args.ts"
                            }
                        }
                    ]
                },
                "save_note": {
                    "steps": [
                        {
                            "op": "update_record",
                            "entity": "note",
                            "record_id": expr,
                            "data": {
                                "title": "form.title"
                            }
                        }
                    ]
                }
            }
        }))
        .expect("valid IR");

        let report = validate_candidate(None, &ir, Some(&storage), NOW_MS, TZ_OFFSET_SECS);
        assert!(
            report.is_valid(),
            "record_id={expr} and dynamic quick-add params should pass Gates 1-4, got: {:?}",
            report.errors
        );
    }

    // 2. Empty `record_id` in `update_record` reports real entity name instead of `""`.
    let empty_id_ir: IslandIr = serde_json::from_value(serde_json::json!({
        "ir_version": "0.5",
        "meta": { "island_id": "empty_id_test", "name": "空ID", "icon": "pencil", "accent": "blue" },
        "schema": { "entities": { "book": { "fields": { "title": { "field_type": "text", "required": true, "default": "" } } } } },
        "state": {},
        "queries": {},
        "views": { "home": { "id": "home", "type": "page", "title": "H", "children": [] } },
        "actions": {
            "bad_update": {
                "steps": [
                    {
                        "op": "update_record",
                        "entity": "book",
                        "record_id": "''",
                        "data": { "title": "'x'" }
                    }
                ]
            }
        }
    }))
    .unwrap();
    storage
        .create_island(
            "empty_id_test",
            "空ID",
            &serde_json::to_string(&empty_id_ir).unwrap(),
            "init",
            NOW_MS,
        )
        .unwrap();
    let err = holm_runtime::execute_action(
        &empty_id_ir,
        &storage,
        holm_runtime::ActionRequest {
            island_id: "empty_id_test",
            action_id: "bad_update",
            active_view_id: "home",
            args: std::collections::BTreeMap::new(),
            form_draft: std::collections::BTreeMap::new(),
            view_state: std::collections::BTreeMap::new(),
            route_params: std::collections::BTreeMap::new(),
            clock: holm_runtime::EvalClock::new(NOW_MS, TZ_OFFSET_SECS),
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect_err("empty record_id must fail");
    assert!(
        err.to_string().contains("book"),
        "expected error to include entity name 'book', got: {err}"
    );
}
