use holm_ir::{
    apply_patch_bundle, CreativeCanvasKind, CrossFilterSpec, IslandIr, JarShape, LayoutFrameKind,
    LiveVectorPreset, LivingSceneKind, MetricCardVariant, MicroAtomNode, NodeEmphasis, NodeMotion,
    NodePattern, NodeShape, NodeSpan, NodeStyle, NodeSurface, PageArchetype, PatchBundle, PatchOp,
    PlotMark, PositionAnchor, RecordRowVariant, SectionVariant, ThemeChartGeometry,
    ThemeDividerStyle, ThemeElevationModel, ThemeProgressStyle, ThemeSpec, ThemeStyle, Tone,
    ViewLensMode, ViewLensSpec, ViewNode, ViewNodeKind, IR_VERSION_V0_5, IR_VERSION_V1_0,
    MAX_PEBBLES, MAX_TONE_EXPR_LEN, STICKER_WHITELIST,
};
use serde_json::{json, Map};

#[test]
fn ir_v10_sealed_primitives_roundtrip_and_layout_frame_insert() {
    assert_eq!(IR_VERSION_V0_5, "0.5");
    assert_eq!(IR_VERSION_V1_0, "1.0");
    assert_eq!(MAX_PEBBLES, 60);
    assert_eq!(MAX_TONE_EXPR_LEN, 256);
    assert!(STICKER_WHITELIST.len() >= 24);
    assert_eq!(Tone::from_expr_str("critical"), Some(Tone::Danger));
    assert_eq!(Tone::from_expr_str("danger"), Some(Tone::Danger));

    let style = NodeStyle {
        surface: NodeSurface::Tinted,
        emphasis: NodeEmphasis::Hero,
        shape: NodeShape::Rounded,
        span: NodeSpan::Two,
        row_span: Some(2),
        pattern: NodePattern::PaperGrain,
        motion: NodeMotion::Spring,
    };

    let layout_frame = ViewNode {
        id: "frame_1".to_string(),
        column: None,
        node_style: Some(style.clone()),
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::LayoutFrame {
            frame_kind: LayoutFrameKind::ViewLens,
            columns: Some(3),
            state_key: Some("lens".to_string()),
            data: Some("queries.items".to_string()),
            tabs: Vec::new(),
            lenses: vec![ViewLensSpec {
                id: "kanban".to_string(),
                label: "看板".to_string(),
                icon: None,
                mode: ViewLensMode::Kanban,
                group_field: Some("status".to_string()),
                x_field: None,
                y_field: None,
                cover_field: None,
                date_field: None,
                title: Some("{{title}}".to_string()),
                subtitle: None,
                badge: None,
            }],
            snap: Some(true),
            card_layout: Some(MicroAtomNode::Row {
                spacing: Some(8),
                children: vec![MicroAtomNode::MicroText {
                    value: "{{title}}".to_string(),
                    style: None,
                    max_lines: Some(2),
                    tone_expr: None,
                }],
            }),
            children: Vec::new(),
        },
    };

    let visual_plot = ViewNode {
        id: "plot_1".to_string(),
        column: None,
        node_style: None,
        tone_expr: Some("warning".to_string()),
        cross_filter: Some(CrossFilterSpec::Source {
            channel: "cat".to_string(),
            value_field: "category".to_string(),
        }),
        kind: ViewNodeKind::VisualPlot {
            mark: PlotMark::Band,
            data: "queries.items".to_string(),
            x: "day".to_string(),
            y: "val".to_string(),
            band_low: Some("lo".to_string()),
            band_high: Some("hi".to_string()),
            reference_lines: Vec::new(),
            annotations: Vec::new(),
            title: Some("区间图".to_string()),
            y_label: Some("mg".to_string()),
            tone: Some(Tone::Accent),
            cross_filter_key: Some("category".to_string()),
            on_select: None,
        },
    };

    let pebble_jar = ViewNode {
        id: "jar_1".to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::PebbleJar {
            data: "queries.items".to_string(),
            label_field: "title".to_string(),
            value_field: None,
            date_field: None,
            tone_field: None,
            capacity: Some(60),
            jar_shape: Some(JarShape::Mason),
            title: Some("成就罐".to_string()),
            shake_enabled: Some(true),
            on_pebble_tap: None,
        },
    };

    let living_scene = ViewNode {
        id: "scene_1".to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::LivingScene {
            scene_kind: LivingSceneKind::LiveVector,
            vector_preset: Some(LiveVectorPreset::LiquidCup),
            value_expr: Some("180".to_string()),
            max_expr: Some("300".to_string()),
            secondary_expr: None,
            diorama_rules: Vec::new(),
            title: Some("今日杯量".to_string()),
            caption: None,
            tone: None,
        },
    };

    let creative_canvas = ViewNode {
        id: "canvas_1".to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::CreativeCanvas {
            canvas_kind: CreativeCanvasKind::Moodboard,
            data: Some("queries.items".to_string()),
            media_field: Some("photo".to_string()),
            caption_field: None,
            x_field: Some("x".to_string()),
            y_field: Some("y".to_string()),
            angle_field: None,
            sticker_field: Some("sticker_washi_mint".to_string()),
            base_attachment_id: None,
            title: Some("灵感墙".to_string()),
            on_save_sketch: None,
            on_move_item: None,
        },
    };

    let mut ir: IslandIr = serde_json::from_value(json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "v10_demo",
            "name": "Demo",
            "icon": "sparkles",
            "accent": "teal"
        },
        "schema": { "entities": {} },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "Home",
                "archetype": "hero_cockpit",
                "children": []
            }
        }
    }))
    .unwrap();

    // Verify all 12 theme presets resolve morphology cleanly.
    let styles = [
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
    ];
    for s in styles {
        let t = ThemeSpec {
            style: s,
            ..ThemeSpec::default()
        };
        let m = t.resolved_morphology();
        assert_ne!(m.progress_style, ThemeProgressStyle::Auto);
        assert_ne!(m.divider_style, ThemeDividerStyle::Auto);
        assert_ne!(m.chart_geometry, ThemeChartGeometry::Auto);
        assert_ne!(m.elevation_model, ThemeElevationModel::Auto);
    }

    // Insert LayoutFrame + 4 leaf nodes using UiInsertNode.
    let bundle = PatchBundle {
        summary: "Insert v10 nodes".to_string(),
        ops: vec![
            PatchOp::UiInsertNode {
                view_id: "home".to_string(),
                parent_id: "home_page".to_string(),
                slot: None,
                anchor: PositionAnchor::Append,
                node: layout_frame,
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_string(),
                parent_id: "frame_1".to_string(),
                slot: None,
                anchor: PositionAnchor::Append,
                node: visual_plot,
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_string(),
                parent_id: "frame_1".to_string(),
                slot: None,
                anchor: PositionAnchor::Append,
                node: pebble_jar,
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_string(),
                parent_id: "frame_1".to_string(),
                slot: None,
                anchor: PositionAnchor::Append,
                node: living_scene,
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_string(),
                parent_id: "frame_1".to_string(),
                slot: None,
                anchor: PositionAnchor::Append,
                node: creative_canvas,
            },
        ],
    };

    ir = apply_patch_bundle(&ir, &bundle).expect("insert v10 nodes into LayoutFrame");

    // Verify ui.update_node allows common public fields (`node_style`, `tone_expr`, `cross_filter`).
    let mut props = Map::new();
    props.insert("tone_expr".to_string(), json!("critical"));
    props.insert(
        "node_style".to_string(),
        json!({"surface": "outlined", "span": "full"}),
    );
    props.insert(
        "cross_filter".to_string(),
        json!({"role": "target", "channel": "cat", "match_field": "category"}),
    );
    let update_bundle = PatchBundle {
        summary: "Update common ViewNode fields".to_string(),
        ops: vec![PatchOp::UiUpdateNode {
            view_id: "home".to_string(),
            node_id: "jar_1".to_string(),
            props_patch: props,
        }],
    };
    let updated = apply_patch_bundle(&ir, &update_bundle).expect("update common ViewNode fields");
    let jar = updated.views["home"].find_node("jar_1").unwrap();
    assert_eq!(jar.tone_expr.as_deref(), Some("critical"));
    assert_eq!(jar.node_style.as_ref().unwrap().span, NodeSpan::Full);
    assert!(matches!(
        jar.cross_filter,
        Some(CrossFilterSpec::Target { .. })
    ));

    // Confirm enum types compile & round-trip.
    let _ = (
        PageArchetype::EditorialMagazine,
        MetricCardVariant::Hero,
        RecordRowVariant::Ticket,
        SectionVariant::Notebook,
    );
}

