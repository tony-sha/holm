use holm_ir::{ChartType, ThemeStyle, ThresholdLine, Tone};
use holm_runtime::ChartPoint;

use crate::security::{escape_html, sanitize_finite, tone_class};

/// Renders a pure inline SVG chart for any of the 5 Holm chart types (`bar`, `line`, `area`, `pie`, `horizontal_bar`).
///
/// Uses [`ThemeStyle::Native`] styling for backwards compatibility.
#[must_use]
pub fn render_chart_html(
    chart_type: ChartType,
    title: Option<&str>,
    y_label: Option<&str>,
    threshold_line: Option<&ThresholdLine>,
    tone: Option<Tone>,
    points: &[ChartPoint],
    empty_label: &str,
) -> String {
    render_chart_html_with_theme(
        chart_type,
        title,
        y_label,
        threshold_line,
        tone,
        points,
        empty_label,
        ThemeStyle::Native,
        0,
    )
}

/// Renders a pure inline SVG chart styled deterministically for the given [`ThemeStyle`].
///
/// Guarantees finite coordinates, escaped labels, `tabular-nums`, generous margins preventing
/// tick/legend overlap, zero external URLs, and native `<title>` hover tooltips.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn render_chart_html_with_theme(
    chart_type: ChartType,
    title: Option<&str>,
    y_label: Option<&str>,
    threshold_line: Option<&ThresholdLine>,
    tone: Option<Tone>,
    points: &[ChartPoint],
    empty_label: &str,
    theme_style: ThemeStyle,
    chart_uid: u32,
) -> String {
    let mut out = String::new();
    let t_class = tone_class(tone);
    out.push_str(&format!("<div class=\"holm-chart-card {t_class}\">"));

    if title.is_some() || y_label.is_some() {
        out.push_str("<div class=\"holm-chart-head\">");
        if let Some(t) = title {
            out.push_str(&format!(
                "<span class=\"holm-chart-title\">{}</span>",
                escape_html(t)
            ));
        } else {
            out.push_str("<span></span>");
        }
        if let Some(u) = y_label {
            out.push_str(&format!(
                "<span class=\"holm-chart-unit\">{}</span>",
                escape_html(u)
            ));
        }
        out.push_str("</div>");
    }

    if points.is_empty() {
        out.push_str(&format!(
            "<div class=\"holm-empty\"><div class=\"holm-empty-subtitle\">{}</div></div>",
            escape_html(empty_label)
        ));
        out.push_str("</div>");
        return out;
    }

    let svg = match chart_type {
        ChartType::Bar => render_bar_svg(points, threshold_line, y_label, theme_style, chart_uid),
        ChartType::Line => render_line_or_area_svg(
            points,
            threshold_line,
            false,
            y_label,
            theme_style,
            chart_uid,
        ),
        ChartType::Area => render_line_or_area_svg(
            points,
            threshold_line,
            true,
            y_label,
            theme_style,
            chart_uid,
        ),
        ChartType::Pie => render_pie_html(points, y_label, theme_style, chart_uid),
        ChartType::HorizontalBar => {
            render_horizontal_bar_svg(points, threshold_line, y_label, theme_style, chart_uid)
        }
    };
    out.push_str(&svg);
    out.push_str("</div>");
    out
}

/// Emits monochrome SVG `<pattern>` hatch definitions scoped by `uid` for `ThemeStyle::EinkMono`.
fn eink_hatch_defs(uid: u32) -> String {
    format!(
        "<defs>\
<pattern id=\"holm-eink-{uid}-0\" width=\"6\" height=\"6\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\"><rect width=\"6\" height=\"6\" fill=\"var(--bg-card)\"/><line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"6\" stroke=\"var(--text-primary)\" stroke-width=\"2\"/></pattern>\
<pattern id=\"holm-eink-{uid}-1\" width=\"6\" height=\"6\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(-45)\"><rect width=\"6\" height=\"6\" fill=\"var(--bg-card)\"/><line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"6\" stroke=\"var(--text-primary)\" stroke-width=\"1.6\"/></pattern>\
<pattern id=\"holm-eink-{uid}-2\" width=\"6\" height=\"6\" patternUnits=\"userSpaceOnUse\"><rect width=\"6\" height=\"6\" fill=\"var(--bg-card)\"/><path d=\"M0 0L6 6M6 0L0 6\" stroke=\"var(--text-primary)\" stroke-width=\"1.1\"/></pattern>\
<pattern id=\"holm-eink-{uid}-3\" width=\"6\" height=\"4\" patternUnits=\"userSpaceOnUse\"><rect width=\"6\" height=\"4\" fill=\"var(--bg-card)\"/><line x1=\"0\" y1=\"2\" x2=\"6\" y2=\"2\" stroke=\"var(--text-primary)\" stroke-width=\"1.4\"/></pattern>\
</defs>"
    )
}

