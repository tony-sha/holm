//! Pure-Rust offline HTML/SVG renderers and class helpers for Holm IR v1.0 (v0.6.0).
//!
//! Security & offline invariants:
//! - Zero external URLs, zero `url(`, zero `<script>`, zero inline `style="..."` injections.
//! - Cross-Filter emits strictly escaped `data-holm-cf-*` attributes (matched via `getAttribute`).
//! - Every dynamic text/attribute passes through [`escape_html`]; every coordinate through [`sanitize_finite`].
//! - `LivingDiorama` SVG is strictly `< 6 KiB`; `PebbleJar` caps rendered pebbles at `MAX_PEBBLES = 60`.
//! - Curated vector sticker library matches [`holm_ir::STICKER_WHITELIST`] 1:1 with pure SVG paths.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use holm_expr::{eval_row_str, EvalClock, ExprValue, RowEvalContext};
use holm_ir::{
    CreativeCanvasKind, CrossFilterSpec, FrameTabSpec, HolmValue, JarShape, LayoutFrameKind,
    LiveVectorPreset, LivingSceneKind, MetricCardVariant, MicroAtomNode, MicroMeterKind,
    MicroThumbAspect, NodeEmphasis, NodeMotion, NodePattern, NodeShape, NodeSpan, NodeStyle,
    NodeSurface, PageArchetype, PlotAnnotation, PlotMark, PlotReferenceLine, RecordRowVariant,
    SectionVariant, SparkMark, TextStyle, ThemeChartGeometry, ThemeDividerStyle,
    ThemeElevationModel, ThemeProgressStyle, ThemeSpec, Tone, ViewLensMode, ViewLensSpec,
    MAX_PEBBLES, STICKER_WHITELIST,
};
use holm_runtime::primitives_v10::{
    compute_plot_annotations, resolve_day_phase, resolve_live_vector_frame, resolve_tone_str,
    settle_pebble_jar_static, PebbleSeedItem, ResolvedDioramaState, ResolvedLiveVectorFrame,
};
use holm_runtime::EvaluatedQueries;

use crate::package::HtmlLocale;
use crate::security::{escape_html, sanitize_finite, tone_class};

/// Pure SVG path definitions matching [`holm_ir::STICKER_WHITELIST`] (24 zero-bitmap vector assets).
pub const STICKER_SVG_PATHS: &[(&str, &str)] = &[
    ("sticker_washi_mint", "<rect x=\"2\" y=\"7\" width=\"20\" height=\"10\" rx=\"1.5\" fill=\"currentColor\" opacity=\"0.35\"/><path d=\"M4 7l-1 10M20 7l1 10\" stroke=\"currentColor\" stroke-width=\"1.2\" stroke-dasharray=\"2 2\"/>"),
    ("sticker_washi_kraft", "<rect x=\"2\" y=\"7\" width=\"20\" height=\"10\" rx=\"1\" fill=\"currentColor\" opacity=\"0.42\"/><path d=\"M5 10h14M5 14h10\" stroke=\"currentColor\" stroke-width=\"1\" opacity=\"0.6\"/>"),
    ("sticker_seal_wax", "<circle cx=\"12\" cy=\"12\" r=\"9\" fill=\"currentColor\" opacity=\"0.85\"/><circle cx=\"12\" cy=\"12\" r=\"6\" fill=\"none\" stroke=\"#ffffff\" stroke-width=\"1.2\" opacity=\"0.8\"/>"),
    ("sticker_star_spark", "<path d=\"M12 2l2.4 7.2L22 12l-7.6 2.8L12 22l-2.4-7.2L2 12l7.6-2.8z\" fill=\"currentColor\"/>"),
    ("sticker_coffee_bean", "<ellipse cx=\"12\" cy=\"12\" rx=\"6.5\" ry=\"9\" transform=\"rotate(-25 12 12)\" fill=\"currentColor\"/><path d=\"M9 5c4 4 2 10 6 14\" fill=\"none\" stroke=\"#ffffff\" stroke-width=\"1.4\" stroke-linecap=\"round\"/>"),
    ("sticker_leaf_pressed", "<path d=\"M12 3C6 7 5 14 12 21c7-7 6-14 0-18z\" fill=\"currentColor\" opacity=\"0.82\"/><path d=\"M12 5v15M12 11l3-2M12 14l-3-2\" stroke=\"#ffffff\" stroke-width=\"1.1\" stroke-linecap=\"round\"/>"),
    ("sticker_paperclip", "<path d=\"M15 7l-6.5 6.5a2 2 0 0 0 2.8 2.8L18 9.6a4 4 0 0 0-5.6-5.6L5.7 10.7a6 6 0 0 0 8.5 8.5l5.3-5.3\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\"/>"),
    ("sticker_pushpin_red", "<circle cx=\"12\" cy=\"8\" r=\"4.5\" fill=\"currentColor\"/><path d=\"M12 12.5V21\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\"/>"),
    ("sticker_tape_grid", "<rect x=\"2\" y=\"7\" width=\"20\" height=\"10\" rx=\"1\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.4\"/><path d=\"M7 7v10M12 7v10M17 7v10M2 12h20\" stroke=\"currentColor\" stroke-width=\"0.9\" opacity=\"0.65\"/>"),
    ("sticker_stamp_ok", "<rect x=\"3\" y=\"6\" width=\"18\" height=\"12\" rx=\"2\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\"/><path d=\"M7.5 12.5l3 3 6-6\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"),
    ("sticker_moon_crescent", "<path d=\"M15.5 4.5A8 8 0 1 0 19.5 15 6.5 6.5 0 0 1 15.5 4.5z\" fill=\"currentColor\"/>"),
    ("sticker_sun_sketch", "<circle cx=\"12\" cy=\"12\" r=\"4.5\" fill=\"currentColor\"/><path d=\"M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M19.1 4.9L17 7M7 17l-2.1 2.1\" stroke=\"currentColor\" stroke-width=\"1.6\" stroke-linecap=\"round\"/>"),
    ("sticker_heart_doodle", "<path d=\"M12 20s-7.5-4.7-7.5-10.2A4.3 4.3 0 0 1 12 6.8a4.3 4.3 0 0 1 7.5 3c0 5.5-7.5 10.2-7.5 10.2z\" fill=\"currentColor\"/>"),
    ("sticker_bolt_ink", "<path d=\"M13 2L4.5 13H11l-1 9L19.5 11H13z\" fill=\"currentColor\"/>"),
    ("sticker_book_mini", "<path d=\"M4 5a2 2 0 0 1 2-2h6v17H6a2 2 0 0 0-2 2zm16 0a2 2 0 0 0-2-2h-6v17h6a2 2 0 0 1 2 2z\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.6\" stroke-linejoin=\"round\"/>"),
    ("sticker_note_corner", "<path d=\"M5 4h14v11l-5 5H5z\" fill=\"currentColor\" opacity=\"0.2\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linejoin=\"round\"/><path d=\"M14 20v-5h5\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\"/>"),
    ("sticker_arrow_curl", "<path d=\"M4 16c4-9 11-9 15-3m0 0l-4-1m4 1l-1-4\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"),
    ("sticker_award_ribbon", "<circle cx=\"12\" cy=\"9\" r=\"5.5\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.7\"/><path d=\"M9 13.8L7.5 21l4.5-2.2L16.5 21 15 13.8\" fill=\"currentColor\" opacity=\"0.8\"/>"),
    ("sticker_drop_dew", "<path d=\"M12 3s6.5 7.2 6.5 12a6.5 6.5 0 0 1-13 0C5.5 10.2 12 3 12 3z\" fill=\"currentColor\"/>"),
    ("sticker_flower_daisy", "<circle cx=\"12\" cy=\"6.5\" r=\"3\" fill=\"currentColor\" opacity=\"0.7\"/><circle cx=\"17.5\" cy=\"12\" r=\"3\" fill=\"currentColor\" opacity=\"0.7\"/><circle cx=\"12\" cy=\"17.5\" r=\"3\" fill=\"currentColor\" opacity=\"0.7\"/><circle cx=\"6.5\" cy=\"12\" r=\"3\" fill=\"currentColor\" opacity=\"0.7\"/><circle cx=\"12\" cy=\"12\" r=\"2.6\" fill=\"#ffffff\"/>"),
    ("sticker_mountain_peak", "<path d=\"M2.5 19l6.5-10 4 5.5 3-4 5.5 8.5z\" fill=\"currentColor\"/>"),
    ("sticker_wave_line", "<path d=\"M2 10c2.5-3 5-3 7.5 0s5 3 7.5 0 3.5-2.2 5-1M2 16c2.5-3 5-3 7.5 0s5 3 7.5 0 3.5-2.2 5-1\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\"/>"),
    ("sticker_clock_mini", "<circle cx=\"12\" cy=\"12\" r=\"8.5\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.7\"/><path d=\"M12 7.5V12l3.5 2\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.7\" stroke-linecap=\"round\"/>"),
    ("sticker_cat_paw", "<ellipse cx=\"12\" cy=\"15\" rx=\"4.6\" ry=\"3.6\" fill=\"currentColor\"/><circle cx=\"7.3\" cy=\"9.8\" r=\"1.9\" fill=\"currentColor\"/><circle cx=\"10.8\" cy=\"7.4\" r=\"1.8\" fill=\"currentColor\"/><circle cx=\"14.6\" cy=\"7.7\" r=\"1.8\" fill=\"currentColor\"/><circle cx=\"17.5\" cy=\"10.4\" r=\"1.8\" fill=\"currentColor\"/>"),
];

