//! Pure-Rust, zero-network, XSS-safe offline HTML/CSS/SVG renderers for WS-C
//! Space & Showcase primitives (`CoverShelf`, `KanbanBoard`, `QuadrantBoard`).
//!
//! Designed as a standalone module ready to be wired into `crates/holm-html/src/lib.rs`,
//! `crates/holm-html/src/render.rs`, and `crates/holm-html/src/assets.rs`
//! (append [`SPACE_PRIMITIVES_CSS`] into `STATIC_CSS`).
//!
//! Security guarantees:
//! - Every dynamic text/attribute is escaped via [`escape_html`].
//! - Every numeric SVG coordinate passes through [`sanitize_finite`].
//! - Only allowlisted `data:image/jpeg;base64,...` URIs are accepted for inline covers.
//! - Zero external URLs, zero CDN fonts, zero inline `<script>` (column switcher uses pure CSS radios).

use std::collections::BTreeMap;

use holm_ir::{ThemeStyle, Tone};
use holm_runtime::{CoverItem, KanbanColumnMeta, KanbanItem, QuadrantPoint};

use crate::package::HtmlLocale;
use crate::security::{escape_html, sanitize_finite, tone_class};

/// Self-contained CSS rules for `CoverShelf`, `KanbanBoard`, and `QuadrantBoard`,
/// bound directly to the active theme CSS variables defined in `assets.rs`.
pub const SPACE_PRIMITIVES_CSS: &str = r#"
/* === WS-C Space & Showcase Primitives === */
.holm-cover-shelf {
  display: grid;
  gap: var(--sp-4);
  grid-template-columns: repeat(var(--shelf-cols, 3), minmax(0, 1fr));
}
@media (max-width: 720px) {
  .holm-cover-shelf {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--sp-3);
  }
}
.holm-cover-card {
  display: flex;
  flex-direction: column;
  gap: var(--sp-2);
  min-width: 0;
  color: var(--text-primary);
}
.holm-cover-frame {
  position: relative;
  aspect-ratio: 3 / 4;
  border-radius: var(--r-md);
  overflow: hidden;
  border: var(--border);
  box-shadow: var(--shadow-card);
  background: var(--bg-subtle);
  transition: transform 160ms ease, box-shadow 160ms ease;
}
.holm-cover-card:hover .holm-cover-frame {
  transform: translateY(-2px);
}
.holm-cover-frame img,
.holm-cover-frame svg {
  width: 100%;
  height: 100%;
  display: block;
  object-fit: cover;
}
.holm-cover-badge {
  position: absolute;
  top: 8px;
  right: 8px;
  padding: 2px 8px;
  border-radius: var(--r-pill);
  font-size: 11px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  background: var(--bg-elevated);
  color: var(--text-primary);
  border: var(--border);
  backdrop-filter: blur(8px);
  -webkit-backdrop-filter: blur(8px);
}
.holm-cover-progress {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 4px;
  background: rgba(0, 0, 0, 0.22);
}
.holm-cover-progress-fill {
  height: 100%;
  background: var(--accent);
}
.holm-cover-title {
  font-family: var(--font-heading);
  font-size: 14px;
  font-weight: 600;
  line-height: 1.3;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.holm-cover-subtitle {
  font-size: 12px;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
:root.theme-eink-mono .holm-cover-frame {
  box-shadow: none;
  border: 1.5px solid var(--text-primary);
}
:root.theme-swiss-brutal .holm-cover-frame {
  border-radius: 2px;
  box-shadow: 3px 3px 0 var(--text-primary);
}

.holm-kanban-wrap {
  display: flex;
  flex-direction: column;
  gap: var(--sp-3);
}
.holm-kanban-filter-input {
  position: absolute;
  opacity: 0;
  pointer-events: none;
}
.holm-kanban-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: var(--sp-2);
}
.holm-kanban-tab {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 5px 12px;
  border-radius: var(--r-pill);
  border: var(--border);
  background: var(--bg-card);
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  user-select: none;
}
.holm-kanban-tab-count {
  font-variant-numeric: tabular-nums;
  color: var(--text-tertiary);
}
.holm-kanban-lanes {
  display: flex;
  gap: var(--sp-3);
  overflow-x: auto;
  padding-bottom: var(--sp-2);
  align-items: flex-start;
}
.holm-kanban-col {
  flex: 1 0 230px;
  max-width: 340px;
  background: var(--bg-subtle);
  border: var(--border);
  border-radius: var(--r-md);
  padding: var(--sp-3);
  display: flex;
  flex-direction: column;
  gap: var(--sp-2);
}
.holm-kanban-col-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-2);
  padding-bottom: var(--sp-1);
}
.holm-kanban-col-title {
  font-family: var(--font-heading);
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}
.holm-kanban-col-count {
  font-size: 11px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  padding: 1px 8px;
  border-radius: var(--r-pill);
  background: var(--accent-soft);
  color: var(--accent);
}
.holm-kanban-card {
  background: var(--bg-card);
  border: var(--border);
  border-radius: var(--r-sm);
  padding: var(--sp-3);
  box-shadow: var(--shadow-card);
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.holm-kanban-card-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
  word-break: break-word;
}
.holm-kanban-card-sub {
  font-size: 12px;
  color: var(--text-secondary);
  word-break: break-word;
}
.holm-kanban-card-trailing {
  font-size: 11px;
  font-variant-numeric: tabular-nums;
  color: var(--text-tertiary);
  margin-top: 2px;
}
.holm-kanban-empty-col {
  font-size: 12px;
  color: var(--text-tertiary);
  padding: var(--sp-3) var(--sp-2);
  text-align: center;
  border: 1px dashed var(--grid-line);
  border-radius: var(--r-sm);
}
.holm-quadrant-card {
  background: var(--bg-card);
  border: var(--border);
  border-radius: var(--r-md);
  padding: var(--sp-4);
  box-shadow: var(--shadow-card);
}
.holm-quadrant-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--sp-2);
}
.holm-quadrant-title {
  font-family: var(--font-heading);
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}
.holm-quadrant-count {
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  color: var(--text-tertiary);
}
.holm-quadrant-svg {
  width: 100%;
  height: auto;
  display: block;
}
"#;

