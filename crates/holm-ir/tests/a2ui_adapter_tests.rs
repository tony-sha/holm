use holm_ir::{
    lower_a2ui_to_island_ir, lower_a2ui_to_panel_spec, slugify_island_id, A2uiError,
    A2uiIslandOptions, ViewNodeKind, IR_VERSION_V1_0, MAX_A2UI_COMPONENTS, MAX_A2UI_DEPTH,
    MAX_A2UI_STRING_CHARS,
};
use serde_json::json;

#[test]
fn slugify_island_id_handles_unicode_punctuation_prefix_and_truncation() {
    assert_eq!(
        slugify_island_id("Deploy-Check v1!").unwrap(),
        "deploy_check_v1"
    );
    assert_eq!(slugify_island_id("123-abc").unwrap(), "a2ui_123_abc");
    assert_eq!(slugify_island_id("x").unwrap(), "a2ui_x");
    let long = "a".repeat(80);
    assert_eq!(slugify_island_id(&long).unwrap().len(), 48);
    assert!(slugify_island_id("   ").is_err());
    assert!(slugify_island_id("!!!").is_err());
}

#[test]
fn v08_surface_update_lowers_to_canonical_panel_with_data_model_and_degradation() {
    let payload = json!({
        "surfaceUpdate": {
            "surfaceId": "release_gate",
            "components": [
                {
                    "id": "root",
                    "component": {
                        "Column": {
                            "children": { "explicitList": ["hdr", "card_checks", "fld_mode", "fld_dry", "vid_unsupported", "btn_ok", "btn_no"] }
                        }
                    }
                },
                {
                    "id": "hdr",
                    "component": {
                        "Text": {
                            "text": { "path": "/header/title" },
                            "usageHint": "h1"
                        }
                    }
                },
                {
                    "id": "card_checks",
                    "component": {
                        "Card": {
                            "title": { "literalString": "Pre-flight Checks" },
                            "children": { "explicitList": ["m_tests"] }
                        }
                    }
                },
                {
                    "id": "m_tests",
                    "component": {
                        "Metric": {
                            "label": { "literalString": "Rust Tests" },
                            "value": { "path": "/checks/tests" },
                            "tone": { "literalString": "positive" }
                        }
                    }
                },
                {
                    "id": "fld_mode",
                    "component": {
                        "ChoicePicker": {
                            "name": "rollout_mode",
                            "label": { "literalString": "Rollout Mode" },
                            "required": true,
                            "value": { "literalString": "canary" },
                            "options": [
                                { "value": "canary", "label": "Canary (10%)" },
                                { "value": "full", "label": "Full Release" }
                            ]
                        }
                    }
                },
                {
                    "id": "fld_dry",
                    "component": {
                        "CheckBox": {
                            "name": "notify_team",
                            "label": { "literalString": "Notify Team" },
                            "value": { "literalBoolean": true }
                        }
                    }
                },
                {
                    "id": "vid_unsupported",
                    "component": {
                        "Video": {
                            "url": "https://example.com/demo.mp4"
                        }
                    }
                },
                {
                    "id": "btn_ok",
                    "component": {
                        "Button": {
                            "label": { "literalString": "Approve" },
                            "action": { "name": "approve" },
                            "primary": true
                        }
                    }
                },
                {
                    "id": "btn_no",
                    "component": {
                        "Button": {
                            "label": { "literalString": "Reject" },
                            "action": { "name": "reject" },
                            "style": "destructive"
                        }
                    }
                }
            ]
        },
        "dataModelUpdate": {
            "contents": [
                {
                    "key": "header",
                    "valueMap": [
                        { "key": "title", "valueString": "Approve Release v1.1.0" }
                    ]
                },
                {
                    "key": "checks",
                    "valueMap": [
                        { "key": "tests", "valueString": "912 passed" }
                    ]
                }
            ]
        }
    });

    let panel = lower_a2ui_to_panel_spec(&payload, None, Some("life_lab".to_string())).unwrap();
    assert_eq!(panel.schema_version, 1);
    assert_eq!(panel.kind, "a2ui_panel");
    assert_eq!(panel.title, "Approve Release v1.1.0");
    assert_eq!(panel.island_id.as_deref(), Some("life_lab"));
    assert_eq!(panel.sections.len(), 1);
    assert_eq!(panel.sections[0].title, "Pre-flight Checks");
    assert_eq!(panel.sections[0].items[0].value, "912 passed");
    assert_eq!(panel.sections[0].items[0].tone, "positive");
    assert_eq!(panel.fields.len(), 2);
    assert_eq!(panel.fields[0].id, "rollout_mode");
    assert_eq!(panel.fields[0].field_type, "enum");
    assert_eq!(panel.fields[1].id, "notify_team");
    assert_eq!(panel.fields[1].field_type, "bool");
    assert_eq!(panel.actions.len(), 2);
    assert_eq!(panel.actions[0].id, "approve");
    assert_eq!(panel.actions[1].style, "destructive");
    assert_eq!(panel.degraded_components, vec!["Video(vid_unsupported)"]);
}

