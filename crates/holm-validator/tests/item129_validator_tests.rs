//! Item 129 Slice A (A1 + A2 + A3 + A4) regression tests for `holm-validator`:
//! - A1: Gate 2 validates cross-island query expressions (no early-return bypass);
//!   `bogus_fn(spent_at) == today()` is rejected in BOTH local and cross-island queries;
//!   `date(spent_at) == today()` passes Gate 2 + Gate 3.
//! - A2: Gate 2 loads source island entity schemas from `storage` for `source_island_id`
//!   queries so pure read-only overview islands (empty `schema.entities`) pass Gate 2
//!   without local mirror tables; missing source island/entity gives clear hints;
//!   `storage = None` stays backward compatible while still catching unknown functions.
//! - A3: `unknown_query_column` hint explicitly lists the target query's output columns.
//! - A4: `FormMode::Edit` requires non-empty `record_id` (`edit_form_missing_record_id`).

use holm_ir::IslandIr;
use holm_storage::HolmStorage;
use holm_validator::validate_candidate;
use serde_json::json;

const NOW_MS: i64 = 1_798_194_600_000;
const TZ_PLUS_8: i32 = 8 * 3600;

fn seed_ledger_storage() -> HolmStorage {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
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
                        "category": { "field_type": "text", "required": false },
                        "spent_at": { "field_type": "timestamp", "required": true }
                    }
                }
            }
        },
        "queries": {
            "tx_list": { "entity": "transaction" }
        },
        "actions": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "极简日常记账",
                "children": [
                    {
                        "id": "tx_list_view",
                        "type": "list",
                        "data": "queries.tx_list",
                        "item_template": {
                            "id": "tx_row",
                            "type": "record_row",
                            "title": "{{title}}"
                        },
                        "empty_state": {
                            "id": "tx_empty",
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
        .expect("install daily_ledger seed");
    storage
}

fn cross_island_overview_ir(filter_expr: &str, source_island_id: &str, entity: &str) -> IslandIr {
    let val = json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "today_overview",
            "name": "今日总览",
            "icon": "sparkles",
            "accent": "indigo"
        },
        "schema": { "entities": {} },
        "queries": {
            "today_spend": {
                "source_island_id": source_island_id,
                "entity": entity,
                "filter": filter_expr,
                "aggregate": { "total": "sum(amount)", "n": "count()" }
            },
            "today_txs": {
                "source_island_id": source_island_id,
                "entity": entity,
                "filter": filter_expr,
                "order_by": { "expr": "spent_at", "direction": "desc" },
                "limit": 10
            }
        },
        "actions": {
            "jump_ledger": {
                "steps": [
                    {
                        "op": "navigate_island",
                        "target_island_id": "daily_ledger",
                        "view_id": "home"
                    }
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
                        "id": "spend_card",
                        "type": "metric_card",
                        "label": "今日支出",
                        "value": "¥{{queries.today_spend.total}}",
                        "subtitle": "{{queries.today_spend.n}} 笔"
                    },
                    {
                        "id": "tx_list",
                        "type": "list",
                        "data": "queries.today_txs",
                        "item_template": {
                            "id": "tx_row",
                            "type": "record_row",
                            "title": "{{title}}",
                            "subtitle": "{{category}} · {{spent_at}}",
                            "trailing": "¥{{amount}}"
                        },
                        "empty_state": {
                            "id": "tx_empty",
                            "type": "empty_state",
                            "title": "今日暂无记录"
                        }
                    },
                    {
                        "id": "btn_jump",
                        "type": "button",
                        "label": "前往记账",
                        "action": { "action": "jump_ledger" }
                    }
                ]
            }
        }
    });
    serde_json::from_value(val).expect("parse overview IR")
}

#[test]
fn a1_a2_pure_cross_island_overview_with_date_today_passes_gate2_and_gate3() {
    let storage = seed_ledger_storage();
    let ir = cross_island_overview_ir("date(spent_at) == today()", "daily_ledger", "transaction");
    assert!(
        ir.schema.entities.is_empty(),
        "must have zero local mirror tables"
    );

    let report = validate_candidate(None, &ir, Some(&storage), NOW_MS, TZ_PLUS_8);
    assert!(
        report.is_valid(),
        "pure cross-island overview with date(spent_at) == today() must pass Gate 2+3: {:?}",
        report.errors
    );
}

