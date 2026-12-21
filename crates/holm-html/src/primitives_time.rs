//! Offline, zero-network, theme-aware HTML/SVG renderers for Holm v0.4.0 WS-B
//! Time & Rhythm primitives: `HeatmapGrid`, `LiveTimer`, and `Timeline`.
//!
//! Security guarantees:
//! - Zero external URLs
//! - Zero inline `style="..."` attributes (uses CSS custom properties & classes only)
//! - Zero inline event handler attributes (`onclick`, etc.)
//! - Full HTML escaping on every user-controlled string

use holm_ir::{ThemeStyle, TimerMode, Tone};
use holm_runtime::{HeatmapCell, TimelineEntry};

use crate::package::HtmlLocale;
use crate::security::{escape_html, sanitize_finite, tone_class};

fn format_clock_mmss(total_secs: u32) -> String {
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

fn format_preset_chip(secs: u32, locale: HtmlLocale) -> String {
    if secs >= 60 && secs.is_multiple_of(60) {
        let m = secs / 60;
        match locale {
            HtmlLocale::En => format!("{m}m"),
            HtmlLocale::ZhHans => format!("{m} 分钟"),
        }
    } else {
        match locale {
            HtmlLocale::En => format!("{secs}s"),
            HtmlLocale::ZhHans => format!("{secs} 秒"),
        }
    }
}

/// Renders a theme-aware `HeatmapGrid` (Year in Pixels / activity grid) with 28d/90d/year range switching
/// and interactive day-detail readout powered by strict CSP-pinned `STATIC_INLINE_JS`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn render_heatmap_grid_html(
    title: Option<&str>,
    days: u32,
    tone: Option<Tone>,
    cells: &[HeatmapCell],
    _theme_style: ThemeStyle,
    locale: HtmlLocale,
    uid: u32,
) -> String {
    let t_cls = tone_class(tone);
    let default_title = match locale {
        HtmlLocale::En => "Activity Heatmap",
        HtmlLocale::ZhHans => "日历热力图",
    };
    let heading = title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_title);
    let (lbl_28, lbl_90, lbl_yr, lbl_less, lbl_more, lbl_hint, lbl_days_unit) = match locale {
        HtmlLocale::En => (
            "28d",
            "90d",
            "1y",
            "Less",
            "More",
            "Click any day to inspect",
            "entries",
        ),
        HtmlLocale::ZhHans => (
            "28天",
            "90天",
            "年度",
            "少",
            "多",
            "点击任意日期查看明细",
            "条记录",
        ),
    };
    let default_range = if days <= 31 {
        "28"
    } else if days <= 100 {
        "90"
    } else {
        "365"
    };

    let mut out = format!(
        "<section class=\"holm-section holm-heatmap-card {t_cls}\" data-primitive=\"heatmap_grid\" data-hm-id=\"{uid}\" data-hm-range=\"{default_range}\">"
    );
    out.push_str("<div class=\"holm-hm-head\"><h3 class=\"holm-section-title\">");
    out.push_str(&escape_html(heading));
    out.push_str("</h3><div class=\"holm-hm-ranges\" role=\"group\">");
    for (val, label) in [("28", lbl_28), ("90", lbl_90), ("365", lbl_yr)] {
        let pressed = if val == default_range {
            "true"
        } else {
            "false"
        };
        out.push_str(&format!(
            "<button type=\"button\" class=\"holm-hm-range-btn\" data-hm-set-range=\"{val}\" aria-pressed=\"{pressed}\">{}</button>",
            escape_html(label)
        ));
    }
    out.push_str("</div></div>");

    out.push_str("<div class=\"holm-hm-scroll\"><div class=\"holm-hm-grid\" role=\"grid\">");
    let total = cells.len();
    for (idx, cell) in cells.iter().enumerate() {
        let lvl = cell.level.min(4);
        let val = sanitize_finite(cell.value);
        let val_str = if (val - val.round()).abs() < 1e-6 {
            format!("{val:.0}")
        } else {
            format!("{val:.1}")
        };
        let age = total.saturating_sub(idx);
        let tip = format!(
            "{} · {} {} · {}",
            cell.date_iso, cell.count, lbl_days_unit, val_str
        );
        let hidden_attr =
            if (default_range == "28" && age > 28) || (default_range == "90" && age > 90) {
                " data-hm-hidden=\"1\""
            } else {
                ""
            };
        out.push_str(&format!(
            "<button type=\"button\" class=\"holm-hm-cell lvl-{lvl}\" data-hm-age=\"{age}\" data-hm-date=\"{date}\" data-hm-info=\"{info}\" aria-label=\"{info}\" title=\"{info}\"{hidden_attr}></button>",
            date = escape_html(&cell.date_iso),
            info = escape_html(&tip),
        ));
    }
    out.push_str("</div></div>");

    out.push_str("<div class=\"holm-hm-foot\">");
    out.push_str(&format!(
        "<span class=\"holm-hm-detail\" data-hm-detail>{}</span>",
        escape_html(lbl_hint)
    ));
    out.push_str("<div class=\"holm-hm-legend\" aria-hidden=\"true\"><span>");
    out.push_str(escape_html(lbl_less).as_str());
    out.push_str("</span>");
    for lvl in 0..=4 {
        out.push_str(&format!("<span class=\"holm-hm-swatch lvl-{lvl}\"></span>"));
    }
    out.push_str("<span>");
    out.push_str(escape_html(lbl_more).as_str());
    out.push_str("</span></div></div></section>");
    out
}