fn eink_pattern_fill(uid: u32, idx: usize) -> String {
    match idx % 5 {
        0 => format!("url(#holm-eink-{uid}-0)"),
        1 => "var(--text-primary)".to_string(),
        2 => format!("url(#holm-eink-{uid}-1)"),
        3 => format!("url(#holm-eink-{uid}-2)"),
        _ => format!("url(#holm-eink-{uid}-3)"),
    }
}

fn bento_area_gradient_defs(uid: u32) -> String {
    format!(
        "<defs><linearGradient id=\"holm-bento-grad-{uid}\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop offset=\"0%\" stop-color=\"var(--tone-fg, var(--accent))\" stop-opacity=\"0.38\"/><stop offset=\"100%\" stop-color=\"var(--tone-fg, var(--accent))\" stop-opacity=\"0.03\"/></linearGradient></defs>"
    )
}

fn format_number(val: f64) -> String {
    let v = sanitize_finite(val);
    if v.abs() >= 100.0 || (v - v.round()).abs() < 1e-6 {
        format!("{v:.0}")
    } else if (v * 10.0 - (v * 10.0).round()).abs() < 1e-6 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

fn compute_nice_max(max_val: f64) -> f64 {
    let safe = sanitize_finite(max_val).max(0.0);
    if safe <= 0.0 {
        return 10.0;
    }
    let exp = safe.log10().floor();
    let base = 10f64.powf(exp);
    let frac = safe / base;
    let nice = if frac <= 1.0 {
        1.0
    } else if frac <= 2.0 {
        2.0
    } else if frac <= 2.5 {
        2.5
    } else if frac <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * base
}

fn x_label_stride(count: usize, plot_width: f64) -> usize {
    if count == 0 {
        return 1;
    }
    let max_labels = (plot_width / 62.0).floor().max(2.0) as usize;
    count.div_ceil(max_labels).max(1)
}

fn compact_axis_label(text: &str) -> String {
    let bytes = text.as_bytes();
    if bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return text[5..].to_string();
    }
    truncate_chars(text, 10)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    s.push('…');
    s
}

fn chart_max_y(points: &[ChartPoint], threshold: Option<&ThresholdLine>) -> f64 {
    let mut m = 0.0f64;
    for p in points {
        let v = sanitize_finite(p.y);
        if v > m {
            m = v;
        }
    }
    if let Some(th) = threshold {
        let tv = sanitize_finite(th.value);
        if tv > m {
            m = tv;
        }
    }
    compute_nice_max(m * 1.08)
}

fn render_y_grid_and_ticks(left: f64, top: f64, plot_w: f64, plot_h: f64, max_y: f64) -> String {
    let mut s = String::new();
    let ticks = 4usize;
    for i in 0..=ticks {
        let ratio = i as f64 / ticks as f64;
        let y = sanitize_finite(top + plot_h * (1.0 - ratio));
        let val = max_y * ratio;
        let dash = if i == 0 {
            ""
        } else {
            " stroke-dasharray=\"3 3\""
        };
        s.push_str(&format!(
            "<line x1=\"{left:.1}\" y1=\"{y:.1}\" x2=\"{x2:.1}\" y2=\"{y:.1}\" stroke=\"var(--grid-line)\" stroke-width=\"1\"{dash}/>",
            x2 = left + plot_w
        ));
        s.push_str(&format!(
            "<text x=\"{tx:.1}\" y=\"{ty:.1}\" text-anchor=\"end\" font-size=\"10\" fill=\"var(--text-tertiary)\">{lbl}</text>",
            tx = left - 8.0,
            ty = y + 3.5,
            lbl = escape_html(&format_number(val))
        ));
    }
    s
}