/// Renders an allowlisted curated vector sticker SVG, returning `None` for any unknown ID.
#[must_use]
pub fn render_sticker_svg(sticker_id: &str) -> Option<String> {
    if !STICKER_WHITELIST.contains(&sticker_id) {
        return None;
    }
    let (_, body) = STICKER_SVG_PATHS.iter().find(|(id, _)| *id == sticker_id)?;
    Some(format!(
        "<svg class=\"holm-sticker\" viewBox=\"0 0 24 24\" width=\"24\" height=\"24\" aria-hidden=\"true\" data-sticker=\"{}\">{body}</svg>",
        escape_html(sticker_id)
    ))
}

/// Maps [`PageArchetype`] to its static CSS class name.
#[must_use]
pub const fn page_archetype_class(archetype: PageArchetype) -> &'static str {
    match archetype {
        PageArchetype::HeroCockpit => "arch-hero-cockpit",
        PageArchetype::EditorialMagazine => "arch-editorial-magazine",
        PageArchetype::ArtifactCard => "arch-artifact-card",
        PageArchetype::JourneyPath => "arch-journey-path",
        PageArchetype::WorkbenchSplit => "arch-workbench-split",
    }
}

/// Maps [`NodeStyle`] orthogonal modifiers to static CSS classes.
#[must_use]
pub fn node_style_classes(style: &NodeStyle) -> String {
    let mut classes = Vec::new();
    match style.surface {
        NodeSurface::Inherit => {}
        NodeSurface::Card => classes.push("ns-surf-card"),
        NodeSurface::Tinted => classes.push("ns-surf-tinted"),
        NodeSurface::Translucent => classes.push("ns-surf-translucent"),
        NodeSurface::Outlined => classes.push("ns-surf-outlined"),
        NodeSurface::Inverted => classes.push("ns-surf-inverted"),
    }
    match style.emphasis {
        NodeEmphasis::Subtle => classes.push("ns-emph-subtle"),
        NodeEmphasis::Default => {}
        NodeEmphasis::Elevated => classes.push("ns-emph-elevated"),
        NodeEmphasis::Hero => classes.push("ns-emph-hero"),
    }
    match style.shape {
        NodeShape::ThemeDefault => {}
        NodeShape::Sharp => classes.push("ns-shape-sharp"),
        NodeShape::Rounded => classes.push("ns-shape-rounded"),
        NodeShape::Pill => classes.push("ns-shape-pill"),
        NodeShape::Chamfer => classes.push("ns-shape-chamfer"),
    }
    match style.span {
        NodeSpan::One => {}
        NodeSpan::Two => classes.push("ns-span-2"),
        NodeSpan::Full => classes.push("ns-span-full"),
    }
    if style.row_span == Some(2) {
        classes.push("ns-rspan-2");
    }
    match style.pattern {
        NodePattern::None => {}
        NodePattern::Dots => classes.push("pat-dots"),
        NodePattern::Grid => classes.push("pat-grid"),
        NodePattern::Diagonal => classes.push("pat-diagonal"),
        NodePattern::PaperGrain => classes.push("pat-paper-grain"),
        NodePattern::LinenWeave => classes.push("pat-linen-weave"),
        NodePattern::HalftoneSoft => classes.push("pat-halftone-soft"),
        NodePattern::TerrazzoSubtle => classes.push("pat-terrazzo-subtle"),
    }
    match style.motion {
        NodeMotion::None => {}
        NodeMotion::Spring => classes.push("ns-mot-spring"),
        NodeMotion::Float => classes.push("ns-mot-float"),
        NodeMotion::Pulse => classes.push("ns-mot-pulse"),
    }
    classes.join(" ")
}

/// Maps resolved [`ThemeSpec`] morphological tokens to static CSS classes.
#[must_use]
pub fn morphology_classes(theme: &ThemeSpec) -> String {
    let m = theme.resolved_morphology();
    let prog = match m.progress_style {
        ThemeProgressStyle::Auto | ThemeProgressStyle::BarRounded => "morph-prog-rounded",
        ThemeProgressStyle::BarSharp => "morph-prog-sharp",
        ThemeProgressStyle::Segmented => "morph-prog-segmented",
        ThemeProgressStyle::Ticks => "morph-prog-ticks",
        ThemeProgressStyle::InkBrush => "morph-prog-ink",
    };
    let div = match m.divider_style {
        ThemeDividerStyle::Auto | ThemeDividerStyle::Hairline => "morph-div-hairline",
        ThemeDividerStyle::Dashed => "morph-div-dashed",
        ThemeDividerStyle::DoubleRule => "morph-div-double",
        ThemeDividerStyle::Dotted => "morph-div-dotted",
        ThemeDividerStyle::Spacer => "morph-div-spacer",
    };
    let chart = match m.chart_geometry {
        ThemeChartGeometry::Auto | ThemeChartGeometry::Smooth => "morph-chart-smooth",
        ThemeChartGeometry::Crisp => "morph-chart-crisp",
        ThemeChartGeometry::Stepped => "morph-chart-stepped",
        ThemeChartGeometry::Capsule => "morph-chart-capsule",
        ThemeChartGeometry::Hatched => "morph-chart-hatched",
    };
    let elev = match m.elevation_model {
        ThemeElevationModel::Auto | ThemeElevationModel::SoftShadow => "morph-elev-soft",
        ThemeElevationModel::Flat => "morph-elev-flat",
        ThemeElevationModel::HardOffset => "morph-elev-hard",
        ThemeElevationModel::Frosted => "morph-elev-frosted",
        ThemeElevationModel::Recessed => "morph-elev-recessed",
    };
    format!("{prog} {div} {chart} {elev}")
}

/// Maps [`MetricCardVariant`] to its static CSS class name.
#[must_use]
pub const fn metric_card_variant_class(v: MetricCardVariant) -> &'static str {
    match v {
        MetricCardVariant::Tile => "mc-tile",
        MetricCardVariant::Hero => "mc-hero",
        MetricCardVariant::Gauge => "mc-gauge",
        MetricCardVariant::Ring => "mc-ring",
        MetricCardVariant::Spark => "mc-spark",
        MetricCardVariant::Ticker => "mc-ticker",
    }
}

/// Maps [`RecordRowVariant`] to its static CSS class name.
#[must_use]
pub const fn record_row_variant_class(v: RecordRowVariant) -> &'static str {
    match v {
        RecordRowVariant::List => "rr-list",
        RecordRowVariant::Ticket => "rr-ticket",
        RecordRowVariant::Card => "rr-card",
        RecordRowVariant::Bubble => "rr-bubble",
        RecordRowVariant::Compact => "rr-compact",
    }
}

/// Maps [`SectionVariant`] to its static CSS class name.
#[must_use]
pub const fn section_variant_class(v: SectionVariant) -> &'static str {
    match v {
        SectionVariant::Card => "sec-card",
        SectionVariant::Bare => "sec-bare",
        SectionVariant::Notebook => "sec-notebook",
        SectionVariant::Terminal => "sec-terminal",
    }
}

/// Emits strictly escaped `data-holm-cf-*` HTML attributes (zero selector interpolation).
#[must_use]
pub fn cross_filter_attrs(cf: Option<&CrossFilterSpec>, value: Option<&str>) -> String {
    match cf {
        Some(CrossFilterSpec::Source { channel, .. }) => {
            let v = escape_html(value.unwrap_or(""));
            format!(
                " data-holm-cf-src=\"{}\" data-holm-cf-val=\"{v}\"",
                escape_html(channel)
            )
        }
        Some(CrossFilterSpec::Target { channel, .. }) => {
            let v = escape_html(value.unwrap_or(""));
            format!(
                " data-holm-cf-tgt=\"{}\" data-holm-cf-val=\"{v}\"",
                escape_html(channel)
            )
        }
        None => String::new(),
    }
}

/// Safely evaluates an optional `tone_expr` against a row context using `holm_expr`.
#[must_use]
pub fn eval_tone_expr(
    expr: Option<&str>,
    row: Option<&BTreeMap<String, HolmValue>>,
    fallback: Option<Tone>,
    clock: EvalClock,
) -> Option<Tone> {
    let raw = expr?.trim();
    if raw.is_empty() {
        return fallback;
    }
    let mut ctx = RowEvalContext::new(clock);
    if let Some(fields) = row {
        for (k, v) in fields {
            ctx.fields.insert(k.clone(), holm_to_expr_value(v));
        }
    }
    match eval_row_str(raw, &ctx) {
        Ok(val) => {
            let s = match val {
                ExprValue::Text(t) => t,
                other => other.to_string(),
            };
            Some(resolve_tone_str(&s, fallback))
        }
        Err(_) => fallback,
    }
}

fn holm_to_expr_value(v: &HolmValue) -> ExprValue {
    match v {
        HolmValue::Null => ExprValue::Null,
        HolmValue::Bool(b) => ExprValue::Bool(*b),
        HolmValue::Int(i) => ExprValue::Int(*i),
        HolmValue::Float(f) => ExprValue::Float(*f),
        HolmValue::Text(s) => ExprValue::Text(s.clone()),
        HolmValue::TimestampMs(ts) => ExprValue::TimestampMs(*ts),
    }
}

