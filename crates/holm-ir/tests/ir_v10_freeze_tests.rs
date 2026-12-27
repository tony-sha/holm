use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::PathBuf;

use holm_ir::{
    apply_patch_bundle, parse_and_validate_theme_pack, ArtifactCanvasItem, ArtifactCheckItem,
    CreativeCanvasKind, CrossFilterSpec, IntervalTrackEntry, IslandIr, JarShape, LayoutFrameKind,
    LivingSceneKind, MicroAtomNode, NodeEmphasis, NodeGraphEdge, NodeGraphNode, NodeMotion,
    NodePattern, NodeShape, NodeSpan, NodeStyle, NodeSurface, PageArchetype, PatchBundle, PlotMark,
    ThemeChartGeometry, ThemeDividerStyle, ThemeElevationModel, ThemeProgressStyle, ThemeSpec,
    ThemeStyle, Tone, ViewNode, ViewNodeKind, IR_VERSION_V0_5, IR_VERSION_V1_0, IR_VERSION_V1_1,
    IR_VERSION_V1_2, MAX_MICRO_ATOM_CHILDREN, MAX_MICRO_ATOM_DEPTH, MAX_MICRO_ATOM_NODES,
    MAX_PEBBLES, MAX_THEME_PACK_BYTES, MAX_TONE_EXPR_LEN, STICKER_WHITELIST,
    THEME_PACK_SCHEMA_VERSION,
};
use serde_json::{json, Value};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("ir_v10_freeze")
        .join(name)
}

