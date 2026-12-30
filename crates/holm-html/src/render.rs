use std::cell::Cell;
use std::collections::BTreeMap;

use holm_agent_bridge::generate_synthetic_samples;
use holm_ir::{
    ButtonStyle, DesktopColumn, DesktopLayout, FieldType, FormMode, HolmValue, IslandIr,
    StackAlignment, TextStyle, ThemeBanner, ThemeStyle, ViewNode, ViewNodeKind,
};
use holm_runtime::{
    build_resolved_arena_with_queries, evaluate_queries, holm_to_storage_json, ir_entity_binding,
    EvalClock, EvaluatedQueries, FlatNodeKind, FlatResolvedNode, ResolvedArena,
};
use holm_storage::{HolmStorage, RecordFilter};

use crate::assets::{STATIC_CSS, STATIC_INLINE_JS, STATIC_INLINE_JS_SHA256};
use crate::charts::render_chart_html_with_theme;
use crate::error::HtmlError;
use crate::icons::render_icon_svg;
use crate::package::{
    HolmIslandPackage, HtmlExportMode, HtmlExportOptions, HtmlExportResult, HtmlLocale,
};
use crate::security::{
    build_csp_meta, build_custom_theme_style, build_pack_palette_style, build_root_theme_classes,
    escape_html, escape_json_for_script, tone_class,
};
use crate::seed_l10n::localize_seed_text;

struct RenderStrings {
    toggle_theme: &'static str,
    print_pdf: &'static str,
    mode_template: &'static str,
    mode_archive: &'static str,
    readonly_hint: &'static str,
    chart_empty: &'static str,
    schema_section: &'static str,
    secondary_views: &'static str,
    col_field: &'static str,
    col_type: &'static str,
    col_required: &'static str,
    col_constraints: &'static str,
    yes: &'static str,
    no: &'static str,
    footer_brand: &'static str,
    footer_template: &'static str,
    footer_archive: &'static str,
    mode_create: &'static str,
    mode_edit: &'static str,
}

impl RenderStrings {
    const fn for_locale(locale: HtmlLocale) -> Self {
        match locale {
            HtmlLocale::En => Self {
                toggle_theme: "Theme",
                print_pdf: "Print / PDF",
                mode_template: "Template · 0 personal records",
                mode_archive: "Archive Snapshot",
                readonly_hint: "Read-only preview — import into Holm App to interact.",
                chart_empty: "No chart data yet",
                schema_section: "Data Schema",
                secondary_views: "Forms & Secondary Views",
                col_field: "Field",
                col_type: "Type",
                col_required: "Required",
                col_constraints: "Constraints",
                yes: "Yes",
                no: "No",
                footer_brand: "Generated offline by Holm · 0 external network requests",
                footer_template: "Synthetic sample data · Safe to share publicly",
                footer_archive: "Static archive snapshot · Embedded #holm-spec excludes records",
                mode_create: "Create Form",
                mode_edit: "Edit Form",
            },
            HtmlLocale::ZhHans => Self {
                toggle_theme: "外观",
                print_pdf: "打印 / PDF",
                mode_template: "分享模板 · 0 真实数据",
                mode_archive: "完整归档快照",
                readonly_hint: "只读预览 — 导入 Holm App 后可交互记账。",
                chart_empty: "暂无图表数据",
                schema_section: "数据结构说明",
                secondary_views: "表单与附属视图预览",
                col_field: "字段",
                col_type: "类型",
                col_required: "必填",
                col_constraints: "约束",
                yes: "是",
                no: "否",
                footer_brand: "由 Holm 离线生成 · 零外部网络请求",
                footer_template: "合成示例数据 · 可安全公开分享",
                footer_archive: "静态归档快照 · 内嵌 #holm-spec 不含真实记录",
                mode_create: "新建表单",
                mode_edit: "编辑表单",
            },
        }
    }
}

/// Exports a stored island as a standalone single-file offline HTML document.
///
/// In `TemplateSynthetic` mode (the default), zero user records are ever read from `storage`.
pub fn export_island_html(
    storage: &HolmStorage,
    island_id: &str,
    opts: HtmlExportOptions,
) -> Result<HtmlExportResult, HtmlError> {
    if storage.get_island(island_id)?.is_none() {
        return Err(HtmlError::IslandNotFound(island_id.to_string()));
    }
    let rev = storage.get_head_revision(island_id)?;
    let ir: IslandIr = serde_json::from_str(&rev.ir_json)?;
    export_island_html_from_ir(&ir, Some(storage), opts)
}

/// Compiles an `IslandIr` into a standalone single-file offline HTML document.
///
/// When `opts.mode == HtmlExportMode::TemplateSynthetic`, `live_storage` is completely ignored
/// and an ephemeral `:memory:` store is populated exclusively with `generate_synthetic_samples`.
pub fn export_island_html_from_ir(
    ir: &IslandIr,
    live_storage: Option<&HolmStorage>,
    opts: HtmlExportOptions,
) -> Result<HtmlExportResult, HtmlError> {
    export_island_html_from_ir_with_media(ir, live_storage, opts, None)
}