fn holm_value_to_f64(v: &HolmValue) -> Option<f64> {
    match v {
        HolmValue::Float(f) if f.is_finite() => Some(*f),
        HolmValue::Int(i) => Some(*i as f64),
        HolmValue::TimestampMs(ts) => Some(*ts as f64),
        HolmValue::Text(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

fn holm_value_to_string(v: &HolmValue) -> String {
    match v {
        HolmValue::Null => String::new(),
        HolmValue::Bool(b) => b.to_string(),
        HolmValue::Int(i) => i.to_string(),
        HolmValue::Float(f) => {
            let sf = sanitize_finite(*f);
            if sf.fract() == 0.0 {
                format!("{sf:.0}")
            } else {
                format!("{sf:.2}")
            }
        }
        HolmValue::Text(s) => s.clone(),
        HolmValue::TimestampMs(ts) => ts.to_string(),
    }
}

/// Resolves simple `{{item.field}}` placeholders against a record row.
#[must_use]
pub fn resolve_item_template_str(raw: &str, row: Option<&BTreeMap<String, HolmValue>>) -> String {
    let Some(fields) = row else {
        return raw.to_string();
    };
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let expr = after[..end].trim();
            let key = expr.strip_prefix("item.").unwrap_or(expr);
            if let Some(v) = fields.get(key) {
                out.push_str(&holm_value_to_string(v));
            }
            rest = &after[end + 2..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn extract_query_rows<'a>(
    data_ref: &str,
    evaluated: &'a EvaluatedQueries,
) -> &'a [BTreeMap<String, HolmValue>] {
    let qid = data_ref
        .trim()
        .strip_prefix("queries.")
        .unwrap_or_else(|| data_ref.trim());
    evaluated.rows(qid).unwrap_or(&[])
}

/// Renders an inline compact SVG gauge or ring for `MetricCard` (`gauge` / `ring`).
#[must_use]
pub fn render_metric_variant_visual(
    variant: MetricCardVariant,
    ratio: f64,
    spark_values: &[f64],
    tone: Option<Tone>,
) -> String {
    let safe_ratio = sanitize_finite(ratio).clamp(0.0, 1.0);
    let t_cls = tone_class(tone);
    match variant {
        MetricCardVariant::Gauge => {
            let r = 34.0_f64;
            let semi = std::f64::consts::PI * r;
            let offset = sanitize_finite(semi * (1.0 - safe_ratio));
            format!(
                "<svg class=\"holm-mc-gauge {t_cls}\" viewBox=\"0 0 88 52\" width=\"88\" height=\"52\" aria-hidden=\"true\"><path d=\"M10 44 A34 34 0 0 1 78 44\" fill=\"none\" stroke=\"var(--bg-subtle)\" stroke-width=\"7\" stroke-linecap=\"round\"/><path d=\"M10 44 A34 34 0 0 1 78 44\" fill=\"none\" stroke=\"var(--tone-fg,var(--accent))\" stroke-width=\"7\" stroke-linecap=\"round\" stroke-dasharray=\"{semi:.2}\" stroke-dashoffset=\"{offset:.2}\"/></svg>"
            )
        }
        MetricCardVariant::Ring => {
            let r = 20.0_f64;
            let circ = 2.0 * std::f64::consts::PI * r;
            let offset = sanitize_finite(circ * (1.0 - safe_ratio));
            format!(
                "<svg class=\"holm-mc-ring {t_cls}\" viewBox=\"0 0 52 52\" width=\"52\" height=\"52\" aria-hidden=\"true\"><circle cx=\"26\" cy=\"26\" r=\"20\" fill=\"none\" stroke=\"var(--bg-subtle)\" stroke-width=\"5\"/><circle cx=\"26\" cy=\"26\" r=\"20\" fill=\"none\" stroke=\"var(--tone-fg,var(--accent))\" stroke-width=\"5\" stroke-linecap=\"round\" stroke-dasharray=\"{circ:.2}\" stroke-dashoffset=\"{offset:.2}\" transform=\"rotate(-90 26 26)\"/></svg>"
            )
        }
        MetricCardVariant::Spark => render_mini_spark_svg(spark_values, SparkMark::Area, tone),
        MetricCardVariant::Tile | MetricCardVariant::Hero | MetricCardVariant::Ticker => {
            String::new()
        }
    }
}

fn render_mini_spark_svg(values: &[f64], mark: SparkMark, tone: Option<Tone>) -> String {
    let t_cls = tone_class(tone);
    if values.is_empty() {
        return format!("<span class=\"holm-spark-empty {t_cls}\">—</span>");
    }
    let finite: Vec<f64> = values.iter().map(|v| sanitize_finite(*v)).collect();
    let min_v = finite.iter().copied().fold(f64::INFINITY, f64::min);
    let max_v = finite.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = (max_v - min_v).max(1e-6);
    let w = 88.0_f64;
    let h = 26.0_f64;
    let n = finite.len();
    let mut body = String::new();
    match mark {
        SparkMark::Bar => {
            let bw = (w / n as f64 - 2.0).max(2.0);
            for (i, v) in finite.iter().enumerate() {
                let x = i as f64 * (w / n as f64) + 1.0;
                let bh = (((v - min_v) / span) * (h - 4.0)).clamp(2.0, h - 2.0);
                let y = h - bh;
                let _ = write!(
                    body,
                    "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{bw:.1}\" height=\"{bh:.1}\" rx=\"1\" fill=\"var(--tone-fg,var(--accent))\"/>"
                );
            }
        }
        SparkMark::Line | SparkMark::Area => {
            let step = if n > 1 { w / (n - 1) as f64 } else { 0.0 };
            let mut pts = Vec::with_capacity(n);
            for (i, v) in finite.iter().enumerate() {
                let x = if n > 1 { i as f64 * step } else { w * 0.5 };
                let y = h - 3.0 - (((v - min_v) / span) * (h - 6.0));
                pts.push(format!("{x:.1},{y:.1}"));
            }
            let joined = pts.join(" ");
            if matches!(mark, SparkMark::Area) && n > 1 {
                let _ = write!(
                    body,
                    "<polygon points=\"0,{h:.1} {joined} {w:.1},{h:.1}\" fill=\"var(--tone-soft,var(--accent-soft))\"/>"
                );
            }
            let _ = write!(
                body,
                "<polyline points=\"{joined}\" fill=\"none\" stroke=\"var(--tone-fg,var(--accent))\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"
            );
        }
    }
    format!(
        "<svg class=\"holm-spark {t_cls}\" viewBox=\"0 0 88 26\" width=\"88\" height=\"26\" aria-hidden=\"true\">{body}</svg>"
    )
}

/// Renders a bounded [`MicroAtomNode`] card layout tree (depth `<= 3`).
#[must_use]
pub fn render_micro_atom_html(
    atom: &MicroAtomNode,
    row: Option<&BTreeMap<String, HolmValue>>,
    evaluated: &EvaluatedQueries,
    clock: EvalClock,
) -> String {
    render_micro_atom_inner(atom, row, evaluated, clock, 1)
}

fn render_micro_atom_inner(
    atom: &MicroAtomNode,
    row: Option<&BTreeMap<String, HolmValue>>,
    evaluated: &EvaluatedQueries,
    clock: EvalClock,
    depth: usize,
) -> String {
    if depth > holm_ir::MAX_MICRO_ATOM_DEPTH {
        return String::new();
    }
    match atom {
        MicroAtomNode::Row { children, .. } => {
            let mut out = String::from("<div class=\"holm-ma-row\">");
            for child in children.iter().take(holm_ir::MAX_MICRO_ATOM_CHILDREN) {
                out.push_str(&render_micro_atom_inner(
                    child,
                    row,
                    evaluated,
                    clock,
                    depth + 1,
                ));
            }
            out.push_str("</div>");
            out
        }
        MicroAtomNode::Col { children, .. } => {
            let mut out = String::from("<div class=\"holm-ma-col\">");
            for child in children.iter().take(holm_ir::MAX_MICRO_ATOM_CHILDREN) {
                out.push_str(&render_micro_atom_inner(
                    child,
                    row,
                    evaluated,
                    clock,
                    depth + 1,
                ));
            }
            out.push_str("</div>");
            out
        }
        MicroAtomNode::MicroText {
            value,
            style,
            max_lines,
            tone_expr,
        } => {
            let txt = resolve_item_template_str(value, row);
            let t_cls = tone_class(eval_tone_expr(tone_expr.as_deref(), row, None, clock));
            let s_cls = match style {
                Some(TextStyle::Headline) => "style-headline",
                Some(TextStyle::Subheadline) => "style-subheadline",
                Some(TextStyle::Caption) => "style-caption",
                Some(TextStyle::Monospace) => "style-monospace",
                Some(TextStyle::Body) | None => "style-body",
            };
            let clamp_cls = match max_lines.unwrap_or(1).clamp(1, 3) {
                1 => "clamp-1",
                2 => "clamp-2",
                _ => "clamp-3",
            };
            format!(
                "<span class=\"holm-ma-text {s_cls} {t_cls} {clamp_cls}\">{}</span>",
                escape_html(&txt)
            )
        }
        MicroAtomNode::MicroBadge {
            label,
            icon,
            tone_expr,
        } => {
            let txt = resolve_item_template_str(label, row);
            let t_cls = tone_class(eval_tone_expr(tone_expr.as_deref(), row, None, clock));
            let sticker = icon
                .as_deref()
                .and_then(render_sticker_svg)
                .unwrap_or_default();
            format!(
                "<span class=\"holm-badge holm-ma-badge {t_cls}\">{sticker}{}</span>",
                escape_html(&txt)
            )
        }
        MicroAtomNode::MicroMeter {
            current,
            target,
            kind,
            tone_expr,
        } => {
            let cur_s = resolve_item_template_str(current, row);
            let tgt_s = resolve_item_template_str(target, row);
            let cur = cur_s.trim().parse::<f64>().unwrap_or(0.0);
            let tgt = tgt_s.trim().parse::<f64>().unwrap_or(100.0).max(1e-6);
            let ratio = sanitize_finite(cur / tgt).clamp(0.0, 1.0);
            let t_cls = tone_class(eval_tone_expr(tone_expr.as_deref(), row, None, clock));
            match kind.unwrap_or_default() {
                MicroMeterKind::Ring => render_metric_variant_visual(
                    MetricCardVariant::Ring,
                    ratio,
                    &[],
                    eval_tone_expr(tone_expr.as_deref(), row, None, clock),
                ),
                MicroMeterKind::Dots => {
                    let lit = (ratio * 5.0).round() as usize;
                    let mut dots = String::new();
                    for i in 0..5 {
                        let cls = if i < lit { "is-lit" } else { "" };
                        let _ = write!(dots, "<span class=\"holm-ma-dot {cls}\"></span>");
                    }
                    format!("<span class=\"holm-ma-dots {t_cls}\">{dots}</span>")
                }
                MicroMeterKind::Bar => {
                    let pct = (ratio * 100.0).round() as u32;
                    let bucket = (pct / 5) * 5;
                    format!(
                        "<div class=\"holm-progress-track holm-ma-bar {t_cls}\" role=\"progressbar\" aria-valuenow=\"{pct}\" aria-valuemin=\"0\" aria-valuemax=\"100\"><div class=\"holm-progress-fill pct-{bucket}\"></div></div>"
                    )
                }
            }
        }
        MicroAtomNode::MicroThumb { field, aspect } => {
            let asp_cls = match aspect.unwrap_or_default() {
                MicroThumbAspect::Square => "asp-square",
                MicroThumbAspect::Portrait => "asp-portrait",
                MicroThumbAspect::Landscape => "asp-landscape",
            };
            let raw = row
                .and_then(|r| r.get(field))
                .map(holm_value_to_string)
                .unwrap_or_default();
            if let Some(svg) = render_sticker_svg(&raw) {
                format!("<span class=\"holm-ma-thumb {asp_cls}\">{svg}</span>")
            } else {
                format!(
                    "<span class=\"holm-ma-thumb {asp_cls} is-placeholder\" aria-label=\"{}\"></span>",
                    escape_html(field)
                )
            }
        }
        MicroAtomNode::MicroSpark {
            data,
            mark,
            tone_expr,
        } => {
            let rows = extract_query_rows(data, evaluated);
            let vals: Vec<f64> = rows
                .iter()
                .filter_map(|r| r.values().find_map(holm_value_to_f64))
                .take(24)
                .collect();
            let t = eval_tone_expr(tone_expr.as_deref(), row, None, clock);
            render_mini_spark_svg(&vals, mark.unwrap_or_default(), t)
        }
        MicroAtomNode::MicroSpacer { weight } => {
            let w = weight.unwrap_or(1).clamp(1, 4);
            format!("<span class=\"holm-ma-spacer sp-w-{w}\" aria-hidden=\"true\"></span>")
        }
    }
}

/// Inputs required to render `VisualPlot` as a pure inline SVG.
pub struct VisualPlotHtmlInput<'a> {
    pub mark: PlotMark,
    pub data_ref: &'a str,
    pub x_field: &'a str,
    pub y_field: &'a str,
    pub band_low: Option<&'a str>,
    pub band_high: Option<&'a str>,
    pub reference_lines: &'a [PlotReferenceLine],
    pub annotations: &'a [PlotAnnotation],
    pub title: Option<&'a str>,
    pub y_label: Option<&'a str>,
    pub tone: Option<Tone>,
    pub cross_filter: Option<&'a CrossFilterSpec>,
    pub cross_filter_key: Option<&'a str>,
    pub evaluated: &'a EvaluatedQueries,
    pub empty_label: &'a str,
}

/// Renders `VisualPlot` covering all 7 marks (`bar`, `line`, `area`, `point`, `arc`, `lollipop`, `band`),
/// `reference_lines`, deterministic annotations (`Peak`, `Trough`, `Anomaly`, `PointIndex`), and Cross-Filter attributes.
#[must_use]
pub fn render_visual_plot_html(input: &VisualPlotHtmlInput<'_>) -> String {
    let rows = extract_query_rows(input.data_ref, input.evaluated);
    let t_cls = tone_class(input.tone);
    let cf_channel = match input.cross_filter {
        Some(CrossFilterSpec::Source { channel, .. }) => Some(channel.as_str()),
        _ => input.cross_filter_key,
    };

    let mut out = format!(
        "<div class=\"holm-chart-card holm-visual-plot {t_cls}\" data-mark=\"{}\">",
        plot_mark_str(input.mark)
    );
    if input.title.is_some() || input.y_label.is_some() {
        out.push_str("<div class=\"holm-chart-head\">");
        if let Some(t) = input.title {
            let _ = write!(
                out,
                "<span class=\"holm-chart-title\">{}</span>",
                escape_html(t)
            );
        } else {
            out.push_str("<span></span>");
        }
        if let Some(u) = input.y_label {
            let _ = write!(
                out,
                "<span class=\"holm-chart-unit\">{}</span>",
                escape_html(u)
            );
        }
        out.push_str("</div>");
    }

    if rows.is_empty() {
        let _ = write!(
            out,
            "<div class=\"holm-empty\"><div class=\"holm-empty-subtitle\">{}</div></div></div>",
            escape_html(input.empty_label)
        );
        return out;
    }

    let mut labels = Vec::with_capacity(rows.len());
    let mut ys = Vec::with_capacity(rows.len());
    let mut lows = Vec::with_capacity(rows.len());
    let mut highs = Vec::with_capacity(rows.len());
    for row in rows {
        labels.push(
            row.get(input.x_field)
                .map(holm_value_to_string)
                .unwrap_or_default(),
        );
        let y = sanitize_finite(
            row.get(input.y_field)
                .and_then(holm_value_to_f64)
                .unwrap_or(0.0),
        );
        ys.push(y);
        let lo = input
            .band_low
            .and_then(|f| row.get(f))
            .and_then(holm_value_to_f64)
            .map(sanitize_finite)
            .unwrap_or(y);
        let hi = input
            .band_high
            .and_then(|f| row.get(f))
            .and_then(holm_value_to_f64)
            .map(sanitize_finite)
            .unwrap_or(y);
        lows.push(lo.min(hi));
        highs.push(hi.max(lo));
    }

    if input.mark == PlotMark::Arc {
        out.push_str(&render_plot_arc_svg(&labels, &ys, cf_channel));
        out.push_str("</div>");
        return out;
    }

    let mut min_y = ys.iter().copied().fold(0.0_f64, f64::min);
    let mut max_y = ys.iter().copied().fold(0.0_f64, f64::max);
    if input.mark == PlotMark::Band {
        min_y = min_y.min(lows.iter().copied().fold(f64::INFINITY, f64::min));
        max_y = max_y.max(highs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    }
    for rl in input.reference_lines {
        let rv = sanitize_finite(rl.value);
        min_y = min_y.min(rv);
        max_y = max_y.max(rv);
    }
    if (max_y - min_y).abs() < 1e-6 {
        max_y = min_y + 1.0;
    }
    let y_span = max_y - min_y;

    let w = 480.0_f64;
    let h = 210.0_f64;
    let pad_l = 42.0_f64;
    let pad_r = 18.0_f64;
    let pad_t = 22.0_f64;
    let pad_b = 34.0_f64;
    let plot_w = w - pad_l - pad_r;
    let plot_h = h - pad_t - pad_b;
    let n = ys.len();
    let x_at = |i: usize| -> f64 {
        if n <= 1 {
            pad_l + plot_w * 0.5
        } else {
            pad_l + (i as f64 / (n - 1) as f64) * plot_w
        }
    };
    let y_at = |v: f64| -> f64 {
        let nv = ((sanitize_finite(v) - min_y) / y_span).clamp(0.0, 1.0);
        pad_t + plot_h * (1.0 - nv)
    };

    let mut svg =
        String::from("<svg class=\"holm-plot-svg\" viewBox=\"0 0 480 210\" role=\"img\">");
    // Baseline & faint gridlines
    for frac in [0.0_f64, 0.5, 1.0] {
        let gy = pad_t + plot_h * (1.0 - frac);
        let gv = min_y + y_span * frac;
        let _ = write!(
            svg,
            "<line x1=\"{pad_l:.1}\" y1=\"{gy:.1}\" x2=\"{:.1}\" y2=\"{gy:.1}\" stroke=\"var(--grid-line)\" stroke-width=\"1\"/><text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" class=\"holm-plot-tick\">{gv:.0}</text>",
            w - pad_r,
            pad_l - 6.0,
            gy + 3.5
        );
    }

    // Band polygon when band mark is active
    if input.mark == PlotMark::Band {
        let mut pts = Vec::with_capacity(n * 2);
        for (i, hi) in highs.iter().enumerate() {
            pts.push(format!("{:.1},{:.1}", x_at(i), y_at(*hi)));
        }
        for i in (0..n).rev() {
            pts.push(format!("{:.1},{:.1}", x_at(i), y_at(lows[i])));
        }
        let _ = write!(
            svg,
            "<polygon class=\"holm-plot-band\" points=\"{}\" fill=\"var(--tone-soft,var(--accent-soft))\" stroke=\"var(--tone-fg,var(--accent))\" stroke-opacity=\"0.35\"/>",
            pts.join(" ")
        );
    }

    // Reference lines (track Y positions so peak/anomaly annotation labels never collide)
    let mut ref_label_ys: Vec<f64> = Vec::new();
    for rl in input.reference_lines {
        let ry = y_at(rl.value);
        let dash = if rl.dashed {
            " stroke-dasharray=\"5 4\""
        } else {
            ""
        };
        let rt_cls = tone_class(rl.tone);
        let _ = write!(
            svg,
            "<line class=\"holm-plot-ref {rt_cls}\" x1=\"{pad_l:.1}\" y1=\"{ry:.1}\" x2=\"{:.1}\" y2=\"{ry:.1}\"{dash} stroke=\"var(--tone-fg,var(--tone-warning))\" stroke-width=\"1.4\"/>",
            w - pad_r
        );
        if let Some(lbl) = rl.label.as_deref().filter(|s| !s.is_empty()) {
            let ly = (ry - 4.0).max(11.0);
            ref_label_ys.push(ly);
            let _ = write!(
                svg,
                "<text class=\"holm-plot-ref-lbl {rt_cls}\" x=\"{:.1}\" y=\"{ly:.1}\" text-anchor=\"end\">{}</text>",
                w - pad_r,
                escape_html(lbl)
            );
        }
    }

    let cf_attr = |lbl: &str| -> String {
        if let Some(ch) = cf_channel {
            format!(
                " class=\"holm-cf-trigger\" data-holm-cf-src=\"{}\" data-holm-cf-val=\"{}\"",
                escape_html(ch),
                escape_html(lbl)
            )
        } else {
            String::new()
        }
    };

    // Primary mark geometry
    match input.mark {
        PlotMark::Bar => {
            let bw = ((plot_w / n.max(1) as f64) * 0.62).clamp(4.0, 38.0);
            let y0 = y_at(min_y.max(0.0).min(max_y));
            for (i, y) in ys.iter().enumerate() {
                let cx = if n == 1 {
                    pad_l + plot_w * 0.5
                } else {
                    pad_l + (i as f64 + 0.5) * (plot_w / n as f64)
                };
                let yt = y_at(*y);
                let top = yt.min(y0);
                let bh = (y0 - yt).abs().max(2.0);
                let _ = write!(
                    svg,
                    "<rect x=\"{:.1}\" y=\"{top:.1}\" width=\"{bw:.1}\" height=\"{bh:.1}\" rx=\"3\" fill=\"var(--tone-fg,var(--accent))\"{}><title>{}: {y:.2}</title></rect>",
                    cx - bw * 0.5,
                    cf_attr(&labels[i]),
                    escape_html(&labels[i])
                );
            }
        }
        PlotMark::Lollipop => {
            let y0 = y_at(min_y);
            for (i, y) in ys.iter().enumerate() {
                let cx = x_at(i);
                let cy = y_at(*y);
                let _ = write!(
                    svg,
                    "<line x1=\"{cx:.1}\" y1=\"{y0:.1}\" x2=\"{cx:.1}\" y2=\"{cy:.1}\" stroke=\"var(--tone-fg,var(--accent))\" stroke-width=\"2\"/><circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"5\" fill=\"var(--tone-fg,var(--accent))\"{}><title>{}: {y:.2}</title></circle>",
                    cf_attr(&labels[i]),
                    escape_html(&labels[i])
                );
            }
        }
        PlotMark::Point => {
            for (i, y) in ys.iter().enumerate() {
                let cx = x_at(i);
                let cy = y_at(*y);
                let _ = write!(
                    svg,
                    "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"5\" fill=\"var(--tone-fg,var(--accent))\"{}><title>{}: {y:.2}</title></circle>",
                    cf_attr(&labels[i]),
                    escape_html(&labels[i])
                );
            }
        }
        PlotMark::Line | PlotMark::Area | PlotMark::Band => {
            let pts: Vec<String> = ys
                .iter()
                .enumerate()
                .map(|(i, y)| format!("{:.1},{:.1}", x_at(i), y_at(*y)))
                .collect();
            let joined = pts.join(" ");
            if input.mark == PlotMark::Area && n > 1 {
                let base_y = pad_t + plot_h;
                let _ = write!(
                    svg,
                    "<polygon points=\"{:.1},{base_y:.1} {joined} {:.1},{base_y:.1}\" fill=\"var(--tone-soft,var(--accent-soft))\"/>",
                    x_at(0),
                    x_at(n - 1)
                );
            }
            let _ = write!(
                svg,
                "<polyline points=\"{joined}\" fill=\"none\" stroke=\"var(--tone-fg,var(--accent))\" stroke-width=\"2.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"
            );
            for (i, y) in ys.iter().enumerate() {
                let _ = write!(
                    svg,
                    "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"3.5\" fill=\"var(--bg-card)\" stroke=\"var(--tone-fg,var(--accent))\" stroke-width=\"2\"{}><title>{}: {y:.2}</title></circle>",
                    x_at(i),
                    y_at(*y),
                    cf_attr(&labels[i]),
                    escape_html(&labels[i])
                );
            }
        }
        PlotMark::Arc => unreachable!("handled above"),
    }

    // X-axis labels (thin out to avoid overlap)
    let stride = (n / 6).max(1);
    for (i, lbl) in labels.iter().enumerate() {
        if i % stride == 0 || i == n - 1 {
            let _ = write!(
                svg,
                "<text class=\"holm-plot-tick\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>",
                x_at(i),
                h - 10.0,
                escape_html(lbl)
            );
        }
    }

    // Annotations (Peak / Trough / Anomaly guarded for <4 samples / PointIndex)
    // Shift labels clear of reference-line labels so e.g. "峰值" never overlaps "上限 300m".
    let resolved_anns = compute_plot_annotations(&ys, input.annotations);
    for ann in resolved_anns {
        if ann.index >= n {
            continue;
        }
        let ax = x_at(ann.index);
        let ay = y_at(ys[ann.index]);
        let at_cls = tone_class(Some(ann.tone));
        let mut lbl_x = ax;
        let mut lbl_y = (ay - 10.0).max(12.0);
        let anchor = if ax > w - pad_r - 92.0 {
            lbl_x = (ax - 10.0).max(pad_l + 18.0);
            "end"
        } else {
            "middle"
        };
        if ref_label_ys
            .iter()
            .any(|&ry| (lbl_y - ry).abs() < 13.0 && ax > w - pad_r - 120.0)
        {
            lbl_y = (ay + 18.0).min(h - pad_b - 4.0);
        }
        let _ = write!(
            svg,
            "<g class=\"holm-plot-ann {at_cls}\"><circle cx=\"{ax:.1}\" cy=\"{ay:.1}\" r=\"5.5\" fill=\"none\" stroke=\"var(--tone-fg,var(--accent))\" stroke-width=\"2\"/><text x=\"{lbl_x:.1}\" y=\"{lbl_y:.1}\" text-anchor=\"{anchor}\">{}</text></g>",
            escape_html(&ann.label)
        );
    }

    svg.push_str("</svg>");
    out.push_str(&svg);
    out.push_str("</div>");
    out
}

fn render_plot_arc_svg(labels: &[String], ys: &[f64], cf_channel: Option<&str>) -> String {
    let total: f64 = ys.iter().map(|v| sanitize_finite(*v).max(0.0)).sum();
    if total <= 0.0 {
        return String::from(
            "<div class=\"holm-empty\"><div class=\"holm-empty-subtitle\">—</div></div>",
        );
    }
    let r = 68.0_f64;
    let circ = 2.0 * std::f64::consts::PI * r;
    let mut svg =
        String::from("<svg class=\"holm-plot-svg\" viewBox=\"0 0 240 200\" role=\"img\">");
    let mut offset = 0.0_f64;
    for (i, (&y, lbl)) in ys.iter().zip(labels.iter()).enumerate() {
        let val = sanitize_finite(y).max(0.0);
        if val <= 0.0 {
            continue;
        }
        let seg = (val / total) * circ;
        let color_var = format!("var(--pie-{})", (i % 7) + 1);
        let cf = if let Some(ch) = cf_channel {
            format!(
                " class=\"holm-cf-trigger\" data-holm-cf-src=\"{}\" data-holm-cf-val=\"{}\"",
                escape_html(ch),
                escape_html(lbl)
            )
        } else {
            String::new()
        };
        let _ = write!(
            svg,
            "<circle cx=\"120\" cy=\"100\" r=\"{r:.1}\" fill=\"none\" stroke=\"{color_var}\" stroke-width=\"24\" stroke-dasharray=\"{seg:.2} {circ:.2}\" stroke-dashoffset=\"-{offset:.2}\" transform=\"rotate(-90 120 100)\"{cf}><title>{}: {val:.2}</title></circle>",
            escape_html(lbl)
        );
        offset += seg;
    }
    svg.push_str("</svg>");
    svg
}

const fn plot_mark_str(m: PlotMark) -> &'static str {
    match m {
        PlotMark::Bar => "bar",
        PlotMark::Line => "line",
        PlotMark::Area => "area",
        PlotMark::Point => "point",
        PlotMark::Arc => "arc",
        PlotMark::Lollipop => "lollipop",
        PlotMark::Band => "band",
    }
}

/// Renders a deterministic static `PebbleJar` SVG (hard cap 60 pebbles + `+N` overflow badge).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn render_pebble_jar_html(
    title: Option<&str>,
    jar_shape: JarShape,
    data_ref: &str,
    label_field: &str,
    value_field: Option<&str>,
    tone_field: Option<&str>,
    capacity: Option<u16>,
    evaluated: &EvaluatedQueries,
    locale: HtmlLocale,
) -> String {
    let rows = extract_query_rows(data_ref, evaluated);
    let items: Vec<PebbleSeedItem> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let record_id = row
                .get("id")
                .or_else(|| row.get("_id"))
                .map(holm_value_to_string)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("pebble_{i}"));
            let label = row
                .get(label_field)
                .map(holm_value_to_string)
                .unwrap_or_default();
            let value = value_field
                .and_then(|f| row.get(f))
                .and_then(holm_value_to_f64)
                .unwrap_or(1.0);
            let tone = tone_field
                .and_then(|f| row.get(f))
                .map(holm_value_to_string)
                .and_then(|s| Tone::from_expr_str(&s))
                .unwrap_or(match i % 5 {
                    0 => Tone::Accent,
                    1 => Tone::Positive,
                    2 => Tone::Warning,
                    3 => Tone::Danger,
                    _ => Tone::Neutral,
                });
            PebbleSeedItem {
                record_id,
                label,
                value,
                tone,
            }
        })
        .collect();
    let cap = capacity.map(|c| c.min(MAX_PEBBLES as u16));
    let settled = settle_pebble_jar_static(&items, cap);
    let shape_cls = match jar_shape {
        JarShape::Mason => "jar-mason",
        JarShape::Flask => "jar-flask",
        JarShape::Pill => "jar-pill",
    };
    let heading = title.unwrap_or(if locale == HtmlLocale::En {
        "Pebble Jar"
    } else {
        "收集罐"
    });
    let mut svg = format!(
        "<svg class=\"holm-jar-svg {shape_cls}\" viewBox=\"0 0 220 260\" width=\"220\" height=\"260\" role=\"img\" aria-label=\"{}\">",
        escape_html(heading)
    );
    match jar_shape {
        JarShape::Mason => {
            svg.push_str("<rect x=\"62\" y=\"12\" width=\"96\" height=\"22\" rx=\"6\" fill=\"var(--bg-subtle)\" stroke=\"var(--text-tertiary)\" stroke-width=\"2\"/><rect x=\"24\" y=\"34\" width=\"172\" height=\"212\" rx=\"26\" fill=\"var(--bg-subtle)\" stroke=\"var(--text-tertiary)\" stroke-width=\"2.5\"/>");
        }
        JarShape::Flask => {
            svg.push_str("<path d=\"M86 14h48v46l56 154a24 24 0 0 1-22 32H52a24 24 0 0 1-22-32L86 60z\" fill=\"var(--bg-subtle)\" stroke=\"var(--text-tertiary)\" stroke-width=\"2.5\" stroke-linejoin=\"round\"/>");
        }
        JarShape::Pill => {
            svg.push_str("<rect x=\"36\" y=\"18\" width=\"148\" height=\"228\" rx=\"74\" fill=\"var(--bg-subtle)\" stroke=\"var(--text-tertiary)\" stroke-width=\"2.5\"/>");
        }
    }
    for p in &settled.pebbles {
        let cx = sanitize_finite(32.0 + p.x * 156.0);
        let cy = sanitize_finite(46.0 + p.y * 190.0);
        let r = sanitize_finite(p.radius * 156.0).clamp(8.0, 18.0);
        let tc = tone_class(Some(p.tone));
        let short = truncate_pebble_label(&p.label);
        let font_sz = (r * 0.56).clamp(6.0, 9.5);
        let _ = write!(
            svg,
            "<g class=\"holm-pebble {tc}\" data-record-id=\"{}\"><circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" fill=\"var(--tone-fg,var(--accent))\" opacity=\"0.88\"/><text x=\"{cx:.1}\" y=\"{cy:.1}\" dy=\"0.35em\" font-size=\"{font_sz:.1}\" text-anchor=\"middle\" class=\"holm-pebble-lbl\">{}</text><title>{}</title></g>",
            escape_html(&p.record_id),
            escape_html(&short),
            escape_html(&p.label)
        );
    }
    svg.push_str("</svg>");
    let overflow = if settled.overflow_count > 0 {
        format!(
            "<span class=\"holm-badge holm-jar-overflow\">+{}</span>",
            settled.overflow_count
        )
    } else {
        String::new()
    };
    format!(
        "<section class=\"holm-section holm-pebble-jar\" data-primitive=\"pebble_jar\" data-count=\"{}\" data-overflow=\"{}\"><div class=\"holm-jar-head\"><h3 class=\"holm-section-title\">{}</h3>{overflow}</div><div class=\"holm-jar-stage\">{svg}</div></section>",
        settled.pebbles.len(),
        settled.overflow_count,
        escape_html(heading)
    )
}

