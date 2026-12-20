//! WS-A Direction 3 §3 / §5.1: IR contract tests for the three high-frequency primitives
//! (`ProgressBar`, `SegmentedControl`) and the expanded `ChartType` enum
//! (`area` / `pie` / `horizontal_bar`).

use holm_ir::ir::SegmentedOption;
use holm_ir::{ChartType, ViewNode, ViewNodeKind};
use serde_json::json;

#[test]
fn chart_type_v2_variants_round_trip_snake_case() {
    for (ty, wire) in [
        (ChartType::Bar, "bar"),
        (ChartType::Line, "line"),
        (ChartType::Area, "area"),
        (ChartType::Pie, "pie"),
        (ChartType::HorizontalBar, "horizontal_bar"),
    ] {
        let value = serde_json::to_value(ty).expect("serialize chart type");
        assert_eq!(value, json!(wire));
        let back: ChartType = serde_json::from_value(value).expect("deserialize chart type");
        assert_eq!(back, ty);
    }

    // Camel / shouted aliases are not accepted at the IR boundary: normalization owns those.
    assert!(serde_json::from_str::<ChartType>("\"Area\"").is_err());
    assert!(serde_json::from_str::<ChartType>("\"HORIZONTAL_BAR\"").is_err());
}

#[test]
fn progress_bar_json_round_trip_and_contract_metadata() {
    let raw = json!({
        "id": "pg_water",
        "type": "progress_bar",
        "label": "今日饮水",
        "current": "queries.sum_ml.total",
        "target": "2000",
        "subtitle": "目标 2000ml",
        "show_percentage": false,
        "tone": "positive"
    });
    let node: ViewNode = serde_json::from_value(raw).expect("parse progress_bar node");
    assert_eq!(node.kind.type_name(), "progress_bar");
    assert_eq!(node.kind.display_name_zh(), "进度条");
    assert_eq!(
        node.kind.allowed_patch_fields(),
        &[
            "label",
            "current",
            "target",
            "subtitle",
            "show_percentage",
            "tone"
        ]
    );
    match &node.kind {
        ViewNodeKind::ProgressBar {
            label,
            current,
            target,
            subtitle,
            show_percentage,
            tone,
        } => {
            assert_eq!(label.as_deref(), Some("今日饮水"));
            assert_eq!(current, "queries.sum_ml.total");
            assert_eq!(target, "2000");
            assert_eq!(subtitle.as_deref(), Some("目标 2000ml"));
            assert_eq!(*show_percentage, Some(false));
            assert!(tone.is_some());
        }
        other => panic!("expected ProgressBar, got {other:?}"),
    }

    // Optional fields omitted on the wire deserialize to None (skip_serializing_if parity).
    let minimal: ViewNode = serde_json::from_value(json!({
        "id": "pg_min",
        "type": "progress_bar",
        "current": "3",
        "target": "5"
    }))
    .expect("minimal progress_bar");
    match minimal.kind {
        ViewNodeKind::ProgressBar {
            label,
            subtitle,
            show_percentage,
            tone,
            ..
        } => {
            assert!(label.is_none());
            assert!(subtitle.is_none());
            assert!(show_percentage.is_none());
            assert!(tone.is_none());
        }
        other => panic!("expected ProgressBar, got {other:?}"),
    }

    // Re-serialization must keep the stable `type` discriminator.
    let wire = serde_json::to_value(&node).expect("reserialize");
    assert_eq!(wire["type"], json!("progress_bar"));
    assert_eq!(wire["current"], json!("queries.sum_ml.total"));
}

#[test]
fn segmented_control_json_round_trip_and_contract_metadata() {
    let raw = json!({
        "id": "seg_kind",
        "type": "segmented_control",
        "state_key": "kind_filter",
        "label": "类型",
        "options": [
            {"value": "all", "label": "全部"},
            {"value": "expense", "label": "支出", "icon": "arrow.down"},
            {"value": "income", "label": "收入"}
        ]
    });
    let node: ViewNode = serde_json::from_value(raw).expect("parse segmented_control node");
    assert_eq!(node.kind.type_name(), "segmented_control");
    assert_eq!(node.kind.display_name_zh(), "分段切换器");
    assert_eq!(
        node.kind.allowed_patch_fields(),
        &["state_key", "label", "options"]
    );
    match &node.kind {
        ViewNodeKind::SegmentedControl {
            state_key,
            label,
            options,
        } => {
            assert_eq!(state_key, "kind_filter");
            assert_eq!(label.as_deref(), Some("类型"));
            assert_eq!(
                options,
                &vec![
                    SegmentedOption {
                        value: "all".to_string(),
                        label: "全部".to_string(),
                        icon: None,
                    },
                    SegmentedOption {
                        value: "expense".to_string(),
                        label: "支出".to_string(),
                        icon: Some("arrow.down".to_string()),
                    },
                    SegmentedOption {
                        value: "income".to_string(),
                        label: "收入".to_string(),
                        icon: None,
                    },
                ]
            );
        }
        other => panic!("expected SegmentedControl, got {other:?}"),
    }

    // `options` is a strong-typed atomic list: it must NOT be accepted as ViewNode children.
    let bad = json!({
        "id": "seg_bad",
        "type": "segmented_control",
        "state_key": "k",
        "options": [{"id": "o1", "type": "text"}]
    });
    assert!(serde_json::from_value::<ViewNode>(bad).is_err());
}

#[test]
fn primitive_patch_fields_stay_atomic_and_structural_fields_remain_forbidden() {
    let pg = ViewNodeKind::ProgressBar {
        label: None,
        current: "1".into(),
        target: "2".into(),
        subtitle: None,
        show_percentage: None,
        tone: None,
    };
    let seg = ViewNodeKind::SegmentedControl {
        state_key: "k".into(),
        label: None,
        options: vec![
            SegmentedOption {
                value: "a".into(),
                label: "A".into(),
                icon: None,
            },
            SegmentedOption {
                value: "b".into(),
                label: "B".into(),
                icon: None,
            },
        ],
    };

    // The allow-list covers value edits only; structural arrays (children/toolbar/...) are
    // never patchable through props_patch for these primitives.
    for forbidden in [
        "id",
        "type",
        "children",
        "toolbar",
        "item_template",
        "empty_state",
    ] {
        assert!(
            !pg.allowed_patch_fields().contains(&forbidden),
            "progress_bar must not allow {forbidden}"
        );
        assert!(
            !seg.allowed_patch_fields().contains(&forbidden),
            "segmented_control must not allow {forbidden}"
        );
    }
}
