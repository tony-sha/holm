use std::collections::BTreeMap;
use std::time::Instant;

use holm_html::{
    build_csp_meta, build_suffixed_island_id, commit_import_island, csp_script_sha256, escape_html,
    escape_json_for_script, export_island_html, export_island_html_from_ir,
    export_island_package_json, export_stored_island_package_json, extract_holm_spec_json,
    parse_import_payload, preview_import_island, render_chart_html, resolve_conflict_island_id,
    HtmlError, HtmlExportMode, HtmlExportOptions, HtmlLocale, MAX_IMPORT_BYTES,
    MAX_RENAME_ATTEMPTS, STATIC_CSS, STATIC_INLINE_JS, STATIC_INLINE_JS_SHA256,
};
use holm_ir::ir::SegmentedOption;
use holm_ir::{
    ActionBinding, ActionDef, ActionStep, ButtonStyle, ChartType, DesktopColumn, DesktopLayout,
    EntitySpec, FieldSpec, FieldType, FormMode, HolmValue, IslandIr, IslandMeta, QuerySpec,
    SchemaSpec, StackAlignment, StateFieldSpec, TextStyle, ThresholdLine, Tone, ViewNode,
    ViewNodeKind, IR_VERSION_V0_5,
};
use holm_runtime::{ir_entity_binding, ChartPoint};
use holm_storage::HolmStorage;
use holm_validator::is_valid_identifier;
use serde_json::json;

const TEST_NOW_MS: i64 = 1_766_200_000_000;
const TEST_TZ_SECS: i32 = 8 * 3600;

fn load_seed_ir(file_name: &str) -> IslandIr {
    let path = format!("{}/../../seeds/{file_name}", env!("CARGO_MANIFEST_DIR"));
    let raw = std::fs::read_to_string(&path).expect("read seed json");
    serde_json::from_str(&raw).expect("parse seed json")
}

fn storage_with_ir(ir: &IslandIr) -> HolmStorage {
    let st = HolmStorage::open_in_memory_with_node_id(Some("test_node")).expect("open memory db");
    let raw = serde_json::to_string(ir).expect("serialize ir");
    st.create_island(&ir.meta.island_id, &ir.meta.name, &raw, "init", TEST_NOW_MS)
        .expect("create island");
    st
}