/// Renders `LivingScene` (`live_vector` 3 presets or `living_diorama` `< 6 KB` static SVG).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn render_living_scene_html(
    scene_kind: LivingSceneKind,
    vector_preset: Option<LiveVectorPreset>,
    vector_frame: Option<&ResolvedLiveVectorFrame>,
    diorama_state: Option<&ResolvedDioramaState>,
    title: Option<&str>,
    caption: Option<&str>,
    tone: Option<Tone>,
    clock: EvalClock,
) -> String {
    let t_cls = tone_class(tone);
    match scene_kind {
        LivingSceneKind::LiveVector => {
            let preset = vector_preset
                .or_else(|| vector_frame.map(|f| f.preset))
                .unwrap_or(LiveVectorPreset::LiquidCup);
            let frame = vector_frame
                .cloned()
                .unwrap_or_else(|| resolve_live_vector_frame(preset, 0.0, 100.0, tone));
            let svg = render_live_vector_svg(&frame);
            let cap = caption
                .filter(|s| !s.is_empty())
                .map(|c| format!("<p class=\"holm-scene-cap\">{}</p>", escape_html(c)))
                .unwrap_or_default();
            let head = title
                .filter(|s| !s.is_empty())
                .map(|t| format!("<h3 class=\"holm-section-title\">{}</h3>", escape_html(t)))
                .unwrap_or_default();
            format!(
                "<section class=\"holm-section holm-living-scene {t_cls}\" data-primitive=\"live_vector\" data-preset=\"{}\" data-stage=\"{}\">{head}<div class=\"holm-scene-stage\">{svg}</div>{cap}</section>",
                live_vector_preset_str(frame.preset),
                frame.stage
            )
        }
        LivingSceneKind::LivingDiorama => {
            let local_hour = ((clock.now_ms.div_euclid(1000) + i64::from(clock.tz_offset_secs))
                .div_euclid(3600)
                .rem_euclid(24)) as u32;
            let state = diorama_state
                .cloned()
                .unwrap_or_else(|| ResolvedDioramaState {
                    day_phase: resolve_day_phase(local_hour).to_string(),
                    weather: "sunny".to_string(),
                    flourish_level: 2,
                    beacon_lit: true,
                });
            let svg = render_living_diorama_svg(&state);
            let cap = caption
                .filter(|s| !s.is_empty())
                .map(|c| format!("<p class=\"holm-scene-cap\">{}</p>", escape_html(c)))
                .unwrap_or_default();
            let head = title
                .filter(|s| !s.is_empty())
                .map(|t| format!("<h3 class=\"holm-section-title\">{}</h3>", escape_html(t)))
                .unwrap_or_default();
            format!(
                "<section class=\"holm-section holm-living-scene {t_cls}\" data-primitive=\"living_diorama\" data-day-phase=\"{}\" data-weather=\"{}\" data-flourish=\"{}\">{head}<div class=\"holm-scene-stage\">{svg}</div>{cap}</section>",
                escape_html(&state.day_phase),
                escape_html(&state.weather),
                state.flourish_level
            )
        }
    }
}

