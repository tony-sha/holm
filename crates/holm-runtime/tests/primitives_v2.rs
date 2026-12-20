//! WS-A Direction 3 §3 / §5.1: runtime evaluation & degradation for
//! `ProgressBar`, `SegmentedControl`, and the expanded `ChartType` forms.

use std::collections::BTreeMap;

use holm_ir::{ChartType, HolmValue, IslandIr};
use holm_runtime::{build_resolved_arena, EvalClock, FlatNodeKind, ResolvedArena};
use holm_storage::HolmStorage;

const NOW_MS: i64 = 1_797_480_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

/// Minimal valid island shell; callers append primitive nodes into `home.children`.
fn island_with_children(children_json: &str, state_json: &str) -> IslandIr {
    let raw = format!(
        r#"{{
          "ir_version": "0.5",
          "meta": {{
            "island_id": "prim_runtime",
            "name": "原语运行时",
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
          "state": {state_json},
          "queries": {{
            "sum_ml": {{"entity": "water", "aggregate": {{"total": "round(sum(ml), 0)"}}}},
            "cat": {{
              "entity": "water",
              "group_by": "kind",
              "aggregate": {{"total": "sum(ml)"}}
            }}
          }},
          "views": {{
            "home": {{"id": "home", "type": "page", "title": "首页", "children": {children_json}}}
          }},
          "actions": {{}}
        }}"#
    );
    serde_json::from_str(&raw).expect("valid fixture IR")
}

fn build(ir: &IslandIr, view_state: BTreeMap<String, HolmValue>) -> ResolvedArena {
    let storage = HolmStorage::open_in_memory().expect("memory storage");
    build_resolved_arena(
        ir,
        &storage,
        "prim_runtime",
        "home",
        &view_state,
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ_OFFSET_SECS),
        1,
        None,
    )
    .expect("build arena")
}

fn node_kind<'a>(arena: &'a ResolvedArena, id: &str) -> &'a FlatNodeKind {
    arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == id)
        .map(|n| &n.kind)
        .unwrap_or_else(|| panic!("node {id} missing from arena"))
}

fn no_placeholders(arena: &ResolvedArena) {
    let ph = arena.error_placeholders();
    assert!(ph.is_empty(), "unexpected placeholders: {ph:?}");
}

#[test]
fn progress_bar_resolves_ratio_and_clamps_overflow() {
    let ir = island_with_children(
        r#"[
          {"id":"pg_ok","type":"progress_bar","label":"今日","current":"1500","target":"2000","show_percentage":true},
          {"id":"pg_over","type":"progress_bar","current":"2600","target":"2000"}
        ]"#,
        r#"{}"#,
    );
    let arena = build(&ir, BTreeMap::new());
    no_placeholders(&arena);

    match node_kind(&arena, "pg_ok") {
        FlatNodeKind::ProgressBar {
            current,
            target,
            ratio,
            show_percentage,
            ..
        } => {
            assert_eq!(*current, 1500.0);
            assert_eq!(*target, 2000.0);
            assert!((ratio - 0.75).abs() < 1e-9);
            assert!(*show_percentage);
        }
        other => panic!("expected ProgressBar, got {other:?}"),
    }

    match node_kind(&arena, "pg_over") {
        FlatNodeKind::ProgressBar { ratio, .. } => {
            assert_eq!(*ratio, 1.0, "overflow must clamp to 1.0");
            assert!(ratio.is_finite());
        }
        other => panic!("expected ProgressBar, got {other:?}"),
    }
}

#[test]
fn progress_bar_supports_template_and_bare_expression_dual_branch() {
    let ir = island_with_children(
        r#"[
          {"id":"pg_tmpl","type":"progress_bar","current":"{{queries.sum_ml.total}}","target":"{{2000}}"},
          {"id":"pg_expr","type":"progress_bar","current":"queries.sum_ml.total","target":"2000"}
        ]"#,
        r#"{}"#,
    );
    // Empty storage -> aggregate sum is 0, so both render ratio 0 without placeholders.
    let arena = build(&ir, BTreeMap::new());
    no_placeholders(&arena);
    for id in ["pg_tmpl", "pg_expr"] {
        match node_kind(&arena, id) {
            FlatNodeKind::ProgressBar { current, ratio, .. } => {
                assert_eq!(*current, 0.0);
                assert_eq!(*ratio, 0.0);
            }
            other => panic!("expected ProgressBar for {id}, got {other:?}"),
        }
    }
}