/// Compiles an `IslandIr` into a standalone single-file offline HTML document with optional
/// pre-loaded raw JPEG thumbnail bytes (keyed by 64-hex `attachment_id`).
///
/// In `FullArchive` mode, all media renderers (`MediaGallery`, `ImagePinboard`, `Filmstrip`,
/// `CompareSlider`) share a single [`crate::primitives_gamify::ArchiveMediaBudget`] capped at
/// [`crate::primitives_gamify::MAX_FULL_ARCHIVE_MEDIA_BASE64_BYTES`] (2 MiB).
///
/// In `TemplateSynthetic` mode, the IR is deterministically sanitized via
/// [`crate::blueprint::sanitize_ir_for_blueprint`], `live_storage` and `raw_jpeg_thumbs` are
/// completely ignored, and zero real 64-hex attachment IDs ever enter the output HTML or
/// `#holm-spec` JSON.
pub fn export_island_html_from_ir_with_media(
    ir: &IslandIr,
    live_storage: Option<&HolmStorage>,
    opts: HtmlExportOptions,
    raw_jpeg_thumbs: Option<&BTreeMap<String, Vec<u8>>>,
) -> Result<HtmlExportResult, HtmlError> {
    let clock = EvalClock::new(opts.now_ms, opts.tz_offset_secs);
    let strings = RenderStrings::for_locale(opts.locale);
    let is_en = opts.locale == HtmlLocale::En;

    // E2E-P0-2: sanitize IR unconditionally in TemplateSynthetic mode so zero personal
    // 64-hex attachment IDs (including ImagePinboard.base_attachment_id) leak into HTML or #holm-spec.
    let sanitized_ir_owned = if opts.mode == HtmlExportMode::TemplateSynthetic {
        Some(crate::blueprint::sanitize_ir_for_blueprint(ir, false).0)
    } else {
        None
    };
    let ir: &IslandIr = sanitized_ir_owned.as_ref().unwrap_or(ir);

    // Review-P2-1: build shared 2 MiB ArchiveMediaBudget map in FullArchive mode only.
    let (inlined_media_uris, media_budget_notice): (
        Option<BTreeMap<String, String>>,
        Option<String>,
    ) = if opts.mode == HtmlExportMode::FullArchive {
        if let Some(raw_map) = raw_jpeg_thumbs {
            let mut budget = crate::primitives_gamify::ArchiveMediaBudget::new();
            let mut uris = BTreeMap::new();
            for (att_id, jpeg_bytes) in raw_map {
                if let Some(uri) = budget.try_inline_jpeg(jpeg_bytes) {
                    uris.insert(att_id.clone(), uri);
                }
            }
            let notice = budget.downgrade_notice(is_en);
            (Some(uris), notice)
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    let (ephemeral_opt, included_record_count) = match opts.mode {
        HtmlExportMode::TemplateSynthetic => {
            let mem = build_synthetic_storage(ir, opts.now_ms, opts.locale)?;
            (Some(mem), 0u64)
        }
        HtmlExportMode::FullArchive => {
            if let Some(st) = live_storage {
                let count = count_active_records_for_ir(st, ir)?;
                (None, count)
            } else {
                let empty = HolmStorage::open_in_memory()?;
                let ir_json = serde_json::to_string(ir)?;
                empty.create_island(
                    &ir.meta.island_id,
                    &ir.meta.name,
                    &ir_json,
                    "empty",
                    opts.now_ms,
                )?;
                (Some(empty), 0u64)
            }
        }
    };

    let active_storage: &HolmStorage = match (&ephemeral_opt, live_storage) {
        (Some(mem), _) => mem,
        (None, Some(st)) => st,
        (None, None) => unreachable!("handled above"),
    };

    let empty_state = BTreeMap::new();
    let empty_params = BTreeMap::new();
    let evaluated = evaluate_queries(
        ir,
        active_storage,
        &ir.meta.island_id,
        &empty_state,
        &empty_params,
        clock,
    )?;

    let primary_view_key = if ir.views.contains_key("home") {
        "home".to_string()
    } else {
        ir.views
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| "home".to_string())
    };

    let theme_style = ir.theme.as_ref().map_or(ThemeStyle::Native, |t| t.style);
    let theme_banner = ir.theme.as_ref().map_or(ThemeBanner::None, |t| t.banner);
    let is_template_mode = opts.mode == HtmlExportMode::TemplateSynthetic;
    let chart_counter = Cell::new(0u32);

    let mut ir_nodes: BTreeMap<String, &ViewNode> = BTreeMap::new();
    for view_node in ir.views.values() {
        index_ir_nodes(view_node, &mut ir_nodes);
    }

    let mut primary_html = String::new();
    if let Some(root_view) = ir.views.get(&primary_view_key) {
        let arena = build_resolved_arena_with_queries(
            ir,
            active_storage,
            &ir.meta.island_id,
            root_view,
            &evaluated,
            &empty_state,
            &empty_params,
            clock,
            1,
            None,
        )?;
        primary_html = render_arena_root(
            &arena,
            ir,
            opts.locale,
            &strings,
            theme_style,
            is_template_mode,
            inlined_media_uris.as_ref(),
            media_budget_notice.as_deref(),
            &chart_counter,
            &evaluated,
            &ir_nodes,
            clock,
        );
    }

    let mut secondary_views_html = String::new();
    let sample_record_ids = collect_sample_record_ids(active_storage, ir);
    for (view_id, view_node) in &ir.views {
        if view_id == &primary_view_key {
            continue;
        }
        let mut route_params = BTreeMap::new();
        if let Some(sample_id) = find_sample_record_id_for_view(view_node, &sample_record_ids) {
            route_params.insert("record_id".to_string(), HolmValue::Text(sample_id));
        }
        let arena = build_resolved_arena_with_queries(
            ir,
            active_storage,
            &ir.meta.island_id,
            view_node,
            &evaluated,
            &empty_state,
            &route_params,
            clock,
            1,
            None,
        )?;
        secondary_views_html.push_str(&render_secondary_view(
            &arena,
            view_id,
            ir,
            opts.locale,
            &strings,
            theme_style,
            is_template_mode,
            inlined_media_uris.as_ref(),
            media_budget_notice.as_deref(),
            &chart_counter,
            &evaluated,
            &ir_nodes,
            clock,
        ));
    }

    let schema_html = render_schema_details(ir, opts.locale, &strings);

    // Embedded package JSON strictly excludes all real user records and local filesystem image paths.
    let mut spec_ir = ir.clone();
    strip_local_artifact_paths(&mut spec_ir);
    let pkg = HolmIslandPackage::new(spec_ir, opts.mode, opts.now_ms);
    let raw_spec_json = serde_json::to_string(&pkg)?;
    let safe_spec_json = escape_json_for_script(&raw_spec_json);

    let title = localize_seed_text(&ir.meta.island_id, opts.locale, &ir.meta.name);
    let mut root_classes = build_root_theme_classes(&ir.meta.accent, ir.theme.as_ref());
    if matches!(
        ir.ir_version.as_str(),
        holm_ir::IR_VERSION_V1_0 | holm_ir::IR_VERSION_V1_1 | holm_ir::IR_VERSION_V1_2
    ) {
        let theme = ir.theme.clone().unwrap_or_default();
        root_classes.push(' ');
        root_classes.push_str(&crate::primitives_v10::morphology_classes(&theme));
    }
    let csp_meta = build_csp_meta(STATIC_INLINE_JS_SHA256);
    let mode_pill_cls = match opts.mode {
        HtmlExportMode::TemplateSynthetic => "holm-mode-pill",
        HtmlExportMode::FullArchive => "holm-mode-pill archive",
    };
    let mode_pill_text = match opts.mode {
        HtmlExportMode::TemplateSynthetic => strings.mode_template,
        HtmlExportMode::FullArchive => strings.mode_archive,
    };
    let footer_mode_text = match opts.mode {
        HtmlExportMode::TemplateSynthetic => strings.footer_template,
        HtmlExportMode::FullArchive => strings.footer_archive,
    };

    let pack_palette_style = match ir.theme.as_ref().and_then(|t| t.pack_palette.as_ref()) {
        Some(palette) => build_pack_palette_style(palette)?,
        None => String::new(),
    };
    let custom_theme_style = match ir.theme.as_ref().and_then(|t| t.custom_design.as_ref()) {
        Some(design) => build_custom_theme_style(design)?,
        None => String::new(),
    };

    let mut html = String::with_capacity(
        primary_html.len()
            + STATIC_CSS.len()
            + crate::primitives_space::SPACE_PRIMITIVES_CSS.len()
            + crate::primitives_gamify::GAMIFY_MEDIA_CSS.len()
            + crate::primitives_media_v5::MEDIA_V5_CSS.len()
            + crate::primitives_tactile::TACTILE_DIAL_CSS.len()
            + pack_palette_style.len()
            + custom_theme_style.len()
            + raw_spec_json.len()
            + 2048,
    );
    html.push_str("<!DOCTYPE html>\n<html lang=\"");
    html.push_str(opts.locale.bcp47());
    html.push_str("\" class=\"");
    html.push_str(&root_classes);
    html.push_str("\">\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str(&csp_meta);
    html.push_str("\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"generator\" content=\"Holm Offline HTML Exporter\">\n<title>");
    html.push_str(&escape_html(&title));
    html.push_str(" · Holm</title>\n<style>");
    let css_blocks = [
        STATIC_CSS,
        crate::primitives_space::SPACE_PRIMITIVES_CSS,
        crate::primitives_gamify::GAMIFY_MEDIA_CSS,
        crate::primitives_media_v5::MEDIA_V5_CSS,
        crate::primitives_tactile::TACTILE_DIAL_CSS,
    ];
    if opts.mode == HtmlExportMode::FullArchive {
        html.push_str(compact_static_css());
        html.push('\n');
        for css in &css_blocks[1..] {
            for line in css.lines() {
                let t = line.trim();
                if !t.is_empty() && !(t.starts_with("/*") && t.ends_with("*/")) {
                    html.push_str(t);
                    html.push('\n');
                }
            }
        }
    } else {
        for css in css_blocks {
            html.push_str(css);
        }
    }
    if primary_html.contains("holm-starter-grid") || primary_html.contains("holm-chip-custom") {
        html.push_str(".holm-starter-grid{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:10px;margin-top:12px;text-align:left}.holm-starter-card{border:1px dashed currentColor;border-radius:var(--r-md);padding:10px;background:var(--bg-card)}.holm-starter-title{font-weight:600;margin-top:4px}.holm-starter-hint{font-size:12px;color:var(--text-secondary);margin-top:4px}.holm-chip-custom{border-style:dashed}\n");
    }
    html.push_str("</style>");
    html.push_str(&pack_palette_style);
    html.push_str(&custom_theme_style);
    html.push_str("\n</head>\n<body>\n");

    // Sticky top bar
    html.push_str("<header class=\"holm-topbar\"><div class=\"holm-topbar-inner\">");
    html.push_str("<div class=\"holm-brand\"><span class=\"holm-brand-dot\"></span><span>Holm</span><span class=\"");
    html.push_str(mode_pill_cls);
    html.push_str("\">");
    html.push_str(escape_html(mode_pill_text).as_str());
    html.push_str("</span></div>");
    html.push_str("<div class=\"holm-topbar-actions\">");
    html.push_str(&format!(
        "<button type=\"button\" id=\"holm-theme-toggle\" class=\"holm-tool-btn\" aria-label=\"{lbl}\">{icon}<span class=\"btn-label\">{lbl}</span></button>",
        lbl = escape_html(strings.toggle_theme),
        icon = render_icon_svg("moon", "holm-icon")
    ));
    html.push_str(&format!(
        "<button type=\"button\" id=\"holm-print-btn\" class=\"holm-tool-btn primary\" aria-label=\"{lbl}\">{icon}<span class=\"btn-label\">{lbl}</span></button>",
        lbl = escape_html(strings.print_pdf),
        icon = render_icon_svg("printer", "holm-icon")
    ));
    html.push_str("</div></div></header>\n");

    // Main content
    html.push_str("<main class=\"holm-shell\">");
    if theme_banner != ThemeBanner::None {
        html.push_str("<div class=\"holm-ambient-banner\" aria-hidden=\"true\"></div>");
    }
    html.push_str(&primary_html);
    if !secondary_views_html.is_empty() {
        html.push_str("<details class=\"holm-details\"><summary>");
        html.push_str(&escape_html(strings.secondary_views));
        html.push_str("</summary><div class=\"holm-details-body\">");
        html.push_str(&secondary_views_html);
        html.push_str("</div></details>");
    }
    html.push_str(&schema_html);
    html.push_str("</main>\n");

    // Footer
    html.push_str("<footer class=\"holm-footer\"><span>");
    html.push_str(&escape_html(strings.footer_brand));
    html.push_str("</span><span>");
    html.push_str(&escape_html(footer_mode_text));
    html.push_str("</span></footer>\n");

    // Toast + Embedded JSON spec + Static progressive-enhancement JS
    html.push_str("<div id=\"holm-toast\" class=\"holm-toast\" role=\"status\" aria-live=\"polite\" hidden></div>\n");
    html.push_str("<script type=\"application/json\" id=\"holm-spec\">");
    html.push_str(&safe_spec_json);
    html.push_str("</script>\n<script>");
    html.push_str(STATIC_INLINE_JS);
    html.push_str("</script>\n</body>\n</html>\n");

    let suffix = match opts.mode {
        HtmlExportMode::TemplateSynthetic => "template",
        HtmlExportMode::FullArchive => "archive",
    };
    let suggested_file_name = format!(
        "{}-{suffix}.html",
        sanitize_filename_segment(&ir.meta.island_id)
    );
    let byte_len = html.len() as u64;

    Ok(HtmlExportResult {
        suggested_file_name,
        html_content: html,
        mode: opts.mode,
        byte_len,
        included_record_count,
    })
}

fn sanitize_filename_segment(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(48)
        .collect();
    if clean.is_empty() {
        "island".to_string()
    } else {
        clean
    }
}

fn build_synthetic_storage(
    ir: &IslandIr,
    now_ms: i64,
    locale: HtmlLocale,
) -> Result<HolmStorage, HtmlError> {
    let mem = HolmStorage::open_in_memory_with_node_id(Some("html_template"))?;
    let ir_json = serde_json::to_string(ir)?;
    mem.create_island(
        &ir.meta.island_id,
        &ir.meta.name,
        &ir_json,
        "template",
        now_ms,
    )?;

    if let Some(curated_rows) = build_curated_seed_samples(ir, now_ms, locale) {
        for (entity_id, rows) in curated_rows {
            let binding = ir_entity_binding(ir, &entity_id);
            for payload in rows {
                mem.insert_record(&ir.meta.island_id, &entity_id, 1, payload, &binding, now_ms)?;
            }
        }
        return Ok(mem);
    }

    let samples = generate_synthetic_samples(&ir.schema);
    // Anchor timestamps relative to `now_ms` so time-window queries (`is_today`, `last_7_days`) populate meaningfully.
    let base_synthetic_ts = samples
        .values()
        .flat_map(|rows| rows.iter())
        .flat_map(|row| row.values())
        .filter_map(|v| match v {
            HolmValue::TimestampMs(ts) => Some(*ts),
            _ => None,
        })
        .max();
    let ts_offset = base_synthetic_ts.map_or(0, |max_ts| now_ms.saturating_sub(max_ts));

    for (entity_id, rows) in samples {
        let binding = ir_entity_binding(ir, &entity_id);
        for (idx, row) in rows.into_iter().enumerate() {
            let mut payload = BTreeMap::new();
            for (k, v) in row {
                let adjusted = match v {
                    HolmValue::TimestampMs(ts) => {
                        HolmValue::TimestampMs(ts.saturating_add(ts_offset))
                    }
                    HolmValue::Text(s) if s.starts_with("mock_") => {
                        HolmValue::Text(humanize_mock_text(&k, idx, locale))
                    }
                    HolmValue::Float(n) if n >= 10_000.0 => {
                        HolmValue::Float(humanize_mock_number(&k, idx))
                    }
                    HolmValue::Int(n) if n >= 10_000 => {
                        HolmValue::Float(humanize_mock_number(&k, idx))
                    }
                    other => other,
                };
                payload.insert(k, holm_to_storage_json(&adjusted)?);
            }
            mem.insert_record(&ir.meta.island_id, &entity_id, 1, payload, &binding, now_ms)?;
        }
    }
    Ok(mem)
}

type CuratedEntityRows = (String, Vec<BTreeMap<String, serde_json::Value>>);

fn build_curated_seed_samples(
    ir: &IslandIr,
    now_ms: i64,
    locale: HtmlLocale,
) -> Option<Vec<CuratedEntityRows>> {
    let hour = 3_600_000i64;
    let day = 24 * hour;
    let is_en = locale == HtmlLocale::En;
    match ir.meta.island_id.as_str() {
        "mood_pixels" if ir.schema.entities.contains_key("moods") => {
            // 28 deterministic synthetic mood records spanning the past 60 days so both the
            // 90-day heatmap grid and 30-day stamp wall render lively preview patterns.
            let entries: &[(i64, i64, &str, &str)] = &[
                (0, 5, "茶香与阳光", "Sunlit tea morning"),
                (1, 4, "专注写作", "Focused writing"),
                (2, 4, "散步吹风", "Evening breeze walk"),
                (3, 3, "平静日常", "Quiet routine"),
                (4, 5, "和老友见面", "Coffee with friends"),
                (5, 4, "读书半小时", "Half-hour reading"),
                (6, 2, "略感疲惫", "Slightly tired"),
                (8, 4, "早起慢跑", "Morning jog"),
                (9, 5, "灵感迸发", "Creative spark"),
                (11, 3, "平稳工作日", "Steady workday"),
                (13, 4, "电影之夜", "Movie night"),
                (14, 5, "周末郊游", "Weekend hike"),
                (16, 3, "雨天听歌", "Rainy playlist"),
                (18, 4, "整理书桌", "Tidy desk reset"),
                (20, 2, "加班偏晚", "Late evening wrap"),
                (22, 4, "做饭小酌", "Home-cooked dinner"),
                (24, 5, "睡到自然醒", "Restful sleep"),
                (27, 4, "轻盈恢复", "Light recovery"),
                (29, 3, "平淡午后", "Slow afternoon"),
                (32, 5, "完成里程碑", "Milestone shipped"),
                (35, 4, "图书馆打卡", "Library afternoon"),
                (38, 3, "微雨通勤", "Drizzle commute"),
                (41, 4, "烘焙面包", "Fresh baked bread"),
                (45, 5, "山顶日落", "Hilltop sunset"),
                (48, 3, "独处放空", "Solo quiet time"),
                (51, 4, "重温唱片", "Spinning old vinyl"),
                (55, 5, "久违重逢", "Warm reunion"),
                (59, 4, "开启新记录", "First pixel logged"),
            ];
            let rows = entries
                .iter()
                .map(|(days_ago, score, zh_note, en_note)| {
                    let mut m = BTreeMap::new();
                    m.insert("mood_score".to_string(), serde_json::json!(*score));
                    m.insert(
                        "note".to_string(),
                        serde_json::json!(if is_en { *en_note } else { *zh_note }),
                    );
                    m.insert(
                        "logged_at".to_string(),
                        serde_json::json!(now_ms - days_ago * day - 2 * hour),
                    );
                    m
                })
                .collect();
            Some(vec![("moods".to_string(), rows)])
        }
        "retro_photo_log" if ir.schema.entities.contains_key("shots") => {
            let items: &[(i64, &str, &str)] = &[
                (0, "街角霓虹", "Corner neon sign"),
                (2, "午后天台", "Rooftop shadows"),
                (5, "雨夜便利店", "Rainy convenience store"),
                (8, "海边长椅", "Seaside bench"),
                (12, "清晨列车", "Early morning train"),
                (15, "复古游戏厅", "Retro arcade hall"),
            ];
            let rows = items
                .iter()
                .map(|(days_ago, zh, en)| {
                    let mut m = BTreeMap::new();
                    m.insert(
                        "caption".to_string(),
                        serde_json::json!(if is_en { *en } else { *zh }),
                    );
                    m.insert("photo_id".to_string(), serde_json::json!(""));
                    m.insert(
                        "taken_at".to_string(),
                        serde_json::json!(now_ms - days_ago * day - 3 * hour),
                    );
                    m
                })
                .collect();
            Some(vec![("shots".to_string(), rows)])
        }
        "monthly_budget" if ir.schema.entities.contains_key("expense") => {
            // Anchor every sample expense inside the exact UTC calendar month of `now_ms` so
            // `in_month(spent_at, state.month_offset)` includes all 5 rows even on the 1st day
            // of the month (such as `GALLERY_FIXED_NOW_MS = 2026-01-01T00:00:00Z`).
            let days_since_epoch = now_ms.div_euclid(day);
            let z = days_since_epoch + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z - era * 146_097;
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let dom = doy - (153 * mp + 2) / 5 + 1;
            let month_start_ms = (days_since_epoch - (dom - 1)) * day;
            let mut rows = Vec::new();
            let items: &[(&str, &str, f64, i64)] = if is_en {
                &[
                    ("Monthly Rent", "Housing", 960.0, 2 * hour),
                    ("Groceries & Meals", "Dining", 245.0, 6 * hour),
                    ("Metro & Rides", "Transport", 115.0, 10 * hour),
                    ("Weekend Lunch", "Dining", 65.0, 14 * hour),
                    ("Apps & Subscriptions", "Fun", 60.0, 18 * hour),
                ]
            } else {
                &[
                    ("本月房租水电", "居住", 2400.0, 2 * hour),
                    ("买菜与日常餐饮", "餐饮", 620.0, 6 * hour),
                    ("地铁通勤与打车", "交通", 290.0, 10 * hour),
                    ("周末朋友聚餐", "餐饮", 180.0, 14 * hour),
                    ("数字订阅会员", "娱乐", 130.0, 18 * hour),
                ]
            };
            for (title, category, amount, offset) in items {
                let mut m = BTreeMap::new();
                m.insert("title".to_string(), serde_json::json!(title));
                m.insert("category".to_string(), serde_json::json!(category));
                m.insert("amount".to_string(), serde_json::json!(amount));
                m.insert(
                    "spent_at".to_string(),
                    serde_json::json!(month_start_ms + offset),
                );
                rows.push(m);
            }
            Some(vec![("expense".to_string(), rows)])
        }
        "daily_ledger" if ir.schema.entities.contains_key("transaction") => {
            let mut rows = Vec::new();
            let items: &[(&str, &str, f64, &str, &str, &str, i64)] = if is_en {
                &[
                    (
                        "Morning Coffee",
                        "餐饮",
                        32.0,
                        "expense",
                        "Oat latte",
                        "",
                        2 * hour,
                    ),
                    ("Team Lunch", "餐饮", 45.0, "expense", "Bento bowl", "", day),
                    (
                        "Monthly Rent",
                        "居住",
                        3200.0,
                        "expense",
                        "Apartment",
                        "",
                        2 * day,
                    ),
                    (
                        "Subway Pass",
                        "交通",
                        18.0,
                        "expense",
                        "Commute",
                        "",
                        3 * day,
                    ),
                    (
                        "Salary Deposit",
                        "薪资",
                        12500.0,
                        "income",
                        "Payroll",
                        "",
                        4 * day,
                    ),
                ]
            } else {
                &[
                    (
                        "早间咖啡",
                        "餐饮",
                        32.0,
                        "expense",
                        "燕麦拿铁",
                        "",
                        2 * hour,
                    ),
                    ("工作日午餐", "餐饮", 45.0, "expense", "轻食便当", "", day),
                    (
                        "本月房租",
                        "居住",
                        3200.0,
                        "expense",
                        "公寓租金",
                        "",
                        2 * day,
                    ),
                    ("地铁通勤", "交通", 18.0, "expense", "往返刷卡", "", 3 * day),
                    (
                        "月度薪资",
                        "薪资",
                        12500.0,
                        "income",
                        "工资到账",
                        "",
                        4 * day,
                    ),
                ]
            };
            for (title, category, amount, kind, note, _unused, offset) in items {
                let mut m = BTreeMap::new();
                m.insert("title".to_string(), serde_json::json!(title));
                m.insert("category".to_string(), serde_json::json!(category));
                m.insert("amount".to_string(), serde_json::json!(amount));
                m.insert("kind".to_string(), serde_json::json!(kind));
                m.insert("note".to_string(), serde_json::json!(note));
                m.insert("spent_at".to_string(), serde_json::json!(now_ms - offset));
                rows.push(m);
            }
            Some(vec![("transaction".to_string(), rows)])
        }
        "caffeine_tracker" if ir.schema.entities.contains_key("entry") => {
            let mut rows = Vec::new();
            let items: &[(&str, f64, f64, &str, i64)] = if is_en {
                &[
                    ("Iced Americano", 120.0, 355.0, "Morning boost", hour),
                    ("Espresso", 65.0, 60.0, "Afternoon shot", 4 * hour),
                    ("Latte", 85.0, 280.0, "Oat milk", day),
                    ("Cold Brew", 150.0, 350.0, "Light ice", 2 * day),
                    ("Matcha Latte", 70.0, 300.0, "Unsweetened", 3 * day),
                ]
            } else {
                &[
                    ("冰美式", 120.0, 355.0, "晨间提神", hour),
                    ("浓缩咖啡", 65.0, 60.0, "午后一杯", 4 * hour),
                    ("热拿铁", 85.0, 280.0, "燕麦奶", day),
                    ("冷萃咖啡", 150.0, 350.0, "少冰", 2 * day),
                    ("抹茶拿铁", 70.0, 300.0, "无糖", 3 * day),
                ]
            };
            for (drink, mg, size_ml, note, offset) in items {
                let mut m = BTreeMap::new();
                m.insert("drink".to_string(), serde_json::json!(drink));
                m.insert("mg".to_string(), serde_json::json!(mg));
                m.insert("size_ml".to_string(), serde_json::json!(size_ml));
                m.insert("note".to_string(), serde_json::json!(note));
                m.insert("taken_at".to_string(), serde_json::json!(now_ms - offset));
                rows.push(m);
            }
            Some(vec![("entry".to_string(), rows)])
        }
        _ => None,
    }
}

fn humanize_mock_text(field: &str, idx: usize, locale: HtmlLocale) -> String {
    let en = ["Coffee", "Lunch", "Book", "Transit", "Gym"];
    let zh = ["咖啡", "午餐", "书本", "通勤", "健身"];
    let pick = if locale == HtmlLocale::En {
        en[idx % en.len()]
    } else {
        zh[idx % zh.len()]
    };
    if field.contains("note") || field.contains("desc") {
        if locale == HtmlLocale::En {
            format!("Sample {pick}")
        } else {
            format!("示例{pick}")
        }
    } else {
        pick.to_string()
    }
}

fn humanize_mock_number(field: &str, idx: usize) -> f64 {
    let lower = field.to_ascii_lowercase();
    if lower.contains("amount") || lower.contains("price") || lower.contains("cost") {
        [32.0, 45.0, 128.0, 3200.0, 18.0][idx % 5]
    } else {
        [20.0, 45.0, 60.0, 85.0, 120.0][idx % 5]
    }
}

fn format_kpi_commas(text: &str) -> String {
    // Only format values containing a decimal/integer run of 4+ digits (e.g. "¥3277.00" -> "¥3,277.00").
    let mut out = String::with_capacity(text.len() + 4);
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let digits = &chars[start..i];
            let preceded_by_dot = start > 0 && chars[start - 1] == '.';
            let preceded_by_hyphen = start > 0 && chars[start - 1] == '-';
            let followed_by_hyphen = i < chars.len() && chars[i] == '-';
            if !preceded_by_dot && !preceded_by_hyphen && !followed_by_hyphen && digits.len() >= 4 {
                for (pos, ch) in digits.iter().enumerate() {
                    if pos > 0 && (digits.len() - pos).is_multiple_of(3) {
                        out.push(',');
                    }
                    out.push(*ch);
                }
            } else {
                for ch in digits {
                    out.push(*ch);
                }
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn count_active_records_for_ir(storage: &HolmStorage, ir: &IslandIr) -> Result<u64, HtmlError> {
    let filter = RecordFilter::default();
    let mut total = 0u64;
    for entity_id in ir.schema.entities.keys() {
        let rows = storage.list_records(&ir.meta.island_id, entity_id, Some(&filter))?;
        total = total.saturating_add(rows.len() as u64);
    }
    Ok(total)
}

fn collect_sample_record_ids(storage: &HolmStorage, ir: &IslandIr) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let filter = RecordFilter {
        limit: Some(1),
        ..RecordFilter::default()
    };
    for entity_id in ir.schema.entities.keys() {
        if let Ok(rows) = storage.list_records(&ir.meta.island_id, entity_id, Some(&filter)) {
            if let Some(first) = rows.first() {
                map.insert(entity_id.clone(), first.record_id.clone());
            }
        }
    }
    map
}

fn find_sample_record_id_for_view(
    node: &holm_ir::ViewNode,
    samples: &BTreeMap<String, String>,
) -> Option<String> {
    if let holm_ir::ViewNodeKind::Form {
        entity,
        mode: FormMode::Edit,
        ..
    } = &node.kind
    {
        if let Some(id) = samples.get(entity) {
            return Some(id.clone());
        }
    }
    for (_, child) in node.all_child_nodes() {
        if let Some(id) = find_sample_record_id_for_view(child, samples) {
            return Some(id);
        }
    }
    None
}

fn index_ir_nodes<'a>(node: &'a ViewNode, map: &mut BTreeMap<String, &'a ViewNode>) {
    map.insert(node.id.clone(), node);
    for (_, child) in node.all_child_nodes() {
        index_ir_nodes(child, map);
    }
}

struct NodeCtx<'a> {
    arena: &'a ResolvedArena,
    ir: &'a IslandIr,
    locale: HtmlLocale,
    strings: &'a RenderStrings,
    theme_style: ThemeStyle,
    is_template_mode: bool,
    inlined_uris: Option<&'a BTreeMap<String, String>>,
    budget_notice: Option<&'a str>,
    chart_counter: &'a Cell<u32>,
    evaluated: &'a EvaluatedQueries,
    ir_nodes: &'a BTreeMap<String, &'a ViewNode>,
    clock: EvalClock,
}

impl<'a> NodeCtx<'a> {
    fn loc(&self, text: &str) -> String {
        localize_seed_text(&self.ir.meta.island_id, self.locale, text)
    }

    fn ir_node(&self, id: &str) -> Option<&'a ViewNode> {
        self.ir_nodes.get(id).copied()
    }

    fn wrap_v10_meta(&self, node: &FlatResolvedNode, inner: String) -> String {
        let Some(ir_node) = self.ir_node(&node.ir_node_id) else {
            return inner;
        };
        let style_cls = ir_node
            .node_style
            .as_ref()
            .map(crate::primitives_v10::node_style_classes)
            .unwrap_or_default();
        let cf_attrs = if matches!(ir_node.kind, ViewNodeKind::VisualPlot { .. }) {
            String::new()
        } else {
            crate::primitives_v10::cross_filter_attrs(ir_node.cross_filter.as_ref(), None)
        };
        let tone_cls = if ir_node.tone_expr.is_some() {
            crate::primitives_v10::eval_tone_expr(
                ir_node.tone_expr.as_deref(),
                None,
                None,
                self.clock,
            )
            .map(|t| tone_class(Some(t)))
            .unwrap_or("")
        } else {
            ""
        };
        if style_cls.is_empty() && cf_attrs.is_empty() && tone_cls.is_empty() {
            inner
        } else {
            format!("<div class=\"holm-ns {style_cls} {tone_cls}\"{cf_attrs}>{inner}</div>")
        }
    }

    fn render_node(&self, index: u32, inside_page_grid: bool) -> String {
        let Some(node) = self.arena.nodes.get(index as usize) else {
            return String::new();
        };
        let col_cls = if inside_page_grid {
            match node.desktop_column {
                Some(DesktopColumn::Left) => " col-left",
                Some(DesktopColumn::Right) => " col-right",
                Some(DesktopColumn::Full) | None => " col-full",
            }
        } else {
            ""
        };

        let inner = self.wrap_v10_meta(node, self.render_node_inner(node));
        if col_cls.is_empty() {
            inner
        } else {
            format!("<div class=\"holm-grid-cell{col_cls}\">{inner}</div>")
        }
    }

    fn render_node_inner(&self, node: &FlatResolvedNode) -> String {
        match &node.kind {
            FlatNodeKind::Page {
                title,
                subtitle,
                desktop_layout,
                toolbar_indices,
                archetype,
                ..
            } => {
                let arch_cls = archetype
                    .or_else(|| {
                        self.ir_node(&node.ir_node_id).and_then(|n| match &n.kind {
                            ViewNodeKind::Page { archetype, .. } => *archetype,
                            _ => None,
                        })
                    })
                    .map(|a| format!(" {}", crate::primitives_v10::page_archetype_class(a)))
                    .unwrap_or_default();
                let mut out = String::new();
                out.push_str(&format!("<section class=\"holm-page{arch_cls}\">"));
                out.push_str(
                    "<div class=\"holm-page-header\"><div class=\"holm-page-title-wrap\">",
                );
                out.push_str("<div class=\"holm-island-badge\">");
                out.push_str(&render_icon_svg(&self.ir.meta.icon, "holm-icon"));
                out.push_str("</div><div><h1 class=\"holm-page-title\">");
                out.push_str(&escape_html(&self.loc(title)));
                out.push_str("</h1>");
                if let Some(sub) = subtitle.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str("<p class=\"holm-page-subtitle\">");
                    out.push_str(&escape_html(&self.loc(sub)));
                    out.push_str("</p>");
                }
                out.push_str("</div></div>");

                if !toolbar_indices.is_empty() {
                    out.push_str("<div class=\"holm-page-toolbar\">");
                    for &ti in toolbar_indices {
                        out.push_str(&self.render_node(ti, false));
                    }
                    out.push_str("</div>");
                }
                out.push_str("</div>");

                let layout_cls = match desktop_layout {
                    Some(DesktopLayout::TwoColumn) => "holm-grid layout-two-column",
                    Some(DesktopLayout::Split) => "holm-grid layout-split",
                    Some(DesktopLayout::SingleColumn) | None => "holm-grid layout-single",
                };
                let is_multi_col = matches!(
                    desktop_layout,
                    Some(DesktopLayout::TwoColumn | DesktopLayout::Split)
                );
                out.push_str(&format!("<div class=\"{layout_cls}\">"));
                for &ci in &node.children_indices {
                    out.push_str(&self.render_node(ci, is_multi_col));
                }
                out.push_str("</div></section>");
                out
            }
            FlatNodeKind::Section { title, subtitle } => {
                let sec_var_cls = self
                    .ir_node(&node.ir_node_id)
                    .and_then(|n| match &n.kind {
                        ViewNodeKind::Section { variant, .. } => *variant,
                        _ => None,
                    })
                    .map(|v| format!(" {}", crate::primitives_v10::section_variant_class(v)))
                    .unwrap_or_default();
                let mut out = format!("<section class=\"holm-section{sec_var_cls}\">");
                if title.is_some() || subtitle.is_some() {
                    out.push_str("<div class=\"holm-section-header\">");
                    if let Some(t) = title.as_deref().filter(|s| !s.is_empty()) {
                        out.push_str("<h2 class=\"holm-section-title\">");
                        out.push_str(&escape_html(&self.loc(t)));
                        out.push_str("</h2>");
                    }
                    if let Some(s) = subtitle.as_deref().filter(|s| !s.is_empty()) {
                        out.push_str("<p class=\"holm-section-subtitle\">");
                        out.push_str(&escape_html(&self.loc(s)));
                        out.push_str("</p>");
                    }
                    out.push_str("</div>");
                }
                out.push_str("<div class=\"holm-vstack\">");
                for &ci in &node.children_indices {
                    out.push_str(&self.render_node(ci, false));
                }
                out.push_str("</div></section>");
                out
            }
            FlatNodeKind::VStack { alignment, .. } => {
                let align_cls = alignment_class(*alignment);
                let mut out = format!("<div class=\"holm-vstack {align_cls}\">");
                for &ci in &node.children_indices {
                    out.push_str(&self.render_node(ci, false));
                }
                out.push_str("</div>");
                out
            }
            FlatNodeKind::HStack { alignment, .. } => {
                let align_cls = alignment_class(*alignment);
                let mut out = format!("<div class=\"holm-hstack {align_cls}\">");
                for &ci in &node.children_indices {
                    out.push_str(&self.render_node(ci, false));
                }
                out.push_str("</div>");
                out
            }
            FlatNodeKind::MetricGrid { columns } => {
                let cols_cls = match columns.unwrap_or(2) {
                    1 => "cols-1",
                    3 => "cols-3",
                    4.. => "cols-4",
                    _ => "cols-2",
                };
                let mut out = format!("<div class=\"holm-metric-grid {cols_cls}\">");
                for &ci in &node.children_indices {
                    out.push_str(&self.render_node(ci, false));
                }
                out.push_str("</div>");
                out
            }
            FlatNodeKind::MetricCard {
                label,
                value,
                subtitle,
                tone,
            } => {
                let t_cls = tone_class(*tone);
                let mc_variant = self.ir_node(&node.ir_node_id).and_then(|n| match &n.kind {
                    ViewNodeKind::MetricCard { variant, .. } => *variant,
                    _ => None,
                });
                let var_cls = mc_variant
                    .map(|v| format!(" {}", crate::primitives_v10::metric_card_variant_class(v)))
                    .unwrap_or_default();
                let mut out = format!("<div class=\"holm-metric-card {t_cls}{var_cls}\">");
                out.push_str("<div class=\"holm-metric-label\">");
                out.push_str(&escape_html(&self.loc(label)));
                out.push_str("</div><div class=\"holm-metric-value\">");
                out.push_str(&escape_html(&format_kpi_commas(&self.loc(value))));
                out.push_str("</div>");
                if let Some(v) = mc_variant {
                    if matches!(
                        v,
                        holm_ir::MetricCardVariant::Gauge
                            | holm_ir::MetricCardVariant::Ring
                            | holm_ir::MetricCardVariant::Spark
                    ) {
                        let spark_vals: Vec<f64> = self
                            .ir_node(&node.ir_node_id)
                            .and_then(|n| match &n.kind {
                                ViewNodeKind::MetricCard { spark_data, .. } => {
                                    spark_data.as_deref()
                                }
                                _ => None,
                            })
                            .and_then(|sd| {
                                let qid = sd.strip_prefix("queries.").unwrap_or(sd);
                                self.evaluated.rows(qid)
                            })
                            .map(|rows| {
                                rows.iter()
                                    .filter_map(|r| {
                                        r.values().find_map(|val| match val {
                                            HolmValue::Float(f) if f.is_finite() => Some(*f),
                                            HolmValue::Int(i) => Some(*i as f64),
                                            _ => None,
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        out.push_str(&crate::primitives_v10::render_metric_variant_visual(
                            v,
                            0.62,
                            &spark_vals,
                            *tone,
                        ));
                    }
                }
                if let Some(sub) = subtitle.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str("<div class=\"holm-metric-subtitle\">");
                    out.push_str(&escape_html(&self.loc(sub)));
                    out.push_str("</div>");
                }
                out.push_str("</div>");
                out
            }
            FlatNodeKind::Chart {
                chart_type,
                title,
                y_label,
                threshold_line,
                tone,
                points,
            } => {
                let localized_title = title.as_deref().map(|t| self.loc(t));
                let localized_th = threshold_line.as_ref().map(|th| holm_ir::ThresholdLine {
                    value: th.value,
                    label: th.label.as_deref().map(|l| self.loc(l)),
                    tone: th.tone,
                });
                let localized_points: Vec<holm_runtime::ChartPoint> = points
                    .iter()
                    .map(|pt| holm_runtime::ChartPoint {
                        x: pt.x.clone(),
                        x_label: self.loc(&pt.x_label),
                        y: pt.y,
                    })
                    .collect();
                let uid = self.chart_counter.get();
                self.chart_counter.set(uid.wrapping_add(1));
                render_chart_html_with_theme(
                    *chart_type,
                    localized_title.as_deref(),
                    y_label.as_deref(),
                    localized_th.as_ref(),
                    *tone,
                    &localized_points,
                    self.strings.chart_empty,
                    self.theme_style,
                    uid,
                )
            }
            FlatNodeKind::List { is_empty, .. } => {
                let mut out = String::from("<div class=\"holm-list\" data-holm-list>");
                if *is_empty && node.children_indices.is_empty() {
                    out.push_str("<div class=\"holm-empty\"><div class=\"holm-empty-subtitle\">—</div></div>");
                } else {
                    for &ci in &node.children_indices {
                        out.push_str(&self.render_node(ci, false));
                    }
                }
                out.push_str("</div>");
                out
            }
            FlatNodeKind::RecordRow {
                title,
                subtitle,
                trailing,
                badge,
                tone,
                progress,
                ..
            } => {
                let t_cls = tone_class(*tone);
                let l_title = self.loc(title);
                let l_sub = subtitle.as_deref().map(|s| self.loc(s));
                let l_badge = badge.as_deref().map(|b| self.loc(b));
                let l_trail = trailing.as_deref().map(|tr| self.loc(tr));

                // Include both raw and localized tokens so offline search & segmented controls match cleanly.
                let mut search_parts = vec![title.as_str(), l_title.as_str()];
                if let Some(s) = subtitle.as_deref() {
                    search_parts.push(s);
                }
                if let Some(s) = l_sub.as_deref() {
                    search_parts.push(s);
                }
                if let Some(b) = badge.as_deref() {
                    search_parts.push(b);
                }
                if let Some(b) = l_badge.as_deref() {
                    search_parts.push(b);
                }
                let search_attr = escape_html(&search_parts.join(" "));

                let rr_var_cls = self
                    .ir_node(&node.ir_node_id)
                    .and_then(|n| match &n.kind {
                        ViewNodeKind::RecordRow { variant, .. } => *variant,
                        _ => None,
                    })
                    .map(|v| format!(" {}", crate::primitives_v10::record_row_variant_class(v)))
                    .unwrap_or_default();
                let mut out = format!(
                    "<div class=\"holm-record-row {t_cls}{rr_var_cls}\" data-search-text=\"{search_attr}\" data-readonly-hint=\"{hint}\">",
                    hint = escape_html(self.strings.readonly_hint)
                );
                out.push_str("<div class=\"holm-record-main\"><div class=\"holm-record-title-line\"><span class=\"holm-record-title\">");
                out.push_str(&escape_html(&l_title));
                out.push_str("</span>");
                if let Some(b) = l_badge.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str("<span class=\"holm-badge\">");
                    out.push_str(&escape_html(b));
                    out.push_str("</span>");
                }
                out.push_str("</div>");
                if let Some(s) = l_sub.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str("<div class=\"holm-record-subtitle\">");
                    out.push_str(&escape_html(s));
                    out.push_str("</div>");
                }
                if let Some(p) = progress {
                    let pct = (if p.is_finite() { *p } else { 0.0 }).clamp(0.0, 1.0) * 100.0;
                    let bucket = (pct / 5.0).round() as u32 * 5;
                    out.push_str(&format!(
                        "<div class=\"holm-row-progress\" role=\"progressbar\" aria-valuenow=\"{pct:.0}\" aria-valuemin=\"0\" aria-valuemax=\"100\"><span class=\"pct-{bucket}\"></span></div>"
                    ));
                }
                out.push_str("</div>");
                if let Some(tr) = l_trail.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str("<div class=\"holm-record-trailing\">");
                    out.push_str(&escape_html(tr));
                    out.push_str("</div>");
                }
                out.push_str("</div>");
                out
            }
            FlatNodeKind::EmptyState {
                icon,
                title,
                subtitle,
                action_label,
                starter_prompts,
                ..
            } => {
                let mut out = String::from("<div class=\"holm-empty\">");
                if let Some(ic) = icon.as_deref() {
                    out.push_str("<div class=\"holm-empty-icon\">");
                    out.push_str(&render_icon_svg(ic, "holm-icon"));
                    out.push_str("</div>");
                }
                out.push_str("<div class=\"holm-empty-title\">");
                out.push_str(&escape_html(&self.loc(title)));
                out.push_str("</div>");
                if let Some(sub) = subtitle.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str("<div class=\"holm-empty-subtitle\">");
                    out.push_str(&escape_html(&self.loc(sub)));
                    out.push_str("</div>");
                }
                if !starter_prompts.is_empty() {
                    out.push_str("<div class=\"holm-starter-grid\">");
                    for item in starter_prompts.iter().take(3) {
                        out.push_str("<div class=\"holm-starter-card\">");
                        if let Some(badge) = item.badge.as_deref().filter(|s| !s.is_empty()) {
                            out.push_str(&format!(
                                "<div class=\"holm-badge\">{}</div>",
                                escape_html(&self.loc(badge))
                            ));
                        }
                        out.push_str(&format!(
                            "<div class=\"holm-starter-title\">{}</div>",
                            escape_html(&self.loc(&item.title))
                        ));
                        if let Some(hint) = item.hint.as_deref().filter(|s| !s.is_empty()) {
                            out.push_str(&format!(
                                "<div class=\"holm-starter-hint\">{}</div>",
                                escape_html(&self.loc(hint))
                            ));
                        }
                        out.push_str("</div>");
                    }
                    out.push_str("</div>");
                }
                if let Some(lbl) = action_label.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str(&format!(
                        "<div class=\"holm-empty-action\"><button type=\"button\" class=\"holm-btn\" data-readonly-hint=\"{hint}\">{lbl}</button></div>",
                        hint = escape_html(self.strings.readonly_hint),
                        lbl = escape_html(&self.loc(lbl))
                    ));
                }
                out.push_str("</div>");
                out
            }
            FlatNodeKind::Text {
                content,
                style,
                tone,
            } => {
                let style_cls = match style {
                    Some(TextStyle::Headline) => "style-headline",
                    Some(TextStyle::Subheadline) => "style-subheadline",
                    Some(TextStyle::Caption) => "style-caption",
                    Some(TextStyle::Monospace) => "style-monospace",
                    Some(TextStyle::Body) | None => "style-body",
                };
                let t_cls = tone_class(*tone);
                format!(
                    "<p class=\"holm-text {style_cls} {t_cls}\">{}</p>",
                    escape_html(&self.loc(content))
                )
            }
            FlatNodeKind::ActionChips {
                custom_label,
                custom_form_node_index,
            } => {
                let mut out = String::from("<div class=\"holm-chips\">");
                for &ci in &node.children_indices {
                    out.push_str(&self.render_node(ci, false));
                }
                if custom_form_node_index.is_some() {
                    let lbl = custom_label.as_deref().unwrap_or("+ 自定义");
                    out.push_str(&format!(
                        "<span class=\"holm-chip holm-chip-custom\">{}</span>",
                        escape_html(&self.loc(lbl))
                    ));
                }
                out.push_str("</div>");
                out
            }
            FlatNodeKind::ChipItem {
                label,
                icon,
                active,
                tone,
                action,
                ..
            } => {
                let t_cls = tone_class(*tone);
                let act_cls = if *active { " active" } else { "" };
                let l_label = self.loc(label);
                let ic = icon
                    .as_deref()
                    .map(|name| render_icon_svg(name, "holm-icon"))
                    .unwrap_or_default();
                if let Some((group, raw_val)) =
                    extract_filter_chip_binding(self.ir, &action.action, &action.params)
                {
                    let pressed = if *active { "true" } else { "false" };
                    format!(
                        "<button type=\"button\" class=\"holm-chip {t_cls}{act_cls}\" data-filter-chip-group=\"{grp}\" data-filter-chip-value=\"{val}\" data-filter-chip-label=\"{lbl}\" aria-pressed=\"{pressed}\">{ic}<span>{lbl}</span></button>",
                        grp = escape_html(&group),
                        val = escape_html(&raw_val),
                        lbl = escape_html(&l_label),
                    )
                } else {
                    format!(
                        "<button type=\"button\" class=\"holm-chip {t_cls}{act_cls}\" data-readonly-hint=\"{hint}\">{ic}<span>{}</span></button>",
                        escape_html(&l_label),
                        hint = escape_html(self.strings.readonly_hint)
                    )
                }
            }
            FlatNodeKind::Button {
                label,
                icon,
                style,
                shortcut,
                disabled,
                ..
            } => {
                let btn_cls = match style {
                    Some(ButtonStyle::Primary) => "btn-primary",
                    Some(ButtonStyle::Destructive) => "btn-destructive",
                    Some(ButtonStyle::Plain) => "btn-plain",
                    Some(ButtonStyle::Secondary) | None => "btn-secondary",
                };
                let dis = if *disabled { " disabled" } else { "" };
                let ic = icon
                    .as_deref()
                    .map(|name| render_icon_svg(name, "holm-icon"))
                    .unwrap_or_default();
                let sc = shortcut
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(|s| format!("<span class=\"holm-shortcut\">{}</span>", escape_html(s)))
                    .unwrap_or_default();
                format!(
                    "<button type=\"button\" class=\"holm-btn {btn_cls}\" data-readonly-hint=\"{hint}\"{dis}>{ic}<span>{}</span>{sc}</button>",
                    escape_html(&self.loc(label)),
                    hint = escape_html(self.strings.readonly_hint)
                )
            }
            FlatNodeKind::IconButton {
                icon,
                label,
                shortcut,
                disabled,
                ..
            } => {
                let dis = if *disabled { " disabled" } else { "" };
                let title_text = match shortcut.as_deref().filter(|s| !s.is_empty()) {
                    Some(sc) => format!("{} ({sc})", self.loc(label)),
                    None => self.loc(label),
                };
                format!(
                    "<button type=\"button\" class=\"holm-icon-btn\" aria-label=\"{lbl}\" title=\"{lbl}\" data-readonly-hint=\"{hint}\"{dis}>{ic}</button>",
                    lbl = escape_html(&title_text),
                    hint = escape_html(self.strings.readonly_hint),
                    ic = render_icon_svg(icon, "holm-icon")
                )
            }
            FlatNodeKind::SearchBar {
                state_key,
                placeholder,
                current_value,
            } => {
                let ph = placeholder.as_deref().unwrap_or("Search…");
                format!(
                    "<div class=\"holm-search-wrap\"><span class=\"holm-search-icon\">{ic}</span><input type=\"search\" class=\"holm-search-input\" data-holm-search=\"{key}\" value=\"{val}\" placeholder=\"{ph}\" aria-label=\"{ph}\"></div>",
                    ic = render_icon_svg("magnifyingglass", "holm-icon"),
                    key = escape_html(state_key),
                    val = escape_html(current_value),
                    ph = escape_html(&self.loc(ph))
                )
            }
            FlatNodeKind::ProgressBar {
                label,
                current,
                target,
                ratio,
                subtitle,
                show_percentage,
                tone,
            } => {
                let t_cls = tone_class(*tone);
                let safe_ratio = (if ratio.is_finite() { *ratio } else { 0.0 }).clamp(0.0, 1.0);
                let pct = safe_ratio * 100.0;
                let bucket = (pct / 5.0).round() as u32 * 5;
                let mut out = format!("<div class=\"holm-progress-card {t_cls}\">");
                if label.is_some() || *show_percentage {
                    out.push_str("<div class=\"holm-progress-head\">");
                    if let Some(lbl) = label.as_deref() {
                        out.push_str("<span class=\"holm-progress-label\">");
                        out.push_str(&escape_html(&self.loc(lbl)));
                        out.push_str("</span>");
                    } else {
                        out.push_str("<span></span>");
                    }
                    if *show_percentage {
                        out.push_str(&format!(
                            "<span class=\"holm-progress-pct\">{pct:.0}%</span>"
                        ));
                    }
                    out.push_str("</div>");
                }
                out.push_str(&format!(
                    "<div class=\"holm-progress-track\" role=\"progressbar\" aria-valuenow=\"{pct:.0}\" aria-valuemin=\"0\" aria-valuemax=\"100\"><div class=\"holm-progress-fill pct-{bucket}\"></div></div>"
                ));
                let sub_text = subtitle.as_deref().map(|s| self.loc(s)).unwrap_or_else(|| {
                    let c = if current.is_finite() { *current } else { 0.0 };
                    let t = if target.is_finite() { *target } else { 0.0 };
                    format!("{c:.0} / {t:.0}")
                });
                out.push_str("<div class=\"holm-progress-subtitle\">");
                out.push_str(&escape_html(&sub_text));
                out.push_str("</div></div>");
                out
            }
            FlatNodeKind::SegmentedControl {
                state_key,
                label,
                current_value,
                options,
            } => {
                let mut out = String::from("<div class=\"holm-segmented-wrap\">");
                if let Some(lbl) = label.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str("<span class=\"holm-segmented-label\">");
                    out.push_str(&escape_html(&self.loc(lbl)));
                    out.push_str("</span>");
                }
                out.push_str("<div class=\"holm-segmented\" role=\"group\">");
                for opt in options {
                    let pressed = if opt.value == *current_value {
                        "true"
                    } else {
                        "false"
                    };
                    let ic = opt
                        .icon
                        .as_deref()
                        .map(|name| render_icon_svg(name, "holm-icon"))
                        .unwrap_or_default();
                    let l_opt = self.loc(&opt.label);
                    out.push_str(&format!(
                        "<button type=\"button\" class=\"holm-seg-btn\" data-seg-group=\"{grp}\" data-seg-value=\"{val}\" data-seg-label=\"{lbl}\" aria-pressed=\"{pressed}\">{ic}<span>{lbl}</span></button>",
                        grp = escape_html(state_key),
                        val = escape_html(&opt.value),
                        lbl = escape_html(&l_opt),
                    ));
                }
                out.push_str("</div></div>");
                out
            }
            FlatNodeKind::Form {
                entity,
                mode,
                submit_label,
                presentation,
                trigger_label,
                sample_prompts,
                ..
            } => {
                let mode_str = match mode {
                    FormMode::Create => self.strings.mode_create,
                    FormMode::Edit => self.strings.mode_edit,
                };
                let mut out = String::from("<div class=\"holm-form-preview\">");
                out.push_str("<div class=\"holm-form-meta\">");
                out.push_str(&format!(
                    "<span class=\"holm-badge tone-accent\">{}</span><span class=\"holm-badge mono\">{}</span>",
                    escape_html(mode_str),
                    escape_html(entity)
                ));
                if let Some(trig) = trigger_label.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str(&format!(
                        "<span class=\"holm-badge\">{}</span>",
                        escape_html(&self.loc(trig))
                    ));
                }
                if *presentation != holm_ir::FormPresentation::Compact {
                    let pres_str = match presentation {
                        holm_ir::FormPresentation::Compact => "compact",
                        holm_ir::FormPresentation::InlineComposer => "inline_composer",
                        holm_ir::FormPresentation::NaturalDraft => "natural_draft",
                    };
                    out.push_str(&format!(
                        "<span class=\"holm-badge mono\">{}</span>",
                        escape_html(pres_str)
                    ));
                }
                if let Some(lbl) = submit_label.as_deref().filter(|s| !s.is_empty()) {
                    out.push_str(&format!(
                        "<span class=\"holm-badge\">{}</span>",
                        escape_html(&self.loc(lbl))
                    ));
                }
                out.push_str("</div>");
                if !sample_prompts.is_empty() {
                    out.push_str("<div class=\"holm-chips\">");
                    for prompt in sample_prompts {
                        out.push_str(&format!(
                            "<span class=\"holm-chip\">{}</span>",
                            escape_html(&self.loc(prompt))
                        ));
                    }
                    out.push_str("</div>");
                }
                out.push_str("<div class=\"holm-field-list\">");
                for &ci in &node.children_indices {
                    out.push_str(&self.render_node(ci, false));
                }
                out.push_str("</div></div>");
                out
            }
            FlatNodeKind::FieldInput {
                field,
                field_type,
                label,
                required,
                min,
                max,
                enum_values,
                enum_labels,
                ..
            } => {
                let type_str = field_type.map(field_type_str).unwrap_or("unknown");
                let mut meta_parts = vec![format!("{field}: {type_str}")];
                if let (Some(lo), Some(hi)) = (min, max) {
                    meta_parts.push(format!("[{lo}..{hi}]"));
                } else if let Some(lo) = min {
                    meta_parts.push(format!("min={lo}"));
                } else if let Some(hi) = max {
                    meta_parts.push(format!("max={hi}"));
                }
                if let Some(vals) = enum_values {
                    let preview: Vec<String> = vals
                        .iter()
                        .map(|v| {
                            let display =
                                enum_labels.get(v).map(String::as_str).unwrap_or(v.as_str());
                            self.loc(display)
                        })
                        .collect();
                    meta_parts.push(format!("enum({})", preview.join("|")));
                }
                let req_badge = if *required {
                    format!(
                        "<span class=\"holm-badge tone-warning\">{}</span>",
                        escape_html(self.strings.yes)
                    )
                } else {
                    String::new()
                };
                format!(
                    "<div class=\"holm-field-item\"><div class=\"holm-field-label\"><span>{}</span>{req_badge}</div><div class=\"holm-field-meta\">{}</div></div>",
                    escape_html(&self.loc(label)),
                    escape_html(&meta_parts.join(" · "))
                )
            }
            FlatNodeKind::ErrorPlaceholder { code, message, .. } => {
                format!(
                    "<div class=\"holm-metric-card tone-danger\"><div class=\"holm-metric-label\">{}</div><div class=\"holm-metric-subtitle\">{}</div></div>",
                    escape_html(code),
                    escape_html(message)
                )
            }
            // WS-B: rich, theme-aware, offline interactive HTML/SVG renderers for Time & Rhythm primitives.
            FlatNodeKind::HeatmapGrid {
                title,
                days,
                tone,
                cells,
                ..
            } => {
                let uid = self.chart_counter.get();
                self.chart_counter.set(uid.saturating_add(1));
                let loc_title = title.as_deref().map(|t| self.loc(t));
                crate::primitives_time::render_heatmap_grid_html(
                    loc_title.as_deref(),
                    *days,
                    *tone,
                    cells,
                    self.theme_style,
                    self.locale,
                    uid,
                )
            }
            FlatNodeKind::LiveTimer {
                title,
                mode,
                default_seconds,
                preset_seconds,
                tone,
                on_complete,
            } => {
                let uid = self.chart_counter.get();
                self.chart_counter.set(uid.saturating_add(1));
                let loc_title = title.as_deref().map(|t| self.loc(t));
                crate::primitives_time::render_live_timer_html(
                    loc_title.as_deref(),
                    *mode,
                    *default_seconds,
                    preset_seconds,
                    *tone,
                    on_complete.is_some(),
                    self.theme_style,
                    self.locale,
                    uid,
                )
            }
            FlatNodeKind::Timeline {
                tone,
                is_empty,
                entries,
                ..
            } => {
                let empty_html = if *is_empty && !node.children_indices.is_empty() {
                    let mut buf = String::new();
                    for &ci in &node.children_indices {
                        buf.push_str(&self.render_node(ci, false));
                    }
                    Some(buf)
                } else {
                    None
                };
                crate::primitives_time::render_timeline_html(
                    *tone,
                    entries,
                    empty_html.as_deref(),
                    self.theme_style,
                    self.locale,
                )
            }
            FlatNodeKind::CoverShelf {
                columns,
                tone,
                items,
                ..
            } => {
                let uid = self.chart_counter.get();
                self.chart_counter.set(uid.saturating_add(1));
                crate::primitives_space::render_cover_shelf_html(
                    *columns,
                    *tone,
                    items,
                    self.theme_style,
                    self.locale,
                    None,
                    uid,
                )
            }
            FlatNodeKind::KanbanBoard {
                tone,
                columns,
                items,
                ..
            } => {
                let uid = self.chart_counter.get();
                self.chart_counter.set(uid.saturating_add(1));
                crate::primitives_space::render_kanban_board_html(
                    columns,
                    items,
                    *tone,
                    self.locale,
                    uid,
                )
            }
            FlatNodeKind::QuadrantBoard {
                label,
                quadrant_labels,
                tone,
                points,
            } => crate::primitives_space::render_quadrant_board_html(
                &self.loc(label),
                quadrant_labels,
                points,
                *tone,
                self.theme_style,
                self.locale,
            ),
            FlatNodeKind::StampGrid {
                title,
                target_count,
                current_streak,
                longest_streak,
                stamp_icon,
                tone,
                cells,
                ..
            } => {
                let loc_title = title.as_deref().map(|t| self.loc(t));
                crate::primitives_gamify::render_stamp_grid_html(
                    loc_title.as_deref(),
                    *target_count,
                    *current_streak,
                    *longest_streak,
                    stamp_icon,
                    *tone,
                    cells,
                    self.locale == HtmlLocale::En,
                )
            }
            FlatNodeKind::RandomPicker {
                title,
                button_label,
                style,
                tone,
                candidates,
                ..
            } => {
                let loc_title = title.as_deref().map(|t| self.loc(t));
                let loc_btn = self.loc(button_label);
                crate::primitives_gamify::render_random_picker_html(
                    loc_title.as_deref(),
                    &loc_btn,
                    *style,
                    *tone,
                    candidates,
                    self.locale == HtmlLocale::En,
                )
            }
            FlatNodeKind::MediaGallery { columns, items, .. } => {
                crate::primitives_gamify::render_media_gallery_html(
                    *columns,
                    items,
                    self.inlined_uris,
                    self.budget_notice,
                    self.theme_style,
                    self.locale == HtmlLocale::En,
                )
            }
            FlatNodeKind::ImagePinboard {
                title,
                base_attachment_id,
                pins,
                ..
            } => crate::primitives_media_v5::render_image_pinboard_html(
                title.as_deref(),
                base_attachment_id.as_deref(),
                pins,
                self.inlined_uris,
                self.budget_notice,
                self.is_template_mode,
                self.locale == HtmlLocale::En,
            ),
            FlatNodeKind::Filmstrip {
                title, tone, items, ..
            } => crate::primitives_media_v5::render_filmstrip_html(
                title.as_deref(),
                *tone,
                items,
                self.inlined_uris,
                self.budget_notice,
                self.is_template_mode,
                self.locale == HtmlLocale::En,
            ),
            FlatNodeKind::CompareSlider {
                title,
                before_label,
                after_label,
                dual_record_mode,
                pairs,
                ..
            } => crate::primitives_media_v5::render_compare_slider_html(
                title.as_deref(),
                before_label.as_deref(),
                after_label.as_deref(),
                *dual_record_mode,
                pairs,
                self.inlined_uris,
                self.budget_notice,
                self.theme_style,
                self.is_template_mode,
                self.locale == HtmlLocale::En,
            ),
            FlatNodeKind::TactileDial {
                field,
                state_key,
                label,
                value,
                min,
                max,
                step,
                unit,
                tone,
                on_change,
            } => crate::primitives_tactile::render_tactile_dial_html(
                crate::primitives_tactile::TactileDialHtmlInput {
                    node_id: &node.ir_node_id,
                    field: field.as_deref(),
                    state_key: state_key.as_deref(),
                    label,
                    value: *value,
                    min: *min,
                    max: *max,
                    step: *step,
                    unit: unit.as_deref(),
                    tone: *tone,
                    has_on_change: on_change.is_some(),
                    is_en: self.locale == HtmlLocale::En,
                },
            ),
            FlatNodeKind::LayoutFrame {
                frame_kind,
                columns,
                data,
                tabs,
                lenses,
                snap,
                ..
            } => {
                let mut children_html = Vec::with_capacity(node.children_indices.len());
                for &ci in &node.children_indices {
                    children_html.push(self.render_node(ci, false));
                }
                let card_layout = self.ir_node(&node.ir_node_id).and_then(|n| match &n.kind {
                    ViewNodeKind::LayoutFrame { card_layout, .. } => card_layout.as_ref(),
                    _ => None,
                });
                crate::primitives_v10::render_layout_frame_html(
                    &node.ir_node_id,
                    *frame_kind,
                    *columns,
                    tabs,
                    lenses,
                    snap.unwrap_or(true),
                    data.as_deref(),
                    card_layout,
                    &children_html,
                    self.evaluated,
                    self.clock,
                )
            }
            FlatNodeKind::VisualPlot {
                mark,
                title,
                y_label,
                tone,
                cross_filter_key,
                ..
            } => {
                let ir_node = self.ir_node(&node.ir_node_id);
                let (data_ref, x_f, y_f, band_low, band_high, ref_lines, anns) =
                    match ir_node.map(|n| &n.kind) {
                        Some(ViewNodeKind::VisualPlot {
                            data,
                            x,
                            y,
                            band_low,
                            band_high,
                            reference_lines,
                            annotations,
                            ..
                        }) => (
                            data.as_str(),
                            x.as_str(),
                            y.as_str(),
                            band_low.as_deref(),
                            band_high.as_deref(),
                            reference_lines.as_slice(),
                            annotations.as_slice(),
                        ),
                        _ => ("", "x", "y", None, None, &[][..], &[][..]),
                    };
                let loc_title = title.as_deref().map(|t| self.loc(t));
                crate::primitives_v10::render_visual_plot_html(
                    &crate::primitives_v10::VisualPlotHtmlInput {
                        mark: *mark,
                        data_ref,
                        x_field: x_f,
                        y_field: y_f,
                        band_low,
                        band_high,
                        reference_lines: ref_lines,
                        annotations: anns,
                        title: loc_title.as_deref(),
                        y_label: y_label.as_deref(),
                        tone: *tone,
                        cross_filter: ir_node.and_then(|n| n.cross_filter.as_ref()),
                        cross_filter_key: cross_filter_key.as_deref(),
                        evaluated: self.evaluated,
                        empty_label: self.strings.chart_empty,
                    },
                )
            }
            FlatNodeKind::PebbleJar {
                title, jar_shape, ..
            } => {
                let (data_ref, label_field, value_field, tone_field, capacity) =
                    match self.ir_node(&node.ir_node_id).map(|n| &n.kind) {
                        Some(ViewNodeKind::PebbleJar {
                            data,
                            label_field,
                            value_field,
                            tone_field,
                            capacity,
                            ..
                        }) => (
                            data.as_str(),
                            label_field.as_str(),
                            value_field.as_deref(),
                            tone_field.as_deref(),
                            *capacity,
                        ),
                        _ => ("", "label", None, None, None),
                    };
                let loc_title = title.as_deref().map(|t| self.loc(t));
                crate::primitives_v10::render_pebble_jar_html(
                    loc_title.as_deref(),
                    *jar_shape,
                    data_ref,
                    label_field,
                    value_field,
                    tone_field,
                    capacity,
                    self.evaluated,
                    self.locale,
                )
            }
            FlatNodeKind::LivingScene {
                scene_kind,
                vector_frame,
                diorama_state,
                title,
                caption,
                tone,
            } => {
                let preset = self.ir_node(&node.ir_node_id).and_then(|n| match &n.kind {
                    ViewNodeKind::LivingScene { vector_preset, .. } => *vector_preset,
                    _ => None,
                });
                let loc_title = title.as_deref().map(|t| self.loc(t));
                let loc_cap = caption.as_deref().map(|c| self.loc(c));
                crate::primitives_v10::render_living_scene_html(
                    *scene_kind,
                    preset,
                    vector_frame.as_ref(),
                    diorama_state.as_ref(),
                    loc_title.as_deref(),
                    loc_cap.as_deref(),
                    *tone,
                    self.clock,
                )
            }
            FlatNodeKind::CreativeCanvas {
                canvas_kind,
                title,
                base_attachment_id,
                ..
            } => {
                let (data_ref, caption_field, x_field, y_field, angle_field, sticker_field) =
                    match self.ir_node(&node.ir_node_id).map(|n| &n.kind) {
                        Some(ViewNodeKind::CreativeCanvas {
                            data,
                            caption_field,
                            x_field,
                            y_field,
                            angle_field,
                            sticker_field,
                            ..
                        }) => (
                            data.as_deref(),
                            caption_field.as_deref(),
                            x_field.as_deref(),
                            y_field.as_deref(),
                            angle_field.as_deref(),
                            sticker_field.as_deref(),
                        ),
                        _ => (None, None, None, None, None, None),
                    };
                let loc_title = title.as_deref().map(|t| self.loc(t));
                crate::primitives_v10::render_creative_canvas_html(
                    *canvas_kind,
                    loc_title.as_deref(),
                    data_ref,
                    caption_field,
                    x_field,
                    y_field,
                    angle_field,
                    sticker_field,
                    base_attachment_id.is_some(),
                    self.is_template_mode,
                    self.evaluated,
                    self.locale,
                )
            }
            FlatNodeKind::CodeDiff {
                title,
                file_path,
                language,
                lines,
                additions,
                deletions,
                truncated,
                empty_message,
                ..
            } => render_code_diff_html(
                title.as_deref().map(|t| self.loc(t)).as_deref(),
                file_path.as_deref(),
                language,
                lines,
                *additions,
                *deletions,
                *truncated,
                empty_message.as_deref().map(|m| self.loc(m)).as_deref(),
                self.locale,
            ),
            FlatNodeKind::LogStream {
                title,
                entries,
                default_collapsed,
                info_count,
                warn_count,
                error_count,
                success_count,
                truncated,
                empty_message,
                ..
            } => render_log_stream_html(
                title.as_deref().map(|t| self.loc(t)).as_deref(),
                entries,
                *default_collapsed,
                *info_count,
                *warn_count,
                *error_count,
                *success_count,
                *truncated,
                empty_message.as_deref().map(|m| self.loc(m)).as_deref(),
                self.locale,
            ),
            FlatNodeKind::JsonTree {
                title,
                nodes,
                initial_expand_depth,
                root_summary,
                parse_error,
                truncated,
                empty_message,
                ..
            } => render_json_tree_html(
                title.as_deref().map(|t| self.loc(t)).as_deref(),
                nodes,
                *initial_expand_depth,
                root_summary,
                parse_error.as_deref(),
                *truncated,
                empty_message.as_deref().map(|m| self.loc(m)).as_deref(),
                self.locale,
            ),
            FlatNodeKind::ArtifactCanvas {
                title,
                mode,
                items,
                checks,
                empty_message,
                ..
            } => render_artifact_canvas_html(
                title.as_deref().map(|t| self.loc(t)).as_deref(),
                mode,
                items,
                checks,
                empty_message.as_deref().map(|m| self.loc(m)).as_deref(),
                self.locale,
            ),
            FlatNodeKind::NodeGraph {
                title,
                layout,
                direction,
                nodes,
                edges,
                layer_count,
                empty_message,
                ..
            } => render_node_graph_html(
                title.as_deref().map(|t| self.loc(t)).as_deref(),
                layout,
                direction,
                nodes,
                edges,
                *layer_count,
                empty_message.as_deref().map(|m| self.loc(m)).as_deref(),
                self.locale,
            ),
            FlatNodeKind::IntervalTrack {
                title,
                mode,
                total_ms,
                unit_label,
                intervals,
                empty_message,
                ..
            } => render_interval_track_html(
                title.as_deref().map(|t| self.loc(t)).as_deref(),
                mode,
                *total_ms,
                unit_label.as_deref(),
                intervals,
                empty_message.as_deref().map(|m| self.loc(m)).as_deref(),
                self.locale,
            ),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_code_diff_html(
    title: Option<&str>,
    file_path: Option<&str>,
    language: &str,
    lines: &[holm_runtime::ResolvedDiffLine],
    additions: u32,
    deletions: u32,
    truncated: bool,
    empty_message: Option<&str>,
    locale: HtmlLocale,
) -> String {
    let mut out = String::from("<section class=\"holm-card holm-diff\">");
    out.push_str("<div class=\"holm-dev-hd\"><div class=\"holm-dev-title\">");
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        out.push_str("<strong>");
        out.push_str(&escape_html(t));
        out.push_str("</strong>");
    }
    if let Some(fp) = file_path.filter(|s| !s.trim().is_empty()) {
        out.push_str("<code class=\"holm-dev-path\">");
        out.push_str(&escape_html(fp));
        out.push_str("</code>");
    }
    out.push_str("</div><div class=\"holm-dev-meta\">");
    if !language.is_empty() && language != "plain" {
        out.push_str("<span class=\"holm-dev-chip\">");
        out.push_str(&escape_html(language));
        out.push_str("</span>");
    }
    out.push_str(&format!(
        "<span class=\"holm-diff-add\">+{additions}</span><span class=\"holm-diff-del\">-{deletions}</span>"
    ));
    out.push_str("</div></div>");

    if lines.is_empty() {
        let msg = empty_message.unwrap_or(match locale {
            HtmlLocale::En => "No diff lines",
            HtmlLocale::ZhHans => "暂无代码差异",
        });
        out.push_str("<p class=\"holm-empty-msg\">");
        out.push_str(&escape_html(msg));
        out.push_str("</p></section>");
        return out;
    }

    out.push_str("<div class=\"holm-diff-body\" role=\"region\">");
    for line in lines {
        let (cls, prefix) = match line.kind {
            holm_runtime::DiffLineKind::Added => ("is-add", "+"),
            holm_runtime::DiffLineKind::Removed => ("is-del", "-"),
            holm_runtime::DiffLineKind::HunkHeader => ("is-hunk", ""),
            holm_runtime::DiffLineKind::FileHeader => ("is-file", ""),
            holm_runtime::DiffLineKind::Context => ("is-ctx", " "),
        };
        let old_s = line.old_line.map_or_else(String::new, |n| n.to_string());
        let new_s = line.new_line.map_or_else(String::new, |n| n.to_string());
        out.push_str("<div class=\"holm-diff-row ");
        out.push_str(cls);
        out.push_str("\"><span class=\"holm-diff-ln\">");
        out.push_str(&old_s);
        out.push_str("</span><span class=\"holm-diff-ln\">");
        out.push_str(&new_s);
        out.push_str("</span><code class=\"holm-diff-code\">");
        out.push_str(prefix);
        out.push_str(&escape_html(&line.text));
        out.push_str("</code></div>");
    }
    out.push_str("</div>");
    if truncated {
        out.push_str("<div class=\"holm-dev-foot\">");
        out.push_str(match locale {
            HtmlLocale::En => "Truncated for display",
            HtmlLocale::ZhHans => "已按上限截断展示",
        });
        out.push_str("</div>");
    }
    out.push_str("</section>");
    out
}