/// Truncates a pebble label cleanly so text fits strictly inside the circular badge (max 2 wide CJK or 3 ASCII chars).
fn truncate_pebble_label(raw: &str) -> String {
    let trimmed = raw.trim();
    let has_wide = trimmed.chars().any(|c| c as u32 > 0x2E7F);
    let max_chars = if has_wide { 2 } else { 3 };
    trimmed.chars().take(max_chars).collect()
}

const fn live_vector_preset_str(p: LiveVectorPreset) -> &'static str {
    match p {
        LiveVectorPreset::LiquidCup => "liquid_cup",
        LiveVectorPreset::SproutPot => "sprout_pot",
        LiveVectorPreset::BudgetOrb => "budget_orb",
    }
}

fn render_live_vector_svg(frame: &ResolvedLiveVectorFrame) -> String {
    let ratio = sanitize_finite(frame.ratio).clamp(0.0, 1.0);
    let tc = tone_class(Some(frame.tone));
    match frame.preset {
        LiveVectorPreset::LiquidCup => {
            let fill_h = (ratio * 92.0).clamp(0.0, 92.0);
            let wy = 114.0 - fill_h;
            format!(
                "<svg class=\"holm-lv-svg {tc}\" viewBox=\"0 0 140 140\" width=\"140\" height=\"140\" role=\"img\" aria-label=\"liquid cup\"><rect x=\"30\" y=\"20\" width=\"80\" height=\"96\" rx=\"12\" fill=\"var(--bg-subtle)\" stroke=\"var(--text-tertiary)\" stroke-width=\"3\"/><path d=\"M32 {wy:.1} Q52 {:.1} 70 {wy:.1} T108 {wy:.1} V114 H32 Z\" fill=\"var(--tone-fg,var(--accent))\" opacity=\"0.82\"/><path d=\"M110 42h12a10 10 0 0 1 0 20h-12\" fill=\"none\" stroke=\"var(--text-tertiary)\" stroke-width=\"3\"/></svg>",
                wy - 5.0
            )
        }
        LiveVectorPreset::SproutPot => {
            let growth = match frame.stage {
                0 => "<circle cx=\"70\" cy=\"84\" r=\"4\" fill=\"var(--tone-fg,var(--tone-positive))\"/>",
                1 => "<path d=\"M70 86V70\" stroke=\"var(--tone-fg,var(--tone-positive))\" stroke-width=\"4\" stroke-linecap=\"round\"/>",
                2 => "<path d=\"M70 86V62\" stroke=\"var(--tone-fg,var(--tone-positive))\" stroke-width=\"4\"/><ellipse cx=\"60\" cy=\"62\" rx=\"10\" ry=\"5\" transform=\"rotate(-25 60 62)\" fill=\"var(--tone-fg,var(--tone-positive))\"/><ellipse cx=\"80\" cy=\"62\" rx=\"10\" ry=\"5\" transform=\"rotate(25 80 62)\" fill=\"var(--tone-fg,var(--tone-positive))\"/>",
                3 => "<path d=\"M70 86V48\" stroke=\"var(--tone-fg,var(--tone-positive))\" stroke-width=\"4\"/><ellipse cx=\"56\" cy=\"66\" rx=\"12\" ry=\"6\" transform=\"rotate(-25 56 66)\" fill=\"var(--tone-fg,var(--tone-positive))\"/><ellipse cx=\"84\" cy=\"62\" rx=\"12\" ry=\"6\" transform=\"rotate(25 84 62)\" fill=\"var(--tone-fg,var(--tone-positive))\"/><ellipse cx=\"62\" cy=\"48\" rx=\"9\" ry=\"5\" transform=\"rotate(-20 62 48)\" fill=\"var(--tone-fg,var(--tone-positive))\"/>",
                4 => "<path d=\"M70 86V42\" stroke=\"var(--tone-fg,var(--tone-positive))\" stroke-width=\"4\"/><ellipse cx=\"56\" cy=\"64\" rx=\"12\" ry=\"6\" transform=\"rotate(-25 56 64)\" fill=\"var(--tone-fg,var(--tone-positive))\"/><ellipse cx=\"84\" cy=\"64\" rx=\"12\" ry=\"6\" transform=\"rotate(25 84 64)\" fill=\"var(--tone-fg,var(--tone-positive))\"/><circle cx=\"70\" cy=\"36\" r=\"9\" fill=\"var(--accent)\" opacity=\"0.85\"/>",
                _ => "<path d=\"M70 86V40\" stroke=\"var(--tone-fg,var(--tone-positive))\" stroke-width=\"4\"/><ellipse cx=\"54\" cy=\"66\" rx=\"13\" ry=\"6\" transform=\"rotate(-25 54 66)\" fill=\"var(--tone-fg,var(--tone-positive))\"/><ellipse cx=\"86\" cy=\"66\" rx=\"13\" ry=\"6\" transform=\"rotate(25 86 66)\" fill=\"var(--tone-fg,var(--tone-positive))\"/><circle cx=\"70\" cy=\"28\" r=\"7\" fill=\"var(--tone-warning)\"/><circle cx=\"60\" cy=\"36\" r=\"6\" fill=\"var(--tone-warning)\"/><circle cx=\"80\" cy=\"36\" r=\"6\" fill=\"var(--tone-warning)\"/><circle cx=\"70\" cy=\"37\" r=\"5\" fill=\"var(--bg-card)\"/>",
            };
            format!(
                "<svg class=\"holm-lv-svg {tc}\" viewBox=\"0 0 140 140\" width=\"140\" height=\"140\" role=\"img\" aria-label=\"sprout pot\">{growth}<polygon points=\"42,88 98,88 88,126 52,126\" fill=\"var(--bg-subtle)\" stroke=\"var(--text-tertiary)\" stroke-width=\"2.5\"/><rect x=\"36\" y=\"84\" width=\"68\" height=\"10\" rx=\"4\" fill=\"var(--text-tertiary)\" opacity=\"0.45\"/></svg>"
            )
        }
        LiveVectorPreset::BudgetOrb => {
            let level = 116.5 - ratio * 93.0;
            let seed = format!("orb:{:.4}:{:?}", ratio, frame.tone);
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for b in seed.bytes() {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
            let clip_id = format!("holm-orb-clip-{hash:08x}");
            format!(
                "<svg class=\"holm-lv-svg {tc}\" viewBox=\"0 0 140 140\" width=\"140\" height=\"140\" role=\"img\" aria-label=\"budget orb\"><defs><clipPath id=\"{clip_id}\"><circle cx=\"70\" cy=\"70\" r=\"46.5\"/></clipPath></defs><circle cx=\"70\" cy=\"70\" r=\"48\" fill=\"var(--bg-subtle)\" stroke=\"var(--text-tertiary)\" stroke-width=\"2.5\"/><g clip-path=\"url(#{clip_id})\"><path d=\"M20 {level:.1} Q45 {:.1} 70 {level:.1} T120 {level:.1} V125 H20 Z\" fill=\"var(--tone-fg,var(--accent))\" opacity=\"0.82\"/></g><text x=\"70\" y=\"75\" text-anchor=\"middle\" class=\"holm-lv-pct\">{:.0}%</text></svg>",
                level - 4.0,
                ratio * 100.0
            )
        }
    }
}

/// Renders a strictly `< 6 KiB` static layered SVG micro-diorama.
#[must_use]
pub fn render_living_diorama_svg(state: &ResolvedDioramaState) -> String {
    let (sky_top, sky_bot, sun_col) = match state.day_phase.as_str() {
        "dawn" => ("#f6b89e", "#fde4cf", "#ffd166"),
        "dusk" => ("#5a4e7c", "#f09a7e", "#ffbe76"),
        "night" => ("#101935", "#243b55", "#f4f1de"),
        _ => ("#89c2d9", "#e0f2f7", "#ffd166"),
    };
    let mut svg = String::with_capacity(1400);
    let _ = write!(
        svg,
        "<svg class=\"holm-diorama-svg\" viewBox=\"0 0 360 180\" width=\"360\" height=\"180\" role=\"img\" aria-label=\"living diorama\"><rect width=\"360\" height=\"180\" fill=\"{sky_bot}\"/><rect width=\"360\" height=\"96\" fill=\"{sky_top}\" opacity=\"0.65\"/>"
    );
    if state.day_phase == "night" {
        svg.push_str("<circle cx=\"60\" cy=\"32\" r=\"1.5\" fill=\"#fff\"/><circle cx=\"145\" cy=\"24\" r=\"1.3\" fill=\"#fff\"/><circle cx=\"230\" cy=\"38\" r=\"1.6\" fill=\"#fff\"/><circle cx=\"312\" cy=\"22\" r=\"1.2\" fill=\"#fff\"/>");
    }
    let _ = write!(
        svg,
        "<circle cx=\"288\" cy=\"44\" r=\"18\" fill=\"{sun_col}\"/>"
    );
    if matches!(state.weather.as_str(), "cloudy" | "rainy") {
        svg.push_str("<g fill=\"#cbd5e1\" opacity=\"0.85\"><ellipse cx=\"104\" cy=\"44\" rx=\"28\" ry=\"12\"/><ellipse cx=\"124\" cy=\"40\" rx=\"22\" ry=\"11\"/></g>");
    }
    if state.weather == "rainy" {
        svg.push_str("<path d=\"M88 60l-5 16M106 62l-5 16M124 60l-5 16M140 62l-5 16\" stroke=\"#64748b\" stroke-width=\"1.6\" stroke-linecap=\"round\"/>");
    }
    // Layered terrain
    svg.push_str("<path d=\"M0 128 Q90 98 190 126 T360 118 V180 H0 Z\" fill=\"#5b8a72\"/><path d=\"M0 144 Q110 124 220 146 T360 138 V180 H0 Z\" fill=\"#3f6a54\"/>");
    // Foliage scaled by flourish_level (0..=4)
    let trees = usize::from(state.flourish_level.min(4));
    const TREE_XS: [i32; 4] = [64, 108, 250, 294];
    for tx in TREE_XS.iter().take(trees) {
        let _ = write!(
            svg,
            "<rect x=\"{}\" y=\"122\" width=\"5\" height=\"18\" fill=\"#5c4033\"/><circle cx=\"{}\" cy=\"116\" r=\"14\" fill=\"#2d5a3f\"/>",
            tx - 2,
            tx
        );
    }
    // Cottage / Lighthouse
    svg.push_str("<rect x=\"162\" y=\"96\" width=\"34\" height=\"42\" rx=\"2\" fill=\"#f5f1e6\" stroke=\"#3f4e4f\" stroke-width=\"1.5\"/><polygon points=\"156,98 179,76 202,98\" fill=\"#a84432\"/>");
    if state.beacon_lit {
        svg.push_str("<polygon points=\"196,86 278,62 278,108\" fill=\"#ffd166\" opacity=\"0.28\"/><rect x=\"174\" y=\"108\" width=\"10\" height=\"12\" rx=\"1\" fill=\"#ffd166\"/>");
    } else {
        svg.push_str(
            "<rect x=\"174\" y=\"108\" width=\"10\" height=\"12\" rx=\"1\" fill=\"#64748b\"/>",
        );
    }
    svg.push_str("</svg>");
    svg
}

/// Renders static offline HTML preview for `CreativeCanvas` (`moodboard` & `native_sketch`).
/// Strictly enforces `overflow: hidden` (INV-11) and never leaks `base_attachment_id` in template mode.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn render_creative_canvas_html(
    canvas_kind: CreativeCanvasKind,
    title: Option<&str>,
    data_ref: Option<&str>,
    caption_field: Option<&str>,
    x_field: Option<&str>,
    y_field: Option<&str>,
    angle_field: Option<&str>,
    sticker_field: Option<&str>,
    has_base_image: bool,
    is_template_mode: bool,
    evaluated: &EvaluatedQueries,
    locale: HtmlLocale,
) -> String {
    match canvas_kind {
        CreativeCanvasKind::Moodboard => {
            let heading = title.unwrap_or(if locale == HtmlLocale::En {
                "Moodboard"
            } else {
                "灵感拼贴板"
            });
            let rows = data_ref
                .map(|r| extract_query_rows(r, evaluated))
                .unwrap_or(&[]);
            let mut cards = String::new();
            for (i, row) in rows.iter().take(12).enumerate() {
                let caption = caption_field
                    .and_then(|f| row.get(f))
                    .map(holm_value_to_string)
                    .unwrap_or_default();
                let x = x_field
                    .and_then(|f| row.get(f))
                    .and_then(holm_value_to_f64)
                    .unwrap_or(0.14 + (i % 4) as f64 * 0.22)
                    .clamp(0.0, 1.0);
                let y = y_field
                    .and_then(|f| row.get(f))
                    .and_then(holm_value_to_f64)
                    .unwrap_or(0.16 + (i / 4) as f64 * 0.28)
                    .clamp(0.0, 1.0);
                let angle = angle_field
                    .and_then(|f| row.get(f))
                    .and_then(holm_value_to_f64)
                    .unwrap_or(((i % 5) as f64 - 2.0) * 2.2)
                    .clamp(-6.0, 6.0);
                let sticker = sticker_field
                    .and_then(|f| row.get(f))
                    .map(holm_value_to_string)
                    .and_then(|id| render_sticker_svg(&id))
                    .unwrap_or_default();
                let _ = write!(
                    cards,
                    "<figure class=\"holm-mb-card\" data-mb-x=\"{x:.3}\" data-mb-y=\"{y:.3}\" data-mb-angle=\"{angle:.1}\"><span class=\"holm-mb-tape\" aria-hidden=\"true\"></span><div class=\"holm-mb-frame\">{sticker}</div><figcaption>{}</figcaption></figure>",
                    escape_html(&caption)
                );
            }
            format!(
                "<section class=\"holm-section holm-moodboard\" data-primitive=\"moodboard\"><h3 class=\"holm-section-title\">{}</h3><div class=\"holm-mb-board\">{cards}</div></section>",
                escape_html(heading)
            )
        }
        CreativeCanvasKind::NativeSketch => {
            let heading = title.unwrap_or(if locale == HtmlLocale::En {
                "Sketch Pad"
            } else {
                "手绘批注板"
            });
            let note = if has_base_image && !is_template_mode {
                if locale == HtmlLocale::En {
                    "Annotated sketch (open in Holm App to draw)"
                } else {
                    "含底图手绘批注（请在 Holm App 内继续绘制）"
                }
            } else if locale == HtmlLocale::En {
                "Read-only sketch preview · Open in Holm App to draw"
            } else {
                "手绘板只读预览 · 打开 Holm App 可继续涂鸦"
            };
            format!(
                "<section class=\"holm-section holm-sketch\" data-primitive=\"native_sketch\"><div class=\"holm-sketch-head\"><h3 class=\"holm-section-title\">{}</h3><span class=\"holm-badge\">{}</span></div><div class=\"holm-sketch-pad pat-grid\"><span class=\"holm-sketch-note\">{}</span></div></section>",
                escape_html(heading),
                escape_html(if locale == HtmlLocale::En { "6 Inks · 3 Tips" } else { "6 墨色 · 3 笔粗" }),
                escape_html(note)
            )
        }
    }
}

