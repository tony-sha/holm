use holm_ir::{
    apply_patch_bundle, PatchBundle, PatchErrorCode, PatchOp, ThemePackModePalette,
    ThemePackPalette, ThemeSpec, ViewNode, ViewNodeKind, IR_VERSION_V0_5,
};
use serde_json::json;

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
