use std::collections::BTreeMap;

use holm_html::charts::render_chart_html_with_theme;
use holm_html::security::{
    build_csp_meta, build_custom_theme_style, build_root_theme_classes, csp_script_sha256,
    is_curated_accent, theme_style_class,
};
use holm_html::{
    export_island_html_from_ir, parse_import_payload, HtmlError, HtmlExportOptions, HtmlLocale,
    STATIC_CSS, STATIC_INLINE_JS, STATIC_INLINE_JS_SHA256,
};
use holm_ir::{
    ActionDef, ActionStep, ChartType, CustomThemeDesign, EntitySpec, FieldSpec, FieldType,
    HolmValue, IslandIr, IslandMeta, QuerySpec, SchemaSpec, ThemeAppearance, ThemeBanner,
    ThemeDensity, ThemeSpec, ThemeStyle, ThemeSurface, ThemeTypography, ThresholdLine, Tone,
    ViewNode, ViewNodeKind, IR_VERSION_V0_5,
};
use holm_runtime::ChartPoint;

const TEST_NOW_MS: i64 = 1_766_200_000_000;
const TEST_TZ_SECS: i32 = 8 * 3600;

const ALL_STYLES: [ThemeStyle; 12] = [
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

fn sample_themed_ir(theme: Option<ThemeSpec>) -> IslandIr {
    let mut fields = BTreeMap::new();
    fields.insert(
        "name".to_string(),
        FieldSpec {
            field_type: FieldType::Text,
            required: true,
            default: None,
            min: None,
            max: None,
            enum_values: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    fields.insert(
        "val".to_string(),
        FieldSpec {
            field_type: FieldType::Number,
            required: true,
            default: Some(HolmValue::Float(10.0)),
            min: Some(0.0),
            max: Some(100.0),
            enum_values: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    let mut entities = BTreeMap::new();
    entities.insert(
        "entry".to_string(),
        EntitySpec {
            label: Some("Entries".to_string()),
            fields,
        },
    );

    let mut queries = BTreeMap::new();
    let mut agg = BTreeMap::new();
    agg.insert("total".to_string(), "sum(val)".to_string());
    queries.insert(
        "by_name".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "entry".to_string(),
            filter: None,
            group_by: Some("name".to_string()),
            group_alias: Some("name".to_string()),
            fill_empty_buckets: None,
            aggregate: agg,
            compute: BTreeMap::new(),
            order_by: None,
            limit: None,
        },
    );

    let home = ViewNode {
        id: "root".to_string(),
        column: None,
        kind: ViewNodeKind::Page {
            title: "Themed Island".to_string(),
            subtitle: Some("Visual gene check".to_string()),
            desktop_layout: None,
            toolbar: Vec::new(),
            children: vec![
                ViewNode {
                    id: "ch_bar".to_string(),
                    column: None,
                    kind: ViewNodeKind::Chart {
                        chart_type: ChartType::Bar,
                        data: "queries.by_name".to_string(),
                        x: "name".to_string(),
                        y: "total".to_string(),
                        title: Some("Bars".to_string()),
                        y_label: Some("pts".to_string()),
                        threshold_line: Some(ThresholdLine {
                            value: 50.0,
                            label: Some("Goal".to_string()),
                            tone: Some(Tone::Warning),
                        }),
                        tone: Some(Tone::Accent),
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
                ViewNode {
                    id: "ch_area".to_string(),
                    column: None,
                    kind: ViewNodeKind::Chart {
                        chart_type: ChartType::Area,
                        data: "queries.by_name".to_string(),
                        x: "name".to_string(),
                        y: "total".to_string(),
                        title: Some("Trend".to_string()),
                        y_label: Some("pts".to_string()),
                        threshold_line: None,
                        tone: Some(Tone::Accent),
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            ],
            archetype: None,
            layout_explicit: false,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    };

    let mut views = BTreeMap::new();
    views.insert("home".to_string(), home);
    let mut actions = BTreeMap::new();
    actions.insert(
        "noop".to_string(),
        ActionDef {
            confirm: None,
            steps: vec![ActionStep::Dismiss],
        },
    );

    IslandIr {
        ir_version: IR_VERSION_V0_5.to_string(),
        meta: IslandMeta {
            island_id: "theme_demo".to_string(),
            name: "Theme Demo".to_string(),
            description: Some("Testing all 6 themes".to_string()),
            icon: "sparkles".to_string(),
            accent: "blue".to_string(),
            capabilities: vec!["local_storage".to_string()],
            cover_attachment_id: None,
        },
        schema: SchemaSpec { entities },
        state: BTreeMap::new(),
        queries,
        views,
        actions,
        integrations: None,
        theme,
        reminders: Vec::new(),
    }
}

fn srgb_luminance(hex: &str) -> f64 {
    let h = hex.trim_start_matches('#');
    assert_eq!(h.len(), 6, "expected 6-digit hex, got {hex}");
    let ch = |i: usize| {
        let v = u8::from_str_radix(&h[i..i + 2], 16).expect("hex byte") as f64 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(0) + 0.7152 * ch(2) + 0.0722 * ch(4)
}

fn blend_hex(fg: &str, alpha: f64, bg: &str) -> String {
    let fh = fg.trim_start_matches('#');
    let bh = bg.trim_start_matches('#');
    let mix = |i: usize| {
        let f = u8::from_str_radix(&fh[i..i + 2], 16).expect("fg") as f64;
        let b = u8::from_str_radix(&bh[i..i + 2], 16).expect("bg") as f64;
        (f * alpha + b * (1.0 - alpha)).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", mix(0), mix(2), mix(4))
}

fn contrast_ratio(a: &str, b: &str) -> f64 {
    let la = srgb_luminance(a);
    let lb = srgb_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn all_6_themes_export_isomorphic_html_with_strict_csp_and_no_external_urls() {
    let computed_pin = csp_script_sha256(STATIC_INLINE_JS);
    assert_eq!(computed_pin, STATIC_INLINE_JS_SHA256);
    assert!(!STATIC_CSS.contains("http://"));
    assert!(!STATIC_CSS.contains("https://"));
    assert!(!STATIC_CSS.contains("url("));

    let expected_csp = build_csp_meta(&computed_pin);

    for style in ALL_STYLES {
        let theme = ThemeSpec {
            style,
            accent: if style == ThemeStyle::EinkMono {
                Some("amber".to_string())
            } else {
                Some("indigo".to_string())
            },
            surface: ThemeSurface::Textured,
            typography: ThemeTypography::Serif,
            density: ThemeDensity::Compact,
            banner: ThemeBanner::Grid,
            pack_palette: None,
            chart_geometry: Default::default(),
            divider_style: Default::default(),
            elevation_model: Default::default(),
            progress_style: Default::default(),
            custom_design: None,
        };
        let ir = sample_themed_ir(Some(theme.clone()));
        let res = export_island_html_from_ir(
            &ir,
            None,
            HtmlExportOptions::template(HtmlLocale::ZhHans, TEST_NOW_MS, TEST_TZ_SECS),
        )
        .expect("export themed html");
        let html = &res.html_content;

        let style_cls = theme_style_class(style);
        assert!(html.contains(style_cls), "missing {style_cls}");
        assert!(html.contains("surface-textured"));
        assert!(html.contains("typo-serif"));
        assert!(html.contains("density-compact"));
        assert!(html.contains("banner-grid"));
        assert!(html.contains("holm-ambient-banner"));
        assert!(html.contains(&expected_csp));
        assert!(!html.contains("http://"));
        assert!(!html.contains("https://"));
        assert!(!html.contains("style=\""));

        let html_tag_end = html.find("<head>").expect("head tag");
        let html_header = &html[..html_tag_end];
        if style == ThemeStyle::EinkMono {
            assert!(
                !html_header.contains("accent-amber"),
                "eink_mono must never emit a chromatic accent class on <html>"
            );
            assert!(html.contains("holm-eink-"));
        } else {
            assert!(html_header.contains("accent-indigo"));
        }

        // Round-trip IR preserves ThemeSpec cleanly
        let parsed = parse_import_payload(html).expect("round-trip themed html");
        assert_eq!(parsed.theme, Some(theme));
    }
}

#[test]
fn all_5_chart_types_adapt_across_all_6_theme_styles() {
    let points = vec![
        ChartPoint {
            x: HolmValue::Text("A".into()),
            x_label: "Alpha".into(),
            y: 40.0,
        },
        ChartPoint {
            x: HolmValue::Text("B".into()),
            x_label: "Beta".into(),
            y: 85.0,
        },
        ChartPoint {
            x: HolmValue::Text("C".into()),
            x_label: "Gamma".into(),
            y: 60.0,
        },
    ];
    let threshold = ThresholdLine {
        value: 70.0,
        label: Some("Target".into()),
        tone: Some(Tone::Warning),
    };

    for style in ALL_STYLES {
        for ct in [
            ChartType::Bar,
            ChartType::Line,
            ChartType::Area,
            ChartType::Pie,
            ChartType::HorizontalBar,
        ] {
            let html = render_chart_html_with_theme(
                ct,
                Some("Metric"),
                Some("u"),
                Some(&threshold),
                Some(Tone::Accent),
                &points,
                "empty",
                style,
                7,
            );
            assert!(html.contains("<svg"), "{style:?}/{ct:?}");
            assert!(!html.contains("NaN"), "{style:?}/{ct:?}");
            assert!(!html.contains("style=\""), "{style:?}/{ct:?}");

            if style == ThemeStyle::EinkMono && ct != ChartType::Line {
                assert!(
                    html.contains("<pattern id=\"holm-eink-7-0\""),
                    "eink_mono {ct:?} must define hatch patterns"
                );
            }
            if style == ThemeStyle::BentoGlass && ct == ChartType::Area {
                assert!(html.contains("linearGradient id=\"holm-bento-grad-7\""));
            }
            if style == ThemeStyle::CyberTelemetry
                && matches!(ct, ChartType::Line | ChartType::Area)
            {
                assert!(html.contains("stroke-opacity=\"0.28\" stroke-width=\"6\""));
            }
            if style == ThemeStyle::SwissBrutal && ct == ChartType::Bar {
                assert!(html.contains("rx=\"0.0\""));
                assert!(html.contains("stroke=\"var(--text-primary)\" stroke-width=\"1.8\""));
            }
            if style == ThemeStyle::SwissBrutal && ct == ChartType::Pie {
                // Solid hard-edged pie omits the donut center hole.
                assert!(!html.contains("r=\"46.0\""));
            }
            if style == ThemeStyle::RetroArcade && ct == ChartType::Bar {
                assert!(html.contains("rx=\"0.0\""));
                assert!(html.contains("stroke=\"var(--text-primary)\" stroke-width=\"1.6\""));
            }
            if style == ThemeStyle::WarmClay && ct == ChartType::Area {
                assert!(html.contains("linearGradient id=\"holm-bento-grad-7\""));
            }
            if style == ThemeStyle::FilmStudio && matches!(ct, ChartType::Line | ChartType::Area) {
                assert!(html.contains("stroke-opacity=\"0.28\" stroke-width=\"6\""));
            }
            if style == ThemeStyle::BlueprintArch && ct == ChartType::Bar {
                assert!(html.contains("stroke=\"var(--accent)\" stroke-width=\"1.0\""));
            }
        }
    }
}

#[test]
fn time_rhythm_primitives_export_cleanly_with_all_new_themes() {
    let mut ir = sample_themed_ir(Some(ThemeSpec {
        style: ThemeStyle::WashiJournal,
        ..ThemeSpec::default()
    }));
    ir.schema.entities.get_mut("entry").unwrap().fields.insert(
        "logged_at".to_string(),
        FieldSpec {
            field_type: FieldType::Timestamp,
            required: true,
            default: None,
            min: None,
            max: None,
            enum_values: None,
            enum_labels: None,
            index_slot: Some(holm_ir::IndexSlot::Ts1),
            deprecated_at: None,
            system: false,
        },
    );
    ir.queries.insert(
        "entries_ts".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "entry".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::new(),
            compute: BTreeMap::new(),
            order_by: None,
            limit: Some(20),
        },
    );
    if let ViewNodeKind::Page { children, .. } = &mut ir.views.get_mut("home").unwrap().kind {
        children.push(ViewNode {
            id: "hm_1".into(),
            column: None,
            kind: ViewNodeKind::HeatmapGrid {
                data: "queries.entries_ts".into(),
                date_field: "logged_at".into(),
                value_field: Some("val".into()),
                scale_max: None,
                days: Some(90),
                title: Some("Activity".into()),
                tone: Some(Tone::Accent),
                on_day_tap: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
        children.push(ViewNode {
            id: "tm_1".into(),
            column: None,
            kind: ViewNodeKind::LiveTimer {
                title: Some("Pomodoro".into()),
                mode: holm_ir::TimerMode::Countdown,
                default_seconds: 1500,
                preset_seconds: Some(vec![300, 900, 1500]),
                tone: Some(Tone::Positive),
                on_complete: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
        children.push(ViewNode {
            id: "tl_1".into(),
            column: None,
            kind: ViewNodeKind::Timeline {
                data: "queries.entries_ts".into(),
                date_field: "logged_at".into(),
                title: "{{name}}".into(),
                subtitle: Some("Value {{val}}".into()),
                badge: Some("Log".into()),
                media_field: None,
                tone: Some(Tone::Neutral),
                on_tap: None,
                empty_state: None,
                card_layout: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
    }

    for style in [
        ThemeStyle::WashiJournal,
        ThemeStyle::RetroArcade,
        ThemeStyle::FilmStudio,
        ThemeStyle::BotanicalZen,
        ThemeStyle::BlueprintArch,
        ThemeStyle::WarmClay,
    ] {
        ir.theme = Some(ThemeSpec {
            style,
            ..ThemeSpec::default()
        });
        let res = export_island_html_from_ir(
            &ir,
            None,
            HtmlExportOptions::template(HtmlLocale::ZhHans, TEST_NOW_MS, TEST_TZ_SECS),
        )
        .expect("export with ws-b primitives");
        let html = &res.html_content;
        assert!(html.contains(theme_style_class(style)));
        assert!(html.contains("data-primitive=\"heatmap_grid\""));
        assert!(html.contains("data-primitive=\"live_timer\""));
        assert!(html.contains("data-primitive=\"timeline\""));
        assert!(!html.contains("style=\""));
        assert!(!html.contains("http://"));
        assert!(!html.contains("https://"));
    }
}

#[test]
fn xss_in_theme_accent_is_neutralized_by_allowlist() {
    assert!(is_curated_accent("amber"));
    assert!(!is_curated_accent("#ff0000"));
    assert!(!is_curated_accent("red;background:url(evil)"));

    let classes = build_root_theme_classes(
        "red\"><script>alert(1)</script>",
        Some(&ThemeSpec {
            style: ThemeStyle::SwissBrutal,
            accent: Some("purple;onclick=alert(1)".to_string()),
            ..ThemeSpec::default()
        }),
    );
    assert!(!classes.contains("script"));
    assert!(!classes.contains("onclick"));
    assert!(classes.contains("theme-swiss-brutal"));
    assert!(classes.contains("accent-blue"));
}

#[test]
fn all_12_theme_modes_meet_wcag_aa_contrast_matrix() {
    struct ThemeContrastRow<'a> {
        name: &'a str,
        surface: &'a str,
        card: &'a str,
        pri: &'a str,
        sec: &'a str,
        tert: &'a str,
        accent: &'a str,
        accent_fg: &'a str,
    }

    let card_glass_dark = blend_hex("#1E222E", 0.68, "#181421");

    let matrix = [
        ThemeContrastRow {
            name: "native-light",
            surface: "#F5F5F7",
            card: "#FFFFFF",
            pri: "#1D1D1F",
            sec: "#515154",
            tert: "#59595E",
            accent: "#0066CC",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "native-dark",
            surface: "#111113",
            card: "#1C1C1F",
            pri: "#F5F5F7",
            sec: "#D1D1D6",
            tert: "#A1A1AA",
            accent: "#409CFF",
            accent_fg: "#0B1929",
        },
        ThemeContrastRow {
            name: "editorial-light",
            surface: "#F7F2E7",
            card: "#FCF9F2",
            pri: "#221D18",
            sec: "#5C4E41",
            tert: "#6E5A48",
            accent: "#B43B2E",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "editorial-dark",
            surface: "#1B1814",
            card: "#24201A",
            pri: "#EFE8DA",
            sec: "#BDB3A2",
            tert: "#A89E8E",
            accent: "#E29578",
            accent_fg: "#1B1814",
        },
        ThemeContrastRow {
            name: "swiss-light",
            surface: "#FBF5E6",
            card: "#FFFDF7",
            pri: "#161616",
            sec: "#383530",
            tert: "#4E4A44",
            accent: "#CE3724",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "swiss-dark",
            surface: "#141414",
            card: "#1E1E1E",
            pri: "#FFFFFF",
            sec: "#D4D4D4",
            tert: "#BDBDBD",
            accent: "#FF7A45",
            accent_fg: "#141414",
        },
        ThemeContrastRow {
            name: "cyber-light",
            surface: "#EBF1F5",
            card: "#F7FAFC",
            pri: "#0F2130",
            sec: "#3D5568",
            tert: "#435B6E",
            accent: "#00796B",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "cyber-dark",
            surface: "#0A0F14",
            card: "#111922",
            pri: "#E6F4F1",
            sec: "#8BA7B3",
            tert: "#8BA7B3",
            accent: "#00D4AA",
            accent_fg: "#0A0F14",
        },
        ThemeContrastRow {
            name: "bento-light",
            surface: "#F7F7F5",
            card: "#FFFFFF",
            pri: "#181A1D",
            sec: "#4A515B",
            tert: "#57606B",
            accent: "#2F3A47",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "bento-dark",
            surface: "#10131C",
            card: &card_glass_dark,
            pri: "#F3F5FA",
            sec: "#B6BECF",
            tert: "#A4ADBF",
            accent: "#818CF8",
            accent_fg: "#10131C",
        },
        ThemeContrastRow {
            name: "eink-light",
            surface: "#F4F4F0",
            card: "#FFFFFF",
            pri: "#000000",
            sec: "#404040",
            tert: "#4A4A4A",
            accent: "#000000",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "eink-dark",
            surface: "#121210",
            card: "#1A1A17",
            pri: "#F5F5F0",
            sec: "#C4C4BE",
            tert: "#B3B3AC",
            accent: "#F5F5F0",
            accent_fg: "#121210",
        },
        ThemeContrastRow {
            name: "washi-light",
            surface: "#F7F3EA",
            card: "#FCF9F2",
            pri: "#231E18",
            sec: "#564C40",
            tert: "#625648",
            accent: "#2B4666",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "washi-dark",
            surface: "#1A1714",
            card: "#24201B",
            pri: "#F2ECE1",
            sec: "#C2B7A6",
            tert: "#ADA18F",
            accent: "#E59886",
            accent_fg: "#1A1714",
        },
        ThemeContrastRow {
            name: "arcade-light",
            surface: "#E9F0DF",
            card: "#F6FAEF",
            pri: "#182618",
            sec: "#3A4D35",
            tert: "#43573D",
            accent: "#235A2C",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "arcade-dark",
            surface: "#0F1612",
            card: "#17221B",
            pri: "#D8F3B8",
            sec: "#9CB88A",
            tert: "#8CA87B",
            accent: "#8BD95A",
            accent_fg: "#0F1612",
        },
        ThemeContrastRow {
            name: "film-light",
            surface: "#F5EFE4",
            card: "#FBF8F1",
            pri: "#231E1A",
            sec: "#5A4C3E",
            tert: "#7A4F2B",
            accent: "#7A4F2B",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "film-dark",
            surface: "#120F0F",
            card: "#1C1717",
            pri: "#F2E9E4",
            sec: "#C2B2AC",
            tert: "#B09F99",
            accent: "#F07167",
            accent_fg: "#120F0F",
        },
        ThemeContrastRow {
            name: "botanical-light",
            surface: "#F1F4EC",
            card: "#FAFBF7",
            pri: "#1D2921",
            sec: "#46574B",
            tert: "#4E6053",
            accent: "#2B6244",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "botanical-dark",
            surface: "#111713",
            card: "#19221C",
            pri: "#E8EFE9",
            sec: "#AEBEB1",
            tert: "#9BAC9E",
            accent: "#81C798",
            accent_fg: "#111713",
        },
        ThemeContrastRow {
            name: "blueprint-light",
            surface: "#EDF3F9",
            card: "#F8FBFE",
            pri: "#0F2742",
            sec: "#314D6D",
            tert: "#3B5878",
            accent: "#164E87",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "blueprint-dark",
            surface: "#0B1B2E",
            card: "#122742",
            pri: "#E8F2FC",
            sec: "#A9C6E2",
            tert: "#97B6D5",
            accent: "#7CC4FA",
            accent_fg: "#0B1B2E",
        },
        ThemeContrastRow {
            name: "clay-light",
            surface: "#F6EFE6",
            card: "#FCF8F2",
            pri: "#291F18",
            sec: "#5E4A3D",
            tert: "#695347",
            accent: "#9C4E26",
            accent_fg: "#FFFFFF",
        },
        ThemeContrastRow {
            name: "clay-dark",
            surface: "#1B1411",
            card: "#261D19",
            pri: "#F5EAE3",
            sec: "#CCB5A8",
            tert: "#BA9F92",
            accent: "#E79D7F",
            accent_fg: "#1B1411",
        },
    ];
    assert_eq!(
        matrix.len(),
        24,
        "expected 12 themes x 2 modes = 24 palettes"
    );

    for row in matrix {
        // Ensure every tested hex token is actually present (case-insensitive) in STATIC_CSS.
        if !row.name.starts_with("bento-") {
            assert!(
                STATIC_CSS
                    .to_ascii_lowercase()
                    .contains(&row.card.to_ascii_lowercase()),
                "{}: card {} missing from STATIC_CSS",
                row.name,
                row.card
            );
        }
        assert!(
            STATIC_CSS
                .to_ascii_lowercase()
                .contains(&row.accent.to_ascii_lowercase()),
            "{}: accent {} missing from STATIC_CSS",
            row.name,
            row.accent
        );
        for (label, fg, bg) in [
            ("pri/surface", row.pri, row.surface),
            ("pri/card", row.pri, row.card),
            ("sec/surface", row.sec, row.surface),
            ("sec/card", row.sec, row.card),
            ("tert/surface", row.tert, row.surface),
            ("tert/card", row.tert, row.card),
            ("accent/surface", row.accent, row.surface),
            ("accent/card", row.accent, row.card),
            ("accent_fg/accent", row.accent_fg, row.accent),
        ] {
            let ratio = contrast_ratio(fg, bg);
            assert!(
                ratio >= 4.5,
                "{} {label} contrast {ratio:.2} < 4.5 ({fg} on {bg})",
                row.name
            );
        }
    }
}

fn sample_custom_design() -> CustomThemeDesign {
    CustomThemeDesign {
        custom_theme_name: Some("京都抹茶手账风".to_string()),
        appearance: Some(ThemeAppearance::Light),
        canvas_bg: Some("#F6F1E3".to_string()),
        card_bg: Some("#FFFBF0".to_string()),
        ink_primary: Some("#2B2A1F".to_string()),
        ink_secondary: Some("#5A5740".to_string()),
        accent: Some("#B23A2B".to_string()),
        accent_fg: Some("#FFFFFF".to_string()),
        accent_secondary: Some("#4F6F3A".to_string()),
        border_color: Some("#D8CDB0".to_string()),
        card_radius: Some(99),
        border_width: Some(8),
        shadow_style: Some("soft".to_string()),
        surface_pattern: Some("paper_grain".to_string()),
    }
}

#[test]
fn custom_theme_style_emits_scoped_vars_clamps_bounds_and_rejects_unsafe_values() {
    let design = sample_custom_design();
    let style = build_custom_theme_style(&design).expect("valid custom design");
    assert!(style.starts_with("<style id=\"holm-custom-theme\">"));
    assert!(style.ends_with("</style>"));
    for fragment in [
        "--bg-surface:#F6F1E3;",
        "--bg-card:#FFFBF0;",
        "--text-primary:#2B2A1F;",
        "--text-secondary:#5A5740;",
        "--accent:#B23A2B;",
        "--accent-fg:#FFFFFF;",
        "--accent-secondary:#4F6F3A;",
        "--border-color:#D8CDB0;",
        "--card-radius:24px;",
        "--border-width:3px;",
        "@media (prefers-color-scheme: dark)",
    ] {
        assert!(style.contains(fragment), "missing {fragment} in {style}");
    }
    // Zero external links, @import, url(), or arbitrary CSS.
    assert!(!style.contains("http://"));
    assert!(!style.contains("https://"));
    assert!(!style.contains("url("));
    assert!(!style.contains("@import"));
    assert!(!style.contains("<script"));

    // Malicious CSS / non-hex colors are rejected strictly.
    for bad in [
        "#fff",
        "#GGGGGG",
        "red",
        "red;background:url(https://evil.example/x)",
        "#FFFFFF;}</style><script>alert(1)</script>",
    ] {
        let mut broken = sample_custom_design();
        broken.accent = Some(bad.to_string());
        let err = build_custom_theme_style(&broken).expect_err("must reject unsafe color");
        assert!(matches!(err, HtmlError::InvalidThemeColor { .. }));
    }
}

#[test]
fn custom_theme_design_exports_inline_vars_with_zero_external_csp() {
    let design = sample_custom_design();
    let mut ir = sample_themed_ir(Some(ThemeSpec {
        style: ThemeStyle::WashiJournal,
        typography: ThemeTypography::Serif,
        custom_design: Some(design.clone()),
        ..ThemeSpec::default()
    }));
    // Keep sample IR valid when EinkMono is not used.
    ir.meta.name = "Custom Theme Demo".to_string();

    let res = export_island_html_from_ir(
        &ir,
        None,
        HtmlExportOptions::template(HtmlLocale::ZhHans, TEST_NOW_MS, TEST_TZ_SECS),
    )
    .expect("export custom themed html");
    let html = &res.html_content;

    let custom_start = html
        .find("<style id=\"holm-custom-theme\">")
        .expect("custom style block present");
    let custom_end = html[custom_start..]
        .find("</style>")
        .expect("custom style close")
        + custom_start
        + "</style>".len();
    let block = &html[custom_start..custom_end];
    assert!(block.contains("--bg-surface:#F6F1E3;"));
    assert!(block.contains("--text-primary:#2B2A1F;"));
    assert!(block.contains("--accent:#B23A2B;"));
    assert!(block.contains("--card-radius:24px;"));
    assert!(block.contains("--border-width:3px;"));
    assert!(!block.contains("http://"));
    assert!(!block.contains("https://"));
    assert!(!block.contains("url("));
    assert!(!block.contains("@import"));

    let expected_csp = build_csp_meta(&csp_script_sha256(STATIC_INLINE_JS));
    assert!(html.contains(&expected_csp));
    assert!(html.contains("default-src 'none'"));
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(!html.contains("style=\""));
    assert!(html.contains("custom-shadow-soft"));
    assert!(html.contains("custom-pattern-paper-grain"));
    assert!(html.contains(theme_style_class(ThemeStyle::WashiJournal)));
    assert!(html.contains("typo-serif"));
}