/// Renders `LayoutFrame` (`bento_grid`, `tabs`, `carousel`, `view_lens`).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn render_layout_frame_html(
    frame_id: &str,
    frame_kind: LayoutFrameKind,
    columns: Option<u8>,
    tabs: &[FrameTabSpec],
    lenses: &[ViewLensSpec],
    snap: bool,
    data_ref: Option<&str>,
    card_layout: Option<&MicroAtomNode>,
    children_html: &[String],
    evaluated: &EvaluatedQueries,
    clock: EvalClock,
) -> String {
    match frame_kind {
        LayoutFrameKind::BentoGrid => {
            let cols = columns.unwrap_or(2).clamp(2, 4);
            let mut out = format!(
                "<div class=\"holm-bento-grid bento-cols-{cols}\" data-primitive=\"bento_grid\">"
            );
            for child in children_html {
                out.push_str(child);
            }
            out.push_str("</div>");
            out
        }
        LayoutFrameKind::Tabs => {
            let grp = escape_html(frame_id);
            let mut btns = String::new();
            let mut panels = String::new();
            for (i, tab) in tabs.iter().enumerate() {
                let active = i == 0;
                let pressed = if active { "true" } else { "false" };
                let hidden = if active { "" } else { " hidden" };
                let _ = write!(
                    btns,
                    "<button type=\"button\" class=\"holm-tab-btn\" role=\"tab\" data-holm-tab-grp=\"{grp}\" data-holm-tab-idx=\"{i}\" aria-selected=\"{pressed}\">{}</button>",
                    escape_html(&tab.label)
                );
                let body = children_html.get(i).map(String::as_str).unwrap_or("");
                let _ = write!(
                    panels,
                    "<div class=\"holm-tab-panel\" role=\"tabpanel\" data-holm-tab-panel=\"{grp}\" data-holm-tab-idx=\"{i}\"{hidden}>{body}</div>"
                );
            }
            format!(
                "<div class=\"holm-tabs\" data-primitive=\"tabs\"><div class=\"holm-tabs-bar\" role=\"tablist\">{btns}</div>{panels}</div>"
            )
        }
        LayoutFrameKind::Carousel => {
            let snap_cls = if snap { " is-snap" } else { "" };
            let mut out =
                format!("<div class=\"holm-carousel{snap_cls}\" data-primitive=\"carousel\">");
            if let (Some(atom), Some(dr)) = (card_layout, data_ref) {
                for row in extract_query_rows(dr, evaluated).iter().take(20) {
                    out.push_str("<div class=\"holm-carousel-item\">");
                    out.push_str(&render_micro_atom_html(atom, Some(row), evaluated, clock));
                    out.push_str("</div>");
                }
            } else {
                for child in children_html {
                    out.push_str("<div class=\"holm-carousel-item\">");
                    out.push_str(child);
                    out.push_str("</div>");
                }
            }
            out.push_str("</div>");
            out
        }
        LayoutFrameKind::ViewLens => {
            let grp = escape_html(frame_id);
            let rows = data_ref
                .map(|r| extract_query_rows(r, evaluated))
                .unwrap_or(&[]);
            let mut btns = String::new();
            let mut panels = String::new();
            for (i, lens) in lenses.iter().enumerate() {
                let active = i == 0;
                let pressed = if active { "true" } else { "false" };
                let hidden = if active { "" } else { " hidden" };
                let _ = write!(
                    btns,
                    "<button type=\"button\" class=\"holm-lens-btn\" data-holm-lens-grp=\"{grp}\" data-holm-lens-idx=\"{i}\" aria-pressed=\"{pressed}\">{}</button>",
                    escape_html(&lens.label)
                );
                let body = render_lens_projection(lens, rows, card_layout, evaluated, clock);
                let _ = write!(
                    panels,
                    "<div class=\"holm-lens-panel\" data-holm-lens-panel=\"{grp}\" data-holm-lens-idx=\"{i}\" data-lens-mode=\"{}\"{hidden}>{body}</div>",
                    lens_mode_str(lens.mode)
                );
            }
            format!(
                "<div class=\"holm-view-lens\" data-primitive=\"view_lens\"><div class=\"holm-lens-bar\" role=\"group\">{btns}</div>{panels}</div>"
            )
        }
    }
}