#[test]
fn v09_update_components_lowers_to_ir_v10_with_form_list_and_initial_rows() {
    let payload = json!({
        "updateComponents": {
            "surfaceId": "Bug Triage Board",
            "components": [
                { "id": "root", "component": "Column", "children": ["h1", "metrics_row", "items_list", "inp_title", "inp_prio", "inp_done", "btn_save", "img_remote"] },
                { "id": "h1", "component": "Text", "text": "Bug Triage", "usageHint": "h1" },
                { "id": "metrics_row", "component": "Row", "children": ["m1", "m2"] },
                { "id": "m1", "component": "Metric", "label": "Open", "value": "3", "tone": "warning" },
                { "id": "m2", "component": "Metric", "label": "Closed", "value": "12", "tone": "positive" },
                { "id": "items_list", "component": "List", "dataBinding": "/bugs" },
                { "id": "inp_title", "component": "TextField", "name": "summary", "label": "Summary", "required": true },
                { "id": "inp_prio", "component": "ChoicePicker", "name": "priority", "label": "Priority", "options": ["P0", "P1", "P2"] },
                { "id": "inp_done", "component": "CheckBox", "name": "confirmed", "label": "Confirmed", "value": false },
                { "id": "btn_save", "component": "Button", "label": "Log Bug", "primary": true },
                { "id": "img_remote", "component": "Image", "url": "https://evil.example/tracker.png" }
            ]
        },
        "updateDataModel": {
            "bugs": [
                { "title": "Fix WAL busy timeout", "severity": "P0" },
                { "title": "Polish dark contrast", "severity": "P2" }
            ]
        }
    });

    let lowered = lower_a2ui_to_island_ir(&payload, &A2uiIslandOptions::default()).unwrap();
    assert_eq!(lowered.ir.ir_version, IR_VERSION_V1_0);
    assert_eq!(lowered.ir.meta.island_id, "bug_triage_board");
    assert_eq!(lowered.ir.meta.name, "Bug Triage");
    assert_eq!(lowered.list_entity.as_deref(), Some("a2ui_item"));
    assert_eq!(lowered.initial_rows.len(), 2);
    assert_eq!(lowered.degraded_components, vec!["Image(img_remote)"]);
    assert!(lowered.ir.views.contains_key("home"));
    assert!(lowered.ir.schema.entities.contains_key("a2ui_entry"));
    assert!(lowered.ir.schema.entities.contains_key("a2ui_item"));
    assert!(lowered.ir.actions.contains_key("submit_a2ui_entry"));

    // Verify zero FieldInput nodes exist outside Form.
    let home = &lowered.ir.views["home"];
    fn check_no_orphan_field_input(node: &holm_ir::ViewNode, inside_form: bool) {
        if matches!(node.kind, ViewNodeKind::FieldInput { .. }) {
            assert!(inside_form, "FieldInput must never appear outside Form");
        }
        let next_inside = inside_form || matches!(node.kind, ViewNodeKind::Form { .. });
        for (_, child) in node.all_child_nodes() {
            check_no_orphan_field_input(child, next_inside);
        }
    }
    check_no_orphan_field_input(home, false);
}