#[test]
fn a1_bogus_fn_is_blocked_in_both_local_and_cross_island_queries() {
    let storage = seed_ledger_storage();

    // 1. Cross-island query with storage = Some(&storage)
    let bad_cross = cross_island_overview_ir(
        "bogus_fn(spent_at) == today()",
        "daily_ledger",
        "transaction",
    );
    let report_with_st = validate_candidate(None, &bad_cross, Some(&storage), NOW_MS, TZ_PLUS_8);
    assert!(
        report_with_st
            .errors
            .iter()
            .any(|e| e.gate == 2 && e.code.contains("unknown_function")),
        "cross-island bogus_fn with storage must be blocked at Gate 2: {:?}",
        report_with_st.errors
    );

    // 2. Cross-island query with storage = None (backward-compatible mode still checks functions!)
    let report_no_st = validate_candidate(None, &bad_cross, None, NOW_MS, TZ_PLUS_8);
    assert!(
        report_no_st
            .errors
            .iter()
            .any(|e| e.gate == 2 && e.code.contains("unknown_function")),
        "cross-island bogus_fn without storage must still be blocked at Gate 2: {:?}",
        report_no_st.errors
    );

    // 3. Local query with bogus_fn
    let bad_local: IslandIr = serde_json::from_value(json!({
        "ir_version": "1.0",
        "meta": { "island_id": "local_test", "name": "本地测试", "icon": "sparkles", "accent": "blue" },
        "schema": {
            "entities": {
                "entry": {
                    "fields": {
                        "spent_at": { "field_type": "timestamp", "required": true }
                    }
                }
            }
        },
        "queries": {
            "today_entries": {
                "entity": "entry",
                "filter": "bogus_fn(spent_at) == today()"
            }
        },
        "actions": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "本地测试",
                "children": []
            }
        }
    }))
    .unwrap();
    let local_report = validate_candidate(None, &bad_local, None, NOW_MS, TZ_PLUS_8);
    assert!(
        local_report
            .errors
            .iter()
            .any(|e| e.gate == 2 && e.code.contains("unknown_function")),
        "local bogus_fn must be blocked at Gate 2: {:?}",
        local_report.errors
    );
}

#[test]
fn a2_cross_island_missing_source_or_entity_reports_clear_diagnostics_with_hints() {
    let storage = seed_ledger_storage();

    // Missing source island
    let missing_island =
        cross_island_overview_ir("is_today(spent_at)", "nonexistent_island", "transaction");
    let r1 = validate_candidate(None, &missing_island, Some(&storage), NOW_MS, TZ_PLUS_8);
    let e1 = r1
        .errors
        .iter()
        .find(|e| e.gate == 2 && e.code == "cross_island_unknown_source")
        .unwrap_or_else(|| panic!("expected cross_island_unknown_source, got {:?}", r1.errors));
    assert!(
        e1.hint.contains("daily_ledger"),
        "hint should list available island daily_ledger: {}",
        e1.hint
    );

    // Existing source island, missing entity
    let missing_entity =
        cross_island_overview_ir("is_today(spent_at)", "daily_ledger", "nonexistent_entity");
    let r2 = validate_candidate(None, &missing_entity, Some(&storage), NOW_MS, TZ_PLUS_8);
    let e2 = r2
        .errors
        .iter()
        .find(|e| e.gate == 2 && e.code == "cross_island_unknown_entity")
        .unwrap_or_else(|| panic!("expected cross_island_unknown_entity, got {:?}", r2.errors));
    assert!(
        e2.hint.contains("transaction"),
        "hint should list available entity transaction: {}",
        e2.hint
    );

    // Existing source island + entity, unknown field in filter
    let bad_field =
        cross_island_overview_ir("is_today(wrong_ts_field)", "daily_ledger", "transaction");
    let r3 = validate_candidate(None, &bad_field, Some(&storage), NOW_MS, TZ_PLUS_8);
    let e3 = r3
        .errors
        .iter()
        .find(|e| e.gate == 2 && e.code == "unknown_field_ref")
        .unwrap_or_else(|| panic!("expected unknown_field_ref, got {:?}", r3.errors));
    assert!(
        e3.hint.contains("spent_at"),
        "hint should list available fields including spent_at: {}",
        e3.hint
    );
}