#[allow(clippy::too_many_arguments)]
fn render_log_stream_html(
    title: Option<&str>,
    entries: &[holm_runtime::ResolvedLogStreamEntry],
    default_collapsed: bool,
    info_count: u32,
    warn_count: u32,
    error_count: u32,
    success_count: u32,
    truncated: bool,
    empty_message: Option<&str>,
    locale: HtmlLocale,
) -> String {
    let mut out = String::from("<section class=\"holm-card holm-log\">");
    out.push_str("<div class=\"holm-dev-hd\"><div class=\"holm-dev-title\"><strong>");
    out.push_str(&escape_html(title.unwrap_or(match locale {
        HtmlLocale::En => "Log Stream",
        HtmlLocale::ZhHans => "日志流",
    })));
    out.push_str("</strong></div><div class=\"holm-dev-meta\">");
    out.push_str(&format!(
        "<span class=\"holm-dev-chip\">INFO {info_count}</span><span class=\"holm-dev-chip is-ok\">OK {success_count}</span><span class=\"holm-dev-chip is-warn\">WARN {warn_count}</span><span class=\"holm-dev-chip is-err\">ERR {error_count}</span>"
    ));
    out.push_str("</div></div>");

    if entries.is_empty() {
        let msg = empty_message.unwrap_or(match locale {
            HtmlLocale::En => "No log entries",
            HtmlLocale::ZhHans => "暂无日志记录",
        });
        out.push_str("<p class=\"holm-empty-msg\">");
        out.push_str(&escape_html(msg));
        out.push_str("</p></section>");
        return out;
    }

    let open_attr = if default_collapsed { "" } else { " open" };
    let mut current_group: Option<&str> = None;
    let mut in_group = false;

    out.push_str("<div class=\"holm-log-body\">");
    for entry in entries {
        let grp = entry.group.as_deref();
        if grp != current_group {
            if in_group {
                out.push_str("</div></details>");
                in_group = false;
            }
            if let Some(g) = grp {
                out.push_str("<details class=\"holm-log-grp\"");
                out.push_str(open_attr);
                out.push_str("><summary>");
                out.push_str(&escape_html(g));
                out.push_str("</summary><div class=\"holm-log-grp-rows\">");
                in_group = true;
            }
            current_group = grp;
        }
        let (lvl_cls, lvl_txt) = match entry.level {
            holm_runtime::LogLevel::Debug => ("is-dbg", "DBG"),
            holm_runtime::LogLevel::Info => ("is-info", "INF"),
            holm_runtime::LogLevel::Warn => ("is-warn", "WRN"),
            holm_runtime::LogLevel::Error => ("is-err", "ERR"),
            holm_runtime::LogLevel::Success => ("is-ok", "OK"),
        };
        out.push_str("<div class=\"holm-log-row ");
        out.push_str(lvl_cls);
        out.push_str("\">");
        if let Some(ts) = entry.timestamp.as_deref() {
            out.push_str("<span class=\"holm-log-ts\">");
            out.push_str(&escape_html(ts));
            out.push_str("</span>");
        }
        out.push_str("<span class=\"holm-log-lvl ");
        out.push_str(lvl_cls);
        out.push_str("\">");
        out.push_str(lvl_txt);
        out.push_str("</span><span class=\"holm-log-msg\">");
        out.push_str(&escape_html(&entry.message));
        out.push_str("</span>");
        if let Some(det) = entry.detail.as_deref().filter(|s| !s.trim().is_empty()) {
            out.push_str("<details class=\"holm-log-det\"><summary>…</summary><pre>");
            out.push_str(&escape_html(det));
            out.push_str("</pre></details>");
        }
        out.push_str("</div>");
    }
    if in_group {
        out.push_str("</div></details>");
    }
    out.push_str("</div>");
    if truncated {
        out.push_str("<div class=\"holm-dev-foot\">");
        out.push_str(match locale {
            HtmlLocale::En => "Truncated for display",
            HtmlLocale::ZhHans => "已按上限截断展示",
        });
        out.push_str("</div>");
    }
    out.push_str("</section>");
    out
}

