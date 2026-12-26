use std::collections::BTreeMap;

use holm_agent_bridge::normalize::{
    auto_repair_candidate_ir, normalize_output, normalize_value, NormalizeContext,
};
use holm_agent_bridge::{ShapeMode, ShapeRequest, ShapeStep, ShaperSessionStore};
use holm_ir::{
    count_diff_summary, format_one_line_summary, ActionBinding, ActionDef, ActionStep, ChangeScope,
    ChangeSummaryItem, FieldSpec, FieldType, FormMode, HolmValue, IslandIr, IslandMeta,
    NodeDiffKind, PresentationMode, QuerySpec, SchemaSpec, ViewNode, ViewNodeKind, IR_VERSION_V0_5,
};
use holm_storage::HolmStorage;
use holm_validator::validate_candidate;
use serde_json::{json, Value};

fn minimal_ir(declare_record_id_field: bool) -> IslandIr {
    let mut fields = BTreeMap::new();
    fields.insert(
        "title".to_string(),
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
    fields.insert(
        "amount".to_string(),
        FieldSpec {
            field_type: FieldType::Number,
            required: false,
            default: Some(HolmValue::Float(0.0)),
            min: None,
            max: None,
            enum_values: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    if declare_record_id_field {
        fields.insert(
            "record_id".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: false,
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
    }

    let mut entities = BTreeMap::new();
    entities.insert(
        "entry".to_string(),
        holm_ir::EntitySpec {
            label: Some("Entry".to_string()),
            fields,
        },
    );

    let mut queries = BTreeMap::new();
    queries.insert(
        "all_entries".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "entry".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::new(),
            compute: BTreeMap::new(),
            order_by: None,
            limit: None,
        },
    );

    let mut actions = BTreeMap::new();
    actions.insert(
        "save_entry".to_string(),
        ActionDef {
            confirm: None,
            steps: vec![
                ActionStep::Validate {
                    condition: "form.amount > 0".to_string(),
                    field_id: Some("amount".to_string()),
                    message: "Amount must be positive".to_string(),
                },
                ActionStep::UpdateRecord {
                    entity: "entry".to_string(),
                    record_id: "item.record_id".to_string(),
                    data: BTreeMap::new(),
                },
                ActionStep::DeleteRecord {
                    entity: "entry".to_string(),
                    record_id: "item.record_id".to_string(),
                },
            ],
        },
    );

    let mut views = BTreeMap::new();
    views.insert(
        "home".to_string(),
        ViewNode {
            id: "home_root".to_string(),
            column: None,
            kind: ViewNodeKind::Page {
                title: "Home".to_string(),
                subtitle: None,
                desktop_layout: None,
                toolbar: vec![],
                children: vec![
                    ViewNode {
                        id: "entries_list".to_string(),
                        column: None,
                        kind: ViewNodeKind::List {
                            data: "queries.all_entries".to_string(),
                            on_delete: None,
                            item_template: Box::new(ViewNode {
                                id: "entry_row".to_string(),
                                column: None,
                                kind: ViewNodeKind::RecordRow {
                                    title: "{{item.title}} ({{item.record_id}})".to_string(),
                                    subtitle: Some("{{item.record_id_ext}}".to_string()),
                                    trailing: None,
                                    badge: None,
                                    tone: None,
                                    progress: None,
                                    on_tap: Some(ActionBinding {
                                        action: "save_entry".to_string(),
                                        params: BTreeMap::from([(
                                            "record_id".to_string(),
                                            "item.record_id".to_string(),
                                        )]),
                                    }),
                                    card_layout: None,
                                    variant: None,
                                },
                                cross_filter: None,
                                node_style: None,
                                tone_expr: None,
                            }),
                            empty_state: Box::new(ViewNode {
                                id: "entries_empty".to_string(),
                                column: None,
                                kind: ViewNodeKind::EmptyState {
                                    icon: None,
                                    title: "Empty".to_string(),
                                    subtitle: None,
                                    action: None,
                                    action_label: None,
                                    starter_prompts: None,
                                },
                                cross_filter: None,
                                node_style: None,
                                tone_expr: None,
                            }),
                            card_layout: None,
                            sortable: false,
                            sort_field: None,
                            sortable_filter_state_key: None,
                        },
                        cross_filter: None,
                        node_style: None,
                        tone_expr: None,
                    },
                    ViewNode {
                        id: "entry_form".to_string(),
                        column: None,
                        kind: ViewNodeKind::Form {
                            entity: "entry".to_string(),
                            mode: FormMode::Edit,
                            record_id: Some("item.record_id".to_string()),
                            submit_action: "save_entry".to_string(),
                            submit_label: None,
                            children: vec![ViewNode {
                                id: "input_amount".to_string(),
                                column: None,
                                kind: ViewNodeKind::FieldInput {
                                    field: "amount".to_string(),
                                    label: "Amount".to_string(),
                                    placeholder: None,
                                    input_style: holm_ir::FieldInputStyle::Auto,
                                    role: holm_ir::FieldInputRole::Default,
                                },
                                cross_filter: None,
                                node_style: None,
                                tone_expr: None,
                            }],
                            presentation: holm_ir::FormPresentation::Compact,
                            collapsible: false,
                            trigger_label: None,
                            ai_assist_label: None,
                            sample_prompts: None,
                        },
                        cross_filter: None,
                        node_style: None,
                        tone_expr: None,
                    },
                ],
                archetype: None,
                layout_explicit: false,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
    );

    IslandIr {
        ir_version: IR_VERSION_V0_5.to_string(),
        meta: IslandMeta {
            island_id: "test_island".to_string(),
            name: "Test".to_string(),
            description: None,
            icon: "star.fill".to_string(),
            accent: "blue".to_string(),
            capabilities: vec![],
            cover_attachment_id: None,
        },
        schema: SchemaSpec { entities },
        state: BTreeMap::new(),
        queries,
        actions,
        views,
        integrations: None,
        theme: None,
        reminders: Vec::new(),
    }
}

#[test]
fn lenient_extract_prefers_object_with_kind_over_earlier_prose_braces() {
    let raw = r#"
Let me explain the schema format like {foo: bar} or {id} first.
Now here is the actual patch:
{"kind": "patch", "summary": "Update title", "ops": []}
Hope that helps!
"#;
    let out = normalize_output(raw, &NormalizeContext::default()).expect("should extract patch");
    assert_eq!(out.value["kind"], "patch");
    assert_eq!(out.value["summary"], "Update title");
}

#[test]
fn tone_aliases_fold_without_touching_meta_accent() {
    let raw = json!({
        "meta": {"island_id": "demo", "name": "Demo", "icon": "star.fill", "accent": "indigo"},
        "cards": [
            {"id": "c1", "type": "metric_card", "tone": "good"},
            {"id": "c2", "type": "metric_card", "tone": "err"},
            {"id": "c3", "type": "metric_card", "tone": "critical"},
            {"id": "c4", "type": "metric_card", "tone": "caution"},
            {"id": "c5", "type": "metric_card", "tone": "primary"},
            {"id": "c6", "type": "metric_card", "tone": "muted"},
            {"id": "c7", "type": "metric_card", "tone": "default"},
        ]
    });
    let out = normalize_value(raw, &NormalizeContext::default()).value;
    assert_eq!(out["meta"]["accent"], "indigo");
    assert_eq!(out["cards"][0]["tone"], "positive");
    assert_eq!(out["cards"][1]["tone"], "danger");
    assert_eq!(out["cards"][2]["tone"], "danger");
    assert_eq!(out["cards"][3]["tone"], "warning");
    assert_eq!(out["cards"][4]["tone"], "accent");
    assert_eq!(out["cards"][5]["tone"], "neutral");
    assert_eq!(out["cards"][6]["tone"], "neutral");
}

#[test]
fn patch_op_key_aliases_fold_to_exact_ir_fields() {
    let raw = json!({
        "kind": "patch",
        "summary": "Alias test",
        "ops": [
            {
                "op": "ui.update_node",
                "view_id": "home",
                "node_id": "m1",
                "patch": {"label": "Updated"}
            },
            {
                "op": "action.upsert",
                "action_id": "a1",
                "action": {"confirm": null, "steps": []}
            },
            {
                "op": "query.upsert",
                "query_id": "q1",
                "query": {"entity": "entry"}
            },
            {
                "op": "state.upsert",
                "key": "tab",
                "value": {"field_type": "text", "default": "all"}
            },
            {
                "op": "schema.add_field",
                "entity": "entry",
                "field_name": "note",
                "value": {"field_type": "text", "required": false}
            },
            {
                "op": "schema.deprecate_field",
                "entity": "entry",
                "name": "old_note",
                "deprecated_at": 1700000000000i64
            }
        ]
    });

    let norm = normalize_value(raw, &NormalizeContext::default());
    let ops = norm.value["ops"].as_array().unwrap();
    assert_eq!(ops[0]["props_patch"]["label"], "Updated");
    assert!(ops[0].get("patch").is_none());

    // P0-5: action.upsert must fold to `def`, never `spec`.
    assert!(ops[1].get("def").is_some());
    assert!(ops[1].get("spec").is_none());
    assert!(ops[1].get("action").is_none());

    assert!(ops[2].get("spec").is_some());
    assert!(ops[2].get("query").is_none());

    assert!(ops[3].get("spec").is_some());
    assert!(ops[3].get("value").is_none());

    assert_eq!(ops[4]["field"], "note");
    assert!(ops[4].get("spec").is_some());

    assert_eq!(ops[5]["field"], "old_note");
}

#[test]
fn string_wrapped_record_id_unwraps_only_single_key_objects() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {"island_id": "x", "name": "X", "icon": "star.fill", "accent": "blue"},
        "schema": {"entities": {}},
        "actions": {
            "a1": {
                "confirm": null,
                "steps": [
                    {"op": "delete_record", "entity": "entry", "record_id": {"value": "item._id"}},
                    {"op": "update_record", "entity": "entry", "record_id": {"expr": "params.id"}, "data": {}},
                    {"op": "delete_record", "entity": "entry", "record_id": {"value": "bad", "extra": "keep"}}
                ]
            }
        },
        "views": {
            "home": {
                "id": "root",
                "type": "page",
                "title": "Home",
                "children": [
                    {
                        "id": "f1",
                        "type": "form",
                        "entity": "entry",
                        "mode": "edit",
                        "record_id": {"expr": "params.record_id"},
                        "submit_action": "a1",
                        "children": []
                    },
                    {
                        "id": "b1",
                        "type": "button",
                        "label": "Go",
                        "action": {"action": "a1", "params": {"record_id": {"value": "item._id"}}}
                    }
                ]
            }
        }
    });

    let out = normalize_value(raw, &NormalizeContext::default()).value;
    let steps = out["actions"]["a1"]["steps"].as_array().unwrap();
    assert_eq!(steps[0]["record_id"], Value::String("item._id".to_string()));
    assert_eq!(
        steps[1]["record_id"],
        Value::String("params.id".to_string())
    );
    // Multi-key object must remain untouched for Gate 1.
    assert!(steps[2]["record_id"].is_object());
    assert_eq!(
        out["views"]["home"]["children"][0]["record_id"],
        Value::String("params.record_id".to_string())
    );
    assert_eq!(
        out["views"]["home"]["children"][1]["action"]["params"]["record_id"],
        Value::String("item._id".to_string())
    );
}

#[test]
fn expr_punctuation_folds_only_in_bare_expr_fields() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {"island_id": "x", "name": "X", "icon": "star.fill", "accent": "blue"},
        "schema": {"entities": {}},
        "queries": {
            "q1": {
                "entity": "entry",
                "filter": "{{ item.status == ‘done’ && func（a，b） }}"
            }
        },
        "actions": {
            "a1": {
                "confirm": null,
                "steps": [
                    {"op": "validate", "condition": "{{ form.name != “” }}", "message": "名称（必填），不能为空"}
                ]
            }
        },
        "views": {
            "home": {
                "id": "root",
                "type": "page",
                "title": "我的小岛（测试），示例",
                "children": [
                    {"id": "t1", "type": "text", "content": "{{item.title}}（中文）"}
                ]
            }
        }
    });

    let out = normalize_value(raw, &NormalizeContext::default()).value;
    assert_eq!(
        out["queries"]["q1"]["filter"],
        "item.status == 'done' && func(a,b)"
    );
    assert_eq!(
        out["actions"]["a1"]["steps"][0]["condition"],
        "form.name != \"\""
    );
    // Prose/template fields must retain Chinese punctuation and `{{...}}`.
    assert_eq!(
        out["actions"]["a1"]["steps"][0]["message"],
        "名称（必填），不能为空"
    );
    assert_eq!(out["views"]["home"]["title"], "我的小岛（测试），示例");
    assert_eq!(
        out["views"]["home"]["children"][0]["content"],
        "{{item.title}}（中文）"
    );
}