#[test]
fn a2_cross_island_without_storage_stays_backward_compatible() {
    // Aggregate-only cross-island query validated without storage should not emit false unbound_field_ref.
    let ir: IslandIr = serde_json::from_value(json!({
        "ir_version": "1.0",
        "meta": { "island_id": "compat_dash", "name": "总览", "icon": "sparkles", "accent": "blue" },
        "schema": { "entities": {} },
        "queries": {
            "today_spend": {
                "source_island_id": "daily_ledger",
                "entity": "transaction",
                "filter": "date(spent_at) == today()",
                "aggregate": { "total": "sum(amount)" }
            }
        },
        "actions": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "总览",
                "children": [
                    {
                        "id": "m1",
                        "type": "metric_card",
                        "label": "今日支出",
                        "value": "¥{{queries.today_spend.total}}"
                    }
                ]
            }
        }
    }))
    .unwrap();

    let report = validate_candidate(None, &ir, None, NOW_MS, TZ_PLUS_8);
    assert!(
        report.is_valid(),
        "storage=None cross-island query with valid expr must stay backward compatible: {:?}",
        report.errors
    );
}

#[test]
fn a3_unknown_query_column_hint_lists_available_columns() {
    let ir: IslandIr = serde_json::from_value(json!({
        "ir_version": "1.0",
        "meta": { "island_id": "col_hint_test", "name": "测试", "icon": "sparkles", "accent": "blue" },
        "schema": {
            "entities": {
                "tx": {
                    "fields": {
                        "amount": { "field_type": "number", "required": true }
                    }
                }
            }
        },
        "queries": {
            "spend_stats": {
                "entity": "tx",
                "aggregate": { "total_amt": "sum(amount)", "n": "count()" }
            }
        },
        "actions": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "测试",
                "children": [
                    {
                        "id": "card_bad",
                        "type": "metric_card",
                        "label": "总额",
                        "value": "{{queries.spend_stats.value}}"
                    }
                ]
            }
        }
    }))
    .unwrap();

    let report = validate_candidate(None, &ir, None, NOW_MS, TZ_PLUS_8);
    let err = report
        .errors
        .iter()
        .find(|e| e.code == "unknown_query_column")
        .unwrap_or_else(|| panic!("expected unknown_query_column, got {:?}", report.errors));
    assert!(
        err.hint.contains("total_amt") && err.hint.contains("n"),
        "unknown_query_column hint must list actual columns (total_amt, n): {}",
        err.hint
    );
}

#[test]
fn a4_edit_form_missing_record_id_fails_gate2_with_clear_hint() {
    let ir: IslandIr = serde_json::from_value(json!({
        "ir_version": "1.0",
        "meta": { "island_id": "edit_check", "name": "编辑校验", "icon": "sparkles", "accent": "blue" },
        "schema": {
            "entities": {
                "wish": {
                    "fields": {
                        "title": { "field_type": "text", "required": true }
                    }
                }
            }
        },
        "queries": {},
        "actions": {
            "update_wish": {
                "steps": [
                    {
                        "op": "update_record",
                        "entity": "wish",
                        "record_id": "form._id",
                        "data": { "title": "form.title" }
                    }
                ]
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "首页",
                "children": []
            },
            "edit_wish": {
                "id": "edit_wish_form",
                "type": "form",
                "entity": "wish",
                "mode": "edit",
                "submit_action": "update_wish",
                "children": [
                    { "id": "f_title", "type": "field_input", "field": "title", "label": "标题" }
                ]
            }
        }
    }))
    .unwrap();

    let report = validate_candidate(None, &ir, None, NOW_MS, TZ_PLUS_8);
    let err = report
        .errors
        .iter()
        .find(|e| e.gate == 2 && e.code == "edit_form_missing_record_id")
        .unwrap_or_else(|| {
            panic!(
                "expected edit_form_missing_record_id at Gate 2, got {:?}",
                report.errors
            )
        });
    assert!(
        err.hint.contains("{{params.record_id}}"),
        "hint should suggest {{{{params.record_id}}}}: {}",
        err.hint
    );
}

fn load_r4_legacy_travel_ir() -> IslandIr {
    let raw = include_str!("../../holm-runtime/tests/fixtures/r4_qa5_travel_wishlist.json");
    serde_json::from_str(raw).expect("parse r4_qa5_travel_wishlist fixture")
}