#[allow(clippy::too_many_arguments)]
fn render_json_tree_html(
    title: Option<&str>,
    nodes: &[holm_runtime::ResolvedJsonTreeNode],
    initial_expand_depth: u32,
    root_summary: &str,
    parse_error: Option<&str>,
    truncated: bool,
    empty_message: Option<&str>,
    locale: HtmlLocale,
) -> String {
    let mut out = String::from("<section class=\"holm-card holm-json\">");
    out.push_str("<div class=\"holm-dev-hd\"><div class=\"holm-dev-title\"><strong>");
    out.push_str(&escape_html(title.unwrap_or(match locale {
        HtmlLocale::En => "JSON Tree",
        HtmlLocale::ZhHans => "结构化树",
    })));
    out.push_str("</strong></div>");
    if !root_summary.is_empty() {
        out.push_str("<div class=\"holm-dev-meta\"><span class=\"holm-dev-chip\">");
        out.push_str(&escape_html(root_summary));
        out.push_str("</span></div>");
    }
    out.push_str("</div>");

    if let Some(err) = parse_error {
        out.push_str("<div class=\"holm-json-err\">");
        out.push_str(&escape_html(err));
        out.push_str("</div></section>");
        return out;
    }
    if nodes.is_empty() {
        let msg = empty_message.unwrap_or(match locale {
            HtmlLocale::En => "Empty JSON payload",
            HtmlLocale::ZhHans => "暂无结构化数据",
        });
        out.push_str("<p class=\"holm-empty-msg\">");
        out.push_str(&escape_html(msg));
        out.push_str("</p></section>");
        return out;
    }

    let mut children_map: std::collections::BTreeMap<
        Option<u32>,
        Vec<&holm_runtime::ResolvedJsonTreeNode>,
    > = std::collections::BTreeMap::new();
    for n in nodes {
        children_map.entry(n.parent_id).or_default().push(n);
    }

    fn emit_json_node(
        node: &holm_runtime::ResolvedJsonTreeNode,
        children_map: &std::collections::BTreeMap<
            Option<u32>,
            Vec<&holm_runtime::ResolvedJsonTreeNode>,
        >,
        expand_depth: u32,
        out: &mut String,
    ) {
        let kids = children_map.get(&Some(node.id));
        let key_html = node.key.as_deref().map_or_else(String::new, |k| {
            format!("<span class=\"holm-json-k\">{}</span>: ", escape_html(k))
        });
        let val_cls = match node.value_kind {
            holm_runtime::JsonValueKind::String => "is-str",
            holm_runtime::JsonValueKind::Number => "is-num",
            holm_runtime::JsonValueKind::Bool => "is-bool",
            holm_runtime::JsonValueKind::Null => "is-null",
            holm_runtime::JsonValueKind::Object | holm_runtime::JsonValueKind::Array => "is-ctr",
        };
        if let Some(children) = kids.filter(|c| !c.is_empty()) {
            let open_attr = if node.depth < expand_depth {
                " open"
            } else {
                ""
            };
            out.push_str("<details class=\"holm-json-branch\"");
            out.push_str(open_attr);
            out.push_str("><summary>");
            out.push_str(&key_html);
            out.push_str("<span class=\"holm-json-v ");
            out.push_str(val_cls);
            out.push_str("\">");
            out.push_str(&escape_html(&node.value_text));
            out.push_str("</span></summary><div class=\"holm-json-kids\">");
            for child in children {
                emit_json_node(child, children_map, expand_depth, out);
            }
            out.push_str("</div></details>");
        } else {
            out.push_str("<div class=\"holm-json-leaf\">");
            out.push_str(&key_html);
            out.push_str("<span class=\"holm-json-v ");
            out.push_str(val_cls);
            out.push_str("\">");
            out.push_str(&escape_html(&node.value_text));
            out.push_str("</span></div>");
        }
    }

    out.push_str("<div class=\"holm-json-body\">");
    if let Some(roots) = children_map.get(&None) {
        for r in roots {
            emit_json_node(r, &children_map, initial_expand_depth, &mut out);
        }
    }
    out.push_str("</div>");
    if truncated {
        out.push_str("<div class=\"holm-dev-foot\">");
        out.push_str(match locale {
            HtmlLocale::En => "Truncated for display",
            HtmlLocale::ZhHans => "已按上限截断展示",
        });
        out.push_str("</div>");
    }
    out.push_str("</section>");
    out
}

