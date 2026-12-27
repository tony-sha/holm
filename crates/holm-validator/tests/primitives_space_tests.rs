pub use holm_validator::diagnostic;

#[path = "../src/primitives_space.rs"]
mod primitives_space;

use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{ActionBinding, IslandIr, ViewNodeKind};
use holm_validator::validate_candidate;
use primitives_space::{validate_space_primitive_gate1, validate_space_primitive_gate2};

#[test]
fn vinyl_shelf_bilingual_gallery_specs_pass_gates_1_to_4() {
    for (name, raw) in [
        (
            "vinyl_shelf.zh.json",
            include_str!("../../../site/gallery/specs/vinyl_shelf.zh.json"),
        ),
        (
            "vinyl_shelf.en.json",
            include_str!("../../../site/gallery/specs/vinyl_shelf.en.json"),
        ),
    ] {
        let ir: IslandIr =
            serde_json::from_str(raw).unwrap_or_else(|e| panic!("{name} invalid JSON: {e}"));
        assert_eq!(ir.ir_version, "0.5");
        assert_eq!(ir.meta.island_id, "vinyl_shelf");
        let report = validate_candidate(None, &ir, None, 1_767_225_600_000, 0);
        assert!(
            report.is_valid(),
            "{name} failed Gate 1-4 validation: {:?}",
            report.errors
        );
    }
}

#[test]
fn gate1_rejects_bad_cover_columns_and_quadrant_ranges() {
    let mut errors = Vec::new();
    validate_space_primitive_gate1(
        "views.home.shelf",
        &ViewNodeKind::CoverShelf {
            data: "queries.all_albums".to_string(),
            title: "".to_string(),
            subtitle: None,
            cover_field: Some(" ".to_string()),
            badge: None,
            progress: None,
            columns: Some(7),
            tone: None,
            on_tap: None,
            empty_state: None,
            card_layout: None,
        },
        &mut errors,
    );
    let codes: BTreeSet<&str> = errors.iter().map(|e| e.code.as_str()).collect();
    assert!(codes.contains("empty_cover_shelf_title"));
    assert!(codes.contains("invalid_cover_shelf_columns"));
    assert!(codes.contains("blank_cover_field"));

    errors.clear();
    validate_space_primitive_gate1(
        "views.home.quad",
        &ViewNodeKind::QuadrantBoard {
            data: "queries.all_albums".to_string(),
            x_field: "rating".to_string(),
            y_field: "progress".to_string(),
            label: "{{item.title}}".to_string(),
            x_min: Some(100.0),
            x_max: Some(10.0),
            y_min: Some(f64::NAN),
            y_max: None,
            quadrant_labels: Some(vec!["Q1".to_string(), "".to_string()]),
            tone: None,
            on_tap: None,
        },
        &mut errors,
    );
    let qcodes: BTreeSet<&str> = errors.iter().map(|e| e.code.as_str()).collect();
    assert!(qcodes.contains("invalid_quadrant_axis_range"));
    assert!(qcodes.contains("non_finite_axis_bound"));
    assert!(qcodes.contains("invalid_quadrant_labels_count"));
}

