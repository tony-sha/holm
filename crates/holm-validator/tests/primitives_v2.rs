//! WS-A Direction 3 §3 / §5.1: Gate 1/2/4 coverage for
//! `SegmentedControl` and `ProgressBar` plus the new chart forms.

use holm_ir::IslandIr;
use holm_validator::validate_candidate;

const NOW_MS: i64 = 1_797_480_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

fn ir_with(children: &str, state: &str) -> IslandIr {
    let raw = format!(
        r#"{{
          "ir_version": "0.5",
          "meta": {{
            "island_id": "prim_gate",
            "name": "原语闸门",
            "icon": "drop.fill",
            "accent": "cyan",
            "capabilities": ["local_storage"]
          }},
          "schema": {{
            "entities": {{
              "water": {{
                "label": "饮水",
                "fields": {{
                  "ml": {{"field_type": "number", "required": true}},
                  "kind": {{"field_type": "enum", "required": false, "enum_values": ["pure", "tea"]}}
                }}
              }}
            }}
          }},
          "state": {state},
          "queries": {{
            "sum_ml": {{"entity": "water", "aggregate": {{"total": "round(sum(ml), 0)"}}}}
          }},
          "views": {{
            "home": {{"id": "home", "type": "page", "title": "首页", "children": {children}}}
          }},
          "actions": {{}}
        }}"#
    );
    serde_json::from_str(&raw).expect("valid fixture IR")
}

fn codes(ir: &IslandIr) -> Vec<String> {
    validate_candidate(None, ir, None, NOW_MS, TZ_OFFSET_SECS)
        .errors
        .into_iter()
        .map(|e| e.code)
        .collect()
}

#[test]
fn gate1_segmented_options_count_duplicate_blank_and_icon() {
    // 1 option -> count error.
    let one = ir_with(
        r#"[{"id":"seg1","type":"segmented_control","state_key":"k","options":[
             {"value":"a","label":"A"}
           ]}]"#,
        r#"{"k":{"field_type":"text","default":"a"}}"#,
    );
    assert!(codes(&one).contains(&"invalid_segmented_options_count".to_string()));

    // 7 options -> count error.
    let seven_values = ["a", "b", "c", "d", "e", "f", "g"]
        .iter()
        .map(|v| format!(r#"{{"value":"{v}","label":"{v}"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let seven = ir_with(
        &format!(
            r#"[{{"id":"seg7","type":"segmented_control","state_key":"k","options":[{seven_values}]}}]"#
        ),
        r#"{"k":{"field_type":"text","default":"a"}}"#,
    );
    assert!(codes(&seven).contains(&"invalid_segmented_options_count".to_string()));

    // Duplicate value + blank value/label + illegal icon.
    let dirty = ir_with(
        r#"[{"id":"segd","type":"segmented_control","state_key":"k","options":[
             {"value":"a","label":"A","icon":"not-a-real-icon"},
             {"value":"a","label":"B"},
             {"value":"  ","label":"   "}
           ]}]"#,
        r#"{"k":{"field_type":"text","default":"a"}}"#,
    );
    let got = codes(&dirty);
    assert!(got.contains(&"duplicate_segmented_option_value".to_string()));
    assert!(got.contains(&"blank_segmented_option_value".to_string()));
    assert!(got.contains(&"blank_segmented_option_label".to_string()));
    assert!(got.contains(&"unknown_icon".to_string()));
}

#[test]
fn gate1_accepts_segmented_control_within_bounds_and_whitelisted_icon() {
    let ir = ir_with(
        r#"[{"id":"seg_ok","type":"segmented_control","state_key":"kind_filter","options":[
             {"value":"all","label":"全部"},
             {"value":"pure","label":"纯水","icon":"drop.fill"},
             {"value":"tea","label":"茶","icon":"leaf"}
           ]}]"#,
        r#"{"kind_filter":{"field_type":"enum","default":"all","enum_values":["all","pure","tea"]}}"#,
    );
    let got = codes(&ir);
    assert!(
        !got.iter().any(|c| c.starts_with("invalid_segmented")
            || c.starts_with("duplicate_segmented")
            || c.starts_with("blank_segmented")
            || c == "unknown_icon"),
        "unexpected segmented gate1 errors: {got:?}"
    );
}

#[test]
fn gate2_segmented_state_existence_type_and_default() {
    // Missing state key.
    let missing = ir_with(
        r#"[{"id":"seg_m","type":"segmented_control","state_key":"ghost","options":[
             {"value":"a","label":"A"},{"value":"b","label":"B"}
           ]}]"#,
        r#"{}"#,
    );
    assert!(codes(&missing).contains(&"unknown_state_key".to_string()));

    // Number state is not selectable.
    let wrong_type = ir_with(
        r#"[{"id":"seg_t","type":"segmented_control","state_key":"count","options":[
             {"value":"1","label":"一"},{"value":"2","label":"二"}
           ]}]"#,
        r#"{"count":{"field_type":"number","default":1}}"#,
    );
    assert!(codes(&wrong_type).contains(&"invalid_segmented_state_type".to_string()));

    // Default not among options.
    let bad_default = ir_with(
        r#"[{"id":"seg_d","type":"segmented_control","state_key":"k","options":[
             {"value":"a","label":"A"},{"value":"b","label":"B"}
           ]}]"#,
        r#"{"k":{"field_type":"text","default":"c"}}"#,
    );
    assert!(codes(&bad_default).contains(&"segmented_default_not_in_options".to_string()));

    // Valid text + enum defaults both pass gate2 for this node.
    let ok_text = ir_with(
        r#"[{"id":"seg_o","type":"segmented_control","state_key":"k","options":[
             {"value":"a","label":"A"},{"value":"b","label":"B"}
           ]}]"#,
        r#"{"k":{"field_type":"text","default":"a"}}"#,
    );
    let got = codes(&ok_text);
    assert!(!got.contains(&"unknown_state_key".to_string()));
    assert!(!got.contains(&"invalid_segmented_state_type".to_string()));
    assert!(!got.contains(&"segmented_default_not_in_options".to_string()));
}