/// Renders an interactive, strictly offline `LiveTimer` (countdown or stopwatch) with circular SVG ring,
/// preset chips, and Start / Pause / Reset / Complete controls.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn render_live_timer_html(
    title: Option<&str>,
    mode: TimerMode,
    default_seconds: u32,
    preset_seconds: &[u32],
    tone: Option<Tone>,
    has_on_complete: bool,
    _theme_style: ThemeStyle,
    locale: HtmlLocale,
    uid: u32,
) -> String {
    let t_cls = tone_class(tone);
    let safe_secs = default_seconds.clamp(1, 14_400);
    let mode_attr = match mode {
        TimerMode::Countdown => "countdown",
        TimerMode::Stopwatch => "stopwatch",
    };
    let (default_title, mode_badge, lbl_start, lbl_pause, lbl_reset, lbl_done, note_done) =
        match locale {
            HtmlLocale::En => (
                "Focus Timer",
                if mode == TimerMode::Countdown {
                    "Countdown"
                } else {
                    "Stopwatch"
                },
                "Start",
                "Pause",
                "Reset",
                "Done",
                if has_on_complete {
                    "Session completed — saved automatically in Holm App."
                } else {
                    "Session completed."
                },
            ),
            HtmlLocale::ZhHans => (
                "专注计时",
                if mode == TimerMode::Countdown {
                    "倒计时"
                } else {
                    "正计时"
                },
                "开始",
                "暂停",
                "重置",
                "完成",
                if has_on_complete {
                    "计时完成 — 在 Holm App 中将自动写入记录。"
                } else {
                    "计时完成。"
                },
            ),
        };
    let heading = title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_title);
    let initial_display = match mode {
        TimerMode::Countdown => format_clock_mmss(safe_secs),
        TimerMode::Stopwatch => "00:00".to_string(),
    };

    let mut out = format!(
        "<section class=\"holm-section holm-timer-card {t_cls}\" data-primitive=\"live_timer\" data-timer-id=\"{uid}\" data-timer-mode=\"{mode_attr}\" data-timer-default=\"{safe_secs}\" data-timer-start=\"{}\" data-timer-pause=\"{}\" data-timer-done-msg=\"{}\">",
        escape_html(lbl_start),
        escape_html(lbl_pause),
        escape_html(note_done),
    );
    out.push_str("<div class=\"holm-timer-head\"><h3 class=\"holm-section-title\">");
    out.push_str(&escape_html(heading));
    out.push_str("</h3><span class=\"holm-badge tone-accent\">");
    out.push_str(escape_html(mode_badge).as_str());
    out.push_str("</span></div>");

    // Progress ring SVG (r=54, circumference ≈ 339.29)
    out.push_str("<div class=\"holm-timer-body\"><div class=\"holm-timer-ring-wrap\">");
    out.push_str("<svg class=\"holm-timer-ring\" viewBox=\"0 0 128 128\" role=\"img\" aria-label=\"Timer ring\">");
    out.push_str("<circle class=\"holm-timer-track\" cx=\"64\" cy=\"64\" r=\"54\" fill=\"none\" stroke-width=\"8\"/>");
    out.push_str("<circle class=\"holm-timer-arc\" data-timer-arc cx=\"64\" cy=\"64\" r=\"54\" fill=\"none\" stroke-width=\"8\" stroke-dasharray=\"339.29\" stroke-dashoffset=\"0\" stroke-linecap=\"round\"/>");
    out.push_str("</svg>");
    out.push_str(&format!(
        "<div class=\"holm-timer-readout tabular\" data-timer-readout>{}</div></div>",
        escape_html(&initial_display)
    ));

    if !preset_seconds.is_empty() {
        out.push_str("<div class=\"holm-timer-presets\">");
        for &ps in preset_seconds.iter().take(6) {
            let active = if ps == safe_secs { " active" } else { "" };
            out.push_str(&format!(
                "<button type=\"button\" class=\"holm-chip{active}\" data-timer-preset=\"{ps}\">{}</button>",
                escape_html(&format_preset_chip(ps, locale))
            ));
        }
        out.push_str("</div>");
    }

    out.push_str("<div class=\"holm-timer-controls\">");
    out.push_str(&format!(
        "<button type=\"button\" class=\"holm-btn btn-primary\" data-timer-toggle>{}</button>",
        escape_html(lbl_start)
    ));
    out.push_str(&format!(
        "<button type=\"button\" class=\"holm-btn\" data-timer-reset>{}</button>",
        escape_html(lbl_reset)
    ));
    out.push_str(&format!(
        "<button type=\"button\" class=\"holm-btn\" data-timer-finish>{}</button>",
        escape_html(lbl_done)
    ));
    out.push_str("</div></div></section>");
    out
}