const fn lens_mode_str(m: ViewLensMode) -> &'static str {
    match m {
        ViewLensMode::Kanban => "kanban",
        ViewLensMode::Quadrant => "quadrant",
        ViewLensMode::Shelf => "shelf",
        ViewLensMode::Timeline => "timeline",
        ViewLensMode::List => "list",
    }
}

fn render_lens_projection(
    lens: &ViewLensSpec,
    rows: &[BTreeMap<String, HolmValue>],
    card_layout: Option<&MicroAtomNode>,
    evaluated: &EvaluatedQueries,
    clock: EvalClock,
) -> String {
    if rows.is_empty() {
        return String::from(
            "<div class=\"holm-empty\"><div class=\"holm-empty-subtitle\">—</div></div>",
        );
    }
    let item_title = |r: &BTreeMap<String, HolmValue>| -> String {
        if let Some(tpl) = lens.title.as_deref() {
            resolve_item_template_str(tpl, Some(r))
        } else {
            r.values()
                .next()
                .map(holm_value_to_string)
                .unwrap_or_default()
        }
    };
    let mut out = format!(
        "<div class=\"holm-lens-grid mode-{}\">",
        lens_mode_str(lens.mode)
    );
    match lens.mode {
        ViewLensMode::Kanban => {
            let mut groups: BTreeMap<String, Vec<&BTreeMap<String, HolmValue>>> = BTreeMap::new();
            let gf = lens.group_field.as_deref().unwrap_or("status");
            for r in rows {
                let k = r
                    .get(gf)
                    .map(holm_value_to_string)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "—".to_string());
                groups.entry(k).or_default().push(r);
            }
            for (col, items) in groups {
                let _ = write!(
                    out,
                    "<div class=\"holm-lens-col\"><div class=\"holm-lens-col-hd\">{}</div>",
                    escape_html(&col)
                );
                for r in items {
                    if let Some(atom) = card_layout {
                        out.push_str(&render_micro_atom_html(atom, Some(r), evaluated, clock));
                    } else {
                        let _ = write!(
                            out,
                            "<div class=\"holm-lens-card\">{}</div>",
                            escape_html(&item_title(r))
                        );
                    }
                }
                out.push_str("</div>");
            }
        }
        _ => {
            for r in rows {
                if let Some(atom) = card_layout {
                    out.push_str("<div class=\"holm-lens-card\">");
                    out.push_str(&render_micro_atom_html(atom, Some(r), evaluated, clock));
                    out.push_str("</div>");
                } else {
                    let _ = write!(
                        out,
                        "<div class=\"holm-lens-card\">{}</div>",
                        escape_html(&item_title(r))
                    );
                }
            }
        }
    }
    out.push_str("</div>");
    out
}