fn read_fixture(name: &str) -> String {
    let path = fixture_path(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn sample_action_binding() -> holm_ir::ActionBinding {
    holm_ir::ActionBinding {
        action: "noop".to_string(),
        params: Default::default(),
    }
}

fn make_node(id: &str, kind: ViewNodeKind) -> ViewNode {
    ViewNode {
        id: id.to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind,
    }
}

fn all_38_view_nodes() -> Vec<ViewNode> {
    let empty = || {
        Box::new(make_node(
            "e",
            ViewNodeKind::EmptyState {
                icon: None,
                title: "Empty".to_string(),
                subtitle: None,
                action: None,
                action_label: None,
                starter_prompts: None,
            },
        ))
    };

    vec![
        // 1. Skeleton & Container (4)
        make_node(
            "n01",
            ViewNodeKind::Page {
                title: "P".to_string(),
                subtitle: None,
                desktop_layout: None,
                archetype: Some(PageArchetype::HeroCockpit),
                layout_explicit: false,
                toolbar: Vec::new(),
                children: Vec::new(),
            },
        ),
        make_node(
            "n02",
            ViewNodeKind::Section {
                title: None,
                subtitle: None,
                variant: None,
                children: Vec::new(),
            },
        ),
        make_node(
            "n03",
            ViewNodeKind::VStack {
                spacing: None,
                alignment: None,
                children: Vec::new(),
            },
        ),
        make_node(
            "n04",
            ViewNodeKind::HStack {
                spacing: None,
                alignment: None,
                children: Vec::new(),
            },
        ),
        // 2. Metrics & Charts (3)
        make_node(
            "n05",
            ViewNodeKind::MetricGrid {
                columns: None,
                children: Vec::new(),
            },
        ),
        make_node(
            "n06",
            ViewNodeKind::MetricCard {
                label: "L".to_string(),
                value: "1".to_string(),
                subtitle: None,
                tone: None,
                variant: None,
                target: None,
                spark_data: None,
            },
        ),
        make_node(
            "n07",
            ViewNodeKind::Chart {
                chart_type: holm_ir::ChartType::Bar,
                data: "queries.x".to_string(),
                x: "x".to_string(),
                y: "y".to_string(),
                title: None,
                y_label: None,
                threshold_line: None,
                tone: None,
            },
        ),
        // 3. Data Streams & Text (4)
        make_node(
            "n08",
            ViewNodeKind::List {
                data: "queries.x".to_string(),
                item_template: Box::new(make_node(
                    "it",
                    ViewNodeKind::RecordRow {
                        title: "{{t}}".to_string(),
                        subtitle: None,
                        trailing: None,
                        badge: None,
                        tone: None,
                        progress: None,
                        on_tap: None,
                        variant: None,
                        card_layout: None,
                    },
                )),
                empty_state: empty(),
                on_delete: None,
                card_layout: None,
                sortable: false,
                sort_field: None,
                sortable_filter_state_key: None,
            },
        ),
        make_node(
            "n09",
            ViewNodeKind::RecordRow {
                title: "R".to_string(),
                subtitle: None,
                trailing: None,
                badge: None,
                tone: None,
                progress: None,
                on_tap: None,
                variant: None,
                card_layout: None,
            },
        ),
        make_node(
            "n10",
            ViewNodeKind::EmptyState {
                icon: None,
                title: "E".to_string(),
                subtitle: None,
                action: None,
                action_label: None,
                starter_prompts: None,
            },
        ),
        make_node(
            "n11",
            ViewNodeKind::Text {
                content: "T".to_string(),
                style: None,
                tone: None,
            },
        ),
        // 4. Interaction & Forms (9)
        make_node(
            "n12",
            ViewNodeKind::ActionChips {
                children: Vec::new(),
                custom_label: None,
                custom_form: None,
            },
        ),
        make_node(
            "n13",
            ViewNodeKind::ChipItem {
                label: "C".to_string(),
                icon: None,
                active: None,
                tone: None,
                action: sample_action_binding(),
            },
        ),
        make_node(
            "n14",
            ViewNodeKind::Button {
                label: "B".to_string(),
                icon: None,
                style: None,
                shortcut: None,
                disabled: None,
                action: sample_action_binding(),
            },
        ),
        make_node(
            "n15",
            ViewNodeKind::IconButton {
                icon: "plus".to_string(),
                label: "IB".to_string(),
                shortcut: None,
                disabled: None,
                action: sample_action_binding(),
            },
        ),
        make_node(
            "n16",
            ViewNodeKind::SearchBar {
                state_key: "q".to_string(),
                placeholder: None,
            },
        ),
        make_node(
            "n17",
            ViewNodeKind::ProgressBar {
                label: None,
                current: "1".to_string(),
                target: "2".to_string(),
                subtitle: None,
                show_percentage: None,
                tone: None,
            },
        ),
        make_node(
            "n18",
            ViewNodeKind::SegmentedControl {
                state_key: "seg".to_string(),
                label: None,
                options: Vec::new(),
            },
        ),
        make_node(
            "n19",
            ViewNodeKind::Form {
                entity: "item".to_string(),
                mode: holm_ir::FormMode::Create,
                record_id: None,
                submit_action: "save".to_string(),
                submit_label: None,
                children: Vec::new(),
                presentation: holm_ir::FormPresentation::Compact,
                collapsible: false,
                trigger_label: None,
                ai_assist_label: None,
                sample_prompts: None,
            },
        ),
        make_node(
            "n20",
            ViewNodeKind::FieldInput {
                field: "title".to_string(),
                label: "Title".to_string(),
                placeholder: None,
                input_style: holm_ir::FieldInputStyle::Auto,
                role: holm_ir::FieldInputRole::Default,
            },
        ),
        // 5. Time & Rhythm (3)
        make_node(
            "n21",
            ViewNodeKind::HeatmapGrid {
                data: "queries.x".to_string(),
                date_field: "d".to_string(),
                value_field: None,
                scale_max: None,
                days: None,
                title: None,
                tone: None,
                on_day_tap: None,
            },
        ),
        make_node(
            "n22",
            ViewNodeKind::LiveTimer {
                title: None,
                mode: holm_ir::TimerMode::Countdown,
                default_seconds: 60,
                preset_seconds: None,
                tone: None,
                on_complete: None,
            },
        ),
        make_node(
            "n23",
            ViewNodeKind::Timeline {
                data: "queries.x".to_string(),
                date_field: "d".to_string(),
                title: "TL".to_string(),
                subtitle: None,
                badge: None,
                media_field: None,
                tone: None,
                on_tap: None,
                empty_state: None,
                card_layout: None,
            },
        ),
        // 6. Space & Showcase (3)
        make_node(
            "n24",
            ViewNodeKind::CoverShelf {
                data: "queries.x".to_string(),
                title: "CS".to_string(),
                subtitle: None,
                cover_field: None,
                badge: None,
                progress: None,
                columns: None,
                tone: None,
                on_tap: None,
                empty_state: None,
                card_layout: None,
            },
        ),
        make_node(
            "n25",
            ViewNodeKind::KanbanBoard {
                data: "queries.x".to_string(),
                group_field: "status".to_string(),
                title: "KB".to_string(),
                subtitle: None,
                trailing: None,
                tone: None,
                on_move: sample_action_binding(),
                on_tap: None,
                card_layout: None,
            },
        ),
        make_node(
            "n26",
            ViewNodeKind::QuadrantBoard {
                data: "queries.x".to_string(),
                x_field: "x".to_string(),
                y_field: "y".to_string(),
                label: "QB".to_string(),
                x_min: None,
                x_max: None,
                y_min: None,
                y_max: None,
                quadrant_labels: None,
                tone: None,
                on_tap: None,
            },
        ),
        // 7. Gamify & Media v4 (3)
        make_node(
            "n27",
            ViewNodeKind::StampGrid {
                data: "queries.x".to_string(),
                date_field: "d".to_string(),
                title: None,
                target_count: None,
                stamp_icon: None,
                tone: None,
                on_stamp: None,
            },
        ),
        make_node(
            "n28",
            ViewNodeKind::RandomPicker {
                data: None,
                options: Some(vec!["a".to_string(), "b".to_string()]),
                label_field: None,
                title: None,
                button_label: None,
                style: None,
                tone: None,
                on_pick: None,
            },
        ),
        make_node(
            "n29",
            ViewNodeKind::MediaGallery {
                data: "queries.x".to_string(),
                media_field: "m".to_string(),
                caption: None,
                date_field: None,
                columns: None,
                on_tap: None,
                on_add: None,
                empty_state: None,
            },
        ),
        // 8. Rich Media & Tactile v5 (4)
        make_node(
            "n30",
            ViewNodeKind::ImagePinboard {
                data: "queries.x".to_string(),
                base_media_field: None,
                base_attachment_id: None,
                x_field: "x".to_string(),
                y_field: "y".to_string(),
                label: "IP".to_string(),
                note_field: None,
                tone_field: None,
                title: None,
                on_pin_tap: None,
                on_pin_add: None,
            },
        ),
        make_node(
            "n31",
            ViewNodeKind::Filmstrip {
                data: "queries.x".to_string(),
                media_field: "m".to_string(),
                date_field: "d".to_string(),
                caption: None,
                title: None,
                tone: None,
                on_tap: None,
            },
        ),
        make_node(
            "n32",
            ViewNodeKind::CompareSlider {
                data: None,
                media_field: None,
                before_media_field: None,
                after_media_field: None,
                before_text_field: None,
                after_text_field: None,
                before_label: None,
                after_label: None,
                date_field: None,
                title: None,
                allow_export_card: None,
            },
        ),
        make_node(
            "n33",
            ViewNodeKind::TactileDial {
                field: None,
                state_key: Some("dial".to_string()),
                label: "D".to_string(),
                min: 0.0,
                max: 10.0,
                step: 1.0,
                unit: None,
                tone: None,
                on_change: None,
            },
        ),
        // 9. IR v1.0 Sealed (5)
        make_node(
            "n34",
            ViewNodeKind::LayoutFrame {
                frame_kind: LayoutFrameKind::BentoGrid,
                columns: Some(2),
                state_key: None,
                data: None,
                tabs: Vec::new(),
                lenses: Vec::new(),
                snap: None,
                card_layout: None,
                children: Vec::new(),
            },
        ),
        make_node(
            "n35",
            ViewNodeKind::VisualPlot {
                mark: PlotMark::Band,
                data: "queries.x".to_string(),
                x: "x".to_string(),
                y: "y".to_string(),
                band_low: None,
                band_high: None,
                reference_lines: Vec::new(),
                annotations: Vec::new(),
                title: None,
                y_label: None,
                tone: None,
                cross_filter_key: None,
                on_select: None,
            },
        ),
        make_node(
            "n36",
            ViewNodeKind::PebbleJar {
                data: "queries.x".to_string(),
                label_field: "l".to_string(),
                value_field: None,
                date_field: None,
                tone_field: None,
                capacity: Some(MAX_PEBBLES as u16),
                jar_shape: Some(JarShape::Mason),
                title: None,
                shake_enabled: None,
                on_pebble_tap: None,
            },
        ),
        make_node(
            "n37",
            ViewNodeKind::LivingScene {
                scene_kind: LivingSceneKind::LiveVector,
                vector_preset: None,
                value_expr: None,
                max_expr: None,
                secondary_expr: None,
                diorama_rules: Vec::new(),
                title: None,
                caption: None,
                tone: None,
            },
        ),
        make_node(
            "n38",
            ViewNodeKind::CreativeCanvas {
                canvas_kind: CreativeCanvasKind::Moodboard,
                data: None,
                media_field: None,
                caption_field: None,
                x_field: None,
                y_field: None,
                angle_field: None,
                sticker_field: None,
                base_attachment_id: None,
                title: None,
                on_save_sketch: None,
                on_move_item: None,
            },
        ),
    ]
}

fn micro_atom_stats(node: &MicroAtomNode) -> (usize, usize, usize, BTreeSet<&'static str>) {
    let mut kinds = BTreeSet::new();
    let tag = match node {
        MicroAtomNode::Row { .. } => "row",
        MicroAtomNode::Col { .. } => "col",
        MicroAtomNode::MicroText { .. } => "micro_text",
        MicroAtomNode::MicroBadge { .. } => "micro_badge",
        MicroAtomNode::MicroMeter { .. } => "micro_meter",
        MicroAtomNode::MicroThumb { .. } => "micro_thumb",
        MicroAtomNode::MicroSpark { .. } => "micro_spark",
        MicroAtomNode::MicroSpacer { .. } => "micro_spacer",
    };
    kinds.insert(tag);
    match node {
        MicroAtomNode::Row { children, .. } | MicroAtomNode::Col { children, .. } => {
            let mut max_child_depth = 0;
            let mut max_branching = children.len();
            let mut total = 1;
            for child in children {
                let (cd, cb, ct, ck) = micro_atom_stats(child);
                max_child_depth = max_child_depth.max(cd);
                max_branching = max_branching.max(cb);
                total += ct;
                kinds.extend(ck);
            }
            (1 + max_child_depth, max_branching, total, kinds)
        }
        _ => (1, 0, 1, kinds),
    }
}

#[test]
fn freeze_view_node_kind_exact_38() {
    let expected: Vec<String> = serde_json::from_str(&read_fixture("view_node_kinds_38.json"))
        .expect("parse view_node_kinds_38.json");
    assert_eq!(expected.len(), 38, "frozen ViewNodeKind count must be 38");

    let nodes = all_38_view_nodes();
    assert_eq!(nodes.len(), 38);

    let mut actual = Vec::with_capacity(38);
    for node in &nodes {
        let encoded = serde_json::to_value(node).expect("serialize ViewNode");
        let serde_tag = encoded
            .get("type")
            .and_then(Value::as_str)
            .expect("ViewNode must have flattened type tag")
            .to_string();
        assert_eq!(serde_tag, node.kind.type_name());
        actual.push(serde_tag);

        // Roundtrip every single one of the 38 primitives.
        let decoded: ViewNode = serde_json::from_value(encoded).expect("deserialize ViewNode");
        assert_eq!(&decoded, node);
    }

    assert_eq!(actual, expected);
    assert_eq!(actual.iter().collect::<BTreeSet<_>>().len(), 38);
}

#[test]
fn freeze_view_node_kind_exact_41_additive() {
    assert_eq!(IR_VERSION_V1_1, "1.1");
    let expected: Vec<String> = serde_json::from_str(&read_fixture("view_node_kinds_41.json"))
        .expect("parse view_node_kinds_41.json");
    assert_eq!(expected.len(), 41, "IR v1.1 ViewNodeKind count must be 41");

    let mut nodes = all_38_view_nodes();
    nodes.push(make_node(
        "n39",
        ViewNodeKind::CodeDiff {
            title: Some("Diff".to_string()),
            file_path: Some("src/main.rs".to_string()),
            language: Some("rust".to_string()),
            view_mode: Some("unified".to_string()),
            source_query: None,
            diff_text: Some("+let ok = true;".to_string()),
            before_text: None,
            after_text: None,
            diff_field: None,
            before_field: None,
            after_field: None,
            file_path_field: None,
            language_field: None,
            max_lines: Some(120),
            empty_message: None,
        },
    ));
    nodes.push(make_node(
        "n40",
        ViewNodeKind::LogStream {
            title: Some("Logs".to_string()),
            source_query: None,
            entries: Vec::new(),
            raw_log: Some("[INFO] ready".to_string()),
            log_field: None,
            timestamp_field: None,
            level_field: None,
            group_field: None,
            message_field: None,
            detail_field: None,
            default_collapsed: Some(false),
            show_level_filter: Some(true),
            max_lines: Some(200),
            empty_message: None,
        },
    ));
    nodes.push(make_node(
        "n41",
        ViewNodeKind::JsonTree {
            title: Some("Payload".to_string()),
            source_query: None,
            json_field: None,
            json_text: Some("{\"ok\":true}".to_string()),
            initial_expand_depth: Some(2),
            searchable: Some(true),
            max_nodes: Some(200),
            empty_message: None,
        },
    ));
    assert_eq!(nodes.len(), 41);

    let mut actual = Vec::with_capacity(41);
    for node in &nodes {
        let encoded = serde_json::to_value(node).expect("serialize ViewNode");
        let serde_tag = encoded
            .get("type")
            .and_then(Value::as_str)
            .expect("ViewNode must have flattened type tag")
            .to_string();
        assert_eq!(serde_tag, node.kind.type_name());
        actual.push(serde_tag);

        let decoded: ViewNode = serde_json::from_value(encoded).expect("deserialize ViewNode");
        assert_eq!(&decoded, node);
    }

    assert_eq!(actual, expected);
    assert_eq!(actual.iter().collect::<BTreeSet<_>>().len(), 41);
    // Original 38 tags remain preserved in exact order.
    let v10: Vec<String> = serde_json::from_str(&read_fixture("view_node_kinds_38.json"))
        .expect("parse view_node_kinds_38.json");
    assert_eq!(&actual[..38], v10.as_slice());
}

#[test]
fn freeze_view_node_kind_exact_44_additive() {
    assert_eq!(IR_VERSION_V1_2, "1.2");
    let expected: Vec<String> = serde_json::from_str(&read_fixture("view_node_kinds_44.json"))
        .expect("parse view_node_kinds_44.json");
    assert_eq!(expected.len(), 44, "IR v1.2 ViewNodeKind count must be 44");

    let mut nodes = all_38_view_nodes();
    nodes.push(make_node(
        "n39",
        ViewNodeKind::CodeDiff {
            title: Some("Diff".to_string()),
            file_path: Some("src/main.rs".to_string()),
            language: Some("rust".to_string()),
            view_mode: Some("unified".to_string()),
            source_query: None,
            diff_text: Some("+let ok = true;".to_string()),
            before_text: None,
            after_text: None,
            diff_field: None,
            before_field: None,
            after_field: None,
            file_path_field: None,
            language_field: None,
            max_lines: Some(120),
            empty_message: None,
        },
    ));
    nodes.push(make_node(
        "n40",
        ViewNodeKind::LogStream {
            title: Some("Logs".to_string()),
            source_query: None,
            entries: Vec::new(),
            raw_log: Some("[INFO] ready".to_string()),
            log_field: None,
            timestamp_field: None,
            level_field: None,
            group_field: None,
            message_field: None,
            detail_field: None,
            default_collapsed: Some(false),
            show_level_filter: Some(true),
            max_lines: Some(200),
            empty_message: None,
        },
    ));
    nodes.push(make_node(
        "n41",
        ViewNodeKind::JsonTree {
            title: Some("Payload".to_string()),
            source_query: None,
            json_field: None,
            json_text: Some("{\"ok\":true}".to_string()),
            initial_expand_depth: Some(2),
            searchable: Some(true),
            max_nodes: Some(200),
            empty_message: None,
        },
    ));
    nodes.push(make_node(
        "n42",
        ViewNodeKind::ArtifactCanvas {
            title: Some("Visual QA".to_string()),
            mode: Some("compare".to_string()),
            items: vec![ArtifactCanvasItem {
                id: "shot_1".to_string(),
                label: "Main view".to_string(),
                attachment_id: None,
                local_image_path: Some("/var/tmp/holm-qa/shot1.png".to_string()),
                before_attachment_id: None,
                before_local_image_path: Some("/var/tmp/holm-qa/shot1_before.png".to_string()),
                before_label: Some("Before".to_string()),
                after_label: Some("After".to_string()),
                caption: Some("Header alignment".to_string()),
            }],
            checks: vec![ArtifactCheckItem {
                id: "chk_contrast".to_string(),
                label: "Contrast AA".to_string(),
                status: "pass".to_string(),
                detail: Some("7.2:1".to_string()),
            }],
            allow_pin_annotations: Some(true),
            empty_message: None,
        },
    ));
    nodes.push(make_node(
        "n43",
        ViewNodeKind::NodeGraph {
            title: Some("Architecture".to_string()),
            layout: Some("dag".to_string()),
            direction: Some("lr".to_string()),
            nodes: vec![
                NodeGraphNode {
                    id: "cli".to_string(),
                    label: "holm-cli".to_string(),
                    subtitle: Some("MCP server".to_string()),
                    group: Some("Control".to_string()),
                    status: Some("healthy".to_string()),
                    detail: None,
                    badges: vec!["stdio".to_string()],
                },
                NodeGraphNode {
                    id: "ui".to_string(),
                    label: "HolmKit".to_string(),
                    subtitle: Some("SwiftUI".to_string()),
                    group: Some("Surface".to_string()),
                    status: Some("active".to_string()),
                    detail: None,
                    badges: Vec::new(),
                },
            ],
            edges: vec![NodeGraphEdge {
                from: "cli".to_string(),
                to: "ui".to_string(),
                label: Some("SQLite".to_string()),
                style: Some("solid".to_string()),
            }],
            selectable: Some(true),
            empty_message: None,
        },
    ));
    nodes.push(make_node(
        "n44",
        ViewNodeKind::IntervalTrack {
            title: Some("Execution Trace".to_string()),
            mode: Some("waterfall".to_string()),
            total_ms: Some(1200),
            unit_label: Some("ms".to_string()),
            intervals: vec![IntervalTrackEntry {
                id: "span_root".to_string(),
                parent_id: None,
                lane: Some("pipeline".to_string()),
                label: "Verify".to_string(),
                start_ms: 0,
                duration_ms: 950,
                status: Some("ok".to_string()),
                metric_badge: Some("950ms".to_string()),
                detail: None,
            }],
            empty_message: None,
        },
    ));
    assert_eq!(nodes.len(), 44);

    let mut actual = Vec::with_capacity(44);
    for node in &nodes {
        let encoded = serde_json::to_value(node).expect("serialize ViewNode");
        let serde_tag = encoded
            .get("type")
            .and_then(Value::as_str)
            .expect("ViewNode must have flattened type tag")
            .to_string();
        assert_eq!(serde_tag, node.kind.type_name());
        actual.push(serde_tag);

        let decoded: ViewNode = serde_json::from_value(encoded).expect("deserialize ViewNode");
        assert_eq!(&decoded, node);
    }

    assert_eq!(actual, expected);
    assert_eq!(actual.iter().collect::<BTreeSet<_>>().len(), 44);
    let v11: Vec<String> = serde_json::from_str(&read_fixture("view_node_kinds_41.json"))
        .expect("parse view_node_kinds_41.json");
    assert_eq!(&actual[..41], v11.as_slice());
}

#[test]
fn freeze_v05_legacy_seeds_roundtrip() {
    let root = repo_root();
    assert_eq!(IR_VERSION_V0_5, "0.5");

    let fixtures_dir = root
        .join("crates")
        .join("holm-ir")
        .join("tests")
        .join("fixtures")
        .join("ir_v10_freeze");
    for seed in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
        let path = fixtures_dir.join(format!("{seed}.v05.json"));
        let raw = fs::read_to_string(&path).expect("read legacy v0.5 seed fixture");
        let ir: IslandIr = serde_json::from_str(&raw).expect("parse legacy v0.5 seed fixture");
        assert_eq!(
            ir.ir_version, IR_VERSION_V0_5,
            "v0.5 fixture {seed} must stay 0.5"
        );

        let reencoded = serde_json::to_string(&ir).expect("re-encode legacy seed fixture");
        let roundtripped: IslandIr =
            serde_json::from_str(&reencoded).expect("re-parse legacy seed fixture");
        assert_eq!(roundtripped, ir, "v0.5 fixture {seed} roundtrip drift");
    }

    let specs_dir = root.join("site").join("gallery").join("specs");
    let classic_slugs = [
        "reading_notes",
        "monthly_budget",
        "fitness_pr",
        "caffeine_rhythm",
        "minimal_habits",
        "sub_manager",
        "mood_pixels",
        "focus_pomodoro",
        "quarterly_board",
        "dinner_wheel",
        "vinyl_shelf",
        "retro_photo_log",
    ];
    for slug in classic_slugs {
        for lang in ["en", "zh"] {
            let path = specs_dir.join(format!("{slug}.{lang}.json"));
            let raw = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("missing classic spec {}: {e}", path.display()));
            let ir: IslandIr = serde_json::from_str(&raw)
                .unwrap_or_else(|e| panic!("parse classic spec {}: {e}", path.display()));
            assert_eq!(
                ir.ir_version, IR_VERSION_V0_5,
                "classic spec {slug}.{lang} must remain 0.5"
            );
            let roundtripped: IslandIr =
                serde_json::from_value(serde_json::to_value(&ir).expect("to_value"))
                    .expect("from_value");
            assert_eq!(roundtripped, ir, "classic spec {slug}.{lang} drift");
        }
    }
}

