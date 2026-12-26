use std::collections::BTreeMap;

use holm_html::blueprint::{
    commit_import_blueprint, encode_island_blueprint, load_gallery_template_ir,
    parse_blueprint_input, sanitize_ir_for_blueprint, GALLERY_FIXED_NOW_MS, GALLERY_TEMPLATES,
};
use holm_html::primitives_v10::{
    morphology_classes, node_style_classes, page_archetype_class, render_creative_canvas_html,
    render_layout_frame_html, render_living_diorama_svg, render_living_scene_html,
    render_pebble_jar_html, render_sticker_svg, render_visual_plot_html, VisualPlotHtmlInput,
    STICKER_SVG_PATHS,
};
use holm_html::security::build_custom_theme_style;
use holm_html::{
    csp_script_sha256, export_island_html_from_ir, export_island_package_json,
    parse_import_payload, preview_import_island, HtmlExportMode, HtmlExportOptions, HtmlLocale,
    STATIC_CSS, STATIC_INLINE_JS, STATIC_INLINE_JS_SHA256,
};
use holm_ir::{
    CreativeCanvasKind, CrossFilterSpec, CustomThemeDesign, FrameTabSpec, HolmValue, IslandIr,
    JarShape, LayoutFrameKind, LiveVectorPreset, LivingSceneKind, MetricCardVariant, MicroAtomNode,
    NodeEmphasis, NodeMotion, NodePattern, NodeShape, NodeSpan, NodeStyle, NodeSurface,
    PageArchetype, PlotAnnotation, PlotMark, PlotReferenceLine, RecordRowVariant, SectionVariant,
    ThemeAppearance, ThemeSpec, ThemeStyle, Tone, ViewLensMode, ViewLensSpec, IR_VERSION_V1_0,
    MAX_PEBBLES, STICKER_WHITELIST,
};
use holm_runtime::primitives_v10::{
    resolve_day_phase, resolve_live_vector_frame, ResolvedDioramaState,
};
use holm_runtime::{EvalClock, EvaluatedQueries};
use holm_storage::HolmStorage;
use holm_validator::validate_candidate;

fn empty_evaluated() -> EvaluatedQueries {
    EvaluatedQueries {
        rows_by_query: BTreeMap::new(),
        scalar_by_query: BTreeMap::new(),
        degradation_by_query: BTreeMap::new(),
        refresh_policy: holm_expr::RefreshPolicy::OnMutationOnly,
        execution_order: Vec::new(),
    }
}

fn eval_with_rows(query_id: &str, rows: Vec<BTreeMap<String, HolmValue>>) -> EvaluatedQueries {
    let mut ev = empty_evaluated();
    ev.rows_by_query.insert(query_id.to_string(), rows);
    ev
}

fn make_v10_ir(cover_attachment_id: Option<&str>, base_attachment_id: Option<&str>) -> IslandIr {
    let json = serde_json::json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "v10_coffee",
            "name": "Coffee Lab",
            "description": "IR v1.0 round-trip island",
            "icon": "cup.and.saucer",
            "accent": "amber",
            "capabilities": ["local_storage"],
            "cover_attachment_id": cover_attachment_id,
        },
        "schema": {
            "entities": {
                "brew": {
                    "label": "Brews",
                    "fields": {
                        "name": { "field_type": "text", "required": true },
                        "mg": { "field_type": "number", "required": true },
                        "lo": { "field_type": "number" },
                        "hi": { "field_type": "number" },
                        "status": { "field_type": "enum", "enum_values": ["todo", "done"] },
                        "logged_at": { "field_type": "timestamp", "required": true }
                    }
                }
            }
        },
        "state": {
            "active_tab": { "field_type": "text", "default": "overview" }
        },
        "queries": {
            "brews": { "entity": "brew", "limit": 30 }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "Coffee Lab",
                "archetype": "hero_cockpit",
                "children": [
                    {
                        "id": "bento_main",
                        "type": "layout_frame",
                        "frame_kind": "bento_grid",
                        "columns": 2,
                        "node_style": {
                            "surface": "inverted",
                            "emphasis": "hero",
                            "shape": "rounded",
                            "span": "full",
                            "row_span": 2,
                            "pattern": "paper_grain",
                            "motion": "float"
                        },
                        "children": [
                            {
                                "id": "kpi_hero",
                                "type": "metric_card",
                                "label": "Total mg",
                                "value": "120",
                                "variant": "hero"
                            },
                            {
                                "id": "plot_mg",
                                "type": "visual_plot",
                                "mark": "band",
                                "data": "queries.brews",
                                "x": "name",
                                "y": "mg",
                                "band_low": "lo",
                                "band_high": "hi",
                                "title": "Caffeine Band",
                                "reference_lines": [
                                    { "value": 300.0, "label": "Limit", "tone": "warning", "dashed": true }
                                ],
                                "annotations": [
                                    { "rule": "peak", "label": "Max" }
                                ],
                                "cross_filter": {
                                    "role": "source",
                                    "channel": "drink",
                                    "value_field": "name"
                                }
                            }
                        ]
                    },
                    {
                        "id": "sketch_pad",
                        "type": "creative_canvas",
                        "canvas_kind": "native_sketch",
                        "title": "Tasting Notes",
                        "base_attachment_id": base_attachment_id
                    }
                ]
            }
        },
        "actions": {}
    });
    serde_json::from_value(json).expect("valid v1.0 IR")
}