fn compact_static_css() -> &'static str {
    static COMPACT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    COMPACT.get_or_init(|| {
        let bytes = STATIC_CSS.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0usize;
        let mut paren_depth = 0usize;
        let mut pending_ws = false;
        while i < bytes.len() {
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                continue;
            }
            let b = bytes[i];
            if b.is_ascii_whitespace() {
                pending_ws = !out.is_empty();
                i += 1;
                continue;
            }
            if pending_ws {
                let prev = *out.last().unwrap_or(&0);
                let drop_ws = paren_depth == 0
                    && (matches!(prev, b'{' | b'}' | b';' | b':' | b',')
                        || matches!(b, b'{' | b'}' | b';' | b','));
                if !drop_ws {
                    out.push(b' ');
                }
                pending_ws = false;
            }
            if b == b'(' {
                paren_depth += 1;
            } else if b == b')' {
                paren_depth = paren_depth.saturating_sub(1);
            }
            out.push(b);
            i += 1;
        }
        String::from_utf8(out).unwrap_or_else(|_| STATIC_CSS.to_string())
    })
}

fn strip_local_artifact_paths(ir: &mut IslandIr) {
    fn clean_node(node: &mut holm_ir::ViewNode) {
        use holm_ir::ViewNodeKind;
        match &mut node.kind {
            ViewNodeKind::ArtifactCanvas { items, .. } => {
                for item in items.iter_mut() {
                    item.local_image_path = None;
                    item.before_local_image_path = None;
                }
            }
            ViewNodeKind::Page {
                toolbar, children, ..
            } => {
                for child in toolbar.iter_mut().chain(children.iter_mut()) {
                    clean_node(child);
                }
            }
            ViewNodeKind::Section { children, .. }
            | ViewNodeKind::VStack { children, .. }
            | ViewNodeKind::HStack { children, .. }
            | ViewNodeKind::MetricGrid { children, .. }
            | ViewNodeKind::Form { children, .. }
            | ViewNodeKind::LayoutFrame { children, .. } => {
                for child in children.iter_mut() {
                    clean_node(child);
                }
            }
            ViewNodeKind::ActionChips {
                children,
                custom_form,
                ..
            } => {
                for child in children.iter_mut() {
                    clean_node(child);
                }
                if let Some(form) = custom_form.as_mut() {
                    clean_node(form);
                }
            }
            ViewNodeKind::List {
                item_template,
                empty_state,
                ..
            } => {
                clean_node(item_template);
                clean_node(empty_state);
            }
            ViewNodeKind::Timeline { empty_state, .. }
            | ViewNodeKind::CoverShelf { empty_state, .. }
            | ViewNodeKind::MediaGallery { empty_state, .. } => {
                if let Some(empty) = empty_state.as_mut() {
                    clean_node(empty);
                }
            }
            ViewNodeKind::MetricCard { .. }
            | ViewNodeKind::Chart { .. }
            | ViewNodeKind::RecordRow { .. }
            | ViewNodeKind::EmptyState { .. }
            | ViewNodeKind::Text { .. }
            | ViewNodeKind::ChipItem { .. }
            | ViewNodeKind::Button { .. }
            | ViewNodeKind::IconButton { .. }
            | ViewNodeKind::SearchBar { .. }
            | ViewNodeKind::ProgressBar { .. }
            | ViewNodeKind::SegmentedControl { .. }
            | ViewNodeKind::FieldInput { .. }
            | ViewNodeKind::HeatmapGrid { .. }
            | ViewNodeKind::LiveTimer { .. }
            | ViewNodeKind::KanbanBoard { .. }
            | ViewNodeKind::QuadrantBoard { .. }
            | ViewNodeKind::StampGrid { .. }
            | ViewNodeKind::RandomPicker { .. }
            | ViewNodeKind::ImagePinboard { .. }
            | ViewNodeKind::Filmstrip { .. }
            | ViewNodeKind::CompareSlider { .. }
            | ViewNodeKind::TactileDial { .. }
            | ViewNodeKind::VisualPlot { .. }
            | ViewNodeKind::PebbleJar { .. }
            | ViewNodeKind::LivingScene { .. }
            | ViewNodeKind::CreativeCanvas { .. }
            | ViewNodeKind::CodeDiff { .. }
            | ViewNodeKind::LogStream { .. }
            | ViewNodeKind::JsonTree { .. }
            | ViewNodeKind::NodeGraph { .. }
            | ViewNodeKind::IntervalTrack { .. } => {}
        }
    }
    for root in ir.views.values_mut() {
        clean_node(root);
    }
}