#[test]
fn freeze_v10_all_new_primitives_canonical_json() {
    assert_eq!(IR_VERSION_V1_0, "1.0");
    assert_eq!(MAX_TONE_EXPR_LEN, 256);
    assert_eq!(MAX_PEBBLES, 60);
    assert_eq!(MAX_MICRO_ATOM_DEPTH, 3);
    assert_eq!(MAX_MICRO_ATOM_CHILDREN, 6);
    assert_eq!(MAX_MICRO_ATOM_NODES, 16);

    let raw = read_fixture("v10_full_feature_ir.json");
    let ir: IslandIr = serde_json::from_str(&raw).expect("parse v10_full_feature_ir.json");
    assert_eq!(ir.ir_version, IR_VERSION_V1_0);

    // Byte-for-byte canonical roundtrip check.
    let expected_val: Value = serde_json::from_str(&raw).expect("parse fixture as Value");
    let actual_val: Value = serde_json::to_value(&ir).expect("serialize IR to Value");
    assert_eq!(
        actual_val, expected_val,
        "v10_full_feature_ir.json drifted from Rust serde canonical layout"
    );

    // Verify all 5 PageArchetype variants are covered.
    let mut archetypes = HashSet::new();
    for view in ir.views.values() {
        if let ViewNodeKind::Page {
            archetype: Some(a), ..
        } = &view.kind
        {
            archetypes.insert(*a);
        }
    }
    assert_eq!(
        archetypes,
        HashSet::from([
            PageArchetype::HeroCockpit,
            PageArchetype::EditorialMagazine,
            PageArchetype::ArtifactCard,
            PageArchetype::JourneyPath,
            PageArchetype::WorkbenchSplit,
        ])
    );

    // Verify all 6 NodeStyle enum axes + row_span roundtrip.
    let surfaces = [
        NodeSurface::Inherit,
        NodeSurface::Card,
        NodeSurface::Tinted,
        NodeSurface::Translucent,
        NodeSurface::Outlined,
        NodeSurface::Inverted,
    ];
    let emphases = [
        NodeEmphasis::Subtle,
        NodeEmphasis::Default,
        NodeEmphasis::Elevated,
        NodeEmphasis::Hero,
    ];
    let shapes = [
        NodeShape::ThemeDefault,
        NodeShape::Sharp,
        NodeShape::Rounded,
        NodeShape::Pill,
        NodeShape::Chamfer,
    ];
    let spans = [NodeSpan::One, NodeSpan::Two, NodeSpan::Full];
    let patterns = [
        NodePattern::None,
        NodePattern::Dots,
        NodePattern::Grid,
        NodePattern::Diagonal,
        NodePattern::PaperGrain,
        NodePattern::LinenWeave,
        NodePattern::HalftoneSoft,
        NodePattern::TerrazzoSubtle,
    ];
    let motions = [
        NodeMotion::None,
        NodeMotion::Spring,
        NodeMotion::Float,
        NodeMotion::Pulse,
    ];
    for i in 0..8 {
        let style = NodeStyle {
            surface: surfaces[i % surfaces.len()],
            emphasis: emphases[i % emphases.len()],
            shape: shapes[i % shapes.len()],
            span: spans[i % spans.len()],
            row_span: Some((i % 3 + 1) as u8),
            pattern: patterns[i % patterns.len()],
            motion: motions[i % motions.len()],
        };
        let rt: NodeStyle =
            serde_json::from_value(serde_json::to_value(&style).expect("serialize NodeStyle"))
                .expect("deserialize NodeStyle");
        assert_eq!(rt, style);
    }

    // Verify MicroAtomNode card_layout covers all 2 containers + 6 leaves within caps.
    let lens = ir.views["home"]
        .find_node("frame_lens")
        .expect("frame_lens exists");
    let ViewNodeKind::LayoutFrame {
        card_layout: Some(card_layout),
        ..
    } = &lens.kind
    else {
        panic!("frame_lens must have card_layout");
    };
    let (depth, branching, total, kinds) = micro_atom_stats(card_layout);
    assert_eq!(depth, 3);
    assert!(branching <= MAX_MICRO_ATOM_CHILDREN);
    assert!(total <= MAX_MICRO_ATOM_NODES);
    assert_eq!(
        kinds,
        BTreeSet::from([
            "row",
            "col",
            "micro_text",
            "micro_badge",
            "micro_meter",
            "micro_thumb",
            "micro_spark",
            "micro_spacer",
        ])
    );

    // Verify all 12 ThemeStyle presets resolve non-auto 4-axis morphology cleanly.
    let theme = ir.theme.as_ref().expect("theme present");
    assert_eq!(theme.progress_style, ThemeProgressStyle::Ticks);
    assert_eq!(theme.divider_style, ThemeDividerStyle::Dotted);
    assert_eq!(theme.chart_geometry, ThemeChartGeometry::Crisp);
    assert_eq!(theme.elevation_model, ThemeElevationModel::Flat);

    for style in [
        ThemeStyle::Native,
        ThemeStyle::EditorialPaper,
        ThemeStyle::SwissBrutal,
        ThemeStyle::CyberTelemetry,
        ThemeStyle::BentoGlass,
        ThemeStyle::EinkMono,
        ThemeStyle::WashiJournal,
        ThemeStyle::RetroArcade,
        ThemeStyle::FilmStudio,
        ThemeStyle::BotanicalZen,
        ThemeStyle::BlueprintArch,
        ThemeStyle::WarmClay,
    ] {
        let resolved = ThemeSpec {
            style,
            ..ThemeSpec::default()
        }
        .resolved_morphology();
        assert_ne!(resolved.progress_style, ThemeProgressStyle::Auto);
        assert_ne!(resolved.divider_style, ThemeDividerStyle::Auto);
        assert_ne!(resolved.chart_geometry, ThemeChartGeometry::Auto);
        assert_ne!(resolved.elevation_model, ThemeElevationModel::Auto);
    }

    // Verify tone_expr canonical mapping.
    assert_eq!(Tone::from_expr_str("neutral"), Some(Tone::Neutral));
    assert_eq!(Tone::from_expr_str("accent"), Some(Tone::Accent));
    assert_eq!(Tone::from_expr_str("positive"), Some(Tone::Positive));
    assert_eq!(Tone::from_expr_str("warning"), Some(Tone::Warning));
    assert_eq!(Tone::from_expr_str("critical"), Some(Tone::Danger));
    assert_eq!(Tone::from_expr_str("danger"), Some(Tone::Danger));
    assert_eq!(Tone::from_expr_str("unknown"), None);
}

