use holm_ir::{
    apply_patch_bundle, CustomThemeDesign, IslandIr, PatchBundle, PatchErrorCode, PatchOp,
    ThemeAppearance, ThemePackModePalette, ThemePackPalette, ThemeSpec, ViewNode, ViewNodeKind,
    IR_VERSION_V0_5,
};
use serde_json::{json, Map, Value};

#[test]
fn v050_new_primitives_roundtrip_and_exhaustive_methods() {
    assert_eq!(IR_VERSION_V0_5, "0.5");

    let nodes = vec![
        ViewNode {
            id: "pinboard_1".to_string(),
            column: None,
            kind: ViewNodeKind::ImagePinboard {
                data: "queries.pins".to_string(),
                base_media_field: None,
                base_attachment_id: None,
                x_field: "px".to_string(),
                y_field: "py".to_string(),
                label: "{{title}}".to_string(),
                note_field: Some("note".to_string()),
                tone_field: None,
                title: Some("平面图".to_string()),
                on_pin_tap: None,
                on_pin_add: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "filmstrip_1".to_string(),
            column: None,
            kind: ViewNodeKind::Filmstrip {
                data: "queries.photos".to_string(),
                media_field: "photo".to_string(),
                date_field: "taken_at".to_string(),
                caption: Some("{{title}}".to_string()),
                title: Some("时光胶片".to_string()),
                tone: None,
                on_tap: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "compare_1".to_string(),
            column: None,
            kind: ViewNodeKind::CompareSlider {
                data: Some("queries.pairs".to_string()),
                media_field: None,
                before_media_field: Some("before_img".to_string()),
                after_media_field: Some("after_img".to_string()),
                before_text_field: None,
                after_text_field: None,
                before_label: Some("前".to_string()),
                after_label: Some("后".to_string()),
                date_field: None,
                title: Some("前后对比".to_string()),
                allow_export_card: Some(true),
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
        ViewNode {
            id: "dial_1".to_string(),
            column: None,
            kind: ViewNodeKind::TactileDial {
                field: None,
                state_key: Some("goal".to_string()),
                label: "目标".to_string(),
                min: 0.0,
                max: 100.0,
                step: 5.0,
                unit: Some("%".to_string()),
                tone: None,
                on_change: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
    ];

    let mut root = ViewNode {
        id: "home_page".to_string(),
        column: None,
        kind: ViewNodeKind::Page {
            title: "Home".to_string(),
            subtitle: None,
            desktop_layout: None,
            toolbar: Vec::new(),
            children: nodes,
            archetype: None,
            layout_explicit: false,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    };

    let expected = [
        ("pinboard_1", "image_pinboard", "图钉标注板", Some("平面图")),
        ("filmstrip_1", "filmstrip", "时间胶片", Some("时光胶片")),
        (
            "compare_1",
            "compare_slider",
            "前后对比滑块",
            Some("前后对比"),
        ),
        ("dial_1", "tactile_dial", "刻度旋钮", Some("目标")),
    ];

    for (id, type_name, zh, label) in expected {
        let found = root.find_node_mut(id).expect("find_node_mut");
        assert_eq!(found.kind.type_name(), type_name);
        assert_eq!(found.kind.display_name_zh(), zh);
        assert_eq!(found.display_label(), label);
        assert!(found.all_child_nodes().is_empty());
        assert!(!found.kind.allowed_patch_fields().is_empty());
        let encoded = serde_json::to_string(found).expect("serialize");
        let decoded: ViewNode = serde_json::from_str(&encoded).expect("deserialize");
        assert_eq!(&decoded, found);
    }
}

#[test]
fn theme_spec_pack_palette_is_optional_and_backward_compatible() {
    let legacy: ThemeSpec = serde_json::from_value(json!({"style": "editorial_paper"})).unwrap();
    assert!(legacy.pack_palette.is_none());
    let encoded = serde_json::to_value(&legacy).unwrap();
    assert!(encoded.get("pack_palette").is_none());

    let mode = ThemePackModePalette {
        bg_surface: "#F4F6F0".to_string(),
        bg_card: "#FFFFFF".to_string(),
        text_primary: "#1D261C".to_string(),
        text_secondary: "#4A5947".to_string(),
        accent: "#2E6A43".to_string(),
        accent_fg: "#FFFFFF".to_string(),
    };
    let with_pack = ThemeSpec {
        pack_palette: Some(ThemePackPalette {
            light: mode.clone(),
            dark: mode,
        }),
        ..ThemeSpec::default()
    };
    let rt: ThemeSpec = serde_json::from_value(serde_json::to_value(&with_pack).unwrap()).unwrap();
    assert_eq!(rt, with_pack);
}

#[test]
fn patch_remove_node_forbids_removing_last_page_child() {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../seeds/caffeine_tracker.json"
    ))
    .expect("read seed");
    let mut ir: holm_ir::IslandIr = serde_json::from_str(&raw).expect("parse seed");
    let single_child = ViewNode {
        id: "only_text".to_string(),
        column: None,
        kind: ViewNodeKind::Text {
            content: "hello".to_string(),
            style: None,
            tone: None,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    };
    let toolbar_btn = ViewNode {
        id: "tb_btn".to_string(),
        column: None,
        kind: ViewNodeKind::IconButton {
            icon: "plus".to_string(),
            label: "Add".to_string(),
            shortcut: None,
            disabled: None,
            action: holm_ir::ActionBinding {
                action: "open_create".to_string(),
                params: Default::default(),
            },
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    };
    ir.views.insert(
        "home".to_string(),
        ViewNode {
            id: "home_page".to_string(),
            column: None,
            kind: ViewNodeKind::Page {
                title: "Home".to_string(),
                subtitle: None,
                desktop_layout: None,
                toolbar: vec![toolbar_btn],
                children: vec![single_child],
                archetype: None,
                layout_explicit: false,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
    );

    // Removing toolbar item is allowed when one body child remains.
    let ok_bundle = PatchBundle {
        summary: "remove toolbar".to_string(),
        ops: vec![PatchOp::UiRemoveNode {
            view_id: "home".to_string(),
            node_id: "tb_btn".to_string(),
        }],
    };
    let after = apply_patch_bundle(&ir, &ok_bundle).expect("toolbar remove should succeed");

    // Removing the last Page.children block must be rejected.
    let err_bundle = PatchBundle {
        summary: "remove last child".to_string(),
        ops: vec![PatchOp::UiRemoveNode {
            view_id: "home".to_string(),
            node_id: "only_text".to_string(),
        }],
    };
    let diags = apply_patch_bundle(&after, &err_bundle).expect_err("must reject empty page");
    assert_eq!(diags[0].code, PatchErrorCode::CannotRemoveLastPageChild);
}

#[test]
fn custom_theme_design_roundtrip_aliases_and_patch_merge() {
    // `custom` and nested `name` aliases deserialize into canonical fields.
    let via_alias: ThemeSpec = serde_json::from_value(json!({
        "style": "washi_journal",
        "typography": "serif",
        "custom": {
            "name": "京都抹茶手账风",
            "appearance": "light",
            "canvas_bg": "#F6F1E3",
            "card_bg": "#FFFBF0",
            "ink_primary": "#2B2A1F",
            "ink_secondary": "#5A5740",
            "accent": "#B23A2B",
            "accent_fg": "#FFFFFF",
            "accent_secondary": "#4F6F3A",
            "border_color": "#D8CDB0",
            "card_radius": 14,
            "border_width": 1,
            "shadow_style": "soft",
            "surface_pattern": "paper_grain"
        }
    }))
    .unwrap();
    assert_eq!(
        via_alias
            .custom_design
            .as_ref()
            .and_then(|d| d.custom_theme_name.as_deref()),
        Some("京都抹茶手账风")
    );
    assert_eq!(
        via_alias.custom_design.as_ref().and_then(|d| d.appearance),
        Some(ThemeAppearance::Light)
    );
    let rt: ThemeSpec = serde_json::from_value(serde_json::to_value(&via_alias).unwrap()).unwrap();
    assert_eq!(rt, via_alias);

    // Patch with `custom` alias + nested `name` merges onto existing baseline style.
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../seeds/caffeine_tracker.json"
    ))
    .expect("read seed");
    let ir: IslandIr = serde_json::from_str(&raw).expect("parse seed");

    let mut patch = Map::new();
    patch.insert("style".to_string(), json!("washi_journal"));
    patch.insert(
        "custom".to_string(),
        json!({
            "name": "和纸手账",
            "appearance": "dark",
            "canvas_bg": "#1E1B16",
            "card_bg": "#2A251E",
            "ink_primary": "#F5EEDC",
            "accent": "#D2694A",
            "accent_fg": "#101010",
            "card_radius": 18,
            "border_width": 2
        }),
    );
    let bundle = PatchBundle {
        summary: "apply custom theme".to_string(),
        ops: vec![PatchOp::ThemeUpdate { patch }],
    };
    let applied = apply_patch_bundle(&ir, &bundle).expect("apply custom theme patch");
    let theme = applied.theme.as_ref().expect("theme present");
    assert_eq!(theme.style, holm_ir::ThemeStyle::WashiJournal);
    let custom = theme.custom_design.as_ref().expect("custom design present");
    assert_eq!(custom.custom_theme_name.as_deref(), Some("和纸手账"));
    assert_eq!(custom.appearance, Some(ThemeAppearance::Dark));
    assert_eq!(custom.canvas_bg.as_deref(), Some("#1E1B16"));
    assert_eq!(custom.card_radius, Some(18));
    assert_eq!(custom.border_width, Some(2));

    // Nested merge patch updates only accent while keeping previous custom fields.
    let mut patch2 = Map::new();
    patch2.insert("custom_design".to_string(), json!({ "accent": "#E08A5B" }));
    let bundle2 = PatchBundle {
        summary: "tweak custom accent".to_string(),
        ops: vec![PatchOp::ThemeUpdate { patch: patch2 }],
    };
    let applied2 = apply_patch_bundle(&applied, &bundle2).expect("merge custom theme patch");
    let custom2 = applied2
        .theme
        .as_ref()
        .and_then(|t| t.custom_design.as_ref())
        .expect("custom still present");
    assert_eq!(custom2.accent.as_deref(), Some("#E08A5B"));
    assert_eq!(custom2.canvas_bg.as_deref(), Some("#1E1B16"));
    assert_eq!(custom2.custom_theme_name.as_deref(), Some("和纸手账"));

    // Switching preset style without custom_design clears stale custom override.
    let mut patch3 = Map::new();
    patch3.insert("style".to_string(), json!("native"));
    let bundle3 = PatchBundle {
        summary: "switch to preset".to_string(),
        ops: vec![PatchOp::ThemeUpdate { patch: patch3 }],
    };
    let applied3 = apply_patch_bundle(&applied2, &bundle3).expect("switch preset theme");
    let theme3 = applied3.theme.as_ref().unwrap();
    assert_eq!(theme3.style, holm_ir::ThemeStyle::Native);
    assert!(theme3.custom_design.is_none());

    // Direct struct construction with alias name round-trips.
    let direct = ThemeSpec {
        style: holm_ir::ThemeStyle::EditorialPaper,
        custom_design: Some(CustomThemeDesign {
            custom_theme_name: Some("纸本".to_string()),
            canvas_bg: Some("#F6F1E3".to_string()),
            ..CustomThemeDesign::default()
        }),
        ..ThemeSpec::default()
    };
    let value: Value = serde_json::to_value(&direct).unwrap();
    assert_eq!(value["custom_design"]["custom_theme_name"], json!("纸本"));
}