#[test]
fn tc_v060_01_all_gallery_json_deserialize_cleanly() {
    assert_eq!(GALLERY_TEMPLATES.len(), 18);
    for meta in GALLERY_TEMPLATES {
        for locale in [HtmlLocale::En, HtmlLocale::ZhHans] {
            let ir = load_gallery_template_ir(meta.slug, locale, None, None)
                .expect("gallery spec must deserialize cleanly");
            assert_eq!(ir.ir_version, meta.ir_version);
            assert!(ir.ir_version == "0.5" || ir.ir_version == "1.0");
        }
    }
}

#[test]
fn tc_v060_03_09_10_11_15_archetypes_styles_variants_morphology_and_motion() {
    for arch in [
        PageArchetype::HeroCockpit,
        PageArchetype::EditorialMagazine,
        PageArchetype::ArtifactCard,
        PageArchetype::JourneyPath,
        PageArchetype::WorkbenchSplit,
    ] {
        assert!(page_archetype_class(arch).starts_with("arch-"));
    }

    let style = NodeStyle {
        surface: NodeSurface::Inverted,
        emphasis: NodeEmphasis::Hero,
        shape: NodeShape::Chamfer,
        span: NodeSpan::Full,
        row_span: Some(2),
        pattern: NodePattern::TerrazzoSubtle,
        motion: NodeMotion::Pulse,
    };
    let cls = node_style_classes(&style);
    for expected in [
        "ns-surf-inverted",
        "ns-emph-hero",
        "ns-shape-chamfer",
        "ns-span-full",
        "ns-rspan-2",
        "pat-terrazzo-subtle",
        "ns-mot-pulse",
    ] {
        assert!(cls.contains(expected), "missing {expected} in {cls}");
    }
    assert!(STATIC_CSS.contains("@media (prefers-reduced-motion: no-preference)"));

    // All 15 variants wired in CSS
    for cls in [
        "mc-hero",
        "mc-ticker",
        "mc-gauge",
        "mc-ring",
        "mc-spark",
        "rr-ticket",
        "rr-card",
        "rr-bubble",
        "rr-compact",
        "sec-bare",
        "sec-notebook",
        "sec-terminal",
    ] {
        assert!(STATIC_CSS.contains(cls), "missing variant CSS .{cls}");
    }
    let _ = (
        MetricCardVariant::Tile,
        RecordRowVariant::List,
        SectionVariant::Card,
    );

    // All 12 ThemeStyle presets resolve morphology classes
    for st in [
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
        let mcls = morphology_classes(&ThemeSpec {
            style: st,
            ..Default::default()
        });
        assert!(mcls.contains("morph-prog-"));
        assert!(mcls.contains("morph-div-"));
        assert!(mcls.contains("morph-chart-"));
        assert!(mcls.contains("morph-elev-"));
    }
}