#[test]
fn freeze_patch_bundle_v10_roundtrip() {
    let base_ir: IslandIr =
        serde_json::from_str(&read_fixture("v10_full_feature_ir.json")).expect("parse base IR");
    let raw_bundle = read_fixture("patch_bundle_v10.json");
    let bundle: PatchBundle = serde_json::from_str(&raw_bundle).expect("parse patch bundle");

    let expected_val: Value = serde_json::from_str(&raw_bundle).expect("parse bundle Value");
    let actual_val: Value = serde_json::to_value(&bundle).expect("serialize bundle Value");
    assert_eq!(actual_val, expected_val);

    let patched = apply_patch_bundle(&base_ir, &bundle).expect("apply v1.0 patch bundle");
    let jar = patched.views["home"]
        .find_node("inserted_jar")
        .expect("inserted_jar present");
    assert_eq!(jar.column, Some(holm_ir::DesktopColumn::Full));
    assert_eq!(jar.tone_expr.as_deref(), Some("critical"));
    let style = jar.node_style.as_ref().expect("node_style present");
    assert_eq!(style.surface, NodeSurface::Outlined);
    assert_eq!(style.emphasis, NodeEmphasis::Hero);
    assert_eq!(style.shape, NodeShape::Pill);
    assert_eq!(style.span, NodeSpan::Full);
    assert_eq!(style.row_span, Some(1));
    assert_eq!(style.pattern, NodePattern::TerrazzoSubtle);
    assert_eq!(style.motion, NodeMotion::Pulse);
    assert!(matches!(
        jar.cross_filter,
        Some(CrossFilterSpec::Target { ref channel, ref match_field })
            if channel == "category" && match_field == "tag"
    ));
}