#[test]
fn l1_repairs_validate_field_id_and_item_record_id_safely() {
    let mut ir = minimal_ir(false);
    let repairs = auto_repair_candidate_ir(None, &mut ir);

    let codes: Vec<&str> = repairs.iter().map(|r| r.code.as_str()).collect();
    assert!(codes.contains(&"repair_validate_field_id_alias"));
    assert!(codes.contains(&"repair_item_record_id_alias"));

    let steps = &ir.actions["save_entry"].steps;
    match &steps[0] {
        ActionStep::Validate { field_id, .. } => {
            assert_eq!(field_id.as_deref(), Some("input_amount"));
        }
        _ => panic!("expected validate"),
    }
    match &steps[1] {
        ActionStep::UpdateRecord { record_id, .. } => assert_eq!(record_id, "item._id"),
        _ => panic!("expected update_record"),
    }
    match &steps[2] {
        ActionStep::DeleteRecord { record_id, .. } => assert_eq!(record_id, "item._id"),
        _ => panic!("expected delete_record"),
    }

    // List row templates and params rewritten while preserving `item.record_id_ext`.
    if let ViewNodeKind::Page { children, .. } = &ir.views["home"].kind {
        if let ViewNodeKind::List { item_template, .. } = &children[0].kind {
            if let ViewNodeKind::RecordRow {
                title,
                subtitle,
                on_tap,
                ..
            } = &item_template.kind
            {
                assert_eq!(title, "{{item.title}} ({{item._id}})");
                assert_eq!(subtitle.as_deref(), Some("{{item.record_id_ext}}"));
                assert_eq!(
                    on_tap.as_ref().unwrap().params.get("record_id"),
                    Some(&"item._id".to_string())
                );
            }
        }
        if let ViewNodeKind::Form { record_id, .. } = &children[1].kind {
            assert_eq!(record_id.as_deref(), Some("item._id"));
        }
    }

    // Idempotency: second run applies zero repairs.
    let second = auto_repair_candidate_ir(None, &mut ir);
    assert!(second.is_empty());

    // Counterexample 1: entity explicitly declaring `record_id` must NOT be rewritten.
    let mut with_real_field = minimal_ir(true);
    let r2 = auto_repair_candidate_ir(None, &mut with_real_field);
    assert!(!r2.iter().any(|r| r.code == "repair_item_record_id_alias"));

    // Counterexample 2: ambiguous duplicate `field_input` bindings must NOT be rewritten.
    let mut ambiguous = minimal_ir(false);
    if let ViewNodeKind::Page { children, .. } = &mut ambiguous.views.get_mut("home").unwrap().kind
    {
        if let ViewNodeKind::Form {
            children: inputs, ..
        } = &mut children[1].kind
        {
            inputs.push(ViewNode {
                id: "input_amount_2".to_string(),
                column: None,
                kind: ViewNodeKind::FieldInput {
                    field: "amount".to_string(),
                    label: "Amount 2".to_string(),
                    placeholder: None,
                    input_style: holm_ir::FieldInputStyle::Auto,
                    role: holm_ir::FieldInputRole::Default,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            });
        }
    }
    let r3 = auto_repair_candidate_ir(None, &mut ambiguous);
    assert!(!r3
        .iter()
        .any(|r| r.code == "repair_validate_field_id_alias"));
}

#[test]
fn shaper_detects_ab_cycle_escalates_to_l3_and_aborts_early() {
    let storage = HolmStorage::open_in_memory().unwrap();
    let store = ShaperSessionStore::new();
    let first = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "Create a tracker".to_string(),
            },
        )
        .unwrap();
    let session_id = match first {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        _ => panic!("expected NeedLlm"),
    };

    // Two distinct Gate 1 parse errors alternating A -> B -> A -> B.
    let err_a = r#"{"kind": "create_island"}"#;
    let err_b = r#"{"kind": "patch"}"#;

    let step1 = store
        .step_shape(&storage, &session_id, err_a, 1000, 0)
        .unwrap();
    assert!(matches!(step1, ShapeStep::NeedLlm { attempt: 2, .. }));

    let step2 = store
        .step_shape(&storage, &session_id, err_b, 1001, 0)
        .unwrap();
    assert!(matches!(step2, ShapeStep::NeedLlm { attempt: 3, .. }));

    let step3 = store
        .step_shape(&storage, &session_id, err_a, 1002, 0)
        .unwrap();
    assert!(matches!(step3, ShapeStep::NeedLlm { attempt: 4, .. }));

    // 4th attempt completes A->B->A->B cycle and must escalate to L3 minimal-change mode.
    let step4 = store
        .step_shape(&storage, &session_id, err_b, 1003, 0)
        .unwrap();
    match step4 {
        ShapeStep::NeedLlm {
            attempt: 5,
            user_prompt,
            ..
        } => {
            assert!(
                user_prompt.contains("最小改动模式（L3）"),
                "expected L3 escalation on AB cycle, got: {user_prompt}"
            );
            assert!(
                user_prompt.contains("llm_output_parse_error"),
                "expected canonical example for llm_output_parse_error"
            );
        }
        other => panic!("expected NeedLlm(L3) on first AB cycle, got: {other:?}"),
    }

    // 5th attempt repeating failure after L3 escalation must terminate early before attempt 6!
    let step5 = store
        .step_shape(&storage, &session_id, err_a, 1004, 0)
        .unwrap();
    match step5 {
        ShapeStep::Failed { message, .. } => {
            assert!(message.contains("AB 循环"));
        }
        other => panic!("expected early Failed after AB+L3, got: {other:?}"),
    }
}