fn render_artifact_canvas_html(
    title: Option<&str>,
    mode: &str,
    items: &[holm_runtime::ResolvedArtifactCanvasItem],
    checks: &[holm_runtime::ResolvedArtifactCheckItem],
    empty_message: Option<&str>,
    locale: HtmlLocale,
) -> String {
    let mut out = String::from("<section class=\"holm-ac-wrap\">");
    out.push_str("<div class=\"holm-cmd-hdr\"><span class=\"holm-cmd-title\">");
    out.push_str(&escape_html(title.unwrap_or(match locale {
        HtmlLocale::En => "Visual Verification",
        HtmlLocale::ZhHans => "视觉核验画布",
    })));
    out.push_str("</span><span class=\"holm-cmd-badge\">");
    out.push_str(&escape_html(mode));
    out.push_str("</span></div>");

    if items.is_empty() {
        out.push_str("<div class=\"holm-dev-foot\">");
        out.push_str(&escape_html(empty_message.unwrap_or(match locale {
            HtmlLocale::En => "No visual artifacts",
            HtmlLocale::ZhHans => "暂无视觉产物",
        })));
        out.push_str("</div></section>");
        return out;
    }

    // Privacy invariant: NEVER emit local_image_path, file://, or /Users/ in HTML.
    out.push_str("<div class=\"holm-ac-grid\">");
    for item in items {
        out.push_str("<div class=\"holm-ac-card\"><div class=\"holm-ac-card-ph\">");
        out.push_str(match locale {
            HtmlLocale::En => "Local capture stored in Holm",
            HtmlLocale::ZhHans => "本地截图仅在 Holm 应用内预览",
        });
        out.push_str("</div><div class=\"holm-ac-card-lbl\">");
        out.push_str(&escape_html(&item.label));
        out.push_str("</div>");
        if let Some(cap) = item.caption.as_deref() {
            out.push_str("<div class=\"holm-ac-card-cap\">");
            out.push_str(&escape_html(cap));
            out.push_str("</div>");
        }
        out.push_str("</div>");
    }
    out.push_str("</div>");

    if !checks.is_empty() {
        out.push_str("<div class=\"holm-ac-checks\">");
        for chk in checks {
            let cls = match chk.status.as_str() {
                "pass" => "is-pass",
                "warn" => "is-warn",
                "fail" => "is-fail",
                _ => "",
            };
            out.push_str("<span class=\"holm-ac-pill ");
            out.push_str(cls);
            out.push_str("\">");
            out.push_str(&escape_html(&chk.label));
            out.push_str("</span>");
        }
        out.push_str("</div>");
    }

    out.push_str("</section>");
    out
}

