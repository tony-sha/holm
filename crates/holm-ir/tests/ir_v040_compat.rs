use std::collections::BTreeMap;

use holm_ir::{
    ActionBinding, IslandIr, PickerStyle, ThemeSpec, ThemeStyle, TimerMode, ViewNode, ViewNodeKind,
    IR_VERSION_V0_5,
};

const ALL_SEED_JSONS: &[(&str, &str)] = &[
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

#[test]
fn all_12_theme_styles_roundtrip_and_default_to_native() {
    let all = [
        (ThemeStyle::Native, "native"),
        (ThemeStyle::EditorialPaper, "editorial_paper"),
        (ThemeStyle::SwissBrutal, "swiss_brutal"),
        (ThemeStyle::CyberTelemetry, "cyber_telemetry"),
        (ThemeStyle::BentoGlass, "bento_glass"),
        (ThemeStyle::EinkMono, "eink_mono"),
        (ThemeStyle::WashiJournal, "washi_journal"),
        (ThemeStyle::RetroArcade, "retro_arcade"),
        (ThemeStyle::FilmStudio, "film_studio"),
        (ThemeStyle::BotanicalZen, "botanical_zen"),
        (ThemeStyle::BlueprintArch, "blueprint_arch"),
        (ThemeStyle::WarmClay, "warm_clay"),
    ];
    assert_eq!(all.len(), 12);
    for (style, name) in all {
        assert_eq!(style.as_str(), name);
        let spec = ThemeSpec {
            style,
            ..ThemeSpec::default()
        };
        let json = serde_json::to_string(&spec).unwrap();
        let back: ThemeSpec = serde_json::from_str(&json).unwrap();
        assert_eq!(back, spec);
    }

    // Missing `style` in legacy ThemeSpec defaults to Native.
    let legacy: ThemeSpec = serde_json::from_str(r#"{}"#).unwrap();
    assert_eq!(legacy.style, ThemeStyle::Native);
}

#[test]
fn all_existing_seeds_remain_100_percent_compatible_with_v040_ir() {
    for (name, raw) in ALL_SEED_JSONS {
        let ir: IslandIr = serde_json::from_str(raw)
            .unwrap_or_else(|e| panic!("seed {name} failed to deserialize: {e}"));
        assert_eq!(ir.ir_version, IR_VERSION_V0_5);
        let serialized = serde_json::to_string(&ir).unwrap();
        let roundtrip: IslandIr = serde_json::from_str(&serialized).unwrap();
        assert_eq!(roundtrip, ir, "roundtrip mismatch for seed {name}");
    }
}

#[test]
fn all_9_v040_creative_primitives_roundtrip_and_traverse_empty_state() {
    let sample_action = ActionBinding {
        action: "act_noop".to_string(),
        params: BTreeMap::new(),
    };
    let make_empty = |id: &str| {
        Box::new(ViewNode {
            id: id.to_string(),
            column: None,
            kind: ViewNodeKind::EmptyState {
                icon: None,
                title: "Empty".to_string(),
                subtitle: None,
                action: None,
                action_label: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        })
    };

    let nodes = vec![
        ViewNode {
            id: "hm".into(),
            column: None,
            kind: ViewNodeKind::HeatmapGrid {
                data: "queries.recent".into(),
                date_field: "ts".into(),
                value_field: Some("score".into()),
                scale_max: Some(5.0),
                days: Some(90),
                title: Some("Heatmap".into()),
                tone: None,
                on_day_tap: Some(sample_action.clone()),
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "tm".into(),
            column: None,
            kind: ViewNodeKind::LiveTimer {
                title: Some("Focus".into()),
                mode: TimerMode::Countdown,
                default_seconds: 1500,
                preset_seconds: Some(vec![300, 1500, 3000]),
                tone: None,
                on_complete: Some(sample_action.clone()),
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "tl".into(),
            column: None,
            kind: ViewNodeKind::Timeline {
                data: "queries.recent".into(),
                date_field: "ts".into(),
                title: "{{title}}".into(),
                subtitle: None,
                badge: None,
                media_field: Some("photo_id".into()),
                tone: None,
                on_tap: Some(sample_action.clone()),
                empty_state: Some(make_empty("tl_empty")),
                card_layout: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "cs".into(),
            column: None,
            kind: ViewNodeKind::CoverShelf {
                data: "queries.books".into(),
                title: "{{title}}".into(),
                subtitle: Some("{{author}}".into()),
                cover_field: Some("cover_id".into()),
                badge: None,
                progress: None,
                columns: Some(3),
                tone: None,
                on_tap: Some(sample_action.clone()),
                empty_state: Some(make_empty("cs_empty")),
                card_layout: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "kb".into(),
            column: None,
            kind: ViewNodeKind::KanbanBoard {
                data: "queries.tasks".into(),
                group_field: "status".into(),
                title: "{{title}}".into(),
                subtitle: None,
                trailing: None,
                tone: None,
                on_move: sample_action.clone(),
                on_tap: Some(sample_action.clone()),
                card_layout: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "qb".into(),
            column: None,
            kind: ViewNodeKind::QuadrantBoard {
                data: "queries.moods".into(),
                x_field: "energy".into(),
                y_field: "valence".into(),
                label: "{{note}}".into(),
                x_min: Some(0.0),
                x_max: Some(10.0),
                y_min: Some(0.0),
                y_max: Some(10.0),
                quadrant_labels: Some(vec!["Q1".into(), "Q2".into(), "Q3".into(), "Q4".into()]),
                tone: None,
                on_tap: Some(sample_action.clone()),
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "sg".into(),
            column: None,
            kind: ViewNodeKind::StampGrid {
                data: "queries.checkins".into(),
                date_field: "ts".into(),
                title: Some("Stamps".into()),
                target_count: Some(30),
                stamp_icon: Some("seal.fill".into()),
                tone: None,
                on_stamp: Some(sample_action.clone()),
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "rp".into(),
            column: None,
            kind: ViewNodeKind::RandomPicker {
                data: None,
                options: Some(vec!["Ramen".into(), "Sushi".into()]),
                label_field: None,
                title: Some("Dinner".into()),
                button_label: Some("Pick".into()),
                style: Some(PickerStyle::BlindBox),
                tone: None,
                on_pick: Some(sample_action.clone()),
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "mg".into(),
            column: None,
            kind: ViewNodeKind::MediaGallery {
                data: "queries.photos".into(),
                media_field: "photo_id".into(),
                caption: Some("{{caption}}".into()),
                date_field: Some("ts".into()),
                columns: Some(3),
                on_tap: Some(sample_action.clone()),
                on_add: Some(sample_action),
                empty_state: Some(make_empty("mg_empty")),
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
    ];

    for mut node in nodes {
        let json = serde_json::to_string(&node).unwrap();
        let back: ViewNode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, node);
        assert!(!node.kind.type_name().is_empty());
        assert!(!node.kind.display_name_zh().is_empty());
        assert!(!node.kind.allowed_patch_fields().is_empty());

        let ids = node.collect_subtree_ids();
        if ids.len() > 1 {
            let child_id = ids[1].clone();
            assert!(node.find_node(&child_id).is_some());
            assert!(node.find_node_mut(&child_id).is_some());
        }
    }
}