/// Renders a `CoverShelf` primitive as pure offline CSS/SVG HTML.
///
/// `inline_thumbs` maps valid 64-hex `attachment_id` strings to strictly validated
/// `data:image/jpeg;base64,...` URIs (for `FullArchive` exports with inline thumbnails enabled).
/// Any missing or invalid thumbnail deterministically renders an SVG typographic book/vinyl cover.
#[must_use]
pub fn render_cover_shelf_html(
    columns: u8,
    tone: Option<Tone>,
    items: &[CoverItem],
    theme_style: ThemeStyle,
    locale: HtmlLocale,
    inline_thumbs: Option<&BTreeMap<String, String>>,
    uid: u32,
) -> String {
    let t_class = tone_class(tone);
    let cols = columns.clamp(2, 5);
    let mut out = String::new();

    if items.is_empty() {
        let msg = if locale == HtmlLocale::En {
            "No covers yet"
        } else {
            "暂时还没有封面"
        };
        out.push_str(&format!(
            "<div class=\"holm-empty {t_class}\" data-primitive=\"cover_shelf\"><div class=\"holm-empty-subtitle\">{}</div></div>",
            escape_html(msg)
        ));
        return out;
    }

    out.push_str(&format!(
        "<div class=\"holm-cover-shelf {t_class}\" data-primitive=\"cover_shelf\" data-columns=\"{cols}\" style=\"--shelf-cols:{cols}\">"
    ));

    for (idx, item) in items.iter().enumerate() {
        let thumb_uri = item
            .cover_attachment_id
            .as_deref()
            .and_then(|id| inline_thumbs.and_then(|m| m.get(id)))
            .map(String::as_str)
            .filter(|uri| is_safe_jpeg_data_uri(uri));

        let artwork = match thumb_uri {
            Some(uri) => format!(
                "<img src=\"{}\" alt=\"{}\" loading=\"lazy\">",
                escape_html(uri),
                escape_html(&item.title)
            ),
            None => render_deterministic_cover_svg(
                &item.title,
                item.subtitle.as_deref(),
                &item.cover_seed,
                theme_style,
                uid.wrapping_mul(31).wrapping_add(idx as u32),
            ),
        };

        out.push_str("<article class=\"holm-cover-card\">");
        out.push_str("<div class=\"holm-cover-frame\">");
        out.push_str(&artwork);

        if let Some(badge) = item.badge.as_deref().filter(|s| !s.trim().is_empty()) {
            out.push_str(&format!(
                "<span class=\"holm-cover-badge\">{}</span>",
                escape_html(badge)
            ));
        }
        if let Some(progress) = item.progress {
            let pct = (sanitize_finite(progress).clamp(0.0, 1.0) * 100.0).round();
            out.push_str(&format!(
                "<div class=\"holm-cover-progress\" role=\"progressbar\" aria-valuenow=\"{pct:.0}\" aria-valuemin=\"0\" aria-valuemax=\"100\"><div class=\"holm-cover-progress-fill\" style=\"width:{pct:.0}%\"></div></div>"
            ));
        }
        out.push_str("</div>");

        out.push_str(&format!(
            "<div class=\"holm-cover-title\" title=\"{0}\">{0}</div>",
            escape_html(&item.title)
        ));
        if let Some(sub) = item.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
            out.push_str(&format!(
                "<div class=\"holm-cover-subtitle\" title=\"{0}\">{0}</div>",
                escape_html(sub)
            ));
        }
        out.push_str("</article>");
    }

    out.push_str("</div>");
    out
}