#[test]
fn gate2_progress_bar_dual_branch_and_static_target() {
    // Static non-positive targets are rejected.
    for (target, expected_code) in [
        ("0", "invalid_progress_target"),
        ("-5", "invalid_progress_target"),
    ] {
        let ir = ir_with(
            &format!(r#"[{{"id":"pg","type":"progress_bar","current":"10","target":"{target}"}}]"#),
            r#"{}"#,
        );
        assert!(
            codes(&ir).contains(&expected_code.to_string()),
            "target {target} must be rejected as {expected_code}"
        );
    }

    // Bare expression pointing at a nonexistent query is caught (template-only check would miss it).
    let unknown_ref = ir_with(
        r#"[{"id":"pg_u","type":"progress_bar","current":"queries.does_not_exist.total","target":"2000"}]"#,
        r#"{}"#,
    );
    assert!(codes(&unknown_ref).contains(&"unknown_query_ref".to_string()));

    // Template form referencing the real query passes gate2.
    let ok = ir_with(
        r#"[{"id":"pg_ok","type":"progress_bar","current":"{{queries.sum_ml.total}}","target":"2000"}]"#,
        r#"{}"#,
    );
    let got = codes(&ok);
    assert!(
        !got.contains(&"invalid_progress_target".to_string()),
        "positive literal target must pass: {got:?}"
    );
    assert!(
        !got.contains(&"unknown_query".to_string()),
        "known query reference must pass: {got:?}"
    );
}

#[test]
fn gate4_counts_progress_as_display_and_segmented_as_entry() {
    let base = ir_with(r#"[]"#, r#"{}"#);

    // Only a ProgressBar -> display=1, entry=0.
    let only_display = ir_with(
        r#"[{"id":"pg","type":"progress_bar","current":"1","target":"2"}]"#,
        r#"{}"#,
    );
    let report = validate_candidate(Some(&base), &only_display, None, NOW_MS, TZ_OFFSET_SECS);
    let ux = report
        .errors
        .iter()
        .find(|e| e.code == "empty_island_ux")
        .expect("empty_island_ux when entry count is zero");
    assert!(ux.actual.contains("display=1"), "actual={}", ux.actual);
    assert!(ux.actual.contains("entry=0"), "actual={}", ux.actual);

    // Only a SegmentedControl -> display=0, entry=1.
    let only_entry = ir_with(
        r#"[{"id":"seg","type":"segmented_control","state_key":"k","options":[
             {"value":"a","label":"A"},{"value":"b","label":"B"}
           ]}]"#,
        r#"{"k":{"field_type":"text","default":"a"}}"#,
    );
    let report = validate_candidate(Some(&base), &only_entry, None, NOW_MS, TZ_OFFSET_SECS);
    let ux = report
        .errors
        .iter()
        .find(|e| e.code == "empty_island_ux")
        .expect("empty_island_ux when display count is zero");
    assert!(ux.actual.contains("display=0"), "actual={}", ux.actual);
    assert!(ux.actual.contains("entry=1"), "actual={}", ux.actual);

    // Both present -> no empty_island_ux.
    let both = ir_with(
        r#"[
          {"id":"pg","type":"progress_bar","current":"1","target":"2"},
          {"id":"seg","type":"segmented_control","state_key":"k","options":[
            {"value":"a","label":"A"},{"value":"b","label":"B"}
          ]}
        ]"#,
        r#"{"k":{"field_type":"text","default":"a"}}"#,
    );
    let report = validate_candidate(Some(&base), &both, None, NOW_MS, TZ_OFFSET_SECS);
    assert!(
        !report.errors.iter().any(|e| e.code == "empty_island_ux"),
        "progress+segmented satisfy display/entry counts: {:?}",
        report.errors
    );
}

#[test]
fn gate1_accepts_new_chart_types() {
    for chart_type in ["area", "pie", "horizontal_bar"] {
        let ir = ir_with(
            &format!(
                r#"[{{"id":"ch","type":"chart","chart_type":"{chart_type}","data":"queries.sum_ml","x":"kind","y":"total"}}]"#
            ),
            r#"{}"#,
        );
        // `sum_ml` has no group_by and only `total`; gate2 may flag the x column, but gate1
        // must not reject the chart_type itself.
        let gate1_only: Vec<_> = validate_candidate(None, &ir, None, NOW_MS, TZ_OFFSET_SECS)
            .errors
            .into_iter()
            .filter(|e| e.gate == 1)
            .map(|e| e.code)
            .collect();
        assert!(
            gate1_only.is_empty(),
            "chart_type {chart_type} rejected by gate1: {gate1_only:?}"
        );
    }
}