#[test]
fn freeze_theme_pack_v1_contract() {
    assert_eq!(THEME_PACK_SCHEMA_VERSION, "holm.theme-pack/v1");
    assert_eq!(MAX_THEME_PACK_BYTES, 16 * 1024);

    let valid_raw = read_fixture("theme_pack_v1_valid.json");
    let pack = parse_and_validate_theme_pack(&valid_raw).expect("valid theme pack");
    assert_eq!(pack.pack_id, "v10_freeze_palette");

    // Reject unknown fields (deny_unknown_fields).
    let mut unknown_val: Value = serde_json::from_str(&valid_raw).unwrap();
    unknown_val["custom_css"] = json!("body { color: red; }");
    assert!(parse_and_validate_theme_pack(&unknown_val.to_string()).is_err());

    // Reject non-#RRGGBB hex value.
    let mut bad_hex: Value = serde_json::from_str(&valid_raw).unwrap();
    bad_hex["palette"]["light"]["accent"] = json!("#2E6A43FF");
    assert!(parse_and_validate_theme_pack(&bad_hex.to_string()).is_err());

    // Reject WCAG contrast < 4.5:1.
    let mut low_contrast: Value = serde_json::from_str(&valid_raw).unwrap();
    low_contrast["palette"]["dark"]["text_primary"] = json!("#333333");
    assert!(parse_and_validate_theme_pack(&low_contrast.to_string()).is_err());

    // Reject payload over 16 KiB.
    let oversized = " ".repeat(MAX_THEME_PACK_BYTES + 1);
    assert!(parse_and_validate_theme_pack(&oversized).is_err());
}