/// Generates a deterministic, high-craft SVG typographic book/vinyl cover with subtle spine sheen
/// or vinyl disc silhouette. Adapts to all 12 Holm themes via CSS tokens and deterministic recipes.
#[must_use]
pub fn render_deterministic_cover_svg(
    title: &str,
    subtitle: Option<&str>,
    seed: &str,
    theme_style: ThemeStyle,
    uid: u32,
) -> String {
    let hash = fnv1a_hash(seed);
    let is_mono = theme_style == ThemeStyle::EinkMono;
    let is_vinyl = ((hash >> 8) & 3) == 0
        || seed.to_ascii_lowercase().contains("vinyl")
        || title.contains("黑胶")
        || title.contains("专辑");

    let (bg_a, bg_b, fg, sub_fg, accent_bar) = if is_mono {
        (
            "var(--bg-card)",
            "var(--bg-subtle)",
            "var(--text-primary)",
            "var(--text-secondary)",
            "var(--text-primary)",
        )
    } else {
        const PALETTES: &[(&str, &str, &str, &str, &str)] = &[
            ("#1f2d3d", "#34495e", "#f7f4ee", "#d0dbe5", "#e29578"),
            ("#3d2525", "#603535", "#fbf5ee", "#e2ccc4", "#e9c46a"),
            ("#22362d", "#335244", "#f3f7f2", "#c5d9cc", "#d4a373"),
            ("#2b2640", "#413a61", "#f4f2fa", "#d3cde6", "#8ecae6"),
            ("#3c3024", "#5c4a38", "#faf4eb", "#dfd2c0", "#e07a5f"),
            ("#19323c", "#295161", "#f2f8fa", "#c4dbe3", "#f2cc8f"),
            ("#3a2736", "#583c52", "#faf2f7", "#dfcdd9", "#a3c9a8"),
            ("#2f3328", "#474f3b", "#f6f7f1", "#d3d8c7", "#d99b66"),
        ];
        PALETTES[(hash as usize) % PALETTES.len()]
    };

    let display_title = truncate_chars(title.trim(), 18);
    let display_sub = subtitle
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(s, 20));
    let monogram = first_display_char(title.trim());

    let mut svg = String::new();
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 180 240\" role=\"img\" aria-label=\"{}\">",
        escape_html(title)
    ));
    svg.push_str(&format!(
        "<defs><linearGradient id=\"hc-bg-{uid}\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"><stop offset=\"0%\" stop-color=\"{bg_a}\"/><stop offset=\"100%\" stop-color=\"{bg_b}\"/></linearGradient>\
<linearGradient id=\"hc-spine-{uid}\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\"><stop offset=\"0%\" stop-color=\"rgba(255,255,255,0.22)\"/><stop offset=\"40%\" stop-color=\"rgba(255,255,255,0.04)\"/><stop offset=\"100%\" stop-color=\"rgba(0,0,0,0.22)\"/></linearGradient></defs>"
    ));
    svg.push_str(&format!(
        "<rect width=\"180\" height=\"240\" fill=\"url(#hc-bg-{uid})\"/>"
    ));

    if is_vinyl {
        // Subtle vinyl record peeking beneath a crisp sleeve
        svg.push_str(&format!(
            "<circle cx=\"118\" cy=\"112\" r=\"62\" fill=\"rgba(0,0,0,0.34)\" stroke=\"{sub_fg}\" stroke-opacity=\"0.28\" stroke-width=\"1\"/>\
<circle cx=\"118\" cy=\"112\" r=\"46\" fill=\"none\" stroke=\"{sub_fg}\" stroke-opacity=\"0.16\" stroke-width=\"1\"/>\
<circle cx=\"118\" cy=\"112\" r=\"31\" fill=\"none\" stroke=\"{sub_fg}\" stroke-opacity=\"0.16\" stroke-width=\"1\"/>\
<circle cx=\"118\" cy=\"112\" r=\"16\" fill=\"{accent_bar}\" opacity=\"0.9\"/>\
<circle cx=\"118\" cy=\"112\" r=\"3.5\" fill=\"{bg_a}\"/>"
        ));
    } else {
        // Book cover embossed framing & subtle geometric motif
        svg.push_str(&format!(
            "<rect x=\"18\" y=\"18\" width=\"144\" height=\"204\" rx=\"3\" fill=\"none\" stroke=\"{fg}\" stroke-opacity=\"0.20\" stroke-width=\"1\"/>"
        ));
        svg.push_str(&format!(
            "<text x=\"148\" y=\"88\" text-anchor=\"end\" font-size=\"64\" font-weight=\"700\" fill=\"{fg}\" fill-opacity=\"0.10\" font-family=\"var(--font-heading)\">{}</text>",
            escape_html(&monogram)
        ));
    }

    // Book spine sheen bar along left edge
    svg.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"14\" height=\"240\" fill=\"url(#hc-spine-{uid})\"/>\
<line x1=\"14\" y1=\"0\" x2=\"14\" y2=\"240\" stroke=\"rgba(0,0,0,0.22)\" stroke-width=\"1\"/>"
    ));

    // Accent strip + typography
    svg.push_str(&format!(
        "<rect x=\"26\" y=\"146\" width=\"32\" height=\"3\" rx=\"1.5\" fill=\"{accent_bar}\"/>"
    ));
    svg.push_str(&format!(
        "<text x=\"26\" y=\"174\" font-size=\"15\" font-weight=\"700\" fill=\"{fg}\" font-family=\"var(--font-heading)\">{}</text>",
        escape_html(&display_title)
    ));
    if let Some(sub) = display_sub {
        svg.push_str(&format!(
            "<text x=\"26\" y=\"196\" font-size=\"11\" fill=\"{sub_fg}\" font-family=\"var(--font-body)\">{}</text>",
            escape_html(&sub)
        ));
    }
    svg.push_str("</svg>");
    svg
}