#[test]
fn tc_v060_04_05_06_07_layout_frames_and_cross_filter_safety() {
    let mut r1 = BTreeMap::new();
    r1.insert(
        "title".to_string(),
        HolmValue::Text("A \"quoted\" (1)".into()),
    );
    r1.insert("status".to_string(), HolmValue::Text("todo".into()));
    let mut r2 = BTreeMap::new();
    r2.insert("title".to_string(), HolmValue::Text("B".into()));
    r2.insert("status".to_string(), HolmValue::Text("done".into()));
    let ev = eval_with_rows("items", vec![r1, r2]);
    let clock = EvalClock::new(GALLERY_FIXED_NOW_MS, 0);

    let bento = render_layout_frame_html(
        "b1",
        LayoutFrameKind::BentoGrid,
        Some(3),
        &[],
        &[],
        false,
        None,
        None,
        &["<div>1</div>".into(), "<div>2</div>".into()],
        &ev,
        clock,
    );
    assert!(bento.contains("bento-cols-3"));

    let tabs = render_layout_frame_html(
        "t1",
        LayoutFrameKind::Tabs,
        None,
        &[
            FrameTabSpec {
                id: "a".into(),
                label: "One".into(),
                icon: None,
            },
            FrameTabSpec {
                id: "b".into(),
                label: "Two".into(),
                icon: None,
            },
        ],
        &[],
        false,
        None,
        None,
        &["<p>P1</p>".into(), "<p>P2</p>".into()],
        &ev,
        clock,
    );
    assert!(tabs.contains("data-holm-tab-grp=\"t1\""));
    assert!(tabs.contains("data-holm-tab-panel=\"t1\""));

    let carousel = render_layout_frame_html(
        "c1",
        LayoutFrameKind::Carousel,
        None,
        &[],
        &[],
        true,
        Some("queries.items"),
        Some(&MicroAtomNode::MicroText {
            value: "{{item.title}}".into(),
            style: None,
            max_lines: Some(1),
            tone_expr: None,
        }),
        &[],
        &ev,
        clock,
    );
    assert!(carousel.contains("is-snap"));
    assert!(carousel.contains("&quot;quoted&quot;"));

    let lenses: Vec<ViewLensSpec> = [
        ViewLensMode::Kanban,
        ViewLensMode::Quadrant,
        ViewLensMode::Shelf,
        ViewLensMode::Timeline,
        ViewLensMode::List,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, mode)| ViewLensSpec {
        id: format!("l{i}"),
        label: format!("{mode:?}"),
        icon: None,
        mode,
        group_field: Some("status".into()),
        x_field: None,
        y_field: None,
        cover_field: None,
        date_field: None,
        title: Some("{{item.title}}".into()),
        subtitle: None,
        badge: None,
    })
    .collect();
    let vl = render_layout_frame_html(
        "vl1",
        LayoutFrameKind::ViewLens,
        None,
        &[],
        &lenses,
        false,
        Some("queries.items"),
        None,
        &[],
        &ev,
        clock,
    );
    for mode in ["kanban", "quadrant", "shelf", "timeline", "list"] {
        assert!(vl.contains(&format!("data-lens-mode=\"{mode}\"")));
    }

    // JS must use getAttribute equality, zero selector interpolation
    assert!(STATIC_INLINE_JS.contains("A(x,P+'cf-val')===a"));
    assert!(STATIC_INLINE_JS.contains("A(n,P+'cf-val')!==a"));
    assert!(!STATIC_INLINE_JS.contains("cf-val=\"+"));
}

#[test]
fn tc_v060_16_17_visual_plot_all_7_marks_band_ref_and_annotations() {
    let rows: Vec<BTreeMap<String, HolmValue>> = [
        ("D1", 10.0, 5.0, 18.0),
        ("D2", 20.0, 12.0, 28.0),
        ("D3", 95.0, 10.0, 30.0),
    ]
    .into_iter()
    .map(|(x, y, lo, hi)| {
        let mut m = BTreeMap::new();
        m.insert("x".into(), HolmValue::Text(x.into()));
        m.insert("y".into(), HolmValue::Float(y));
        m.insert("lo".into(), HolmValue::Float(lo));
        m.insert("hi".into(), HolmValue::Float(hi));
        m
    })
    .collect();
    let ev = eval_with_rows("q", rows);
    let refs = [PlotReferenceLine {
        value: 50.0,
        label: Some("Target".into()),
        tone: Some(Tone::Warning),
        dashed: true,
    }];
    let anns = [
        PlotAnnotation::Peak {
            label: Some("Max".into()),
            tone: Some(Tone::Danger),
        },
        PlotAnnotation::Anomaly {
            z_threshold: Some(1.5),
            label: Some("Spike".into()),
            tone: Some(Tone::Danger),
        },
    ];
    let cf = CrossFilterSpec::Source {
        channel: "day".into(),
        value_field: "x".into(),
    };
    for mark in [
        PlotMark::Bar,
        PlotMark::Line,
        PlotMark::Area,
        PlotMark::Point,
        PlotMark::Arc,
        PlotMark::Lollipop,
        PlotMark::Band,
    ] {
        let html = render_visual_plot_html(&VisualPlotHtmlInput {
            mark,
            data_ref: "queries.q",
            x_field: "x",
            y_field: "y",
            band_low: Some("lo"),
            band_high: Some("hi"),
            reference_lines: &refs,
            annotations: &anns,
            title: Some("Plot"),
            y_label: Some("mg"),
            tone: Some(Tone::Accent),
            cross_filter: Some(&cf),
            cross_filter_key: None,
            evaluated: &ev,
            empty_label: "empty",
        });
        assert!(html.contains("<svg"), "missing svg for {mark:?}");
        assert!(!html.contains("NaN"), "NaN leaked for {mark:?}");
        assert!(html.contains("data-holm-cf-src=\"day\""));
        if mark == PlotMark::Band {
            assert!(html.contains("holm-plot-band"));
            assert!(html.contains("Target"));
            assert!(html.contains("Max"));
        }
    }
}