#[test]
fn shaper_view_node_hint_includes_progress_bar_and_segmented_control() {
    let storage = HolmStorage::open_in_memory().unwrap();
    let store = ShaperSessionStore::new();
    let first = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "Create a tracker".to_string(),
            },
        )
        .unwrap();
    let session_id = match first {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        _ => panic!("expected NeedLlm"),
    };

    let bad_view = r#"{
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {"island_id": "demo", "name": "Demo", "icon": "star.fill", "accent": "blue"},
        "schema": {"entities": {}},
        "views": {"home": {"id": "root", "type": "unknown_widget"}}
    }"#;

    let step = store
        .step_shape(&storage, &session_id, bad_view, 1000, 0)
        .unwrap();
    match step {
        ShapeStep::NeedLlm { user_prompt, .. } => {
            assert!(user_prompt.contains("progress_bar"));
            assert!(user_prompt.contains("segmented_control"));
        }
        other => panic!("expected NeedLlm, got: {other:?}"),
    }
}

#[test]
fn ir_diff_format_one_line_summary_and_counts() {
    assert_eq!(format_one_line_summary(&[]), "无变更");

    let single = vec![ChangeSummaryItem {
        scope: ChangeScope::View,
        target_id: "c1".to_string(),
        kind: NodeDiffKind::Added,
        description: "  新增  指标卡片  ".to_string(),
    }];
    assert_eq!(format_one_line_summary(&single), "新增 指标卡片");

    let multi = vec![
        ChangeSummaryItem {
            scope: ChangeScope::View,
            target_id: "c1".to_string(),
            kind: NodeDiffKind::Added,
            description: "a".to_string(),
        },
        ChangeSummaryItem {
            scope: ChangeScope::View,
            target_id: "c2".to_string(),
            kind: NodeDiffKind::Added,
            description: "b".to_string(),
        },
        ChangeSummaryItem {
            scope: ChangeScope::View,
            target_id: "g1".to_string(),
            kind: NodeDiffKind::Modified,
            description: "c".to_string(),
        },
        ChangeSummaryItem {
            scope: ChangeScope::Schema,
            target_id: "entry.note".to_string(),
            kind: NodeDiffKind::Added,
            description: "d".to_string(),
        },
    ];
    let counts = count_diff_summary(&multi);
    assert_eq!(counts.added, 3);
    assert_eq!(counts.modified, 1);
    assert_eq!(counts.moved, 0);
    assert_eq!(counts.removed, 0);
    assert_eq!(counts.schema_changed, 1);

    let line = format_one_line_summary(&multi);
    assert!(line.contains("新增 2 个组件"));
    assert!(line.contains("修改 1 个组件"));
    assert!(line.contains("新增 1 项字段"));
    assert!(line.contains(" · "));
}