/// Renders a `KanbanBoard` primitive as horizontal swimlanes with a pure-CSS, zero-JS
/// column filter/switcher (CSP-safe under `script-src 'sha256-...'`, zero XSS risk).
#[must_use]
pub fn render_kanban_board_html(
    columns: &[KanbanColumnMeta],
    items: &[KanbanItem],
    tone: Option<Tone>,
    locale: HtmlLocale,
    uid: u32,
) -> String {
    let t_class = tone_class(tone);
    let mut out = String::new();

    if columns.is_empty() && items.is_empty() {
        let msg = if locale == HtmlLocale::En {
            "No board items yet"
        } else {
            "看板暂时为空"
        };
        out.push_str(&format!(
            "<div class=\"holm-empty {t_class}\" data-primitive=\"kanban_board\"><div class=\"holm-empty-subtitle\">{}</div></div>",
            escape_html(msg)
        ));
        return out;
    }

    // Group items by column key while keeping deterministic ordering.
    let mut by_col: BTreeMap<&str, Vec<&KanbanItem>> = BTreeMap::new();
    for item in items {
        by_col
            .entry(item.column_key.as_str())
            .or_default()
            .push(item);
    }

    let radio_group = format!("holm-kb-{uid}");
    let all_label = if locale == HtmlLocale::En {
        "All"
    } else {
        "全部"
    };
    let empty_col_label = if locale == HtmlLocale::En {
        "Empty"
    } else {
        "暂无条目"
    };

    out.push_str(&format!(
        "<div class=\"holm-kanban-wrap {t_class}\" data-primitive=\"kanban_board\" id=\"{radio_group}\">"
    ));

    // Inline scoped pure-CSS rules for zero-JS column filter tabs
    if columns.len() > 1 {
        out.push_str("<style>");
        out.push_str(&format!(
            "#{radio_group}-all:checked ~ .holm-kanban-tabs label[for=\"{radio_group}-all\"]{{background:var(--accent);color:var(--accent-fg);border-color:transparent;}}"
        ));
        for idx in 0..columns.len() {
            out.push_str(&format!(
                "#{radio_group}-c{idx}:checked ~ .holm-kanban-tabs label[for=\"{radio_group}-c{idx}\"]{{background:var(--accent);color:var(--accent-fg);border-color:transparent;}}\
#{radio_group}-c{idx}:checked ~ .holm-kanban-lanes .holm-kanban-col:not([data-col-idx=\"{idx}\"]){{display:none;}}"
            ));
        }
        out.push_str("</style>");

        out.push_str(&format!(
            "<input class=\"holm-kanban-filter-input\" type=\"radio\" name=\"{radio_group}\" id=\"{radio_group}-all\" checked>"
        ));
        for idx in 0..columns.len() {
            out.push_str(&format!(
                "<input class=\"holm-kanban-filter-input\" type=\"radio\" name=\"{radio_group}\" id=\"{radio_group}-c{idx}\">"
            ));
        }

        out.push_str("<div class=\"holm-kanban-tabs\" role=\"tablist\">");
        out.push_str(&format!(
            "<label class=\"holm-kanban-tab\" for=\"{radio_group}-all\"><span>{}</span><span class=\"holm-kanban-tab-count\">{}</span></label>",
            escape_html(all_label),
            items.len()
        ));
        for (idx, col) in columns.iter().enumerate() {
            out.push_str(&format!(
                "<label class=\"holm-kanban-tab\" for=\"{radio_group}-c{idx}\"><span>{}</span><span class=\"holm-kanban-tab-count\">{}</span></label>",
                escape_html(&col.label),
                col.count
            ));
        }
        out.push_str("</div>");
    }

    out.push_str("<div class=\"holm-kanban-lanes\">");
    for (idx, col) in columns.iter().enumerate() {
        let col_items = by_col
            .get(col.key.as_str())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        out.push_str(&format!(
            "<section class=\"holm-kanban-col\" data-col-idx=\"{idx}\" data-col-key=\"{}\">",
            escape_html(&col.key)
        ));
        out.push_str(&format!(
            "<header class=\"holm-kanban-col-head\"><span class=\"holm-kanban-col-title\">{}</span><span class=\"holm-kanban-col-count\">{}</span></header>",
            escape_html(&col.label),
            col.count
        ));

        if col_items.is_empty() {
            out.push_str(&format!(
                "<div class=\"holm-kanban-empty-col\">{}</div>",
                escape_html(empty_col_label)
            ));
        } else {
            for item in col_items {
                out.push_str("<article class=\"holm-kanban-card\">");
                out.push_str(&format!(
                    "<div class=\"holm-kanban-card-title\">{}</div>",
                    escape_html(&item.title)
                ));
                if let Some(sub) = item.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
                    out.push_str(&format!(
                        "<div class=\"holm-kanban-card-sub\">{}</div>",
                        escape_html(sub)
                    ));
                }
                if let Some(tr) = item.trailing.as_deref().filter(|s| !s.trim().is_empty()) {
                    out.push_str(&format!(
                        "<div class=\"holm-kanban-card-trailing\">{}</div>",
                        escape_html(tr)
                    ));
                }
                out.push_str("</article>");
            }
        }
        out.push_str("</section>");
    }
    out.push_str("</div></div>");
    out
}