fn render_horizontal_threshold(
    left: f64,
    top: f64,
    plot_w: f64,
    plot_h: f64,
    max_y: f64,
    threshold: &ThresholdLine,
) -> String {
    let val = sanitize_finite(threshold.value);
    if max_y <= 0.0 || val < 0.0 {
        return String::new();
    }
    let ratio = (val / max_y).clamp(0.0, 1.0);
    let y = sanitize_finite(top + plot_h * (1.0 - ratio));
    let color = match threshold.tone {
        Some(Tone::Danger) => "var(--tone-danger)",
        Some(Tone::Positive) => "var(--tone-positive)",
        Some(Tone::Accent) => "var(--accent)",
        _ => "var(--tone-warning)",
    };
    let mut s = format!(
        "<line x1=\"{left:.1}\" y1=\"{y:.1}\" x2=\"{x2:.1}\" y2=\"{y:.1}\" stroke=\"{color}\" stroke-width=\"1.4\" stroke-dasharray=\"5 4\"/>",
        x2 = left + plot_w
    );
    if let Some(label) = threshold.label.as_deref().filter(|l| !l.is_empty()) {
        let display_label = truncate_chars(label, 24);
        // Estimate pill width generously for mixed CJK / Latin text so text never clips.
        let estimated_text_w: f64 = display_label
            .chars()
            .map(|ch| if ch.is_ascii() { 6.2 } else { 11.0 })
            .sum();
        let pill_w = (estimated_text_w + 14.0).clamp(42.0, plot_w);
        let pill_h = 17.0;
        let pill_x = left + plot_w - pill_w;
        // Always place the pill cleanly above the dashed line unless near the very top edge.
        let pill_y = if y - pill_h - 4.0 < 2.0 {
            y + 5.0
        } else {
            y - pill_h - 4.0
        };
        let text_x = pill_x + pill_w / 2.0;
        let text_y = pill_y + 12.0;
        s.push_str(&format!(
            "<rect x=\"{pill_x:.1}\" y=\"{pill_y:.1}\" width=\"{pill_w:.1}\" height=\"{pill_h:.1}\" rx=\"8.5\" ry=\"8.5\" fill=\"var(--bg-card)\" fill-opacity=\"0.94\" stroke=\"{color}\" stroke-opacity=\"0.42\" stroke-width=\"0.9\"/>"
        ));
        s.push_str(&format!(
            "<text x=\"{text_x:.1}\" y=\"{text_y:.1}\" text-anchor=\"middle\" font-size=\"10\" font-weight=\"600\" fill=\"{color}\">{text}</text>",
            text = escape_html(&display_label)
        ));
    }
    s
}

fn render_bar_svg(
    points: &[ChartPoint],
    threshold: Option<&ThresholdLine>,
    y_label: Option<&str>,
    theme_style: ThemeStyle,
    chart_uid: u32,
) -> String {
    let width = 560.0;
    let height = 230.0;
    let left = 46.0;
    let right = 18.0;
    let top = 28.0;
    let bottom = 36.0;
    let plot_w = width - left - right;
    let plot_h = height - top - bottom;
    let max_y = chart_max_y(points, threshold);
    let count = points.len();
    let step = plot_w / count as f64;
    let width_ratio = match theme_style {
        ThemeStyle::CyberTelemetry => 0.42,
        ThemeStyle::SwissBrutal => 0.68,
        _ => 0.62,
    };
    let bar_w = (step * width_ratio).clamp(5.0, 44.0);
    let stride = x_label_stride(count, plot_w);
    let unit = y_label.unwrap_or("");
    let rx = match theme_style {
        ThemeStyle::EditorialPaper
        | ThemeStyle::SwissBrutal
        | ThemeStyle::EinkMono
        | ThemeStyle::RetroArcade
        | ThemeStyle::BlueprintArch => 0.0,
        ThemeStyle::CyberTelemetry | ThemeStyle::FilmStudio => 1.0,
        ThemeStyle::BentoGlass | ThemeStyle::WarmClay => (bar_w / 2.0).min(12.0),
        ThemeStyle::WashiJournal | ThemeStyle::BotanicalZen => 3.0,
        ThemeStyle::Native => 4.0,
    };

    let mut s = format!(
        "<svg class=\"holm-chart-svg\" viewBox=\"0 0 {width:.0} {height:.0}\" role=\"img\" aria-label=\"Bar chart\">"
    );
    if theme_style == ThemeStyle::EinkMono {
        s.push_str(&eink_hatch_defs(chart_uid));
    }
    s.push_str(&render_y_grid_and_ticks(left, top, plot_w, plot_h, max_y));

    for (i, pt) in points.iter().enumerate() {
        let v = sanitize_finite(pt.y).max(0.0);
        let h = sanitize_finite((v / max_y) * plot_h).clamp(0.0, plot_h);
        let cx = left + step * (i as f64 + 0.5);
        let x = sanitize_finite(cx - bar_w / 2.0);
        let y = sanitize_finite(top + plot_h - h);
        let tip = if unit.is_empty() {
            format!("{}: {}", pt.x_label, format_number(v))
        } else {
            format!("{}: {} {}", pt.x_label, format_number(v), unit)
        };
        let (fill, stroke_attr) = match theme_style {
            ThemeStyle::SwissBrutal => (
                "var(--tone-fg, var(--accent))".to_string(),
                " stroke=\"var(--text-primary)\" stroke-width=\"1.8\"",
            ),
            ThemeStyle::RetroArcade => (
                "var(--tone-fg, var(--accent))".to_string(),
                " stroke=\"var(--text-primary)\" stroke-width=\"1.6\"",
            ),
            ThemeStyle::BlueprintArch => (
                "var(--tone-fg, var(--accent))".to_string(),
                " stroke=\"var(--accent)\" stroke-width=\"1.0\"",
            ),
            ThemeStyle::EinkMono => (
                eink_pattern_fill(chart_uid, 0),
                " stroke=\"var(--text-primary)\" stroke-width=\"1.5\"",
            ),
            _ => ("var(--tone-fg, var(--accent))".to_string(), ""),
        };
        s.push_str(&format!(
            "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{bar_w:.1}\" height=\"{h:.1}\" rx=\"{rx:.1}\" ry=\"{rx:.1}\" fill=\"{fill}\"{stroke_attr}><title>{}</title></rect>",
            escape_html(&tip)
        ));

        if i % stride == 0 || i == count - 1 {
            s.push_str(&format!(
                "<text x=\"{cx:.1}\" y=\"{ty:.1}\" text-anchor=\"middle\" font-size=\"10\" fill=\"var(--text-tertiary)\">{lbl}</text>",
                ty = height - 12.0,
                lbl = escape_html(&compact_axis_label(&pt.x_label))
            ));
        }
    }

    if let Some(th) = threshold {
        s.push_str(&render_horizontal_threshold(
            left, top, plot_w, plot_h, max_y, th,
        ));
    }
    s.push_str("</svg>");
    s
}