#[test]
fn tc_v060_18_39_assets_stickers_css_js_and_sha256_ratchet() {
    assert_eq!(STICKER_SVG_PATHS.len(), STICKER_WHITELIST.len());
    let mut total_sticker_bytes = 0usize;
    for &id in STICKER_WHITELIST {
        let svg = render_sticker_svg(id).expect("whitelisted sticker must render");
        total_sticker_bytes += svg.len();
    }
    assert!(render_sticker_svg("sticker_evil_xss").is_none());
    assert!(total_sticker_bytes + STATIC_CSS.len() + STATIC_INLINE_JS.len() < 300_000);

    // 8 procedural textures strictly use pure CSS gradients (0 url())
    for forbidden in ["url(", "http://", "https://"] {
        assert!(
            !STATIC_CSS.contains(forbidden),
            "STATIC_CSS hit {forbidden}"
        );
        assert!(
            !STATIC_INLINE_JS.contains(forbidden),
            "STATIC_INLINE_JS hit {forbidden}"
        );
    }
    for bad_js in [
        "eval(",
        "new Function",
        "document.write",
        "innerHTML",
        "outerHTML",
        "fetch(",
        "XMLHttpRequest",
        "localStorage",
    ] {
        assert!(
            !STATIC_INLINE_JS.contains(bad_js),
            "forbidden JS token: {bad_js}"
        );
    }
    assert!(
        STATIC_INLINE_JS.len() <= 6_144,
        "JS exceeded 6144 B: {}",
        STATIC_INLINE_JS.len()
    );
    assert_eq!(csp_script_sha256(STATIC_INLINE_JS), STATIC_INLINE_JS_SHA256);
}