#[test]
fn r2_legacy_edit_form_grandfathering_rollback_and_strict_new_island_contract() {
    use holm_ir::{FormMode, ViewNode, ViewNodeKind};
    use holm_validator::{validate_rollback, validate_synced_revision};

    let storage = HolmStorage::open_in_memory().expect("open memory");
    let legacy_ir = load_r4_legacy_travel_ir();
    let legacy_json = serde_json::to_string(&legacy_ir).unwrap();
    storage
        .install_deterministic_seed(
            &legacy_ir.meta.island_id,
            &legacy_ir.meta.name,
            &legacy_json,
            "pre-item129-seed",
            NOW_MS - 10_000,
        )
        .expect("seed pre-item129 legacy island");

    // 1. Fresh island creation (`base_ir == None`) still strictly rejects missing edit record_id.
    let fresh_report = validate_candidate(None, &legacy_ir, Some(&storage), NOW_MS, TZ_PLUS_8);
    assert!(
        fresh_report
            .errors
            .iter()
            .any(|e| e.gate == 2 && e.code == "edit_form_missing_record_id"),
        "fresh candidate without base must still fail edit_form_missing_record_id: {:?}",
        fresh_report.errors
    );

    // 2. Existing legacy island renamed / tweaked on unrelated view is grandfathered (`base_ir == Some`).
    let mut renamed = legacy_ir.clone();
    renamed.meta.name = "我的旅行心愿单".to_string();
    let rename_report = validate_candidate(
        Some(&legacy_ir),
        &renamed,
        Some(&storage),
        NOW_MS,
        TZ_PLUS_8,
    );
    assert!(
        rename_report.is_valid(),
        "unrelated rename on pre-Item129 legacy island must pass Gate 2 grandfathering: {:?}",
        rename_report.errors
    );

    // 3. Adding a NEW second edit form missing `record_id` on top of a legacy island is STILL blocked.
    let mut with_second_edit = legacy_ir.clone();
    with_second_edit.views.insert(
        "edit_wish_second".to_string(),
        ViewNode {
            id: "edit_wish_second_form".to_string(),
            column: None,
            node_style: None,
            tone_expr: None,
            cross_filter: None,
            kind: ViewNodeKind::Form {
                entity: "wish".to_string(),
                mode: FormMode::Edit,
                record_id: None,
                submit_action: "update_wish".to_string(),
                submit_label: Some("保存".to_string()),
                children: vec![ViewNode {
                    id: "second_dest_input".to_string(),
                    column: None,
                    node_style: None,
                    tone_expr: None,
                    cross_filter: None,
                    kind: ViewNodeKind::FieldInput {
                        field: "destination".to_string(),
                        label: "目的地".to_string(),
                        placeholder: None,
                        input_style: holm_ir::FieldInputStyle::Auto,
                        role: holm_ir::FieldInputRole::Default,
                    },
                }],
                presentation: holm_ir::FormPresentation::Compact,
                collapsible: false,
                trigger_label: None,
                ai_assist_label: None,
                sample_prompts: None,
            },
        },
    );
    let second_report = validate_candidate(
        Some(&legacy_ir),
        &with_second_edit,
        Some(&storage),
        NOW_MS,
        TZ_PLUS_8,
    );
    assert!(
        second_report.errors.iter().any(|e| {
            e.gate == 2
                && e.code == "edit_form_missing_record_id"
                && e.path == "views.edit_wish_second.edit_wish_second_form.record_id"
        }),
        "new edit form missing record_id on legacy island must still be blocked: {:?}",
        second_report.errors
    );

    // 4. Removing `record_id` from an edit form that previously had a valid `record_id` is blocked.
    let mut valid_base = legacy_ir.clone();
    if let Some(ViewNode {
        kind: ViewNodeKind::Form { record_id, .. },
        ..
    }) = valid_base.views.get_mut("edit_wish")
    {
        *record_id = Some("{{params.record_id}}".to_string());
    }
    let regress_report = validate_candidate(
        Some(&valid_base),
        &legacy_ir,
        Some(&storage),
        NOW_MS,
        TZ_PLUS_8,
    );
    assert!(
        regress_report
            .errors
            .iter()
            .any(|e| e.gate == 2 && e.code == "edit_form_missing_record_id"),
        "removing record_id from a previously valid edit form must be blocked: {:?}",
        regress_report.errors
    );

    // 5. `validate_rollback` and `validate_synced_revision` tolerate pre-Item129 legacy revisions.
    let rollback_report = validate_rollback(&legacy_ir, &storage, NOW_MS, TZ_PLUS_8);
    assert!(
        rollback_report.is_valid(),
        "validate_rollback must accept pre-Item129 legacy revision: {:?}",
        rollback_report.errors
    );
    let sync_report = validate_synced_revision(None, &legacy_ir, Some(&storage), NOW_MS, TZ_PLUS_8);
    assert!(
        sync_report.is_valid(),
        "validate_synced_revision must accept pre-Item129 legacy root revision: {:?}",
        sync_report.errors
    );
}