fn render_line_or_area_svg(
    points: &[ChartPoint],
    threshold: Option<&ThresholdLine>,
    is_area: bool,
    y_label: Option<&str>,
    theme_style: ThemeStyle,
    chart_uid: u32,
) -> String {
    let width = 560.0;
    let height = 230.0;
    let left = 46.0;
    let right = 18.0;
    let top = 28.0;
    let bottom = 36.0;
    let plot_w = width - left - right;
    let plot_h = height - top - bottom;
    let max_y = chart_max_y(points, threshold);
    let count = points.len();
    let stride = x_label_stride(count, plot_w);
    let unit = y_label.unwrap_or("");
    let aria = if is_area { "Area chart" } else { "Line chart" };

    let mut coords: Vec<(f64, f64, f64, &str)> = Vec::with_capacity(count);
    for (i, pt) in points.iter().enumerate() {
        let v = sanitize_finite(pt.y).max(0.0);
        let x = if count == 1 {
            left + plot_w / 2.0
        } else {
            left + plot_w * (i as f64 / (count - 1) as f64)
        };
        let y = sanitize_finite(top + plot_h - (v / max_y).clamp(0.0, 1.0) * plot_h);
        coords.push((x, y, v, pt.x_label.as_str()));
    }

    let mut s = format!(
        "<svg class=\"holm-chart-svg\" viewBox=\"0 0 {width:.0} {height:.0}\" role=\"img\" aria-label=\"{aria}\">"
    );
    if is_area && matches!(theme_style, ThemeStyle::BentoGlass | ThemeStyle::WarmClay) {
        s.push_str(&bento_area_gradient_defs(chart_uid));
    } else if is_area && theme_style == ThemeStyle::EinkMono {
        s.push_str(&eink_hatch_defs(chart_uid));
    }
    s.push_str(&render_y_grid_and_ticks(left, top, plot_w, plot_h, max_y));

    if coords.len() >= 2 {
        let line_pts: String = if matches!(
            theme_style,
            ThemeStyle::SwissBrutal | ThemeStyle::RetroArcade | ThemeStyle::BlueprintArch
        ) {
            // Stepped line geometry for Swiss brutalist, arcade LCD, and CAD blueprint charts.
            let mut stepped = Vec::with_capacity(coords.len() * 2);
            for (idx, (x, y, _, _)) in coords.iter().enumerate() {
                if idx > 0 {
                    let prev_y = coords[idx - 1].1;
                    stepped.push(format!("{x:.1},{prev_y:.1}"));
                }
                stepped.push(format!("{x:.1},{y:.1}"));
            }
            stepped.join(" ")
        } else {
            coords
                .iter()
                .map(|(x, y, _, _)| format!("{x:.1},{y:.1}"))
                .collect::<Vec<_>>()
                .join(" ")
        };

        if is_area {
            let baseline_y = top + plot_h;
            let first_x = coords[0].0;
            let last_x = coords[coords.len() - 1].0;
            let area_fill = match theme_style {
                ThemeStyle::BentoGlass | ThemeStyle::WarmClay => {
                    format!("fill=\"url(#holm-bento-grad-{chart_uid})\"")
                }
                ThemeStyle::EinkMono => {
                    format!("fill=\"url(#holm-eink-{chart_uid}-0)\"")
                }
                ThemeStyle::CyberTelemetry | ThemeStyle::RetroArcade => {
                    "fill=\"var(--tone-fg, var(--accent))\" fill-opacity=\"0.20\"".to_string()
                }
                ThemeStyle::WashiJournal | ThemeStyle::BotanicalZen | ThemeStyle::FilmStudio => {
                    "fill=\"var(--tone-fg, var(--accent))\" fill-opacity=\"0.16\"".to_string()
                }
                _ => "fill=\"var(--tone-fg, var(--accent))\" fill-opacity=\"0.12\"".to_string(),
            };
            s.push_str(&format!(
                "<polygon points=\"{first_x:.1},{baseline_y:.1} {line_pts} {last_x:.1},{baseline_y:.1}\" {area_fill}/>"
            ));
        }

        if matches!(
            theme_style,
            ThemeStyle::CyberTelemetry | ThemeStyle::FilmStudio
        ) {
            s.push_str(&format!(
                "<polyline points=\"{line_pts}\" fill=\"none\" stroke=\"var(--tone-fg, var(--accent))\" stroke-opacity=\"0.28\" stroke-width=\"6\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>"
            ));
        }
        let stroke_w = match theme_style {
            ThemeStyle::EditorialPaper | ThemeStyle::BlueprintArch => "1.8",
            ThemeStyle::SwissBrutal => "2.6",
            ThemeStyle::RetroArcade | ThemeStyle::WarmClay => "2.4",
            ThemeStyle::EinkMono
            | ThemeStyle::CyberTelemetry
            | ThemeStyle::FilmStudio
            | ThemeStyle::WashiJournal
            | ThemeStyle::BotanicalZen => "2.0",
            _ => "2.2",
        };
        let join = if matches!(
            theme_style,
            ThemeStyle::SwissBrutal | ThemeStyle::RetroArcade | ThemeStyle::BlueprintArch
        ) {
            "miter"
        } else {
            "round"
        };
        let cap = if matches!(
            theme_style,
            ThemeStyle::SwissBrutal | ThemeStyle::RetroArcade | ThemeStyle::BlueprintArch
        ) {
            "square"
        } else {
            "round"
        };
        s.push_str(&format!(
            "<polyline points=\"{line_pts}\" fill=\"none\" stroke=\"var(--tone-fg, var(--accent))\" stroke-width=\"{stroke_w}\" stroke-linejoin=\"{join}\" stroke-linecap=\"{cap}\"/>"
        ));
    }

    for (i, (x, y, v, lbl)) in coords.iter().enumerate() {
        let tip = if unit.is_empty() {
            format!("{lbl}: {}", format_number(*v))
        } else {
            format!("{lbl}: {} {}", format_number(*v), unit)
        };
        if theme_style == ThemeStyle::CyberTelemetry {
            s.push_str(&format!(
                "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"6.2\" fill=\"var(--tone-fg, var(--accent))\" fill-opacity=\"0.24\"/>"
            ));
            s.push_str(&format!(
                "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"3.2\" fill=\"var(--tone-fg, var(--accent))\" stroke=\"var(--bg-card)\" stroke-width=\"1.2\"><title>{}</title></circle>",
                escape_html(&tip)
            ));
        } else if matches!(
            theme_style,
            ThemeStyle::SwissBrutal | ThemeStyle::RetroArcade
        ) {
            s.push_str(&format!(
                "<rect x=\"{rx:.1}\" y=\"{ry:.1}\" width=\"7\" height=\"7\" fill=\"var(--tone-fg, var(--accent))\" stroke=\"var(--text-primary)\" stroke-width=\"1.4\"><title>{}</title></rect>",
                escape_html(&tip),
                rx = x - 3.5,
                ry = y - 3.5
            ));
        } else {
            s.push_str(&format!(
                "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"3.8\" fill=\"var(--bg-card)\" stroke=\"var(--tone-fg, var(--accent))\" stroke-width=\"2\"><title>{}</title></circle>",
                escape_html(&tip)
            ));
        }
        if i % stride == 0 || i == count - 1 {
            s.push_str(&format!(
                "<text x=\"{x:.1}\" y=\"{ty:.1}\" text-anchor=\"middle\" font-size=\"10\" fill=\"var(--text-tertiary)\">{text}</text>",
                ty = height - 12.0,
                text = escape_html(&truncate_chars(lbl, 10))
            ));
        }
    }

    if let Some(th) = threshold {
        s.push_str(&render_horizontal_threshold(
            left, top, plot_w, plot_h, max_y, th,
        ));
    }
    s.push_str("</svg>");
    s
}

