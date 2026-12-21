use holm_agent_bridge::shaper::MAX_HEAL_PREV_OUTPUT_BYTES;
use holm_agent_bridge::{
    auto_repair_candidate_ir, build_create_user_prompt, normalize_output,
    pack_other_islands_catalog_block, NormalizeContext, OtherIslandCatalogEntry, ShapeMode,
    ShapeRequest, ShapeStep, ShaperSessionStore,
};
use holm_ir::ShapeOutput;
use holm_storage::HolmStorage;
use serde_json::json;

const NOW_MS: i64 = 1_766_000_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

#[test]
fn six_deterministic_normalize_rules_repair_complex_dashboard_quirks() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "commute_finance",
            "name": "通勤财务",
            "description": "测试全部 6 条归一规则",
            "icon": "tram",
            "accent": "blue",
            "capabilities": ["local_storage"]
        },
        "schema": {
            "entities": {
                "expense": {
                    "fields": {
                        "amount": { "field_type": "number", "required": true }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "total_exp": {
                "entity": "expense",
                "aggregate": { "value": "sum(amount)" }
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "通勤财务",
                "children": [
                    {
                        "id": "stack_main",
                        "type": "v_stack",
                        "spacing": "l",
                        "children": [
                            {
                                "id": "stack_inner",
                                "type": "h_stack",
                                "spacing": "s",
                                "children": [
                                    {
                                        "id": "card_neg",
                                        "type": "metric_card",
                                        "label": "本月支出",
                                        "value": "{{queries.total_exp.compute}}",
                                        "tone": "negative"
                                    },
                                    {
                                        "id": "card_pos",
                                        "type": "metric_card",
                                        "label": "结余",
                                        "value": "{{queries.total_exp.computed}}",
                                        "tone": "positive"
                                    }
                                ]
                            },
                            {
                                "id": "stack_mid",
                                "type": "v_stack",
                                "spacing": "m",
                                "children": [
                                    {
                                        "id": "card_warn",
                                        "type": "metric_card",
                                        "label": "预警",
                                        "value": "0",
                                        "tone": "warn"
                                    }
                                ]
                            },
                            {
                                "id": "create_form",
                                "type": "form",
                                "entity": "expense",
                                "mode": "create",
                                "submit_action": { "action": "add_expense", "params": { "src": "quick" } },
                                "children": [
                                    { "id": "f_amount", "type": "field_input", "field": "amount", "label": "金额" }
                                ]
                            }
                        ]
                    }
                ]
            }
        },
        "actions": {
            "add_expense": {
                "steps": [
                    { "validate": { "condition": "form.amount > 0", "message": "金额必须大于 0" } },
                    { "op": "insert_record", "entity": "expense", "data": { "amount": "form.amount" } }
                ]
            }
        }
    });

    let ctx = NormalizeContext { base_ir: None };
    let normalized = normalize_output(&raw.to_string(), &ctx).expect("normalize_output");
    let parsed: ShapeOutput = serde_json::from_value(normalized.value).expect("deserialize");
    let ShapeOutput::CreateIsland(mut ir) = parsed else {
        panic!("expected CreateIsland");
    };
    let _ = auto_repair_candidate_ir(None, &mut ir);
    assert_eq!(ir.meta.icon, "figure.walk");

    // Verify spacing, tone, submit_action, validate unwrap, and queries.<id>.compute -> .value.
    let serialized = serde_json::to_string(&ir).expect("serialize");
    assert!(serialized.contains("\"spacing\":16"));
    assert!(serialized.contains("\"spacing\":12"));
    assert!(serialized.contains("\"spacing\":8"));
    assert!(serialized.contains("\"tone\":\"danger\""));
    assert!(serialized.contains("\"tone\":\"positive\""));
    assert!(serialized.contains("\"tone\":\"warning\""));
    assert!(serialized.contains("\"submit_action\":\"add_expense\""));
    assert!(serialized.contains("\"op\":\"validate\""));
    assert!(serialized.contains("{{queries.total_exp.value}}"));
    assert!(!serialized.contains(".compute}}"));
    assert!(!serialized.contains(".computed}}"));
}

#[test]
fn l3_self_heal_prompt_enforces_create_island_and_24k_cap_and_in_month_hint() {
    assert_eq!(MAX_HEAL_PREV_OUTPUT_BYTES, 24_576);
    let create_prompt = build_create_user_prompt("做一个财务驾驶舱");
    assert!(create_prompt.contains("in_month(ts, month_offset)"));

    let storage = HolmStorage::open_in_memory().expect("storage");
    let sessions = ShaperSessionStore::new();
    let ShapeStep::NeedLlm { session_id, .. } = sessions
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "新建财务驾驶舱".to_string(),
            },
        )
        .expect("begin")
    else {
        panic!("expected NeedLlm");
    };

    let padding = "x".repeat(14_000);
    let bad_output = format!(r#"{{"kind":"create_island","meta":{{"note":"{padding}"}}}}"#);
    let ShapeStep::NeedLlm { user_prompt, .. } = sessions
        .step_shape(&storage, &session_id, &bad_output, NOW_MS, TZ_OFFSET_SECS)
        .expect("step_shape heal")
    else {
        panic!("expected NeedLlm heal round");
    };
    assert!(user_prompt.contains("只允许输出 `kind: \"create_island\"`"));
    assert!(user_prompt.contains("严禁输出 `kind: \"patch\"`"));
    assert!(user_prompt.contains("24576"));
}

#[test]
fn catalog_block_escapes_carriage_return_and_quotes() {
    let entries = vec![OtherIslandCatalogEntry {
        island_id: "notes".to_string(),
        name: "My \"Quoted\"\r\nIsland".to_string(),
        entities: vec![("item".to_string(), vec!["title".to_string()])],
    }];
    let (block, included) = pack_other_islands_catalog_block(&entries, false);
    assert_eq!(included, 1);
    assert!(!block.contains('\r'));
    assert!(!block.contains("\"Quoted\""));
}

#[test]
fn layout_spacing_supports_comfortable_and_cozy_aliases() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "spacing_test",
            "name": "Spacing",
            "icon": "list.bullet",
            "accent": "blue",
            "capabilities": ["local_storage"]
        },
        "schema": {
            "entities": {
                "item": {
                    "fields": {
                        "title": { "field_type": "text", "required": true }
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
                "title": "Spacing",
                "children": [
                    {
                        "id": "v1",
                        "type": "v_stack",
                        "spacing": "comfortable",
                        "children": [
                            { "id": "h1", "type": "h_stack", "spacing": "cozy", "children": [] }
                        ]
                    }
                ]
            }
        },
        "actions": {}
    });
    let normalized =
        normalize_output(&raw.to_string(), &NormalizeContext { base_ir: None }).expect("normalize");
    assert_eq!(
        normalized.value["views"]["home"]["children"][0]["spacing"],
        16
    );
    assert_eq!(
        normalized.value["views"]["home"]["children"][0]["children"][0]["spacing"],
        12
    );
}