#[allow(clippy::too_many_arguments)]
fn render_node_graph_html(
    title: Option<&str>,
    layout: &str,
    direction: &str,
    nodes: &[holm_runtime::ResolvedNodeGraphNode],
    edges: &[holm_runtime::ResolvedNodeGraphEdge],
    layer_count: u32,
    empty_message: Option<&str>,
    locale: HtmlLocale,
) -> String {
    let mut out = String::from("<section class=\"holm-ng-wrap\">");
    out.push_str("<div class=\"holm-cmd-hdr\"><span class=\"holm-cmd-title\">");
    out.push_str(&escape_html(title.unwrap_or(match locale {
        HtmlLocale::En => "Topology",
        HtmlLocale::ZhHans => "结构拓扑图",
    })));
    out.push_str("</span><span class=\"holm-cmd-badge\">");
    out.push_str(&escape_html(layout));
    out.push_str(" · ");
    out.push_str(&escape_html(direction));
    out.push_str("</span></div>");

    if nodes.is_empty() {
        out.push_str("<div class=\"holm-dev-foot\">");
        out.push_str(&escape_html(empty_message.unwrap_or(match locale {
            HtmlLocale::En => "No nodes",
            HtmlLocale::ZhHans => "暂无节点",
        })));
        out.push_str("</div></section>");
        return out;
    }

    let is_tb = direction == "tb";
    let mut max_in_layer: u32 = 1;
    for n in nodes {
        max_in_layer = max_in_layer.max(n.order_in_layer.saturating_add(1));
    }
    let node_w: f64 = 136.0;
    let node_h: f64 = 48.0;
    let gap_x: f64 = if is_tb { 24.0 } else { 44.0 };
    let gap_y: f64 = if is_tb { 40.0 } else { 18.0 };
    let pad: f64 = 16.0;
    let cols = if is_tb {
        max_in_layer
    } else {
        layer_count.max(1)
    };
    let rows = if is_tb {
        layer_count.max(1)
    } else {
        max_in_layer
    };
    let svg_w = pad * 2.0 + (cols as f64) * node_w + ((cols.saturating_sub(1)) as f64) * gap_x;
    let svg_h = pad * 2.0 + (rows as f64) * node_h + ((rows.saturating_sub(1)) as f64) * gap_y;

    let mut pos: std::collections::BTreeMap<&str, (f64, f64)> = std::collections::BTreeMap::new();
    for n in nodes {
        let (c, r) = if is_tb {
            (n.order_in_layer, n.layer)
        } else {
            (n.layer, n.order_in_layer)
        };
        let x = pad + (c as f64) * (node_w + gap_x);
        let y = pad + (r as f64) * (node_h + gap_y);
        pos.insert(n.id.as_str(), (x, y));
    }

    out.push_str(&format!(
        "<svg class=\"holm-ng-svg\" viewBox=\"0 0 {svg_w:.0} {svg_h:.0}\" role=\"img\" aria-label=\"{}\">",
        escape_html(title.unwrap_or("Node graph"))
    ));
    for e in edges {
        if let (Some(&(x1, y1)), Some(&(x2, y2))) =
            (pos.get(e.from.as_str()), pos.get(e.to.as_str()))
        {
            let (sx, sy, tx, ty) = if is_tb {
                (x1 + node_w / 2.0, y1 + node_h, x2 + node_w / 2.0, y2)
            } else {
                (x1 + node_w, y1 + node_h / 2.0, x2, y2 + node_h / 2.0)
            };
            let mx = (sx + tx) / 2.0;
            let my = (sy + ty) / 2.0;
            let cls = if e.style == "dashed" {
                "holm-ng-edge is-dashed"
            } else {
                "holm-ng-edge"
            };
            if is_tb {
                out.push_str(&format!(
                    "<path class=\"{cls}\" d=\"M{sx:.1},{sy:.1} C{sx:.1},{my:.1} {tx:.1},{my:.1} {tx:.1},{ty:.1}\"/>"
                ));
            } else {
                out.push_str(&format!(
                    "<path class=\"{cls}\" d=\"M{sx:.1},{sy:.1} C{mx:.1},{sy:.1} {mx:.1},{ty:.1} {tx:.1},{ty:.1}\"/>"
                ));
            }
        }
    }
    for n in nodes {
        if let Some(&(x, y)) = pos.get(n.id.as_str()) {
            let st_cls = match n.status.as_str() {
                "warn" => "is-warn",
                "error" => "is-error",
                "idle" => "is-idle",
                _ => "",
            };
            out.push_str(&format!(
                "<rect class=\"holm-ng-node {st_cls}\" x=\"{x:.1}\" y=\"{y:.1}\" width=\"{node_w:.0}\" height=\"{node_h:.0}\" rx=\"8\"/>"
            ));
            out.push_str(&format!(
                "<text class=\"holm-ng-lbl\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                x + 10.0,
                y + 20.0,
                escape_html(&n.label)
            ));
            if let Some(sub) = n.subtitle.as_deref() {
                out.push_str(&format!(
                    "<text class=\"holm-ng-sub\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                    x + 10.0,
                    y + 36.0,
                    escape_html(sub)
                ));
            }
        }
    }
    out.push_str("</svg><ul class=\"holm-ng-list\">");
    for n in nodes {
        out.push_str("<li class=\"holm-ng-li\"><strong>");
        out.push_str(&escape_html(&n.label));
        out.push_str("</strong>");
        if let Some(sub) = n.subtitle.as_deref() {
            out.push_str(" · ");
            out.push_str(&escape_html(sub));
        }
        out.push_str("</li>");
    }
    out.push_str("</ul></section>");
    out
}