#[test]
fn progress_bar_non_positive_target_degrades_to_placeholder() {
    let ir = island_with_children(
        r#"[
          {"id":"pg_zero","type":"progress_bar","current":"10","target":"0"},
          {"id":"pg_neg","type":"progress_bar","current":"10","target":"-5"}
        ]"#,
        r#"{}"#,
    );
    let arena = build(&ir, BTreeMap::new());
    let ph = arena.error_placeholders();
    assert!(ph
        .iter()
        .any(|(_, id, code, _)| *id == "pg_zero" && *code == "progress_bar_invalid_value"));
    assert!(ph
        .iter()
        .any(|(_, id, code, _)| *id == "pg_neg" && *code == "progress_bar_invalid_value"));
    assert_eq!(ph.len(), 2);
}

#[test]
fn segmented_control_reads_state_falls_back_and_degrades_empty() {
    let ir = island_with_children(
        r#"[
          {"id":"seg_ok","type":"segmented_control","state_key":"kind_filter","options":[
            {"value":"all","label":"全部"},
            {"value":"pure","label":"纯水"},
            {"value":"tea","label":"茶"}
          ]},
          {"id":"seg_bad","type":"segmented_control","state_key":"kind_filter","options":[
            {"value":"all","label":"全部"},
            {"value":"pure","label":"纯水"}
          ]},
          {"id":"seg_empty","type":"segmented_control","state_key":"kind_filter","options":[]}
        ]"#,
        r#"{"kind_filter":{"field_type":"text","default":"all"}}"#,
    );

    // 1. State value present and valid -> current_value tracks it.
    let mut state = BTreeMap::new();
    state.insert(
        "kind_filter".to_string(),
        HolmValue::Text("tea".to_string()),
    );
    let arena = build(&ir, state);
    // seg_empty is an intentional defense-in-depth degradation.
    assert_eq!(arena.error_placeholders().len(), 1);
    assert!(arena
        .error_placeholders()
        .iter()
        .any(|(_, id, code, _)| *id == "seg_empty" && *code == "segmented_control_no_options"));

    match node_kind(&arena, "seg_ok") {
        FlatNodeKind::SegmentedControl {
            state_key,
            current_value,
            options,
            ..
        } => {
            assert_eq!(state_key, "kind_filter");
            assert_eq!(current_value, "tea");
            assert_eq!(options.len(), 3);
            assert_eq!(options[1].value, "pure");
        }
        other => panic!("expected SegmentedControl, got {other:?}"),
    }

    // 2. State value missing / not in options -> first option fallback (never leaks illegal value).
    let arena2 = build(&ir, BTreeMap::new());
    match node_kind(&arena2, "seg_ok") {
        FlatNodeKind::SegmentedControl { current_value, .. } => {
            assert_eq!(current_value, "all");
        }
        other => panic!("expected SegmentedControl, got {other:?}"),
    }
    match node_kind(&arena2, "seg_bad") {
        FlatNodeKind::SegmentedControl { current_value, .. } => {
            assert_eq!(current_value, "all", "illegal state value must fall back");
        }
        other => panic!("expected SegmentedControl, got {other:?}"),
    }
}

#[test]
fn chart_v2_types_pass_through_to_flat_kind() {
    let ir = island_with_children(
        r#"[
          {"id":"ch_area","type":"chart","chart_type":"area","data":"queries.cat","x":"kind","y":"total"},
          {"id":"ch_pie","type":"chart","chart_type":"pie","data":"queries.cat","x":"kind","y":"total"},
          {"id":"ch_hbar","type":"chart","chart_type":"horizontal_bar","data":"queries.cat","x":"kind","y":"total"}
        ]"#,
        r#"{}"#,
    );
    let arena = build(&ir, BTreeMap::new());
    no_placeholders(&arena);
    for (id, expected) in [
        ("ch_area", ChartType::Area),
        ("ch_pie", ChartType::Pie),
        ("ch_hbar", ChartType::HorizontalBar),
    ] {
        match node_kind(&arena, id) {
            FlatNodeKind::Chart {
                chart_type, points, ..
            } => {
                assert_eq!(*chart_type, expected);
                // Empty storage -> empty points, but node still resolves cleanly.
                assert!(points.is_empty());
            }
            other => panic!("expected Chart for {id}, got {other:?}"),
        }
    }
}