fn render_pie_html(
    points: &[ChartPoint],
    y_label: Option<&str>,
    theme_style: ThemeStyle,
    chart_uid: u32,
) -> String {
    const COLORS: [&str; 7] = [
        "var(--pie-1)",
        "var(--pie-2)",
        "var(--pie-3)",
        "var(--pie-4)",
        "var(--pie-5)",
        "var(--pie-6)",
        "var(--pie-7)",
    ];
    let positive: Vec<(&ChartPoint, f64)> = points
        .iter()
        .map(|p| (p, sanitize_finite(p.y).max(0.0)))
        .filter(|(_, v)| *v > 0.0)
        .collect();
    let total: f64 = positive.iter().map(|(_, v)| *v).sum();
    let unit = y_label.unwrap_or("");

    let mut out = String::from("<div class=\"holm-pie-wrap\">");
    out.push_str("<svg class=\"holm-chart-svg\" viewBox=\"0 0 200 200\" role=\"img\" aria-label=\"Pie chart\">");
    if theme_style == ThemeStyle::EinkMono {
        out.push_str(&eink_hatch_defs(chart_uid));
    }

    let cx = 100.0;
    let cy = 100.0;
    let r = 82.0;
    let inner_r = match theme_style {
        ThemeStyle::SwissBrutal | ThemeStyle::RetroArcade => 0.0,
        ThemeStyle::EditorialPaper | ThemeStyle::WashiJournal => 40.0,
        ThemeStyle::CyberTelemetry | ThemeStyle::BlueprintArch => 56.0,
        ThemeStyle::EinkMono => 42.0,
        ThemeStyle::BentoGlass | ThemeStyle::WarmClay => 50.0,
        ThemeStyle::FilmStudio | ThemeStyle::BotanicalZen => 48.0,
        ThemeStyle::Native => 46.0,
    };
    let slice_stroke = match theme_style {
        ThemeStyle::SwissBrutal | ThemeStyle::EinkMono => "var(--text-primary)",
        _ => "var(--bg-card)",
    };
    let slice_stroke_w = match theme_style {
        ThemeStyle::SwissBrutal => "2.2",
        ThemeStyle::BentoGlass => "2.5",
        ThemeStyle::EinkMono => "1.5",
        _ => "1.5",
    };

    if total <= 0.0 || positive.is_empty() {
        out.push_str(&format!(
            "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" fill=\"var(--bg-subtle)\"/>"
        ));
    } else if positive.len() == 1 {
        let (pt, v) = positive[0];
        let tip = if unit.is_empty() {
            format!("{}: {} (100%)", pt.x_label, format_number(v))
        } else {
            format!("{}: {} {} (100%)", pt.x_label, format_number(v), unit)
        };
        let fill = if theme_style == ThemeStyle::EinkMono {
            eink_pattern_fill(chart_uid, 0)
        } else {
            COLORS[0].to_string()
        };
        out.push_str(&format!(
            "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" fill=\"{fill}\" stroke=\"{slice_stroke}\" stroke-width=\"{slice_stroke_w}\"><title>{}</title></circle>",
            escape_html(&tip)
        ));
    } else {
        let mut start_angle = -std::f64::consts::FRAC_PI_2;
        for (idx, (pt, v)) in positive.iter().enumerate() {
            let frac = v / total;
            let sweep = frac * std::f64::consts::TAU;
            let end_angle = start_angle + sweep;
            let large_arc = if sweep > std::f64::consts::PI { 1 } else { 0 };
            let x1 = sanitize_finite(cx + r * start_angle.cos());
            let y1 = sanitize_finite(cy + r * start_angle.sin());
            let x2 = sanitize_finite(cx + r * end_angle.cos());
            let y2 = sanitize_finite(cy + r * end_angle.sin());
            let color = if theme_style == ThemeStyle::EinkMono {
                eink_pattern_fill(chart_uid, idx)
            } else {
                COLORS[idx % COLORS.len()].to_string()
            };
            let pct = frac * 100.0;
            let tip = if unit.is_empty() {
                format!("{}: {} ({pct:.1}%)", pt.x_label, format_number(*v))
            } else {
                format!("{}: {} {} ({pct:.1}%)", pt.x_label, format_number(*v), unit)
            };
            out.push_str(&format!(
                "<path d=\"M {cx:.1} {cy:.1} L {x1:.2} {y1:.2} A {r:.1} {r:.1} 0 {large_arc} 1 {x2:.2} {y2:.2} Z\" fill=\"{color}\" stroke=\"{slice_stroke}\" stroke-width=\"{slice_stroke_w}\"><title>{}</title></path>",
                escape_html(&tip)
            ));
            start_angle = end_angle;
        }
    }

    if inner_r > 0.0 {
        let center_stroke = if theme_style == ThemeStyle::EinkMono {
            " stroke=\"var(--text-primary)\" stroke-width=\"1.5\""
        } else {
            ""
        };
        out.push_str(&format!(
            "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{inner_r:.1}\" fill=\"var(--bg-card)\"{center_stroke}/>"
        ));
        out.push_str(&format!(
            "<text x=\"{cx:.1}\" y=\"{ty:.1}\" text-anchor=\"middle\" font-size=\"18\" font-weight=\"650\" fill=\"var(--text-primary)\">{tot}</text>",
            ty = cy + 4.0,
            tot = escape_html(&format_number(total))
        ));
        if !unit.is_empty() {
            out.push_str(&format!(
                "<text x=\"{cx:.1}\" y=\"{ty:.1}\" text-anchor=\"middle\" font-size=\"10\" fill=\"var(--text-tertiary)\">{u}</text>",
                ty = cy + 19.0,
                u = escape_html(&truncate_chars(unit, 10))
            ));
        }
    }
    out.push_str("</svg>");

    out.push_str("<ul class=\"holm-pie-legend\">");
    for (idx, (pt, v)) in positive.iter().enumerate() {
        let swatch_idx = idx % COLORS.len();
        let pct = if total > 0.0 {
            (*v / total) * 100.0
        } else {
            0.0
        };
        let val_str = if unit.is_empty() {
            format!("{} · {pct:.1}%", format_number(*v))
        } else {
            format!("{} {unit} · {pct:.1}%", format_number(*v))
        };
        out.push_str(&format!(
            "<li class=\"holm-pie-legend-item\"><span class=\"holm-pie-swatch pie-swatch-{swatch_idx}\"></span><span class=\"holm-pie-name\">{}</span><span class=\"holm-pie-val\">{}</span></li>",
            escape_html(&pt.x_label),
            escape_html(&val_str)
        ));
    }
    out.push_str("</ul></div>");
    out
}

