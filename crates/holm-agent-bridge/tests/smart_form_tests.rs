use std::collections::BTreeMap;

use holm_agent_bridge::{
    build_smart_form_prompt_context, extract_smart_form_offline,
    validate_and_merge_smart_form_fill, SmartFormFieldSource, SmartFormMode,
};
use holm_ir::{EntitySpec, FieldSpec, FieldType};
use serde_json::json;

fn caffeine_entity() -> EntitySpec {
    let mut fields = BTreeMap::new();
    fields.insert(
        "drink".to_string(),
        FieldSpec {
            field_type: FieldType::Text,
            required: true,
            default: None,
            enum_values: None,
            min: None,
            max: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    fields.insert(
        "caffeine_mg".to_string(),
        FieldSpec {
            field_type: FieldType::Number,
            required: true,
            default: None,
            enum_values: None,
            min: Some(0.0),
            max: Some(1000.0),
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    fields.insert(
        "size".to_string(),
        FieldSpec {
            field_type: FieldType::Enum,
            required: false,
            default: None,
            enum_values: Some(vec![
                "tall".to_string(),
                "grande".to_string(),
                "venti".to_string(),
            ]),
            min: None,
            max: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    EntitySpec {
        label: Some("Intake".to_string()),
        fields,
    }
}

#[test]
fn smart_form_protects_manual_values_and_clamps_numbers_and_adjustments() {
    let entity = caffeine_entity();
    let mut current = BTreeMap::new();
    current.insert("drink".to_string(), json!("手填美式"));

    let ctx = build_smart_form_prompt_context(
        "intake",
        &entity,
        SmartFormMode::CompleteEmpty,
        "补全空项",
        &current,
        &[],
        1_700_000_000_000,
        28_800,
    );
    assert!(ctx.contains("intake"));

    let model_json = json!({
        "fields": {
            "drink": "尝试覆盖",
            "caffeine_mg": "1500mg",
            "size": "grande",
            "bad_field": "drop me"
        },
        "estimated": ["caffeine_mg"],
        "notes": { "caffeine_mg": "按大杯估算" },
        "quick_adjustments": [
            { "field": "caffeine_mg", "label": "超大杯", "value": 9999 },
            { "field": "size", "label": "无效杯型", "value": "mega" }
        ]
    })
    .to_string();

    let res = validate_and_merge_smart_form_fill(&entity, &current, &model_json);
    assert_eq!(res.fields.get("drink"), Some(&json!("手填美式")));
    assert_eq!(
        res.sources.get("drink"),
        Some(&SmartFormFieldSource::Manual)
    );
    assert_eq!(res.fields.get("caffeine_mg"), Some(&json!(1000.0)));
    assert_eq!(
        res.sources.get("caffeine_mg"),
        Some(&SmartFormFieldSource::Estimated)
    );
    assert_eq!(res.fields.get("size"), Some(&json!("grande")));
    assert_eq!(
        res.sources.get("size"),
        Some(&SmartFormFieldSource::Extracted)
    );
    assert_eq!(res.quick_adjustments.len(), 1);
    assert_eq!(res.quick_adjustments[0].value, json!(1000.0));
    assert!(res.quick_adjustments[0].label.contains("1000"));
    assert!(!res.diagnostics.is_empty());

    // Duplicate field-name labels must be enriched with distinct canonical values.
    let dup_json = json!({
        "fields": { "caffeine_mg": 130 },
        "estimated": ["caffeine_mg"],
        "notes": {},
        "quick_adjustments": [
            { "field": "caffeine_mg", "label": "caffeine_mg", "value": 95 },
            { "field": "caffeine_mg", "label": "caffeine_mg", "value": 195 }
        ]
    })
    .to_string();
    let dup_res = validate_and_merge_smart_form_fill(&entity, &current, &dup_json);
    assert_eq!(dup_res.quick_adjustments.len(), 2);
    assert_eq!(dup_res.quick_adjustments[0].label, "95 mg");
    assert_eq!(dup_res.quick_adjustments[1].label, "195 mg");

    let offline = extract_smart_form_offline(
        "intake",
        &entity,
        &current,
        "120mg",
        1_700_000_000_000,
        28_800,
    );
    assert!(offline.is_offline_fallback);
    assert_eq!(offline.fields.get("drink"), Some(&json!("手填美式")));
}