#[test]
fn gate3_shadow_arena_node_error_exposes_sanitized_sub_reason() {
    let storage = HolmStorage::open_in_memory().unwrap();
    let mut ir = minimal_ir(false);
    // Replace the valid island_id and add an edit form whose `record_id` expression triggers a
    // shadow-arena placeholder error.
    ir.meta.island_id = "shadow_test".to_string();
    storage
        .create_island(
            "shadow_test",
            "Shadow",
            &serde_json::to_string(&ir).unwrap(),
            "init",
            1000,
        )
        .unwrap();

    if let ViewNodeKind::Page { children, .. } = &mut ir.views.get_mut("home").unwrap().kind {
        // Keep the list row valid so Gate 2 passes and Gate 3 evaluates the broken edit form.
        if let ViewNodeKind::List { item_template, .. } = &mut children[0].kind {
            if let ViewNodeKind::RecordRow {
                title,
                subtitle,
                on_tap,
                ..
            } = &mut item_template.kind
            {
                *title = "{{item.title}}".to_string();
                *subtitle = None;
                *on_tap = None;
            }
        }
        children[1] = ViewNode {
            id: "broken_edit_form".to_string(),
            column: None,
            kind: ViewNodeKind::Form {
                entity: "entry".to_string(),
                mode: FormMode::Edit,
                record_id: Some("1 / 0".to_string()),
                submit_action: "save_entry".to_string(),
                submit_label: None,
                children: vec![],
                presentation: holm_ir::FormPresentation::Compact,
                collapsible: false,
                trigger_label: None,
                ai_assist_label: None,
                sample_prompts: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        };
    }
    // Keep action valid so Gate 2 passes and Gate 3 evaluates the shadow arena.
    ir.actions.get_mut("save_entry").unwrap().steps = vec![ActionStep::Navigate {
        view_id: "home".to_string(),
        presentation: PresentationMode::Push,
        params: BTreeMap::new(),
    }];

    let report = validate_candidate(None, &ir, Some(&storage), 2000, 0);
    let err = report
        .errors
        .iter()
        .find(|e| e.code == "shadow_arena_node_error")
        .unwrap_or_else(|| panic!("expected shadow_arena_node_error, got: {:?}", report.errors));
    assert_ne!(err.actual, "constraint_violation");
    assert_eq!(err.actual, "form_record_not_found");
    assert!(err.hint.contains("record_id"));
}

#[test]
fn subscription_list_on_delete_normalizes_all_row_id_aliases_to_item_id() {
    // Owner repro: views.home.subscription_list.on_delete.params.record_id = "record_id"
    let aliases = [
        "record_id",
        "id",
        "_id",
        "item.id",
        "item.record_id",
        "row.id",
        "row._id",
        "$item.id",
        "$item._id",
        "{{id}}",
        "{{item.id}}",
        "{{record_id}}",
        "{{item.record_id}}",
    ];

    for alias in aliases {
        let mut ir = minimal_ir(false);
        ir.actions.insert(
            "delete_subscription".to_string(),
            ActionDef {
                confirm: None,
                steps: vec![ActionStep::DeleteRecord {
                    entity: "entry".to_string(),
                    record_id: "{{params.record_id}}".to_string(),
                }],
            },
        );
        if let ViewNodeKind::Page { children, .. } = &mut ir.views.get_mut("home").unwrap().kind {
            children[0].id = "subscription_list".to_string();
            if let ViewNodeKind::List { on_delete, .. } = &mut children[0].kind {
                *on_delete = Some(ActionBinding {
                    action: "delete_subscription".to_string(),
                    params: BTreeMap::from([("record_id".to_string(), alias.to_string())]),
                });
            }
        }

        let repairs = auto_repair_candidate_ir(None, &mut ir);
        assert!(
            repairs
                .iter()
                .any(|r| r.code == "repair_item_record_id_alias"),
            "alias `{alias}` was not repaired"
        );
        if let ViewNodeKind::Page { children, .. } = &ir.views["home"].kind {
            if let ViewNodeKind::List { on_delete, .. } = &children[0].kind {
                assert_eq!(
                    on_delete.as_ref().unwrap().params.get("record_id"),
                    Some(&"item._id".to_string()),
                    "alias `{alias}` did not normalize to item._id"
                );
            }
        }
    }

    // Verify {$expr: ...} / {expr: ...} / {value: ...} wrappers unwrap cleanly at JSON level too.
    for wrapper in [
        json!({"$expr": "record_id"}),
        json!({"expr": "item.id"}),
        json!({"value": "row._id"}),
    ] {
        let raw = json!({
            "kind": "create_island",
            "ir_version": "0.5",
            "meta": {"island_id": "sub_mgr", "name": "Subs", "icon": "creditcard.fill", "accent": "blue"},
            "schema": {
                "entities": {
                    "subscription": {
                        "fields": {
                            "name": {"field_type": "text", "required": true}
                        }
                    }
                }
            },
            "queries": {"subs": {"entity": "subscription"}},
            "actions": {
                "delete_sub": {
                    "confirm": null,
                    "steps": [{"op": "delete_record", "entity": "subscription", "record_id": "{{params.record_id}}"}]
                }
            },
            "views": {
                "home": {
                    "id": "root",
                    "type": "page",
                    "title": "订阅管理",
                    "children": [
                        {
                            "id": "subscription_list",
                            "type": "list",
                            "data": "queries.subs",
                            "on_delete": {"action": "delete_sub", "params": {"record_id": wrapper}},
                            "item_template": {"id": "sub_row", "type": "record_row", "title": "{{item.name}}"},
                            "empty_state": {"id": "sub_empty", "type": "empty_state", "title": "暂无订阅"}
                        }
                    ]
                }
            }
        });
        let norm = normalize_value(raw, &NormalizeContext::default());
        let mut ir: IslandIr = serde_json::from_value(json!({
            "ir_version": norm.value["ir_version"],
            "meta": norm.value["meta"],
            "schema": norm.value["schema"],
            "state": {},
            "queries": norm.value["queries"],
            "actions": norm.value["actions"],
            "views": norm.value["views"],
        }))
        .expect("deserialize normalized IR");
        let _ = auto_repair_candidate_ir(None, &mut ir);
        if let ViewNodeKind::Page { children, .. } = &ir.views["home"].kind {
            if let ViewNodeKind::List { on_delete, .. } = &children[0].kind {
                assert_eq!(
                    on_delete.as_ref().unwrap().params.get("record_id"),
                    Some(&"item._id".to_string())
                );
            }
        }
        let report = validate_candidate(None, &ir, None, 1000, 0);
        assert!(
            !report.errors.iter().any(|e| e.code == "unknown_field_ref"),
            "unexpected unknown_field_ref after normalization: {:?}",
            report.errors
        );
    }

    // Verify Gate 2 directly suggests `item._id` when an un-normalized `on_delete.params.record_id = "record_id"` reaches Gate 2.
    let mut raw_ir = minimal_ir(false);
    raw_ir.actions.insert(
        "delete_subscription".to_string(),
        ActionDef {
            confirm: None,
            steps: vec![ActionStep::DeleteRecord {
                entity: "entry".to_string(),
                record_id: "{{params.record_id}}".to_string(),
            }],
        },
    );
    if let ViewNodeKind::Page { children, .. } = &mut raw_ir.views.get_mut("home").unwrap().kind {
        children[0].id = "subscription_list".to_string();
        if let ViewNodeKind::List { on_delete, .. } = &mut children[0].kind {
            *on_delete = Some(ActionBinding {
                action: "delete_subscription".to_string(),
                params: BTreeMap::from([("record_id".to_string(), "record_id".to_string())]),
            });
        }
    }
    let gate_report = validate_candidate(None, &raw_ir, None, 1000, 0);
    let err = gate_report
        .errors
        .iter()
        .find(|e| {
            e.code == "unknown_field_ref"
                && e.path == "views.home.subscription_list.on_delete.params.record_id"
        })
        .unwrap_or_else(|| {
            panic!(
                "expected Gate 2 unknown_field_ref on subscription_list.on_delete.params.record_id, got: {:?}",
                gate_report.errors
            )
        });
    assert!(
        err.hint.contains("item._id"),
        "expected hint to mention item._id, got: {}",
        err.hint
    );

    // Canonical `"{{item._id}}"` and `"item._id"` must remain untouched.
    for canonical in ["item._id", "{{item._id}}"] {
        let mut canon_ir = minimal_ir(false);
        canon_ir.actions.clear();
        canon_ir.actions.insert(
            "delete_subscription".to_string(),
            ActionDef {
                confirm: None,
                steps: vec![ActionStep::DeleteRecord {
                    entity: "entry".to_string(),
                    record_id: "{{params.record_id}}".to_string(),
                }],
            },
        );
        if let ViewNodeKind::Page { children, .. } =
            &mut canon_ir.views.get_mut("home").unwrap().kind
        {
            children.truncate(1);
            if let ViewNodeKind::List {
                item_template,
                on_delete,
                ..
            } = &mut children[0].kind
            {
                if let ViewNodeKind::RecordRow {
                    title,
                    subtitle,
                    on_tap,
                    ..
                } = &mut item_template.kind
                {
                    *title = "{{item.title}}".to_string();
                    *subtitle = None;
                    *on_tap = None;
                }
                *on_delete = Some(ActionBinding {
                    action: "delete_subscription".to_string(),
                    params: BTreeMap::from([("record_id".to_string(), canonical.to_string())]),
                });
            }
        }
        let canon_repairs = auto_repair_candidate_ir(None, &mut canon_ir);
        assert!(
            !canon_repairs
                .iter()
                .any(|r| r.code == "repair_item_record_id_alias"),
            "canonical `{canonical}` must not be rewritten"
        );
    }
}

#[test]
fn expr_operators_and_trivial_count_normalize_outside_string_literals() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {"island_id": "sub_ops", "name": "Ops", "icon": "star.fill", "accent": "blue"},
        "schema": {"entities": {"sub": {"fields": {"status": {"field_type": "text"}}}}},
        "queries": {
            "active_subs": {
                "entity": "sub",
                "filter": "status === 'active' and note !== 'foo and bar === 1' or flag == true",
                "aggregate": {"total": "count(*)", "ones": "count(1)", "ids": "count(_id)"}
            }
        },
        "views": {"home": {"id": "root", "type": "page", "title": "Ops", "children": []}}
    });

    let out = normalize_value(raw, &NormalizeContext::default()).value;
    assert_eq!(
        out["queries"]["active_subs"]["filter"],
        "status == 'active' && note != 'foo and bar === 1' || flag == true"
    );
    assert_eq!(
        out["queries"]["active_subs"]["aggregate"]["total"],
        "count()"
    );
    assert_eq!(
        out["queries"]["active_subs"]["aggregate"]["ones"],
        "count()"
    );
    assert_eq!(out["queries"]["active_subs"]["aggregate"]["ids"], "count()");
}