#[test]
fn freeze_sticker_whitelist_24() {
    let expected = [
        "sticker_washi_mint",
        "sticker_washi_kraft",
        "sticker_seal_wax",
        "sticker_star_spark",
        "sticker_coffee_bean",
        "sticker_leaf_pressed",
        "sticker_paperclip",
        "sticker_pushpin_red",
        "sticker_tape_grid",
        "sticker_stamp_ok",
        "sticker_moon_crescent",
        "sticker_sun_sketch",
        "sticker_heart_doodle",
        "sticker_bolt_ink",
        "sticker_book_mini",
        "sticker_note_corner",
        "sticker_arrow_curl",
        "sticker_award_ribbon",
        "sticker_drop_dew",
        "sticker_flower_daisy",
        "sticker_mountain_peak",
        "sticker_wave_line",
        "sticker_clock_mini",
        "sticker_cat_paw",
    ];
    assert!(
        STICKER_WHITELIST.len() >= 24,
        "sticker whitelist must never shrink below 24"
    );
    assert_eq!(
        &STICKER_WHITELIST[..24],
        &expected[..],
        "first 24 sticker IDs are frozen and must not be renamed or reordered"
    );
}

#[test]
fn freeze_island_ir_embedded_in_oplog_payload() {
    let raw = read_fixture("v10_full_feature_ir.json");
    let ir: IslandIr = serde_json::from_str(&raw).expect("parse IR");
    let payload = json!({
        "rev_id": "01J00000000000000000000000",
        "parent_rev_id": null,
        "schema_rev": 1,
        "ir_json": serde_json::to_string(&ir).expect("encode ir_json"),
        "summary": "freeze test",
        "created_at": 1_797_480_000_000_i64
    });
    let wire = serde_json::to_string(&payload).expect("encode oplog payload");
    let decoded_payload: Value = serde_json::from_str(&wire).expect("decode oplog payload");
    let decoded_ir_json = decoded_payload["ir_json"].as_str().expect("ir_json string");
    let decoded_ir: IslandIr = serde_json::from_str(decoded_ir_json).expect("decode embedded IR");
    assert_eq!(decoded_ir, ir);
}