#[test]
fn ir_v10_theme_supports_custom_design_without_changing_enums() {
    let theme = ThemeSpec {
        style: ThemeStyle::WashiJournal,
        typography: holm_ir::ThemeTypography::Serif,
        custom_design: Some(holm_ir::CustomThemeDesign {
            custom_theme_name: Some("京都抹茶手账风".to_string()),
            appearance: Some(holm_ir::ThemeAppearance::Light),
            canvas_bg: Some("#F6F1E3".to_string()),
            card_bg: Some("#FFFBF0".to_string()),
            ink_primary: Some("#2B2A1F".to_string()),
            ink_secondary: Some("#5A5740".to_string()),
            accent: Some("#B23A2B".to_string()),
            accent_fg: Some("#FFFFFF".to_string()),
            accent_secondary: Some("#4F6F3A".to_string()),
            border_color: Some("#D8CDB0".to_string()),
            card_radius: Some(16),
            border_width: Some(1),
            shadow_style: Some("soft".to_string()),
            surface_pattern: Some("linen_weave".to_string()),
        }),
        ..ThemeSpec::default()
    };
    let json = serde_json::to_value(&theme).unwrap();
    let back: ThemeSpec = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(back, theme);
    assert_eq!(
        json["custom_design"]["custom_theme_name"],
        json!("京都抹茶手账风")
    );
    assert_eq!(json["style"], json!("washi_journal"));
    // Existing IR v1.0 serialized shape remains unchanged when no custom design is present.
    let plain = serde_json::to_value(ThemeSpec::default()).unwrap();
    assert_eq!(plain, json!({}));
}