fn render_horizontal_bar_svg(
    points: &[ChartPoint],
    threshold: Option<&ThresholdLine>,
    y_label: Option<&str>,
    theme_style: ThemeStyle,
    chart_uid: u32,
) -> String {
    let width = 560.0;
    let row_h = 34.0;
    let top = 16.0;
    let bottom = 26.0;
    let height = top + bottom + (points.len() as f64) * row_h;
    let left = 112.0;
    let right = 68.0;
    let plot_w = width - left - right;
    let plot_h = height - top - bottom;
    let max_val = chart_max_y(points, threshold);
    let unit = y_label.unwrap_or("");
    let bar_h = match theme_style {
        ThemeStyle::CyberTelemetry => 12.0,
        _ => 18.0,
    };
    let rx = match theme_style {
        ThemeStyle::EditorialPaper
        | ThemeStyle::SwissBrutal
        | ThemeStyle::EinkMono
        | ThemeStyle::RetroArcade
        | ThemeStyle::BlueprintArch => 0.0,
        ThemeStyle::CyberTelemetry | ThemeStyle::FilmStudio => 1.0,
        ThemeStyle::BentoGlass | ThemeStyle::WarmClay => 9.0,
        ThemeStyle::WashiJournal | ThemeStyle::BotanicalZen => 3.0,
        ThemeStyle::Native => 5.0,
    };

    let mut s = format!(
        "<svg class=\"holm-chart-svg\" viewBox=\"0 0 {width:.0} {height:.0}\" role=\"img\" aria-label=\"Horizontal bar chart\">"
    );
    if theme_style == ThemeStyle::EinkMono {
        s.push_str(&eink_hatch_defs(chart_uid));
    }

    for (i, pt) in points.iter().enumerate() {
        let v = sanitize_finite(pt.y).max(0.0);
        let y_mid = top + (i as f64 + 0.5) * row_h;
        let bar_y = y_mid - bar_h / 2.0;
        let bar_w = sanitize_finite((v / max_val) * plot_w).clamp(0.0, plot_w);
        let tip = if unit.is_empty() {
            format!("{}: {}", pt.x_label, format_number(v))
        } else {
            format!("{}: {} {}", pt.x_label, format_number(v), unit)
        };
        let (fill, stroke_attr) = match theme_style {
            ThemeStyle::SwissBrutal => (
                "var(--tone-fg, var(--accent))".to_string(),
                " stroke=\"var(--text-primary)\" stroke-width=\"1.8\"",
            ),
            ThemeStyle::RetroArcade => (
                "var(--tone-fg, var(--accent))".to_string(),
                " stroke=\"var(--text-primary)\" stroke-width=\"1.6\"",
            ),
            ThemeStyle::BlueprintArch => (
                "var(--tone-fg, var(--accent))".to_string(),
                " stroke=\"var(--accent)\" stroke-width=\"1.0\"",
            ),
            ThemeStyle::EinkMono => (
                eink_pattern_fill(chart_uid, 0),
                " stroke=\"var(--text-primary)\" stroke-width=\"1.5\"",
            ),
            _ => ("var(--tone-fg, var(--accent))".to_string(), ""),
        };

        s.push_str(&format!(
            "<text x=\"{lx:.1}\" y=\"{ty:.1}\" text-anchor=\"end\" font-size=\"12\" fill=\"var(--text-secondary)\">{lbl}</text>",
            lx = left - 10.0,
            ty = y_mid + 4.0,
            lbl = escape_html(&truncate_chars(&pt.x_label, 14))
        ));
        s.push_str(&format!(
            "<rect x=\"{left:.1}\" y=\"{bar_y:.1}\" width=\"{plot_w:.1}\" height=\"{bar_h:.1}\" rx=\"{rx:.1}\" fill=\"var(--bg-subtle)\"/>"
        ));
        s.push_str(&format!(
            "<rect x=\"{left:.1}\" y=\"{bar_y:.1}\" width=\"{bar_w:.1}\" height=\"{bar_h:.1}\" rx=\"{rx:.1}\" fill=\"{fill}\"{stroke_attr}><title>{}</title></rect>",
            escape_html(&tip)
        ));
        s.push_str(&format!(
            "<text x=\"{vx:.1}\" y=\"{ty:.1}\" text-anchor=\"start\" font-size=\"11\" font-weight=\"600\" fill=\"var(--text-primary)\">{val}</text>",
            vx = left + plot_w + 8.0,
            ty = y_mid + 4.0,
            val = escape_html(&format_number(v))
        ));
    }

    if let Some(th) = threshold {
        let tv = sanitize_finite(th.value);
        if max_val > 0.0 && tv >= 0.0 {
            let tx = sanitize_finite(left + (tv / max_val).clamp(0.0, 1.0) * plot_w);
            let color = match th.tone {
                Some(Tone::Danger) => "var(--tone-danger)",
                Some(Tone::Positive) => "var(--tone-positive)",
                Some(Tone::Accent) => "var(--accent)",
                _ => "var(--tone-warning)",
            };
            s.push_str(&format!(
                "<line x1=\"{tx:.1}\" y1=\"{top:.1}\" x2=\"{tx:.1}\" y2=\"{y2:.1}\" stroke=\"{color}\" stroke-width=\"1.4\" stroke-dasharray=\"5 4\"/>",
                y2 = top + plot_h
            ));
            if let Some(label) = th.label.as_deref().filter(|l| !l.is_empty()) {
                s.push_str(&format!(
                    "<text x=\"{tx:.1}\" y=\"{ly:.1}\" text-anchor=\"middle\" font-size=\"10\" font-weight=\"600\" fill=\"{color}\">{text}</text>",
                    ly = height - 8.0,
                    text = escape_html(&truncate_chars(label, 18))
                ));
            }
        }
    }

    s.push_str("</svg>");
    s
}