#[test]
fn gate2_unknown_field_ref_and_expr_diagnostics_are_actionable() {
    // 1. `unknown_field_ref` lists available fields in current scope.
    let mut ir = minimal_ir(false);
    ir.queries.get_mut("all_entries").unwrap().filter = Some("nonexistent_col == 1".to_string());
    let report = validate_candidate(None, &ir, None, 1000, 0);
    let field_err = report
        .errors
        .iter()
        .find(|e| e.code == "unknown_field_ref" && e.actual == "nonexistent_col")
        .expect("expected unknown_field_ref");
    assert!(
        field_err.hint.contains("title") && field_err.hint.contains("_id"),
        "expected available fields in hint, got: {}",
        field_err.hint
    );

    // 2. `expr_invalid_arity` gives exact `holm-expr` signature.
    let mut ir2 = minimal_ir(false);
    ir2.queries
        .get_mut("all_entries")
        .unwrap()
        .aggregate
        .insert("c".to_string(), "count(title)".to_string());
    let report2 = validate_candidate(None, &ir2, None, 1000, 0);
    let arity_err = report2
        .errors
        .iter()
        .find(|e| e.code == "expr_invalid_arity")
        .expect("expected expr_invalid_arity");
    assert!(
        arity_err.hint.contains("count()"),
        "expected real count() signature, got: {}",
        arity_err.hint
    );

    // 3. `expr_lex_error` reports offending token/character reason.
    let mut ir3 = minimal_ir(false);
    ir3.queries.get_mut("all_entries").unwrap().filter = Some("title = 'abc'".to_string());
    let report3 = validate_candidate(None, &ir3, None, 1000, 0);
    let lex_err = report3
        .errors
        .iter()
        .find(|e| e.code == "expr_lex_error")
        .expect("expected expr_lex_error");
    assert!(
        lex_err.hint.contains("==") && lex_err.hint.contains("`=`"),
        "expected specific lex error hint, got: {}",
        lex_err.hint
    );
}