#[test]
fn gate2_requires_enum_group_field_and_numeric_quadrant_axes() {
    let ir: IslandIr = serde_json::from_str(include_str!(
        "../../../site/gallery/specs/vinyl_shelf.zh.json"
    ))
    .expect("valid IR");
    let mut query_cols = BTreeMap::new();
    let cols: BTreeSet<String> = [
        "title", "artist", "status", "rating", "progress", "cover_id",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    query_cols.insert("all_albums".to_string(), cols);

    let mut errors = Vec::new();
    validate_space_primitive_gate2(
        "views.home.board_bad",
        &ViewNodeKind::KanbanBoard {
            data: "queries.all_albums".to_string(),
            group_field: "title".to_string(),
            title: "{{item.title}}".to_string(),
            subtitle: None,
            trailing: None,
            tone: None,
            on_move: ActionBinding {
                action: "missing_action".to_string(),
                params: BTreeMap::new(),
            },
            on_tap: None,
            card_layout: None,
        },
        &ir,
        &query_cols,
        &mut errors,
    );
    let kcodes: BTreeSet<&str> = errors.iter().map(|e| e.code.as_str()).collect();
    assert!(kcodes.contains("kanban_group_field_must_be_enum"));
    assert!(kcodes.contains("unknown_action"));

    errors.clear();
    validate_space_primitive_gate2(
        "views.home.quad_bad",
        &ViewNodeKind::QuadrantBoard {
            data: "queries.all_albums".to_string(),
            x_field: "title".to_string(),
            y_field: "rating".to_string(),
            label: "{{item.title}}".to_string(),
            x_min: Some(0.0),
            x_max: Some(100.0),
            y_min: Some(0.0),
            y_max: Some(5.0),
            quadrant_labels: None,
            tone: None,
            on_tap: None,
        },
        &ir,
        &query_cols,
        &mut errors,
    );
    assert!(errors
        .iter()
        .any(|e| e.code == "quadrant_axis_must_be_number"));

    errors.clear();
    validate_space_primitive_gate2(
        "views.home.shelf_bad",
        &ViewNodeKind::CoverShelf {
            data: "queries.all_albums".to_string(),
            title: "{{item.title}}".to_string(),
            subtitle: None,
            cover_field: Some("rating".to_string()),
            badge: None,
            progress: None,
            columns: Some(3),
            tone: None,
            on_tap: None,
            empty_state: None,
            card_layout: None,
        },
        &ir,
        &query_cols,
        &mut errors,
    );
    assert!(errors.iter().any(|e| e.code == "cover_field_must_be_text"));
}

#[test]
fn all_nine_starter_seeds_pass_gates_1_to_4() {
    let seeds = [
        (
            "agent_approvals",
            include_str!("../../../seeds/agent_approvals.json"),
        ),
        (
            "eval_cockpit",
            include_str!("../../../seeds/eval_cockpit.json"),
        ),
        (
            "agent_task_inbox",
            include_str!("../../../seeds/agent_task_inbox.json"),
        ),
        (
            "local_knowledge_cards",
            include_str!("../../../seeds/local_knowledge_cards.json"),
        ),
        (
            "decision_journal",
            include_str!("../../../seeds/decision_journal.json"),
        ),
        ("life_lab", include_str!("../../../seeds/life_lab.json")),
        (
            "temp_rule_lab",
            include_str!("../../../seeds/temp_rule_lab.json"),
        ),
        (
            "weekend_handoff",
            include_str!("../../../seeds/weekend_handoff.json"),
        ),
        (
            "object_afterlife",
            include_str!("../../../seeds/object_afterlife.json"),
        ),
        (
            "user_manual",
            include_str!("../../../seeds/user_manual.json"),
        ),
        (
            "caffeine_tracker",
            include_str!("../../../seeds/caffeine_tracker.json"),
        ),
        (
            "daily_ledger",
            include_str!("../../../seeds/daily_ledger.json"),
        ),
        (
            "habit_pulse",
            include_str!("../../../seeds/habit_pulse.json"),
        ),
    ];
    for (slug, raw) in seeds {
        let ir: IslandIr =
            serde_json::from_str(raw).unwrap_or_else(|e| panic!("{slug} invalid JSON: {e}"));
        assert_eq!(ir.ir_version, "1.0", "{slug} must be IR v1.0");
        let report = validate_candidate(None, &ir, None, 1_767_225_600_000, 0);
        assert!(
            report.is_valid(),
            "{slug} failed Gate 1-4 validation: {:?}",
            report.errors
        );
    }
}

#[test]
fn v120_agent_starter_seeds_and_dev_primitives_pass_gates_1_to_4() {
    let agent_seeds = [
        (
            "agent_approvals",
            include_str!("../../../seeds/agent_approvals.json"),
        ),
        (
            "eval_cockpit",
            include_str!("../../../seeds/eval_cockpit.json"),
        ),
        (
            "agent_task_inbox",
            include_str!("../../../seeds/agent_task_inbox.json"),
        ),
        (
            "local_knowledge_cards",
            include_str!("../../../seeds/local_knowledge_cards.json"),
        ),
    ];
    for (slug, raw) in agent_seeds {
        let ir: IslandIr =
            serde_json::from_str(raw).unwrap_or_else(|e| panic!("{slug} invalid JSON: {e}"));
        let report = validate_candidate(None, &ir, None, 1_767_225_600_000, 0);
        assert!(
            report.is_valid(),
            "{slug} failed Gate 1-4 validation: {:?}",
            report.errors
        );
    }

    // Gate 1 rejects out-of-range max_lines / unknown language / bad initial_expand_depth;
    // Gate 2 rejects unknown source_query and unknown *_field.
    let mut bad_ir: IslandIr =
        serde_json::from_str(include_str!("../../../seeds/agent_approvals.json")).unwrap();
    bad_ir.ir_version = "1.1".to_string();
    if let holm_ir::ViewNodeKind::Page { children, .. } =
        &mut bad_ir.views.get_mut("home").unwrap().kind
    {
        children.push(holm_ir::ViewNode {
            id: "bad_diff".to_string(),
            column: None,
            node_style: None,
            tone_expr: None,
            cross_filter: None,
            kind: holm_ir::ViewNodeKind::CodeDiff {
                title: Some("Bad".to_string()),
                file_path: None,
                language: Some("cobol99".to_string()),
                view_mode: Some("split".to_string()),
                source_query: Some("queries.missing_query".to_string()),
                diff_text: None,
                before_text: None,
                after_text: None,
                diff_field: Some("missing_field".to_string()),
                before_field: None,
                after_field: None,
                file_path_field: None,
                language_field: None,
                max_lines: Some(999),
                empty_message: None,
            },
        });
    }
    let bad_report = validate_candidate(None, &bad_ir, None, 1_767_225_600_000, 0);
    assert!(
        !bad_report.is_valid(),
        "invalid CodeDiff must fail Gate 1/2"
    );
}