/// Renders a theme-aware vertical `Timeline` with axis rail, date node badges,
/// optional missing-photo placeholder cards, and empty-state fallback.
#[must_use]
pub fn render_timeline_html(
    tone: Option<Tone>,
    entries: &[TimelineEntry],
    empty_html: Option<&str>,
    _theme_style: ThemeStyle,
    locale: HtmlLocale,
) -> String {
    let t_cls = tone_class(tone);
    let (lbl_photo_placeholder, lbl_empty) = match locale {
        HtmlLocale::En => ("Photo stored on original device", "No timeline entries yet"),
        HtmlLocale::ZhHans => ("此照片仅保存在原设备", "暂无时间轴记录"),
    };

    let mut out = format!(
        "<section class=\"holm-section holm-timeline-card {t_cls}\" data-primitive=\"timeline\">"
    );
    if entries.is_empty() {
        if let Some(eh) = empty_html.filter(|s| !s.is_empty()) {
            out.push_str(eh);
        } else {
            out.push_str(&format!(
                "<div class=\"holm-empty\"><div class=\"holm-empty-subtitle\">{}</div></div>",
                escape_html(lbl_empty)
            ));
        }
        out.push_str("</section>");
        return out;
    }

    out.push_str("<ol class=\"holm-timeline-list\">");
    for entry in entries {
        out.push_str("<li class=\"holm-timeline-item\">");
        out.push_str("<span class=\"holm-timeline-node\" aria-hidden=\"true\"></span>");
        out.push_str("<div class=\"holm-timeline-content\">");
        out.push_str("<div class=\"holm-timeline-meta\">");
        out.push_str(&format!(
            "<time class=\"holm-timeline-date mono\">{}</time>",
            escape_html(&entry.date_label)
        ));
        if let Some(badge) = entry.badge.as_deref().filter(|s| !s.trim().is_empty()) {
            out.push_str(&format!(
                "<span class=\"holm-badge tone-accent\">{}</span>",
                escape_html(badge)
            ));
        }
        out.push_str("</div>");
        out.push_str(&format!(
            "<div class=\"holm-timeline-title\">{}</div>",
            escape_html(&entry.title)
        ));
        if let Some(sub) = entry.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
            out.push_str(&format!(
                "<div class=\"holm-timeline-subtitle\">{}</div>",
                escape_html(sub)
            ));
        }
        if entry.attachment_id.is_some() {
            out.push_str(&format!(
                "<div class=\"holm-timeline-media-placeholder\">{}</div>",
                escape_html(lbl_photo_placeholder)
            ));
        }
        out.push_str("</div></li>");
    }
    out.push_str("</ol></section>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heatmap_html_escapes_xss_and_has_no_inline_styles() {
        let cells = vec![HeatmapCell {
            date_iso: "2025-12-20".into(),
            count: 2,
            value: 3.5,
            level: 3,
        }];
        let html = render_heatmap_grid_html(
            Some("<script>alert(1)</script>"),
            90,
            Some(Tone::Accent),
            &cells,
            ThemeStyle::WashiJournal,
            HtmlLocale::ZhHans,
            1,
        );
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("style=\""));
        assert!(!html.contains("http://"));
        assert!(!html.contains("https://"));
        assert!(html.contains("data-hm-set-range=\"28\""));
        assert!(html.contains("data-hm-set-range=\"90\""));
        assert!(html.contains("data-hm-set-range=\"365\""));
    }

    #[test]
    fn live_timer_and_timeline_html_are_safe_and_offline() {
        let timer = render_live_timer_html(
            Some("Pomodoro <b>Focus</b>"),
            TimerMode::Countdown,
            1_500,
            &[300, 900, 1_500],
            Some(Tone::Positive),
            true,
            ThemeStyle::RetroArcade,
            HtmlLocale::En,
            2,
        );
        assert!(timer.contains("25:00"));
        assert!(timer.contains("&lt;b&gt;Focus&lt;/b&gt;"));
        assert!(!timer.contains("style=\""));
        assert!(timer.contains("data-timer-toggle"));

        let timeline = render_timeline_html(
            Some(Tone::Neutral),
            &[TimelineEntry {
                record_id: "rec_1".into(),
                date_label: "2025-12-20".into(),
                title: "Shipped \"v0.4\"".into(),
                subtitle: Some("Milestone note".into()),
                badge: Some("Done".into()),
                attachment_id: Some("a".repeat(64)),
                on_tap: None,
            }],
            None,
            ThemeStyle::FilmStudio,
            HtmlLocale::ZhHans,
        );
        assert!(timeline.contains("此照片仅保存在原设备"));
        assert!(timeline.contains("&quot;v0.4&quot;"));
        assert!(!timeline.contains("style=\""));
    }
}