#[test]
fn lenient_extract_never_replaces_broken_root_with_nested_child() {
    // Missing one closing `}` at EOF on a root create_island object must recover via Stage 2
    // bracket repair instead of extracting the nested `meta` object (which would drop `kind`).
    let broken_root = r#"{"kind":"create_island","ir_version":"0.5","meta":{"island_id":"sub_mgr","name":"Subs","icon":"creditcard.fill","accent":"blue"},"schema":{"entities":{"sub":{"fields":{"name":{"field_type":"text","required":true}}}}},"views":{"home":{"id":"root","type":"page","title":"Subs","children":[]}}"#;
    let out = normalize_output(broken_root, &NormalizeContext::default())
        .expect("stage 2 bracket repair should recover broken root");
    assert_eq!(out.value["kind"], "create_island");
    assert_eq!(out.value["meta"]["island_id"], "sub_mgr");
    assert!(out.value.get("views").is_some());
}

#[test]
fn bare_expr_single_equals_and_brace_wrappers_normalize() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {"island_id": "sub_eq", "name": "Eq", "icon": "star.fill", "accent": "blue"},
        "schema": {"entities": {"sub": {"fields": {"active": {"field_type": "bool"}}}}},
        "queries": {
            "q": {"entity": "sub", "filter": "active = true and note != 'a=b'"}
        },
        "actions": {
            "del": {
                "confirm": null,
                "steps": [
                    {"op": "validate", "condition": "{form.amount > 0}", "message": "err"},
                    {"op": "delete_record", "entity": "sub", "record_id": "{{params.record_id}}"}
                ]
            }
        },
        "views": {"home": {"id": "root", "type": "page", "title": "Eq", "children": []}}
    });
    let out = normalize_value(raw, &NormalizeContext::default()).value;
    assert_eq!(
        out["queries"]["q"]["filter"],
        "active == true && note != 'a=b'"
    );
    assert_eq!(
        out["actions"]["del"]["steps"][0]["condition"],
        "form.amount > 0"
    );
    assert_eq!(
        out["actions"]["del"]["steps"][1]["record_id"],
        "params.record_id"
    );
}