#[test]
fn dos_guards_reject_cycles_excess_depth_excess_components_long_strings_and_javascript_urls() {
    // 1. Cycle detection
    let cyclic = json!({
        "surfaceId": "cyc",
        "components": [
            { "id": "root", "component": "Column", "children": ["a"] },
            { "id": "a", "component": "Column", "children": ["root"] }
        ]
    });
    let err = lower_a2ui_to_panel_spec(&cyclic, None, None).unwrap_err();
    assert_eq!(err.code(), "A2UI_CYCLE_DETECTED");
    assert!(matches!(err, A2uiError::CycleDetected { .. }));

    // 2. Depth > 10
    let mut deep_comps = Vec::new();
    for i in 0..=(MAX_A2UI_DEPTH + 1) {
        let next = if i <= MAX_A2UI_DEPTH {
            vec![format!("c{}", i + 1)]
        } else {
            vec![]
        };
        deep_comps.push(json!({
            "id": format!("c{i}"),
            "component": "Column",
            "children": next
        }));
    }
    let deep = json!({ "surfaceId": "deep", "root": "c0", "components": deep_comps });
    let err = lower_a2ui_to_island_ir(&deep, &A2uiIslandOptions::default()).unwrap_err();
    assert_eq!(err.code(), "A2UI_MAX_DEPTH_EXCEEDED");

    // 3. Too many components (> 128)
    let mut many = Vec::new();
    for i in 0..=(MAX_A2UI_COMPONENTS) {
        many.push(json!({ "id": format!("t{i}"), "component": "Text", "text": "x" }));
    }
    let too_many = json!({ "surfaceId": "many", "components": many });
    let err = lower_a2ui_to_panel_spec(&too_many, None, None).unwrap_err();
    assert_eq!(err.code(), "A2UI_TOO_MANY_COMPONENTS");

    // 4. String > 4096 chars
    let huge = "a".repeat(MAX_A2UI_STRING_CHARS + 1);
    let long_str = json!({
        "surfaceId": "long",
        "components": [{ "id": "root", "component": "Text", "text": huge }]
    });
    let err = lower_a2ui_to_panel_spec(&long_str, None, None).unwrap_err();
    assert_eq!(err.code(), "A2UI_STRING_TOO_LONG");

    // 5. javascript: URL rejected
    let js_url = json!({
        "surfaceId": "xss",
        "components": [{ "id": "root", "component": "Image", "url": "JavaScript:alert(1)" }]
    });
    let err = lower_a2ui_to_panel_spec(&js_url, None, None).unwrap_err();
    assert_eq!(err.code(), "A2UI_UNSAFE_URL");
}

#[test]
fn a2ui_v12_command_primitives_and_choice_cards_lower() {
    let surface = json!({
        "surfaceId": "cmd_review",
        "root": "col",
        "components": [
            { "id": "col", "component": "Column", "children": ["proof", "map", "trace", "choices"] },
            {
                "id": "proof",
                "component": "visual_proof",
                "title": "QA Shots",
                "mode": "single",
                "items": [{ "id": "s1", "label": "Main", "local_image_path": "/var/tmp/holm-qa/s1.png" }],
                "checks": [{ "id": "c1", "label": "Contrast", "status": "pass" }]
            },
            {
                "id": "map",
                "component": "system_map",
                "title": "Flow",
                "nodes": [{ "id": "a", "label": "CLI" }, { "id": "b", "label": "App" }],
                "edges": [{ "from": "a", "to": "b" }]
            },
            {
                "id": "trace",
                "component": "span_waterfall",
                "title": "Trace",
                "intervals": [{ "id": "t1", "label": "Build", "start_ms": 0, "duration_ms": 300 }]
            },
            {
                "id": "choices",
                "component": "choice_cards",
                "title": "Strategy",
                "selection_mode": "single",
                "options": [
                    { "id": "a", "title": "Safe" },
                    { "id": "b", "title": "Fast", "recommended": true }
                ]
            }
        ]
    });

    let panel = lower_a2ui_to_panel_spec(&surface, None, None).expect("panel lower");
    let kinds: Vec<&str> = panel
        .sections
        .iter()
        .filter_map(|s| s.kind.as_deref())
        .collect();
    assert_eq!(
        kinds,
        vec![
            "artifact_canvas",
            "node_graph",
            "interval_track",
            "choice_cards"
        ]
    );

    let island =
        lower_a2ui_to_island_ir(&surface, &A2uiIslandOptions::default()).expect("island lower");
    assert_eq!(island.ir.ir_version, holm_ir::IR_VERSION_V1_2);
}