fn build_all_20_primitives_ir() -> IslandIr {
    let mut fields = BTreeMap::new();
    fields.insert(
        "title".to_string(),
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
        "amount".to_string(),
        FieldSpec {
            field_type: FieldType::Number,
            required: true,
            default: Some(HolmValue::Float(10.0)),
            min: Some(0.0),
            max: Some(1000.0),
            enum_values: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    fields.insert(
        "category".to_string(),
        FieldSpec {
            field_type: FieldType::Enum,
            required: true,
            default: Some(HolmValue::Text("alpha".to_string())),
            min: None,
            max: None,
            enum_values: Some(vec!["alpha".to_string(), "beta".to_string()]),
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );

    let mut entities = BTreeMap::new();
    entities.insert(
        "item".to_string(),
        EntitySpec {
            label: Some("Items".to_string()),
            fields,
        },
    );

    let mut state = BTreeMap::new();
    state.insert(
        "search".to_string(),
        StateFieldSpec {
            field_type: FieldType::Text,
            default: HolmValue::Text(String::new()),
        },
    );
    state.insert(
        "tab".to_string(),
        StateFieldSpec {
            field_type: FieldType::Text,
            default: HolmValue::Text("all".to_string()),
        },
    );

    let mut queries = BTreeMap::new();
    queries.insert(
        "all_items".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "item".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::new(),
            compute: BTreeMap::new(),
            order_by: None,
            limit: Some(50),
        },
    );
    let mut agg = BTreeMap::new();
    agg.insert("total".to_string(), "sum(amount)".to_string());
    agg.insert("cnt".to_string(), "count()".to_string());
    queries.insert(
        "summary".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "item".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: agg,
            compute: BTreeMap::new(),
            order_by: None,
            limit: None,
        },
    );
    let mut by_cat_agg = BTreeMap::new();
    by_cat_agg.insert("total".to_string(), "sum(amount)".to_string());
    queries.insert(
        "by_cat".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "item".to_string(),
            filter: None,
            group_by: Some("category".to_string()),
            group_alias: Some("cat".to_string()),
            fill_empty_buckets: None,
            aggregate: by_cat_agg,
            compute: BTreeMap::new(),
            order_by: None,
            limit: None,
        },
    );

    let noop = ActionBinding {
        action: "noop".to_string(),
        params: BTreeMap::new(),
    };

    let home = ViewNode {
        id: "root_page".to_string(),
        column: None,
        kind: ViewNodeKind::Page {
            title: "All Primitives Showcase".to_string(),
            subtitle: Some("Testing all 20 primitives".to_string()),
            desktop_layout: Some(DesktopLayout::TwoColumn),
            toolbar: vec![ViewNode {
                id: "tb_icon".to_string(),
                column: None,
                kind: ViewNodeKind::IconButton {
                    icon: "plus".to_string(),
                    label: "Add".to_string(),
                    shortcut: Some("cmd+n".to_string()),
                    disabled: None,
                    action: noop.clone(),
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            }],
            children: vec![
                ViewNode {
                    id: "mg".to_string(),
                    column: Some(DesktopColumn::Full),
                    kind: ViewNodeKind::MetricGrid {
                        columns: Some(2),
                        children: vec![
                            ViewNode {
                                id: "mc1".to_string(),
                                column: None,
                                kind: ViewNodeKind::MetricCard {
                                    label: "Total".to_string(),
                                    value: "{{queries.summary.total}}".to_string(),
                                    subtitle: Some("Sum".to_string()),
                                    tone: Some(Tone::Positive),
                                    spark_data: None,
                                    target: None,
                                    variant: None,
                                },
                                cross_filter: None,
                                node_style: None,
                                tone_expr: None,
                            },
                            ViewNode {
                                id: "mc2".to_string(),
                                column: None,
                                kind: ViewNodeKind::MetricCard {
                                    label: "Count".to_string(),
                                    value: "{{queries.summary.cnt}}".to_string(),
                                    subtitle: None,
                                    tone: Some(Tone::Danger),
                                    spark_data: None,
                                    target: None,
                                    variant: None,
                                },
                                cross_filter: None,
                                node_style: None,
                                tone_expr: None,
                            },
                        ],
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
                ViewNode {
                    id: "sec_left".to_string(),
                    column: Some(DesktopColumn::Left),
                    kind: ViewNodeKind::Section {
                        title: Some("Controls".to_string()),
                        subtitle: Some("Stacks, inputs, chips".to_string()),
                        children: vec![ViewNode {
                            id: "vs".to_string(),
                            column: None,
                            kind: ViewNodeKind::VStack {
                                spacing: Some(8),
                                alignment: Some(StackAlignment::Leading),
                                children: vec![
                                    ViewNode {
                                        id: "hs".to_string(),
                                        column: None,
                                        kind: ViewNodeKind::HStack {
                                            spacing: Some(8),
                                            alignment: Some(StackAlignment::Center),
                                            children: vec![
                                                ViewNode {
                                                    id: "btn_p".to_string(),
                                                    column: None,
                                                    kind: ViewNodeKind::Button {
                                                        label: "Primary".to_string(),
                                                        icon: Some("sparkles".to_string()),
                                                        style: Some(ButtonStyle::Primary),
                                                        shortcut: Some("cmd+enter".to_string()),
                                                        disabled: None,
                                                        action: noop.clone(),
                                                    },
                                                    cross_filter: None,
                                                    node_style: None,
                                                    tone_expr: None,
                                                },
                                                ViewNode {
                                                    id: "txt_h".to_string(),
                                                    column: None,
                                                    kind: ViewNodeKind::Text {
                                                        content: "Headline note".to_string(),
                                                        style: Some(TextStyle::Headline),
                                                        tone: Some(Tone::Accent),
                                                    },
                                                    cross_filter: None,
                                                    node_style: None,
                                                    tone_expr: None,
                                                },
                                            ],
                                        },
                                        cross_filter: None,
                                        node_style: None,
                                        tone_expr: None,
                                    },
                                    ViewNode {
                                        id: "chips".to_string(),
                                        column: None,
                                        kind: ViewNodeKind::ActionChips {
                                            children: vec![ViewNode {
                                                id: "chip1".to_string(),
                                                column: None,
                                                kind: ViewNodeKind::ChipItem {
                                                    label: "Quick".to_string(),
                                                    icon: Some("bolt".to_string()),
                                                    active: Some("true".to_string()),
                                                    tone: Some(Tone::Warning),
                                                    action: noop.clone(),
                                                },
                                                cross_filter: None,
                                                node_style: None,
                                                tone_expr: None,
                                            }],
                                            custom_label: None,
                                            custom_form: None,
                                        },
                                        cross_filter: None,
                                        node_style: None,
                                        tone_expr: None,
                                    },
                                    ViewNode {
                                        id: "srch".to_string(),
                                        column: None,
                                        kind: ViewNodeKind::SearchBar {
                                            state_key: "search".to_string(),
                                            placeholder: Some("Filter items".to_string()),
                                        },
                                        cross_filter: None,
                                        node_style: None,
                                        tone_expr: None,
                                    },
                                    ViewNode {
                                        id: "seg".to_string(),
                                        column: None,
                                        kind: ViewNodeKind::SegmentedControl {
                                            state_key: "tab".to_string(),
                                            label: Some("Category".to_string()),
                                            options: vec![
                                                SegmentedOption {
                                                    value: "all".to_string(),
                                                    label: "All".to_string(),
                                                    icon: None,
                                                },
                                                SegmentedOption {
                                                    value: "alpha".to_string(),
                                                    label: "alpha".to_string(),
                                                    icon: None,
                                                },
                                            ],
                                        },
                                        cross_filter: None,
                                        node_style: None,
                                        tone_expr: None,
                                    },
                                    ViewNode {
                                        id: "pb".to_string(),
                                        column: None,
                                        kind: ViewNodeKind::ProgressBar {
                                            label: Some("Goal".to_string()),
                                            current: "queries.summary.total".to_string(),
                                            target: "100".to_string(),
                                            subtitle: Some("Monthly target".to_string()),
                                            show_percentage: Some(true),
                                            tone: Some(Tone::Accent),
                                        },
                                        cross_filter: None,
                                        node_style: None,
                                        tone_expr: None,
                                    },
                                ],
                            },
                            cross_filter: None,
                            node_style: None,
                            tone_expr: None,
                        }],
                        variant: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
                ViewNode {
                    id: "sec_right".to_string(),
                    column: Some(DesktopColumn::Right),
                    kind: ViewNodeKind::Section {
                        title: Some("Chart & List".to_string()),
                        subtitle: None,
                        children: vec![
                            ViewNode {
                                id: "ch".to_string(),
                                column: None,
                                kind: ViewNodeKind::Chart {
                                    chart_type: ChartType::Pie,
                                    data: "queries.by_cat".to_string(),
                                    x: "cat".to_string(),
                                    y: "total".to_string(),
                                    title: Some("Share".to_string()),
                                    y_label: Some("pts".to_string()),
                                    threshold_line: None,
                                    tone: Some(Tone::Accent),
                                },
                                cross_filter: None,
                                node_style: None,
                                tone_expr: None,
                            },
                            ViewNode {
                                id: "lst".to_string(),
                                column: None,
                                kind: ViewNodeKind::List {
                                    data: "queries.all_items".to_string(),
                                    item_template: Box::new(ViewNode {
                                        id: "rr".to_string(),
                                        column: None,
                                        kind: ViewNodeKind::RecordRow {
                                            title: "{{item.title}}".to_string(),
                                            subtitle: Some("{{item.category}}".to_string()),
                                            trailing: Some("{{item.amount}}".to_string()),
                                            badge: Some("{{item.category}}".to_string()),
                                            tone: Some(Tone::Neutral),
                                            progress: Some("item.amount / 100".to_string()),
                                            on_tap: None,
                                            card_layout: None,
                                            variant: None,
                                        },
                                        cross_filter: None,
                                        node_style: None,
                                        tone_expr: None,
                                    }),
                                    empty_state: Box::new(ViewNode {
                                        id: "es".to_string(),
                                        column: None,
                                        kind: ViewNodeKind::EmptyState {
                                            icon: Some("tray".to_string()),
                                            title: "No items".to_string(),
                                            subtitle: Some("Add your first item".to_string()),
                                            action: Some(noop.clone()),
                                            action_label: Some("Add".to_string()),
                                            starter_prompts: None,
                                        },
                                        cross_filter: None,
                                        node_style: None,
                                        tone_expr: None,
                                    }),
                                    on_delete: None,
                                    card_layout: None,
                                    sortable: false,
                                    sort_field: None,
                                    sortable_filter_state_key: None,
                                },
                                cross_filter: None,
                                node_style: None,
                                tone_expr: None,
                            },
                        ],
                        variant: None,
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

    let create_view = ViewNode {
        id: "create_page".to_string(),
        column: None,
        kind: ViewNodeKind::Page {
            title: "New Item".to_string(),
            subtitle: None,
            desktop_layout: Some(DesktopLayout::SingleColumn),
            toolbar: vec![],
            children: vec![ViewNode {
                id: "create_form".to_string(),
                column: None,
                kind: ViewNodeKind::Form {
                    entity: "item".to_string(),
                    mode: FormMode::Create,
                    record_id: None,
                    submit_action: "noop".to_string(),
                    submit_label: Some("Save".to_string()),
                    children: vec![
                        ViewNode {
                            id: "fi_title".to_string(),
                            column: None,
                            kind: ViewNodeKind::FieldInput {
                                field: "title".to_string(),
                                label: "Title".to_string(),
                                placeholder: Some("Enter title".to_string()),
                                input_style: holm_ir::FieldInputStyle::Auto,
                                role: holm_ir::FieldInputRole::Default,
                            },
                            cross_filter: None,
                            node_style: None,
                            tone_expr: None,
                        },
                        ViewNode {
                            id: "fi_amount".to_string(),
                            column: None,
                            kind: ViewNodeKind::FieldInput {
                                field: "amount".to_string(),
                                label: "Amount".to_string(),
                                placeholder: None,
                                input_style: holm_ir::FieldInputStyle::Auto,
                                role: holm_ir::FieldInputRole::Default,
                            },
                            cross_filter: None,
                            node_style: None,
                            tone_expr: None,
                        },
                    ],
                    presentation: holm_ir::FormPresentation::Compact,
                    collapsible: false,
                    trigger_label: None,
                    ai_assist_label: None,
                    sample_prompts: None,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            }],
            archetype: None,
            layout_explicit: false,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    };

    let mut views = BTreeMap::new();
    views.insert("home".to_string(), home);
    views.insert("create".to_string(), create_view);

    let mut actions = BTreeMap::new();
    actions.insert(
        "noop".to_string(),
        ActionDef {
            confirm: None,
            steps: vec![ActionStep::Toast {
                message: "ok".to_string(),
                tone: Some(Tone::Positive),
            }],
        },
    );

    IslandIr {
        ir_version: IR_VERSION_V0_5.to_string(),
        meta: IslandMeta {
            island_id: "all_primitives".to_string(),
            name: "All Primitives".to_string(),
            description: Some("Full primitive coverage".to_string()),
            icon: "sparkles".to_string(),
            accent: "indigo".to_string(),
            capabilities: vec!["local_storage".to_string()],
            cover_attachment_id: None,
        },
        schema: SchemaSpec { entities },
        state,
        queries,
        views,
        actions,
        integrations: None,
        theme: None,
        reminders: Vec::new(),
    }
}

#[test]
fn escape_json_for_script_is_valid_rfc8259_and_blocks_breakout() {
    let payload = json!({
        "a": "</script><script>alert(1)</script>",
        "b": "<!-- comment -->",
        "c": "<SCRIPT type='x'>",
        "d": "line1\u{2028}line2\u{2029}end",
        "e": "quotes \"and\" 'single' & < >"
    });
    let raw = serde_json::to_string(&payload).unwrap();
    let escaped = escape_json_for_script(&raw);

    assert!(!escaped.contains("</script"), "must escape </");
    assert!(!escaped.contains("<!--"), "must escape <!--");
    assert!(!escaped.contains("-->"), "must escape -->");
    assert!(
        !escaped.contains("<SCRIPT"),
        "must escape <script case-insensitively"
    );
    assert!(!escaped.contains('\u{2028}'), "must escape U+2028");
    assert!(!escaped.contains('\u{2029}'), "must escape U+2029");
    assert!(
        !escaped.contains(r"<\!--"),
        "must never emit illegal RFC 8259 \\! escape"
    );

    assert!(escaped.contains(r"\u003c/"));
    assert!(escaped.contains(r"\u003c!--"));
    assert!(escaped.contains(r"--\u003e"));
    assert!(escaped.contains(r"\u003cSCRIPT"));
    assert!(escaped.contains(r"\u003e"));
    assert!(escaped.contains(r"\u0026"));
    assert!(escaped.contains(r"\u2028"));
    assert!(escaped.contains(r"\u2029"));

    // Must round-trip losslessly through serde_json!
    let round_trip: serde_json::Value =
        serde_json::from_str(&escaped).expect("escaped JSON must be strictly valid RFC 8259");
    assert_eq!(round_trip, payload);
}

#[test]
fn csp_sha256_pin_and_static_assets_are_strict() {
    let computed = csp_script_sha256(STATIC_INLINE_JS);
    assert_eq!(
        computed, STATIC_INLINE_JS_SHA256,
        "STATIC_INLINE_JS_SHA256 out of date; update to {computed}"
    );
    // Known FIPS 180-4 vector: SHA-256("abc")
    assert_eq!(
        csp_script_sha256("abc"),
        "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
    );
    assert!(
        STATIC_INLINE_JS.len() <= 6144,
        "inline JS exceeds 6 KiB budget"
    );

    let csp = build_csp_meta(&computed);
    assert!(csp.contains(&format!("script-src 'sha256-{computed}'")));
    assert!(!csp.contains("script-src 'unsafe-inline'"));
    assert!(csp.contains("default-src 'none'"));
    assert!(csp.contains("base-uri 'none'"));
    assert!(csp.contains("form-action 'none'"));

    // Forbidden JS patterns
    for forbidden in [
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
            !STATIC_INLINE_JS.contains(forbidden),
            "forbidden JS token found: {forbidden}"
        );
    }

    // Forbidden external URLs in CSS/JS
    for url in ["http://", "https://", "url("] {
        assert!(
            !STATIC_CSS.contains(url),
            "external reference in CSS: {url}"
        );
        assert!(
            !STATIC_INLINE_JS.contains(url),
            "external reference in JS: {url}"
        );
    }
    assert!(STATIC_CSS.contains("@media (prefers-color-scheme: dark)"));
    assert!(STATIC_CSS.contains("@media print"));
    assert!(STATIC_CSS.contains("tabular-nums"));
}

#[test]
fn all_5_chart_types_render_cleanly_and_sanitize_non_finite() {
    let points = vec![
        ChartPoint {
            x: HolmValue::Text("Mon".into()),
            x_label: "Mon <x>".into(),
            y: 120.0,
        },
        ChartPoint {
            x: HolmValue::Text("Tue".into()),
            x_label: "Tue".into(),
            y: f64::NAN,
        },
        ChartPoint {
            x: HolmValue::Text("Wed".into()),
            x_label: "Wed".into(),
            y: f64::INFINITY,
        },
        ChartPoint {
            x: HolmValue::Text("Thu".into()),
            x_label: "Thu".into(),
            y: 260.0,
        },
    ];
    let th = ThresholdLine {
        value: 200.0,
        label: Some("Limit <200>".into()),
        tone: Some(Tone::Warning),
    };

    for ct in [
        ChartType::Bar,
        ChartType::Line,
        ChartType::Area,
        ChartType::Pie,
        ChartType::HorizontalBar,
    ] {
        let html = render_chart_html(
            ct,
            Some("Weekly <chart>"),
            Some("mg"),
            Some(&th),
            Some(Tone::Accent),
            &points,
            "No data",
        );
        assert!(html.contains("<svg"), "missing svg for {ct:?}");
        assert!(html.contains("<title>"), "missing tooltip title for {ct:?}");
        assert!(!html.contains("NaN"), "NaN leaked for {ct:?}");
        assert!(!html.contains("inf"), "inf leaked for {ct:?}");
        assert!(!html.contains("style=\""), "inline style found for {ct:?}");
        assert!(
            html.contains("&lt;chart&gt;"),
            "title not escaped for {ct:?}"
        );
        assert!(html.contains("&lt;x&gt;"), "x_label not escaped for {ct:?}");
        if ct == ChartType::Pie {
            assert!(
                !html.contains("stroke-dasharray"),
                "pie chart must ignore threshold_line"
            );
            assert!(html.contains("pie-swatch-0"));
        } else {
            assert!(
                html.contains("stroke-dasharray=\"5 4\""),
                "missing threshold line for {ct:?}"
            );
        }
    }

    let empty = render_chart_html(
        ChartType::Bar,
        Some("Empty"),
        None,
        None,
        None,
        &[],
        "No data",
    );
    assert!(empty.contains("No data"));
}

#[test]
fn all_20_primitives_render_without_inline_styles_or_external_urls() {
    let ir = build_all_20_primitives_ir();
    let opts = HtmlExportOptions::template(HtmlLocale::En, TEST_NOW_MS, TEST_TZ_SECS);
    let res = export_island_html_from_ir(&ir, None, opts).expect("export all primitives");

    let html = &res.html_content;
    for marker in [
        "holm-page",
        "holm-section",
        "holm-vstack",
        "holm-hstack",
        "holm-metric-grid",
        "holm-metric-card",
        "holm-chart-card",
        "holm-list",
        "holm-record-row",
        "holm-text",
        "holm-chips",
        "holm-chip",
        "holm-btn",
        "holm-icon-btn",
        "holm-search-input",
        "holm-progress-card",
        "holm-segmented",
        "holm-form-preview",
        "holm-field-item",
    ] {
        assert!(html.contains(marker), "missing primitive marker: {marker}");
    }
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(
        !html.contains("style=\""),
        "no inline style attributes allowed"
    );

    // Empty storage FullArchive should render the EmptyState primitive too.
    let empty_opts = HtmlExportOptions {
        mode: HtmlExportMode::FullArchive,
        locale: HtmlLocale::En,
        now_ms: TEST_NOW_MS,
        tz_offset_secs: TEST_TZ_SECS,
    };
    let empty_res =
        export_island_html_from_ir(&ir, None, empty_opts).expect("export empty archive");
    assert!(empty_res.html_content.contains("holm-empty"));
}

#[test]
fn xss_corpus_is_neutralized_across_html_and_embedded_spec() {
    let mut ir = build_all_20_primitives_ir();
    let xss =
        "</script><script>alert(1)</script><!--<img src=x onerror=alert(2)>-->\u{2028}\u{2029}'\"";
    ir.meta.name = format!("Evil {xss}");
    ir.meta.accent = "red;background:url(javascript:alert(3))".to_string();
    if let ViewNodeKind::Page { title, .. } = &mut ir.views.get_mut("home").unwrap().kind {
        *title = format!("Title {xss}");
    }

    let st = storage_with_ir(&ir);
    let binding = ir_entity_binding(&ir, "item");
    let mut payload = BTreeMap::new();
    payload.insert("title".to_string(), json!(format!("Row {xss}")));
    payload.insert("amount".to_string(), json!(42.0));
    payload.insert("category".to_string(), json!("alpha"));
    st.insert_record(
        &ir.meta.island_id,
        "item",
        1,
        payload,
        &binding,
        TEST_NOW_MS,
    )
    .expect("insert xss record");

    let res = export_island_html(
        &st,
        &ir.meta.island_id,
        HtmlExportOptions {
            mode: HtmlExportMode::FullArchive,
            locale: HtmlLocale::En,
            now_ms: TEST_NOW_MS,
            tz_offset_secs: TEST_TZ_SECS,
        },
    )
    .expect("export xss archive");

    let html = &res.html_content;
    let spec_start = html
        .find("<script type=\"application/json\" id=\"holm-spec\">")
        .expect("spec start");
    let spec_end = html[spec_start..].find("</script>").expect("spec end") + spec_start;
    let dom_only = format!("{}{}", &html[..spec_start], &html[spec_end..]);

    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(!html.contains("<img src=x onerror=alert(2)>"));
    assert!(!dom_only.contains("url(javascript:alert(3))"));
    assert!(!dom_only.contains("red;background"));
    assert!(dom_only.contains(&escape_html("<img src=x onerror=alert(2)>")));

    // Embedded spec still extracts and parses cleanly!
    let spec = extract_holm_spec_json(html).expect("extract holm-spec");
    let parsed_ir = parse_import_payload(html).expect("round-trip parse xss html");
    assert_eq!(parsed_ir.meta.name, ir.meta.name);
    assert!(!spec.contains("</script"));
    assert!(!spec.contains(r"<\!--"));
    assert!(!spec.contains("Row "));
}

#[test]
fn template_mode_excludes_real_records_and_archive_excludes_them_from_spec() {
    let ir = load_seed_ir("caffeine_tracker.json");
    let st = storage_with_ir(&ir);
    let binding = ir_entity_binding(&ir, "entry");
    let secret = "CANARY_SECRET_DRINK_998877";

    let mut payload = BTreeMap::new();
    payload.insert("drink".to_string(), json!(secret));
    payload.insert("mg".to_string(), json!(150.0));
    payload.insert("size_ml".to_string(), json!(300.0));
    payload.insert("taken_at".to_string(), json!(TEST_NOW_MS));
    payload.insert("note".to_string(), json!("TOP_SECRET_NOTE"));
    let rec = st
        .insert_record(
            &ir.meta.island_id,
            "entry",
            1,
            payload,
            &binding,
            TEST_NOW_MS,
        )
        .expect("insert live record");

    let mut deleted_payload = BTreeMap::new();
    deleted_payload.insert("drink".to_string(), json!("DELETED_CANARY_445566"));
    deleted_payload.insert("mg".to_string(), json!(80.0));
    deleted_payload.insert("taken_at".to_string(), json!(TEST_NOW_MS));
    let del_rec = st
        .insert_record(
            &ir.meta.island_id,
            "entry",
            1,
            deleted_payload,
            &binding,
            TEST_NOW_MS,
        )
        .expect("insert deleted record");
    st.soft_delete_record(
        &ir.meta.island_id,
        "entry",
        &del_rec.record_id,
        TEST_NOW_MS + 1,
    )
    .expect("soft delete");

    // TemplateSynthetic: ZERO real records anywhere
    let tmpl = export_island_html(
        &st,
        &ir.meta.island_id,
        HtmlExportOptions::template(HtmlLocale::ZhHans, TEST_NOW_MS, TEST_TZ_SECS),
    )
    .expect("export template");
    assert_eq!(tmpl.included_record_count, 0);
    assert!(!tmpl.html_content.contains(secret));
    assert!(!tmpl.html_content.contains("TOP_SECRET_NOTE"));
    assert!(!tmpl.html_content.contains("DELETED_CANARY_445566"));

    // FullArchive: active record rendered in HTML, soft-deleted excluded, #holm-spec excludes ALL records
    let arch = export_island_html(
        &st,
        &ir.meta.island_id,
        HtmlExportOptions {
            mode: HtmlExportMode::FullArchive,
            locale: HtmlLocale::ZhHans,
            now_ms: TEST_NOW_MS,
            tz_offset_secs: TEST_TZ_SECS,
        },
    )
    .expect("export archive");
    assert_eq!(arch.included_record_count, 1);
    assert!(arch.html_content.contains(secret));
    assert!(!arch.html_content.contains("DELETED_CANARY_445566"));
    let spec = extract_holm_spec_json(&arch.html_content).expect("extract spec");
    assert!(!spec.contains(secret));
    assert!(!spec.contains(&rec.record_id));
}

#[test]
fn all_3_seed_islands_export_bilingual_and_round_trip_import() {
    let cases = [
        ("caffeine_tracker.json", "Caffeine Radar"),
        ("daily_ledger.json", "Daily Ledger"),
        ("habit_pulse.json", "Habit Pulse"),
    ];

    for (file, expected_en_title) in cases {
        let ir = load_seed_ir(file);
        let st = storage_with_ir(&ir);

        let zh = export_island_html(
            &st,
            &ir.meta.island_id,
            HtmlExportOptions::template(HtmlLocale::ZhHans, TEST_NOW_MS, TEST_TZ_SECS),
        )
        .expect("export zh");
        assert!(zh.html_content.contains(&ir.meta.name));

        let en = export_island_html(
            &st,
            &ir.meta.island_id,
            HtmlExportOptions::template(HtmlLocale::En, TEST_NOW_MS, TEST_TZ_SECS),
        )
        .expect("export en");
        assert!(
            en.html_content.contains(expected_en_title),
            "expected English overlay '{expected_en_title}' for {file}"
        );

        // Round-trip import from HTML into fresh DB passes all 4 gates
        let fresh = HolmStorage::open_in_memory().unwrap();
        let preview = preview_import_island(&en.html_content, &fresh, TEST_NOW_MS, TEST_TZ_SECS)
            .expect("preview html import");
        assert!(
            preview.diagnostics.is_empty(),
            "diagnostics for {file}: {:?}",
            preview.diagnostics
        );
        assert!(!preview.renamed_due_to_conflict);
        let created = commit_import_island(&en.html_content, &fresh, TEST_NOW_MS, TEST_TZ_SECS)
            .expect("commit html import");
        assert_eq!(created.island_id, ir.meta.island_id);

        // Round-trip import from .holm.json into DB with existing island auto-renames!
        let pkg_json = export_stored_island_package_json(&st, &ir.meta.island_id, TEST_NOW_MS)
            .expect("export .holm.json");
        let conflict_preview = preview_import_island(&pkg_json, &fresh, TEST_NOW_MS, TEST_TZ_SECS)
            .expect("preview conflict");
        assert!(conflict_preview.renamed_due_to_conflict);
        assert_eq!(
            conflict_preview.resolved_island_id,
            format!("{}_2", ir.meta.island_id)
        );
        assert!(conflict_preview.diagnostics.is_empty());
        let renamed = commit_import_island(&pkg_json, &fresh, TEST_NOW_MS, TEST_TZ_SECS)
            .expect("commit renamed");
        assert_eq!(renamed.island_id, format!("{}_2", ir.meta.island_id));
    }
}

#[test]
fn conflict_rename_trims_trailing_underscores_and_caps_at_1000() {
    // 48-char id ending with underscores right at truncation boundary
    let long_id = format!("{}___abc", "a".repeat(42));
    assert_eq!(long_id.len(), 48);
    let candidate = build_suffixed_island_id(&long_id, 2).expect("suffixed id");
    assert!(candidate.len() <= 48);
    assert!(
        !candidate.contains("__2"),
        "must trim trailing underscores: {candidate}"
    );
    assert!(
        is_valid_identifier(&candidate),
        "must stay valid: {candidate}"
    );

    // Exhaustion cap at 1..=1000
    let st = HolmStorage::open_in_memory().unwrap();
    let ir = build_all_20_primitives_ir();
    let ir_json = serde_json::to_string(&ir).unwrap();
    st.create_island("cap", "cap", &ir_json, "seed", TEST_NOW_MS)
        .unwrap();
    for n in 2..=(MAX_RENAME_ATTEMPTS + 1) {
        let id = format!("cap_{n}");
        st.create_island(&id, &id, &ir_json, "seed", TEST_NOW_MS)
            .unwrap();
    }
    let err = resolve_conflict_island_id("cap", &st).expect_err("must exhaust after 1000");
    assert!(matches!(
        err,
        HtmlError::IslandIdConflictExhausted { attempts: 1000, .. }
    ));
}

#[test]
fn import_rejects_oversized_invalid_and_gate_failing_payloads() {
    let huge = "x".repeat(MAX_IMPORT_BYTES + 1);
    assert!(matches!(
        parse_import_payload(&huge),
        Err(HtmlError::PayloadTooLarge { .. })
    ));

    let bad_html = "<html><body>no spec block</body></html>";
    assert!(matches!(
        parse_import_payload(bad_html),
        Err(HtmlError::InvalidImportFormat)
    ));

    let ir = build_all_20_primitives_ir();
    let mut bad_pkg: serde_json::Value = serde_json::from_str(
        &export_island_package_json(&ir, HtmlExportMode::TemplateSynthetic, TEST_NOW_MS).unwrap(),
    )
    .unwrap();
    bad_pkg["package_version"] = json!(99);
    assert!(matches!(
        parse_import_payload(&bad_pkg.to_string()),
        Err(HtmlError::UnsupportedPackageVersion(99))
    ));

    let mut bad_ir = ir.clone();
    bad_ir.ir_version = "0.4".to_string();
    assert!(matches!(
        parse_import_payload(&serde_json::to_string(&bad_ir).unwrap()),
        Err(HtmlError::UnsupportedIrVersion(_))
    ));

    // Gate validation failure blocks commit without mutating storage
    let mut invalid_gate = ir;
    invalid_gate.meta.accent = "not_a_real_accent".to_string();
    let st = HolmStorage::open_in_memory().unwrap();
    let res = commit_import_island(
        &serde_json::to_string(&invalid_gate).unwrap(),
        &st,
        TEST_NOW_MS,
        TEST_TZ_SECS,
    );
    assert!(matches!(res, Err(HtmlError::ValidationFailed { .. })));
    assert!(st
        .get_island(&invalid_gate.meta.island_id)
        .unwrap()
        .is_none());
}

#[test]
fn archive_export_1000_records_performance() {
    let ir = load_seed_ir("caffeine_tracker.json");
    let st = storage_with_ir(&ir);
    let binding = ir_entity_binding(&ir, "entry");

    for i in 0..1_000i64 {
        let mut payload = BTreeMap::new();
        payload.insert("drink".to_string(), json!(format!("Coffee {i}")));
        payload.insert("mg".to_string(), json!((i % 200) + 50));
        payload.insert("size_ml".to_string(), json!(240));
        // Spread across 7 days; only today's records appear in today_entries (limit 50), all 1000 aggregate cleanly.
        payload.insert("taken_at".to_string(), json!(TEST_NOW_MS - i * 300_000));
        payload.insert("note".to_string(), json!("bench"));
        st.insert_record(
            &ir.meta.island_id,
            "entry",
            1,
            payload,
            &binding,
            TEST_NOW_MS,
        )
        .expect("insert bench record");
    }

    let start = Instant::now();
    let res = export_island_html(
        &st,
        &ir.meta.island_id,
        HtmlExportOptions {
            mode: HtmlExportMode::FullArchive,
            locale: HtmlLocale::En,
            now_ms: TEST_NOW_MS,
            tz_offset_secs: TEST_TZ_SECS,
        },
    )
    .expect("export 1000 records");
    let elapsed = start.elapsed();

    assert_eq!(res.included_record_count, 1_000);
    assert!(
        res.byte_len < 150 * 1024,
        "html too large: {} bytes",
        res.byte_len
    );
    eprintln!(
        "1000-record archive export elapsed: {:?}, size: {} bytes",
        elapsed, res.byte_len
    );
    // In release mode strictly < 50ms; allow generous margin under debug unoptimized builds.
    #[cfg(not(debug_assertions))]
    assert!(
        elapsed.as_millis() < 50,
        "1000-record export took {:?} (>= 50ms)",
        elapsed
    );
    #[cfg(debug_assertions)]
    assert!(
        elapsed.as_millis() < 2_000,
        "debug 1000-record export unexpectedly slow: {:?}",
        elapsed
    );
}

#[test]
fn daily_ledger_filter_chips_emit_resolved_values_and_all_resets() {
    let ir = load_seed_ir("daily_ledger.json");
    let st = storage_with_ir(&ir);
    let binding = ir_entity_binding(&ir, "transaction");
    let mut exp = BTreeMap::new();
    exp.insert("title".to_string(), json!("Lunch"));
    exp.insert("amount".to_string(), json!(45));
    exp.insert("kind".to_string(), json!("expense"));
    exp.insert("category".to_string(), json!("Dining"));
    exp.insert("spent_at".to_string(), json!(TEST_NOW_MS));
    exp.insert("note".to_string(), json!(""));
    st.insert_record(
        &ir.meta.island_id,
        "transaction",
        1,
        exp,
        &binding,
        TEST_NOW_MS,
    )
    .expect("insert expense");

    let mut inc = BTreeMap::new();
    inc.insert("title".to_string(), json!("Salary"));
    inc.insert("amount".to_string(), json!(12000));
    inc.insert("kind".to_string(), json!("income"));
    inc.insert("category".to_string(), json!("Salary"));
    inc.insert("spent_at".to_string(), json!(TEST_NOW_MS));
    inc.insert("note".to_string(), json!(""));
    st.insert_record(
        &ir.meta.island_id,
        "transaction",
        1,
        inc,
        &binding,
        TEST_NOW_MS,
    )
    .expect("insert income");

    let res = export_island_html(
        &st,
        &ir.meta.island_id,
        HtmlExportOptions {
            mode: HtmlExportMode::FullArchive,
            locale: HtmlLocale::En,
            now_ms: TEST_NOW_MS,
            tz_offset_secs: TEST_TZ_SECS,
        },
    )
    .expect("export ledger html");

    assert!(
        !res.html_content
            .contains("data-filter-chip-value=\"args.kind\""),
        "filter chip must resolve args.kind instead of emitting literal args.kind"
    );
    assert!(res.html_content.contains("data-filter-chip-value=\"all\""));
    assert!(res
        .html_content
        .contains("data-filter-chip-value=\"expense\""));
    assert!(res
        .html_content
        .contains("data-filter-chip-value=\"income\""));
    assert!(res.html_content.contains("val.toLowerCase()==='all'"));
}

#[test]
fn tc_v050_32_template_synthetic_strips_pinboard_base_attachment_id() {
    let real_att_id = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let mut fields = BTreeMap::new();
    fields.insert(
        "title".to_string(),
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
        "px".to_string(),
        FieldSpec {
            field_type: FieldType::Number,
            required: true,
            default: None,
            min: Some(0.0),
            max: Some(1.0),
            enum_values: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    fields.insert(
        "py".to_string(),
        FieldSpec {
            field_type: FieldType::Number,
            required: true,
            default: None,
            min: Some(0.0),
            max: Some(1.0),
            enum_values: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    let mut entities = BTreeMap::new();
    entities.insert(
        "pins".to_string(),
        EntitySpec {
            label: None,
            fields,
        },
    );
    let mut queries = BTreeMap::new();
    queries.insert(
        "all_pins".to_string(),
        QuerySpec {
            source_island_id: None,
            entity: "pins".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            aggregate: BTreeMap::new(),
            compute: BTreeMap::new(),
            order_by: None,
            limit: None,
            fill_empty_buckets: None,
            fallback_empty_label: None,
        },
    );
    let mut views = BTreeMap::new();
    views.insert(
        "home".to_string(),
        ViewNode {
            id: "home_page".to_string(),
            column: None,
            kind: ViewNodeKind::Page {
                title: "户型图".to_string(),
                subtitle: None,
                desktop_layout: None,
                toolbar: Vec::new(),
                children: vec![ViewNode {
                    id: "pinboard_main".to_string(),
                    column: None,
                    kind: ViewNodeKind::ImagePinboard {
                        data: "queries.all_pins".to_string(),
                        base_media_field: None,
                        base_attachment_id: Some(real_att_id.to_string()),
                        x_field: "px".to_string(),
                        y_field: "py".to_string(),
                        label: "{{item.title}}".to_string(),
                        note_field: None,
                        tone_field: None,
                        title: Some("客厅标注".to_string()),
                        on_pin_tap: None,
                        on_pin_add: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                }],
                archetype: None,
                layout_explicit: false,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        },
    );
    let ir = IslandIr {
        ir_version: IR_VERSION_V0_5.to_string(),
        meta: IslandMeta {
            island_id: "floorplan_test".to_string(),
            name: "户型标注".to_string(),
            description: None,
            icon: "house".to_string(),
            accent: "blue".to_string(),
            capabilities: Vec::new(),
            cover_attachment_id: None,
        },
        theme: None,
        integrations: None,
        schema: SchemaSpec { entities },
        state: BTreeMap::new(),
        queries,
        actions: BTreeMap::new(),
        reminders: Vec::new(),
        views,
    };

    let exported = export_island_html_from_ir(
        &ir,
        None,
        HtmlExportOptions::template(HtmlLocale::ZhHans, TEST_NOW_MS, TEST_TZ_SECS),
    )
    .expect("export template html");
    assert_eq!(
        exported.html_content.matches(real_att_id).count(),
        0,
        "TemplateSynthetic HTML must contain zero occurrences of real 64-hex base_attachment_id"
    );
}

#[test]
fn dev_primitives_offline_html_escapes_xss_and_stays_under_caps() {
    let xss = "<script>alert(1)</script><img src=x onerror=alert(2)>";
    let mut views = BTreeMap::new();
    views.insert(
        "home".to_string(),
        ViewNode {
            id: "dev_page".to_string(),
            column: None,
            node_style: None,
            tone_expr: None,
            cross_filter: None,
            kind: ViewNodeKind::Page {
                title: "Dev Primitives".to_string(),
                subtitle: None,
                desktop_layout: None,
                archetype: None,
                layout_explicit: false,
                toolbar: Vec::new(),
                children: vec![
                    ViewNode {
                        id: "n_diff".to_string(),
                        column: None,
                        node_style: None,
                        tone_expr: None,
                        cross_filter: None,
                        kind: ViewNodeKind::CodeDiff {
                            title: Some(format!("Diff {xss}")),
                            file_path: Some("src/lib.rs".to_string()),
                            language: Some("rust".to_string()),
                            view_mode: Some("unified".to_string()),
                            source_query: None,
                            diff_text: Some(format!("@@ -1,1 +1,1 @@\n-old {xss}\n+new {xss}\n")),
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
                    },
                    ViewNode {
                        id: "n_log".to_string(),
                        column: None,
                        node_style: None,
                        tone_expr: None,
                        cross_filter: None,
                        kind: ViewNodeKind::LogStream {
                            title: Some("Logs".to_string()),
                            source_query: None,
                            entries: Vec::new(),
                            raw_log: Some(format!(
                                "::group::Run {xss}\n12:00:00 [ERROR] {xss}\n::endgroup::"
                            )),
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
                    },
                    ViewNode {
                        id: "n_json".to_string(),
                        column: None,
                        node_style: None,
                        tone_expr: None,
                        cross_filter: None,
                        kind: ViewNodeKind::JsonTree {
                            title: Some("JSON".to_string()),
                            source_query: None,
                            json_field: None,
                            json_text: Some(
                                serde_json::json!({"payload": xss, "ok": true}).to_string(),
                            ),
                            initial_expand_depth: Some(2),
                            searchable: Some(true),
                            max_nodes: Some(200),
                            empty_message: None,
                        },
                    },
                ],
            },
        },
    );
    let ir = IslandIr {
        ir_version: holm_ir::IR_VERSION_V1_1.to_string(),
        meta: IslandMeta {
            island_id: "dev_html_xss".to_string(),
            name: "Dev HTML XSS".to_string(),
            description: None,
            icon: "sparkles".to_string(),
            accent: "pine".to_string(),
            capabilities: vec!["local_storage".to_string()],
            cover_attachment_id: None,
        },
        theme: None,
        integrations: None,
        schema: SchemaSpec {
            entities: BTreeMap::new(),
        },
        state: BTreeMap::new(),
        queries: BTreeMap::new(),
        actions: BTreeMap::new(),
        reminders: Vec::new(),
        views,
    };

    let exported = export_island_html_from_ir(
        &ir,
        None,
        HtmlExportOptions::template(HtmlLocale::En, TEST_NOW_MS, TEST_TZ_SECS),
    )
    .expect("export v1.1 dev primitives html");
    let html = &exported.html_content;
    assert!(html.contains("holm-diff"));
    assert!(html.contains("holm-log"));
    assert!(html.contains("holm-json"));
    assert!(html.contains("accent-pine"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(!html.contains("<img src=x onerror=alert(2)>"));
    assert!(!html.contains("style=\""));
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(exported.byte_len < 150 * 1024);
    let roundtrip = parse_import_payload(html).expect("import v1.1 html");
    assert_eq!(roundtrip.ir_version, holm_ir::IR_VERSION_V1_1);
}

#[test]
fn export_v12_command_primitives_zero_local_path_leak() {
    use holm_ir::{
        ArtifactCanvasItem, ArtifactCheckItem, IntervalTrackEntry, NodeGraphEdge, NodeGraphNode,
        IR_VERSION_V1_2,
    };

    let secret_path = "/Users/alice/private/capture.png";
    let root = ViewNode {
        id: "home_page".to_string(),
        node_style: None,
        column: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::Page {
            title: "Command Center".to_string(),
            subtitle: None,
            desktop_layout: None,
            archetype: None,
            layout_explicit: false,
            toolbar: Vec::new(),
            children: vec![
                ViewNode {
                    id: "ac_1".to_string(),
                    column: None,
                    node_style: None,
                    tone_expr: None,
                    cross_filter: None,
                    kind: ViewNodeKind::ArtifactCanvas {
                        title: Some("Visual QA".to_string()),
                        mode: Some("compare".to_string()),
                        items: vec![ArtifactCanvasItem {
                            id: "shot_1".to_string(),
                            label: "Before vs After".to_string(),
                            attachment_id: None,
                            local_image_path: Some(secret_path.to_string()),
                            before_attachment_id: None,
                            before_local_image_path: Some(
                                "/Users/alice/private/before.png".to_string(),
                            ),
                            before_label: Some("Before".to_string()),
                            after_label: Some("After".to_string()),
                            caption: Some("Aligned header".to_string()),
                        }],
                        checks: vec![ArtifactCheckItem {
                            id: "chk_1".to_string(),
                            label: "Contrast AA".to_string(),
                            status: "pass".to_string(),
                            detail: None,
                        }],
                        allow_pin_annotations: Some(true),
                        empty_message: None,
                    },
                },
                ViewNode {
                    id: "ng_1".to_string(),
                    column: None,
                    node_style: None,
                    tone_expr: None,
                    cross_filter: None,
                    kind: ViewNodeKind::NodeGraph {
                        title: Some("System Topology".to_string()),
                        layout: Some("dag".to_string()),
                        direction: Some("lr".to_string()),
                        nodes: vec![
                            NodeGraphNode {
                                id: "n1".to_string(),
                                label: "CLI".to_string(),
                                subtitle: Some("stdio".to_string()),
                                group: None,
                                status: Some("healthy".to_string()),
                                detail: None,
                                badges: vec!["mcp".to_string()],
                            },
                            NodeGraphNode {
                                id: "n2".to_string(),
                                label: "Panel".to_string(),
                                subtitle: Some("SwiftUI".to_string()),
                                group: None,
                                status: Some("active".to_string()),
                                detail: None,
                                badges: Vec::new(),
                            },
                        ],
                        edges: vec![NodeGraphEdge {
                            from: "n1".to_string(),
                            to: "n2".to_string(),
                            label: Some("SQLite".to_string()),
                            style: Some("solid".to_string()),
                        }],
                        selectable: Some(true),
                        empty_message: None,
                    },
                },
                ViewNode {
                    id: "it_1".to_string(),
                    column: None,
                    node_style: None,
                    tone_expr: None,
                    cross_filter: None,
                    kind: ViewNodeKind::IntervalTrack {
                        title: Some("Execution Trace".to_string()),
                        mode: Some("waterfall".to_string()),
                        total_ms: None,
                        unit_label: Some("ms".to_string()),
                        intervals: vec![IntervalTrackEntry {
                            id: "s1".to_string(),
                            parent_id: None,
                            lane: Some("main".to_string()),
                            label: "Verify".to_string(),
                            start_ms: 0,
                            duration_ms: 420,
                            status: Some("ok".to_string()),
                            metric_badge: Some("420ms".to_string()),
                            detail: Some("All gates passed".to_string()),
                        }],
                        empty_message: None,
                    },
                },
            ],
        },
    };

    let mut views = BTreeMap::new();
    views.insert("home".to_string(), root);
    let ir = IslandIr {
        ir_version: IR_VERSION_V1_2.to_string(),
        meta: IslandMeta {
            island_id: "cmd_center".to_string(),
            name: "Command Center".to_string(),
            description: None,
            icon: "sparkles".to_string(),
            accent: "pine".to_string(),
            capabilities: vec!["local_storage".to_string()],
            cover_attachment_id: None,
        },
        schema: SchemaSpec {
            entities: BTreeMap::new(),
        },
        state: BTreeMap::new(),
        queries: BTreeMap::new(),
        views,
        actions: BTreeMap::new(),
        integrations: None,
        theme: None,
        reminders: Vec::new(),
    };

    for mode in [
        HtmlExportMode::TemplateSynthetic,
        HtmlExportMode::FullArchive,
    ] {
        let exported = export_island_html_from_ir(
            &ir,
            None,
            HtmlExportOptions {
                mode,
                locale: HtmlLocale::En,
                now_ms: TEST_NOW_MS,
                tz_offset_secs: TEST_TZ_SECS,
            },
        )
        .expect("export v1.2 html");
        let html = &exported.html_content;
        assert!(html.contains("holm-ac-wrap"));
        assert!(html.contains("holm-ng-svg"));
        assert!(html.contains("holm-it-track"));
        assert!(
            !html.contains(secret_path),
            "must never leak local_image_path"
        );
        assert!(!html.contains("/Users/"), "must never leak /Users/");
        assert!(!html.contains("file://"), "must never leak file://");
        assert!(!html.contains("style=\""), "must not emit inline style=");
        assert!(!html.contains("http://"));
        assert!(!html.contains("https://"));
        let roundtrip = parse_import_payload(html).expect("import v1.2 html");
        assert_eq!(roundtrip.ir_version, IR_VERSION_V1_2);
    }
}

#[test]
fn strip_local_artifact_paths_covers_boxed_list_empty_state() {
    use holm_ir::{
        ArtifactCanvasItem, EntitySpec, FieldSpec, FieldType, QuerySpec, IR_VERSION_V1_2,
    };

    let secret_after = "/Users/alice/private/nested_after.png";
    let secret_before = "/Users/alice/private/nested_before.png";

    let mut fields = BTreeMap::new();
    fields.insert(
        "title".to_string(),
        FieldSpec {
            field_type: FieldType::Text,
            required: true,
            default: None,
            enum_values: None,
            enum_labels: None,
            min: None,
            max: None,
            index_slot: None,
            system: false,
            deprecated_at: None,
        },
    );
    let mut entities = BTreeMap::new();
    entities.insert(
        "note".to_string(),
        EntitySpec {
            label: Some("Note".to_string()),
            fields,
        },
    );
    let mut queries = BTreeMap::new();
    queries.insert(
        "all_notes".to_string(),
        QuerySpec {
            entity: "note".to_string(),
            source_island_id: None,
            filter: None,
            order_by: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            fallback_empty_label: None,
            aggregate: BTreeMap::new(),
            compute: BTreeMap::new(),
            limit: None,
        },
    );

    let nested_canvas = ViewNode {
        id: "ac_nested".to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::ArtifactCanvas {
            title: Some("Nested Proof".to_string()),
            mode: Some("compare".to_string()),
            items: vec![ArtifactCanvasItem {
                id: "shot_nested".to_string(),
                label: "Nested".to_string(),
                attachment_id: None,
                local_image_path: Some(secret_after.to_string()),
                before_attachment_id: None,
                before_local_image_path: Some(secret_before.to_string()),
                before_label: Some("Before".to_string()),
                after_label: Some("After".to_string()),
                caption: None,
            }],
            checks: Vec::new(),
            allow_pin_annotations: Some(true),
            empty_message: None,
        },
    };
    let row_tmpl = ViewNode {
        id: "row_1".to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::RecordRow {
            title: "{{item.title}}".to_string(),
            subtitle: None,
            trailing: None,
            badge: None,
            tone: None,
            progress: None,
            variant: None,
            card_layout: None,
            on_tap: None,
        },
    };
    let list_node = ViewNode {
        id: "list_1".to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::List {
            data: "queries.all_notes".to_string(),
            item_template: Box::new(row_tmpl),
            empty_state: Box::new(nested_canvas),
            on_delete: None,
            sortable: false,
            sort_field: None,
            sortable_filter_state_key: None,
            card_layout: None,
        },
    };
    let root = ViewNode {
        id: "home_page".to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::Page {
            title: "Nested Test".to_string(),
            subtitle: None,
            desktop_layout: None,
            archetype: None,
            layout_explicit: false,
            toolbar: Vec::new(),
            children: vec![list_node],
        },
    };
    let mut views = BTreeMap::new();
    views.insert("home".to_string(), root);
    let ir = IslandIr {
        ir_version: IR_VERSION_V1_2.to_string(),
        meta: IslandMeta {
            island_id: "nested_leak_test".to_string(),
            name: "Nested Leak Test".to_string(),
            description: None,
            icon: "sparkles".to_string(),
            accent: "pine".to_string(),
            capabilities: vec!["local_storage".to_string()],
            cover_attachment_id: None,
        },
        schema: SchemaSpec { entities },
        state: BTreeMap::new(),
        queries,
        views,
        actions: BTreeMap::new(),
        integrations: None,
        theme: None,
        reminders: Vec::new(),
    };

    for mode in [
        HtmlExportMode::TemplateSynthetic,
        HtmlExportMode::FullArchive,
    ] {
        let exported = export_island_html_from_ir(
            &ir,
            None,
            HtmlExportOptions {
                mode,
                locale: HtmlLocale::En,
                now_ms: TEST_NOW_MS,
                tz_offset_secs: TEST_TZ_SECS,
            },
        )
        .expect("export nested html");
        let html = &exported.html_content;
        assert!(
            !html.contains("local_image_path"),
            "must not emit local_image_path"
        );
        assert!(
            !html.contains("before_local_image_path"),
            "must not emit before_local_image_path"
        );
        assert!(
            !html.contains(secret_after),
            "must not leak nested after path"
        );
        assert!(
            !html.contains(secret_before),
            "must not leak nested before path"
        );
        assert!(!html.contains("/Users/"), "must not leak /Users/");
        assert!(!html.contains("file://"), "must not leak file://");
    }
}

#[test]
fn interval_track_tail_spans_do_not_panic_and_stay_in_bounds() {
    use holm_ir::{
        IntervalTrackEntry, IslandIr, IslandMeta, SchemaSpec, ViewNode, ViewNodeKind,
        IR_VERSION_V1_2,
    };
    use std::collections::BTreeMap;

    let cases: &[(&str, u64, Vec<IntervalTrackEntry>)] = &[
        (
            "dogfood_tail_span",
            2_768_000,
            vec![IntervalTrackEntry {
                id: "tail".to_string(),
                parent_id: None,
                lane: Some("main".to_string()),
                label: "Tail Cleanup".to_string(),
                start_ms: 2_743_000,
                duration_ms: 25_000,
                status: Some("ok".to_string()),
                metric_badge: Some("25s".to_string()),
                detail: None,
            }],
        ),
        (
            "edge_offsets_and_zero_duration",
            1_000,
            vec![
                IntervalTrackEntry {
                    id: "pct_999".to_string(),
                    parent_id: None,
                    lane: None,
                    label: "At 99.9%".to_string(),
                    start_ms: 999,
                    duration_ms: 1,
                    status: Some("ok".to_string()),
                    metric_badge: None,
                    detail: None,
                },
                IntervalTrackEntry {
                    id: "zero_dur_start".to_string(),
                    parent_id: None,
                    lane: None,
                    label: "Zero Dur Start".to_string(),
                    start_ms: 0,
                    duration_ms: 0,
                    status: Some("warn".to_string()),
                    metric_badge: None,
                    detail: None,
                },
                IntervalTrackEntry {
                    id: "zero_dur_tail".to_string(),
                    parent_id: None,
                    lane: None,
                    label: "Zero Dur Tail".to_string(),
                    start_ms: 995,
                    duration_ms: 0,
                    status: Some("warn".to_string()),
                    metric_badge: None,
                    detail: None,
                },
                IntervalTrackEntry {
                    id: "past_total".to_string(),
                    parent_id: None,
                    lane: None,
                    label: "Past Total".to_string(),
                    start_ms: 1_200,
                    duration_ms: 50,
                    status: Some("error".to_string()),
                    metric_badge: None,
                    detail: None,
                },
            ],
        ),
    ];

    for (name, total_ms, intervals) in cases {
        let root = ViewNode {
            id: "root".to_string(),
            column: None,
            node_style: None,
            tone_expr: None,
            cross_filter: None,
            kind: ViewNodeKind::IntervalTrack {
                title: Some((*name).to_string()),
                mode: Some("waterfall".to_string()),
                total_ms: Some(*total_ms),
                unit_label: Some("ms".to_string()),
                intervals: intervals.clone(),
                empty_message: None,
            },
        };
        let mut views = BTreeMap::new();
        views.insert("home".to_string(), root);
        let ir = IslandIr {
            ir_version: IR_VERSION_V1_2.to_string(),
            meta: IslandMeta {
                island_id: format!("it_{name}"),
                name: (*name).to_string(),
                description: None,
                icon: "clock".to_string(),
                accent: "pine".to_string(),
                capabilities: vec!["local_storage".to_string()],
                cover_attachment_id: None,
            },
            schema: SchemaSpec {
                entities: BTreeMap::new(),
            },
            state: BTreeMap::new(),
            queries: BTreeMap::new(),
            views,
            actions: BTreeMap::new(),
            integrations: None,
            theme: None,
            reminders: Vec::new(),
        };

        let exported = export_island_html_from_ir(
            &ir,
            None,
            HtmlExportOptions {
                mode: HtmlExportMode::TemplateSynthetic,
                locale: HtmlLocale::En,
                now_ms: TEST_NOW_MS,
                tz_offset_secs: TEST_TZ_SECS,
            },
        )
        .unwrap_or_else(|e| panic!("export failed for {name}: {e:?}"));

        let html = &exported.html_content;
        let mut bar_count = 0;
        for chunk in html.split("class=\"holm-it-bar ").skip(1) {
            let x_str = chunk
                .split("x=\"")
                .nth(1)
                .and_then(|s| s.split('"').next())
                .expect("bar x attr");
            let w_str = chunk
                .split("width=\"")
                .nth(1)
                .and_then(|s| s.split('"').next())
                .expect("bar width attr");
            let x: f64 = x_str.parse().expect("parse bar x");
            let w: f64 = w_str.parse().expect("parse bar width");
            assert!(
                x.is_finite() && w.is_finite(),
                "non-finite bar geometry in {name}: x={x}, w={w}"
            );
            assert!(
                x >= 0.0 && w >= 0.0 && x + w <= 100.01,
                "out-of-bounds bar in {name}: x={x}, w={w}"
            );
            bar_count += 1;
        }
        assert_eq!(bar_count, intervals.len(), "expected all bars in {name}");
    }
}
