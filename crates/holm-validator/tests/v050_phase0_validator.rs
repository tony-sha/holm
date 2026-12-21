use holm_ir::{
    IslandIr, ThemePackModePalette, ThemePackPalette, ThemeSpec, ViewNode, ViewNodeKind,
};
use holm_validator::validate_candidate;

fn load_caffeine_ir() -> IslandIr {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../seeds/caffeine_tracker.json"
    ))
    .expect("read seed");
    serde_json::from_str(&raw).expect("parse seed")
}

#[test]
fn gate1_validates_theme_pack_palette_contrast() {
    let mut ir = load_caffeine_ir();
    let bad_mode = ThemePackModePalette {
        bg_surface: "#FFFFFF".to_string(),
        bg_card: "#FFFFFF".to_string(),
        text_primary: "#9A9A9A".to_string(),
        text_secondary: "#555555".to_string(),
        accent: "#2E6A43".to_string(),
        accent_fg: "#FFFFFF".to_string(),
    };
    let good_mode = ThemePackModePalette {
        bg_surface: "#121712".to_string(),
        bg_card: "#1A211A".to_string(),
        text_primary: "#ECF2EA".to_string(),
        text_secondary: "#A7B8A3".to_string(),
        accent: "#76C48D".to_string(),
        accent_fg: "#0F1B12".to_string(),
    };
    ir.theme = Some(ThemeSpec {
        pack_palette: Some(ThemePackPalette {
            light: bad_mode,
            dark: good_mode.clone(),
        }),
        ..ThemeSpec::default()
    });
    let report = validate_candidate(None, &ir, None, 1_700_000_000_000, 0);
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "invalid_theme_pack_palette"),
        "expected invalid_theme_pack_palette, got {:?}",
        report.errors
    );

    ir.theme = Some(ThemeSpec {
        pack_palette: Some(ThemePackPalette {
            light: ThemePackModePalette {
                bg_surface: "#F4F6F0".to_string(),
                bg_card: "#FFFFFF".to_string(),
                text_primary: "#1D261C".to_string(),
                text_secondary: "#4A5947".to_string(),
                accent: "#2E6A43".to_string(),
                accent_fg: "#FFFFFF".to_string(),
            },
            dark: good_mode,
        }),
        ..ThemeSpec::default()
    });
    let ok_report = validate_candidate(None, &ir, None, 1_700_000_000_000, 0);
    assert!(
        !ok_report
            .errors
            .iter()
            .any(|e| e.code == "invalid_theme_pack_palette"),
        "valid palette must pass gate1: {:?}",
        ok_report.errors
    );
}

#[test]
fn gate4_rejects_empty_page_children_and_counts_new_primitives() {
    let base = load_caffeine_ir();
    let mut empty_ir = base.clone();
    empty_ir.views.insert(
        "home".to_string(),
        ViewNode {
            id: "home_page".to_string(),
            column: None,
            kind: ViewNodeKind::Page {
                title: "Empty".to_string(),
                subtitle: None,
                desktop_layout: None,
                toolbar: Vec::new(),
                children: Vec::new(),
                archetype: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
    );
    let report = validate_candidate(Some(&base), &empty_ir, None, 1_700_000_000_000, 0);
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "empty_page_children"),
        "expected empty_page_children, got {:?}",
        report.errors
    );

    // One CompareSlider (display) + one TactileDial (entry) satisfies gate4 display/entry counts.
    let mut prim_ir = base.clone();
    prim_ir.views.insert(
        "home".to_string(),
        ViewNode {
            id: "home_page".to_string(),
            column: None,
            kind: ViewNodeKind::Page {
                title: "New Prims".to_string(),
                subtitle: None,
                desktop_layout: None,
                toolbar: Vec::new(),
                children: vec![
                    ViewNode {
                        id: "cmp_1".to_string(),
                        column: None,
                        kind: ViewNodeKind::CompareSlider {
                            data: None,
                            media_field: None,
                            before_media_field: None,
                            after_media_field: None,
                            before_label: Some("A".to_string()),
                            after_label: Some("B".to_string()),
                            date_field: None,
                            title: Some("Compare".to_string()),
                            allow_export_card: None,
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
                            state_key: None,
                            label: "Goal".to_string(),
                            min: 0.0,
                            max: 10.0,
                            step: 1.0,
                            unit: None,
                            tone: None,
                            on_change: None,
                        },
                        cross_filter: None,
                        node_style: None,
                        tone_expr: None,
                    },
                ],
                archetype: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
    );
    let prim_report = validate_candidate(Some(&base), &prim_ir, None, 1_700_000_000_000, 0);
    assert!(
        !prim_report
            .errors
            .iter()
            .any(|e| e.code == "empty_island_ux" || e.code == "empty_page_children"),
        "CompareSlider + TactileDial should satisfy Gate 4 display & entry counts: {:?}",
        prim_report.errors
    );
}