/// Renders a crisp responsive inline SVG `QuadrantBoard` scatter plot adapting to the active theme.
/// Expects `quadrant_labels` ordered `[Q1 TopRight, Q2 TopLeft, Q3 BottomLeft, Q4 BottomRight]`.
#[must_use]
pub fn render_quadrant_board_html(
    label: &str,
    quadrant_labels: &[String],
    points: &[QuadrantPoint],
    tone: Option<Tone>,
    theme_style: ThemeStyle,
    locale: HtmlLocale,
) -> String {
    let t_class = tone_class(tone);
    let is_mono = theme_style == ThemeStyle::EinkMono;
    let is_cyber = theme_style == ThemeStyle::CyberTelemetry;
    let is_blueprint = theme_style == ThemeStyle::BlueprintArch;

    let count_suffix = if locale == HtmlLocale::En {
        format!("{} pts", points.len())
    } else {
        format!("{} 个点", points.len())
    };

    let aria_label = if label.trim().is_empty() {
        if locale == HtmlLocale::En {
            "Quadrant"
        } else {
            "四象限"
        }
    } else {
        label
    };
    let head_title_html = if label.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<span class=\"holm-quadrant-title\">{}</span>",
            escape_html(label)
        )
    };
    let mut out = format!(
        "<section class=\"holm-quadrant-card {t_class}\" data-primitive=\"quadrant_board\"><div class=\"holm-quadrant-head\">{head_title_html}<span class=\"holm-quadrant-count\">{}</span></div>",
        escape_html(&count_suffix)
    );

    let (w, h, pad) = (560.0_f64, 380.0_f64, 28.0_f64);
    let inner_w = w - pad * 2.0;
    let inner_h = h - pad * 2.0;
    let mid_x = pad + inner_w / 2.0;
    let mid_y = pad + inner_h / 2.0;

    let fallback_labels = if locale == HtmlLocale::En {
        ["Q1 High+", "Q2 High-", "Q3 Low-", "Q4 Low+"]
    } else {
        ["高能·愉悦", "高能·紧绷", "低能·平静", "低能·低落"]
    };
    let ql = |idx: usize| -> &str {
        quadrant_labels
            .get(idx)
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback_labels[idx])
    };

    out.push_str(&format!(
        "<svg class=\"holm-quadrant-svg\" viewBox=\"0 0 {w:.0} {h:.0}\" role=\"img\" aria-label=\"{}\">",
        escape_html(aria_label)
    ));

    // Quadrant background tint planes
    if !is_mono {
        out.push_str(&format!(
            "<rect x=\"{mid_x:.1}\" y=\"{pad:.1}\" width=\"{hw:.1}\" height=\"{hh:.1}\" fill=\"var(--accent-soft)\" fill-opacity=\"0.55\"/>\
<rect x=\"{pad:.1}\" y=\"{pad:.1}\" width=\"{hw:.1}\" height=\"{hh:.1}\" fill=\"var(--tone-warning-soft)\" fill-opacity=\"0.42\"/>\
<rect x=\"{pad:.1}\" y=\"{mid_y:.1}\" width=\"{hw:.1}\" height=\"{hh:.1}\" fill=\"var(--bg-subtle)\" fill-opacity=\"0.65\"/>\
<rect x=\"{mid_x:.1}\" y=\"{mid_y:.1}\" width=\"{hw:.1}\" height=\"{hh:.1}\" fill=\"var(--tone-positive-soft)\" fill-opacity=\"0.38\"/>",
            hw = inner_w / 2.0,
            hh = inner_h / 2.0,
        ));
    }

    // Optional blueprint / telemetry grid decoration
    if is_blueprint || is_cyber {
        for i in 1..4 {
            let gx = pad + inner_w * (f64::from(i) / 4.0);
            let gy = pad + inner_h * (f64::from(i) / 4.0);
            out.push_str(&format!(
                "<line x1=\"{gx:.1}\" y1=\"{pad:.1}\" x2=\"{gx:.1}\" y2=\"{by:.1}\" stroke=\"var(--grid-line)\" stroke-width=\"0.8\"/>\
<line x1=\"{pad:.1}\" y1=\"{gy:.1}\" x2=\"{bx:.1}\" y2=\"{gy:.1}\" stroke=\"var(--grid-line)\" stroke-width=\"0.8\"/>",
                bx = pad + inner_w,
                by = pad + inner_h
            ));
        }
    }
    if is_cyber {
        out.push_str(&format!(
            "<circle cx=\"{mid_x:.1}\" cy=\"{mid_y:.1}\" r=\"72\" fill=\"none\" stroke=\"var(--grid-line)\" stroke-width=\"0.9\" stroke-dasharray=\"3 4\"/>\
<circle cx=\"{mid_x:.1}\" cy=\"{mid_y:.1}\" r=\"132\" fill=\"none\" stroke=\"var(--grid-line)\" stroke-width=\"0.9\" stroke-dasharray=\"3 4\"/>"
        ));
    }

    // Outer frame & crosshair axes
    let stroke_w = if theme_style == ThemeStyle::SwissBrutal {
        2.0
    } else {
        1.2
    };
    out.push_str(&format!(
        "<rect x=\"{pad:.1}\" y=\"{pad:.1}\" width=\"{inner_w:.1}\" height=\"{inner_h:.1}\" rx=\"6\" fill=\"none\" stroke=\"var(--grid-line)\" stroke-width=\"{stroke_w:.1}\"/>\
<line x1=\"{mid_x:.1}\" y1=\"{pad:.1}\" x2=\"{mid_x:.1}\" y2=\"{by:.1}\" stroke=\"var(--text-tertiary)\" stroke-width=\"{stroke_w:.1}\" stroke-dasharray=\"4 4\"/>\
<line x1=\"{pad:.1}\" y1=\"{mid_y:.1}\" x2=\"{bx:.1}\" y2=\"{mid_y:.1}\" stroke=\"var(--text-tertiary)\" stroke-width=\"{stroke_w:.1}\" stroke-dasharray=\"4 4\"/>",
        bx = pad + inner_w,
        by = pad + inner_h
    ));

    // Quadrant labels: [Q1 top-right, Q2 top-left, Q3 bottom-left, Q4 bottom-right]
    out.push_str(&format!(
        "<text x=\"{rx:.1}\" y=\"{ty:.1}\" text-anchor=\"end\" font-size=\"11\" font-weight=\"600\" fill=\"var(--text-secondary)\">{}</text>\
<text x=\"{lx:.1}\" y=\"{ty:.1}\" text-anchor=\"start\" font-size=\"11\" font-weight=\"600\" fill=\"var(--text-secondary)\">{}</text>\
<text x=\"{lx:.1}\" y=\"{by_txt:.1}\" text-anchor=\"start\" font-size=\"11\" font-weight=\"600\" fill=\"var(--text-secondary)\">{}</text>\
<text x=\"{rx:.1}\" y=\"{by_txt:.1}\" text-anchor=\"end\" font-size=\"11\" font-weight=\"600\" fill=\"var(--text-secondary)\">{}</text>",
        escape_html(ql(0)),
        escape_html(ql(1)),
        escape_html(ql(2)),
        escape_html(ql(3)),
        lx = pad + 10.0,
        rx = pad + inner_w - 10.0,
        ty = pad + 18.0,
        by_txt = pad + inner_h - 10.0,
    ));

    if points.is_empty() {
        let empty_msg = if locale == HtmlLocale::En {
            "No points yet"
        } else {
            "暂无坐标数据"
        };
        out.push_str(&format!(
            "<text x=\"{mid_x:.1}\" y=\"{y:.1}\" text-anchor=\"middle\" font-size=\"13\" fill=\"var(--text-tertiary)\">{}</text>",
            escape_html(empty_msg),
            y = mid_y + 4.0
        ));
    } else {
        for (idx, pt) in points.iter().enumerate() {
            let xn = sanitize_finite(pt.x_norm).clamp(0.0, 1.0);
            let yn = sanitize_finite(pt.y_norm).clamp(0.0, 1.0);
            // Keep dots inside a safe margin (X: 10%..90%, Y: 14%..86%) to avoid edge clipping
            // and quadrant corner label collisions.
            let cx = pad + inner_w * (0.10 + xn * 0.80);
            let cy = pad + inner_h * (0.14 + (1.0 - yn) * 0.72);
            let raw_x = sanitize_finite(pt.raw_x);
            let raw_y = sanitize_finite(pt.raw_y);
            let tooltip = format!("{} ({raw_x:.1}, {raw_y:.1})", pt.label);
            let fill = if is_mono {
                "var(--bg-card)"
            } else {
                "var(--tone-fg, var(--accent))"
            };
            let stroke = if is_mono {
                "var(--text-primary)"
            } else {
                "var(--bg-card)"
            };
            let text_anchor = if xn > 0.65 {
                "end"
            } else if xn < 0.35 {
                "start"
            } else {
                "middle"
            };
            let lx = if xn > 0.65 {
                cx - 10.0
            } else if xn < 0.35 {
                cx + 10.0
            } else {
                cx
            };
            let ly = if yn < 0.22 {
                cy - 12.0
            } else if idx % 2 == 0 {
                cy - 11.0
            } else {
                cy + 16.0
            };
            let short_label = truncate_chars(&pt.label, 10);

            out.push_str(&format!(
                "<g><title>{}</title><circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"7\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"2\"/><text x=\"{lx:.1}\" y=\"{ly:.1}\" text-anchor=\"{text_anchor}\" font-size=\"11\" font-weight=\"500\" fill=\"var(--text-primary)\">{}</text></g>",
                escape_html(&tooltip),
                escape_html(&short_label)
            ));
        }
    }

    out.push_str("</svg></section>");
    out
}

/// Validates that `uri` is strictly a safe `data:image/jpeg;base64,<b64>` URI.
#[must_use]
pub fn is_safe_jpeg_data_uri(uri: &str) -> bool {
    let Some(b64) = uri.strip_prefix("data:image/jpeg;base64,") else {
        return false;
    };
    !b64.is_empty()
        && b64
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

fn fnv1a_hash(input: &str) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let mut h = OFFSET;
    for b in input.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(PRIME);
    }
    h
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn first_display_char(input: &str) -> String {
    input
        .chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "H".to_string())
}