fn render_interval_track_html(
    title: Option<&str>,
    mode: &str,
    total_ms: u64,
    unit_label: Option<&str>,
    intervals: &[holm_runtime::ResolvedIntervalEntry],
    empty_message: Option<&str>,
    locale: HtmlLocale,
) -> String {
    let mut out = String::from("<section class=\"holm-it-wrap\">");
    let unit = unit_label.unwrap_or("ms");
    out.push_str("<div class=\"holm-cmd-hdr\"><span class=\"holm-cmd-title\">");
    out.push_str(&escape_html(title.unwrap_or(match locale {
        HtmlLocale::En => "Timeline",
        HtmlLocale::ZhHans => "时间泳道轨",
    })));
    out.push_str("</span><span class=\"holm-cmd-badge\">");
    out.push_str(&escape_html(&format!("{mode} · {total_ms}{unit}")));
    out.push_str("</span></div>");

    if intervals.is_empty() {
        out.push_str("<div class=\"holm-dev-foot\">");
        out.push_str(&escape_html(empty_message.unwrap_or(match locale {
            HtmlLocale::En => "No intervals",
            HtmlLocale::ZhHans => "暂无时间跨度",
        })));
        out.push_str("</div></section>");
        return out;
    }

    let denom = total_ms.max(1) as f64;
    for item in intervals {
        let raw_left = (item.start_ms as f64) / denom * 100.0;
        let left_pct = if raw_left.is_finite() {
            raw_left.clamp(0.0, 98.8)
        } else {
            0.0
        };
        let max_w = (100.0 - left_pct).max(0.0);
        let min_w = 1.2_f64.min(max_w);
        let raw_w = (item.duration_ms as f64) / denom * 100.0;
        let width_pct = if raw_w.is_finite() {
            raw_w.clamp(min_w, max_w)
        } else {
            min_w
        };
        let depth_cls = match item.depth {
            0 => "",
            1 => " d1",
            2 => " d2",
            3 => " d3",
            _ => " d4",
        };
        let bar_cls = match item.status.as_str() {
            "warn" => "is-warn",
            "error" => "is-error",
            "running" => "is-running",
            _ => "",
        };
        let dur_text = item
            .metric_badge
            .clone()
            .unwrap_or_else(|| format!("{}{unit}", item.duration_ms));
        out.push_str("<div class=\"holm-it-row\"><div class=\"holm-it-lbl");
        out.push_str(depth_cls);
        out.push_str("\">");
        out.push_str(&escape_html(&item.label));
        out.push_str(&format!(
            "</div><svg class=\"holm-it-track\" viewBox=\"0 0 100 10\" preserveAspectRatio=\"none\" role=\"img\" aria-label=\"{}\"><rect class=\"holm-it-bar {bar_cls}\" x=\"{left_pct:.2}\" y=\"1\" width=\"{width_pct:.2}\" height=\"8\" rx=\"1.5\"/></svg><span class=\"holm-it-dur\">{}</span>",
            escape_html(&item.label),
            escape_html(&dur_text)
        ));
        if let Some(detail) = item.detail.as_deref() {
            out.push_str("<details class=\"holm-it-det\"><summary>");
            out.push_str(match locale {
                HtmlLocale::En => "Detail",
                HtmlLocale::ZhHans => "详情",
            });
            out.push_str("</summary><div>");
            out.push_str(&escape_html(detail));
            out.push_str("</div></details>");
        }
        out.push_str("</div>");
    }
    out.push_str("</section>");
    out
}

fn alignment_class(alignment: Option<StackAlignment>) -> &'static str {
    match alignment {
        Some(StackAlignment::Leading) => "align-leading",
        Some(StackAlignment::Center) => "align-center",
        Some(StackAlignment::Trailing) => "align-trailing",
        Some(StackAlignment::Top) => "align-top",
        Some(StackAlignment::Bottom) => "align-bottom",
        None => "",
    }
}

fn field_type_str(ft: FieldType) -> &'static str {
    match ft {
        FieldType::Text => "text",
        FieldType::Number => "number",
        FieldType::Timestamp => "timestamp",
        FieldType::Enum => "enum",
        FieldType::Bool => "bool",
    }
}

#[allow(clippy::too_many_arguments)]
fn render_arena_root(
    arena: &ResolvedArena,
    ir: &IslandIr,
    locale: HtmlLocale,
    strings: &RenderStrings,
    theme_style: ThemeStyle,
    is_template_mode: bool,
    inlined_uris: Option<&BTreeMap<String, String>>,
    budget_notice: Option<&str>,
    chart_counter: &Cell<u32>,
    evaluated: &EvaluatedQueries,
    ir_nodes: &BTreeMap<String, &ViewNode>,
    clock: EvalClock,
) -> String {
    let ctx = NodeCtx {
        arena,
        ir,
        locale,
        strings,
        theme_style,
        is_template_mode,
        inlined_uris,
        budget_notice,
        chart_counter,
        evaluated,
        ir_nodes,
        clock,
    };
    ctx.render_node(arena.root_index, false)
}

#[allow(clippy::too_many_arguments)]
fn render_secondary_view(
    arena: &ResolvedArena,
    view_id: &str,
    ir: &IslandIr,
    locale: HtmlLocale,
    strings: &RenderStrings,
    theme_style: ThemeStyle,
    is_template_mode: bool,
    inlined_uris: Option<&BTreeMap<String, String>>,
    budget_notice: Option<&str>,
    chart_counter: &Cell<u32>,
    evaluated: &EvaluatedQueries,
    ir_nodes: &BTreeMap<String, &ViewNode>,
    clock: EvalClock,
) -> String {
    let ctx = NodeCtx {
        arena,
        ir,
        locale,
        strings,
        theme_style,
        is_template_mode,
        inlined_uris,
        budget_notice,
        chart_counter,
        evaluated,
        ir_nodes,
        clock,
    };
    let title = arena
        .root()
        .and_then(|n| match &n.kind {
            FlatNodeKind::Page { title, .. } => Some(ctx.loc(title)),
            _ => None,
        })
        .unwrap_or_else(|| view_id.to_string());
    let mut out = format!(
        "<div class=\"holm-secondary-view\"><h3 class=\"holm-section-title\">{} <span class=\"holm-badge mono\">{}</span></h3>",
        escape_html(&title),
        escape_html(view_id)
    );
    if let Some(root) = arena.root() {
        for &ci in &root.children_indices {
            out.push_str(&ctx.render_node(ci, false));
        }
    }
    out.push_str("</div>");
    out
}

fn render_schema_details(ir: &IslandIr, locale: HtmlLocale, strings: &RenderStrings) -> String {
    if ir.schema.entities.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "<details class=\"holm-details\"><summary>{}</summary><div class=\"holm-details-body\">",
        escape_html(strings.schema_section)
    );
    for (entity_id, spec) in &ir.schema.entities {
        let heading = spec
            .label
            .as_deref()
            .map(|l| localize_seed_text(&ir.meta.island_id, locale, l))
            .unwrap_or_else(|| entity_id.clone());
        out.push_str(&format!(
            "<div class=\"holm-form-meta\"><strong>{}</strong><span class=\"holm-badge mono\">{}</span></div>",
            escape_html(&heading),
            escape_html(entity_id)
        ));
        out.push_str(&format!(
            "<table class=\"holm-schema-table\"><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>",
            escape_html(strings.col_field),
            escape_html(strings.col_type),
            escape_html(strings.col_required),
            escape_html(strings.col_constraints)
        ));
        for (field_name, field_spec) in &spec.fields {
            let mut constraints = Vec::new();
            if let (Some(lo), Some(hi)) = (field_spec.min, field_spec.max) {
                constraints.push(format!("{lo}..{hi}"));
            } else if let Some(lo) = field_spec.min {
                constraints.push(format!(">= {lo}"));
            } else if let Some(hi) = field_spec.max {
                constraints.push(format!("<= {hi}"));
            }
            if let Some(vals) = &field_spec.enum_values {
                let localized: Vec<String> = vals
                    .iter()
                    .map(|v| localize_seed_text(&ir.meta.island_id, locale, v))
                    .collect();
                constraints.push(localized.join(" / "));
            }
            out.push_str(&format!(
                "<tr><td class=\"mono\">{}</td><td class=\"mono\">{}</td><td>{}</td><td>{}</td></tr>",
                escape_html(field_name),
                escape_html(field_type_str(field_spec.field_type)),
                escape_html(if field_spec.required { strings.yes } else { strings.no }),
                escape_html(&constraints.join(" · "))
            ));
        }
        out.push_str("</tbody></table>");
    }
    out.push_str("</div></details>");
    out
}

/// Detects filter-style `action_chips` whose action executes a `set_state` step, returning
/// `(state_key, raw_value)` so the inline JS can bind active toggling and live row filtering.
fn extract_filter_chip_binding(
    ir: &IslandIr,
    action_id: &str,
    params: &BTreeMap<String, HolmValue>,
) -> Option<(String, String)> {
    let action_def = ir.actions.get(action_id)?;
    for step in &action_def.steps {
        if let holm_ir::ActionStep::SetState { key, value } = step {
            let trimmed = value
                .trim()
                .strip_prefix("{{")
                .and_then(|s| s.strip_suffix("}}"))
                .map(str::trim)
                .unwrap_or_else(|| value.trim());
            let resolved_raw = if let Some(param_key) = trimmed
                .strip_prefix("params.")
                .or_else(|| trimmed.strip_prefix("args."))
            {
                match params.get(param_key) {
                    Some(HolmValue::Text(s)) => s.clone(),
                    Some(HolmValue::Int(n)) => n.to_string(),
                    Some(HolmValue::Float(n)) => n.to_string(),
                    Some(HolmValue::Bool(b)) => b.to_string(),
                    _ => String::new(),
                }
            } else {
                trimmed.to_string()
            };
            let resolved = resolved_raw
                .trim()
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
                .or_else(|| {
                    resolved_raw
                        .trim()
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                })
                .unwrap_or_else(|| resolved_raw.trim())
                .to_string();
            if !key.is_empty() && !resolved.is_empty() {
                return Some((key.clone(), resolved));
            }
        }
    }
    None
}