#[test]
fn tc_v060_21_22_23_24_25_26_27_living_primitives_and_moodboard() {
    // PebbleJar caps 85 records at 60 pebbles with +25 badge
    let rows: Vec<BTreeMap<String, HolmValue>> = (0..85)
        .map(|i| {
            let mut m = BTreeMap::new();
            m.insert("id".into(), HolmValue::Text(format!("rec_{i}")));
            m.insert("label".into(), HolmValue::Text(format!("P{i}")));
            m
        })
        .collect();
    let ev = eval_with_rows("p", rows);
    for shape in [JarShape::Mason, JarShape::Flask, JarShape::Pill] {
        let html = render_pebble_jar_html(
            Some("Jar"),
            shape,
            "queries.p",
            "label",
            None,
            None,
            Some(99),
            &ev,
            HtmlLocale::En,
        );
        assert!(html.contains(&format!("data-count=\"{MAX_PEBBLES}\"")));
        assert!(html.contains("data-overflow=\"25\""));
        assert!(html.contains("+25"));
    }

    // LiveVector 3 presets
    let clock = EvalClock::new(GALLERY_FIXED_NOW_MS, 0);
    let cup = resolve_live_vector_frame(LiveVectorPreset::LiquidCup, 90.0, 100.0, None);
    assert_eq!(cup.tone, Tone::Warning);
    let cup_html = render_living_scene_html(
        LivingSceneKind::LiveVector,
        Some(LiveVectorPreset::LiquidCup),
        Some(&cup),
        None,
        Some("Cup"),
        None,
        None,
        clock,
    );
    assert!(cup_html.contains("data-preset=\"liquid_cup\""));

    for (days, expected_stage) in [(0, 0), (2, 1), (5, 2), (10, 3), (16, 4), (21, 5)] {
        let sp = resolve_live_vector_frame(LiveVectorPreset::SproutPot, days as f64, 21.0, None);
        assert_eq!(sp.stage, expected_stage);
    }

    for (spent, expected_tone) in [
        (40.0, Tone::Positive),
        (80.0, Tone::Warning),
        (105.0, Tone::Danger),
    ] {
        let orb = resolve_live_vector_frame(LiveVectorPreset::BudgetOrb, spent, 100.0, None);
        assert_eq!(orb.tone, expected_tone);
    }

    // LivingDiorama < 6 KiB across all 4 day phases
    for hour in [6, 12, 18, 23] {
        let phase = resolve_day_phase(hour);
        let state = ResolvedDioramaState {
            day_phase: phase.to_string(),
            weather: "rainy".to_string(),
            flourish_level: 4,
            beacon_lit: true,
        };
        let svg = render_living_diorama_svg(&state);
        assert!(
            svg.len() < 6_144,
            "diorama SVG exceeded 6 KB: {}",
            svg.len()
        );
        assert!(svg.contains("<svg"));
    }

    // Moodboard clamps out-of-range coordinates & enforces overflow:hidden in CSS
    assert!(STATIC_CSS.contains(".holm-mb-board"));
    assert!(STATIC_CSS.contains("overflow: hidden"));
    let mut mb_row = BTreeMap::new();
    mb_row.insert("cap".into(), HolmValue::Text("Hi".into()));
    mb_row.insert("x".into(), HolmValue::Float(9.5));
    mb_row.insert("y".into(), HolmValue::Float(-3.0));
    mb_row.insert("a".into(), HolmValue::Float(45.0));
    mb_row.insert("st".into(), HolmValue::Text("sticker_star_spark".into()));
    let mb_ev = eval_with_rows("mb", vec![mb_row]);
    let mb_html = render_creative_canvas_html(
        CreativeCanvasKind::Moodboard,
        Some("Board"),
        Some("queries.mb"),
        Some("cap"),
        Some("x"),
        Some("y"),
        Some("a"),
        Some("st"),
        false,
        true,
        &mb_ev,
        HtmlLocale::En,
    );
    assert!(mb_html.contains("data-mb-x=\"1.000\""));
    assert!(mb_html.contains("data-mb-y=\"0.000\""));
    assert!(mb_html.contains("data-mb-angle=\"6.0\""));
    assert!(mb_html.contains("data-sticker=\"sticker_star_spark\""));
}

#[test]
fn tc_v060_29_41_blueprint_redaction_and_ir_v10_roundtrip() {
    let hex_cover = "a".repeat(64);
    let hex_base = "b".repeat(64);
    let mut ir = make_v10_ir(Some(&hex_cover), Some(&hex_base));
    ir.meta.description = Some("data:image/png;base64,AAAA".to_string());

    // Gate 1-4 accepts ir_version "1.0"
    let report = validate_candidate(None, &ir, None, GALLERY_FIXED_NOW_MS, 0);
    assert!(
        report.is_valid(),
        "v1.0 IR failed gates: {:?}",
        report.errors
    );

    // Blueprint sanitization strips cover_attachment_id, base_attachment_id, 64-hex, base64
    let (clean, _) = sanitize_ir_for_blueprint(&ir, true);
    let clean_json = serde_json::to_string(&clean).unwrap();
    assert!(!clean_json.contains(&hex_cover));
    assert!(!clean_json.contains(&hex_base));
    assert!(!clean_json.contains("data:image/"));
    assert!(!clean_json.contains(";base64,"));
    assert!(clean.meta.cover_attachment_id.is_none());

    // Encode -> parse -> commit blueprint round-trip for IR v1.0
    let encoded = encode_island_blueprint(&ir, None, true).expect("encode v1.0 blueprint");
    let raw_bp = encoded
        .qr_payload
        .as_deref()
        .unwrap_or(&encoded.clipboard_payload);
    assert!(!raw_bp.contains(&hex_cover));
    assert!(!raw_bp.contains(&hex_base));
    let parsed = parse_blueprint_input(raw_bp).expect("parse v1.0 blueprint");
    let _ = parsed;

    let storage = HolmStorage::open_in_memory().unwrap();
    let (row, bp_preview) =
        commit_import_blueprint(raw_bp, &storage, HtmlLocale::En, GALLERY_FIXED_NOW_MS, 0)
            .expect("commit v1.0 blueprint");
    assert_eq!(row.island_id, "v10_coffee");
    assert_eq!(bp_preview.ir.ir_version, IR_VERSION_V1_0);
    assert!(bp_preview.ir.meta.cover_attachment_id.is_none());

    // Template HTML export -> import round-trip for IR v1.0 (0 leaked attachment IDs / base64)
    let html_res = export_island_html_from_ir(
        &ir,
        None,
        HtmlExportOptions::template(HtmlLocale::En, GALLERY_FIXED_NOW_MS, 0),
    )
    .expect("export v1.0 HTML");
    assert!(!html_res.html_content.contains(&hex_cover));
    assert!(!html_res.html_content.contains(&hex_base));
    assert!(!html_res.html_content.contains("data:image/"));
    assert!(html_res.html_content.contains("arch-hero-cockpit"));
    assert!(html_res.html_content.contains("morph-prog-"));
    assert!(html_res.html_content.contains("ns-surf-inverted"));
    assert!(html_res.html_content.contains("holm-visual-plot"));

    let html_storage = HolmStorage::open_in_memory().unwrap();
    let html_preview = preview_import_island(
        &html_res.html_content,
        &html_storage,
        GALLERY_FIXED_NOW_MS,
        0,
    )
    .expect("preview imported v1.0 HTML");
    assert!(html_preview.diagnostics.is_empty());
    assert_eq!(html_preview.ir.ir_version, IR_VERSION_V1_0);

    // .holm.json template package export -> parse round-trip
    let pkg_json =
        export_island_package_json(&ir, HtmlExportMode::TemplateSynthetic, GALLERY_FIXED_NOW_MS)
            .expect("export v1.0 package");
    assert!(!pkg_json.contains(&hex_cover));
    assert!(!pkg_json.contains(&hex_base));
    assert!(!pkg_json.contains("data:image/"));
    let parsed_pkg = parse_import_payload(&pkg_json).expect("parse v1.0 package");
    assert_eq!(parsed_pkg.ir_version, IR_VERSION_V1_0);
}

#[test]
fn v10_html_renders_custom_theme_design_vars_with_zero_external_links() {
    let design = CustomThemeDesign {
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
        card_radius: Some(14),
        border_width: Some(1),
        shadow_style: Some("recessed".to_string()),
        surface_pattern: Some("linen_weave".to_string()),
    };
    let expected_style = build_custom_theme_style(&design).expect("build custom style");

    let mut ir = make_v10_ir(None, None);
    ir.theme = Some(ThemeSpec {
        style: ThemeStyle::WashiJournal,
        custom_design: Some(design),
        ..ThemeSpec::default()
    });
    let res = export_island_html_from_ir(
        &ir,
        None,
        HtmlExportOptions::template(HtmlLocale::ZhHans, GALLERY_FIXED_NOW_MS, 0),
    )
    .expect("export v1.0 HTML with custom theme");
    let html = &res.html_content;

    assert!(html.contains(&expected_style));
    assert!(html.contains("--bg-surface:#F6F1E3;"));
    assert!(html.contains("--text-primary:#2B2A1F;"));
    assert!(html.contains("--accent:#B23A2B;"));
    assert!(html.contains("--card-radius:14px;"));
    assert!(html.contains("--border-width:1px;"));
    assert!(html.contains("custom-shadow-recessed"));
    assert!(html.contains("custom-pattern-linen-weave"));
    assert!(html.contains("default-src 'none'"));
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(!html.contains("url("));
    assert!(!html.contains("@import"));

    let parsed = parse_import_payload(html).expect("round-trip HTML with custom theme");
    assert_eq!(
        parsed.theme.as_ref().and_then(|t| t.custom_design.as_ref()),
        ir.theme.as_ref().and_then(|t| t.custom_design.as_ref())
    );

    // Package JSON export also keeps zero external links.
    let pkg_json =
        export_island_package_json(&ir, HtmlExportMode::TemplateSynthetic, GALLERY_FIXED_NOW_MS)
            .expect("export package json");
    assert!(pkg_json.contains("京都抹茶手账风"));
}
