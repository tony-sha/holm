//! Offline HTML/SVG renderers and `FullArchive` media budget enforcement for v0.4.0 WS-D:
//! - [`render_stamp_grid_html`]: tactile stamp wall + current/longest streak badges
//! - [`render_random_picker_html`]: static/candidate wheel or blind-box card preview
//! - [`render_media_gallery_html`]: responsive photo grid with deterministic SVG placeholders
//!   (and optional Base64 JPEG thumbnails strictly bounded to `<= 2 MiB` encoded!)
//! - [`GAMIFY_MEDIA_CSS`]: theme-aware CSS rules for all 12 curated themes (light & dark)
//!
//! Designed to be plugged directly into `crates/holm-html/src/render.rs` and `assets.rs`
//! by the Integrator.

use std::collections::BTreeMap;

use holm_ir::{PickerStyle, ThemeStyle, Tone};
use holm_runtime::{MediaGalleryItem, PickerCandidate, StampCell};

use crate::security::{base64_encode, escape_html, tone_class};

/// Strict `FullArchive` budget for all inlined Base64 JPEG thumbnail URIs combined (2 MiB).
/// Leaves ~2 MiB headroom for HTML/CSS/JS/SVG/`#holm-spec` so exported archives remain strictly
/// under `MAX_IMPORT_BYTES` (4 MiB) and always round-trip cleanly back into Holm.
pub const MAX_FULL_ARCHIVE_MEDIA_BASE64_BYTES: usize = 2 * 1024 * 1024;

/// Strictly validates a `data:image/jpeg;base64,...` URI matching the CSP allowlist.
#[must_use]
pub fn is_valid_jpeg_data_uri(uri: &str) -> bool {
    let Some(payload) = uri.strip_prefix("data:image/jpeg;base64,") else {
        return false;
    };
    !payload.is_empty()
        && payload
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

/// Tracks the cumulative Base64-encoded size of inlined thumbnails during `FullArchive` export.
/// Gracefully degrades any additional images to SVG placeholders once the 2 MiB cap is reached.
#[derive(Debug, Clone, Default)]
pub struct ArchiveMediaBudget {
    pub used_base64_bytes: usize,
    pub inlined_count: usize,
    pub downgraded_count: usize,
    pub limit_reached: bool,
}

impl ArchiveMediaBudget {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Encodes `jpeg_bytes` into a strict `data:image/jpeg;base64,...` URI if it fits inside
    /// [`MAX_FULL_ARCHIVE_MEDIA_BASE64_BYTES`]. Rejects non-JPEG magic bytes gracefully.
    pub fn try_inline_jpeg(&mut self, jpeg_bytes: &[u8]) -> Option<String> {
        if jpeg_bytes.len() < 3
            || jpeg_bytes[0] != 0xFF
            || jpeg_bytes[1] != 0xD8
            || jpeg_bytes[2] != 0xFF
        {
            self.downgraded_count += 1;
            return None;
        }
        let encoded = base64_encode(jpeg_bytes);
        let uri = format!("data:image/jpeg;base64,{encoded}");
        let uri_bytes = uri.len();
        if self.used_base64_bytes.saturating_add(uri_bytes) > MAX_FULL_ARCHIVE_MEDIA_BASE64_BYTES {
            self.limit_reached = true;
            self.downgraded_count += 1;
            return None;
        }
        self.used_base64_bytes += uri_bytes;
        self.inlined_count += 1;
        Some(uri)
    }

    /// Returns a human-readable bilingual downgrade note when thumbnails were omitted to respect
    /// the 2 MiB Base64 budget.
    #[must_use]
    pub fn downgrade_notice(&self, is_en: bool) -> Option<String> {
        if self.downgraded_count == 0 {
            return None;
        }
        if is_en {
            Some(format!(
                "{} thumbnail(s) kept as calm placeholders to stay within the 2 MiB offline archive budget.",
                self.downgraded_count
            ))
        } else {
            Some(format!(
                "已内联 {} 张缩略图；为控制离线归档在 4 MB 导入上限内，其余 {} 张已自动改为占位封面。",
                self.inlined_count, self.downgraded_count
            ))
        }
    }
}

/// Renders a tactile `StampGrid` wall with streak badges and accessible stamped/unstamped cells.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn render_stamp_grid_html(
    title: Option<&str>,
    target_count: u32,
    current_streak: u32,
    longest_streak: u32,
    stamp_icon: &str,
    tone: Option<Tone>,
    cells: &[StampCell],
    is_en: bool,
) -> String {
    let heading = title.unwrap_or(if is_en {
        "Stamp Wall"
    } else {
        "印章打卡墙"
    });
    let streak_label = if is_en {
        format!("Streak {current_streak}d · Best {longest_streak}d")
    } else {
        format!("当前连击 {current_streak} 天 · 最长 {longest_streak} 天")
    };
    let stamped_count = cells.iter().filter(|c| c.stamped).count();
    let progress_label = if is_en {
        format!("{stamped_count} / {target_count}")
    } else {
        format!("已盖章 {stamped_count} / {target_count}")
    };

    let mut grid_html = String::new();
    for cell in cells {
        let state_cls = if cell.stamped {
            "is-stamped"
        } else {
            "is-empty"
        };
        let mark = if cell.stamped { "✦" } else { "" };
        let aria = if cell.stamped {
            format!("{} stamped", cell.date_iso)
        } else {
            format!("{} empty", cell.date_iso)
        };
        grid_html.push_str(&format!(
            "<div class=\"holm-stamp-cell {state_cls}\" role=\"img\" aria-label=\"{}\" title=\"{}\"><span class=\"holm-stamp-mark\">{mark}</span><span class=\"holm-stamp-date\">{}</span></div>",
            escape_html(&aria),
            escape_html(&cell.date_iso),
            escape_html(&cell.label),
        ));
    }

    format!(
        "<section class=\"holm-section holm-stamp-grid {tone_cls}\" data-primitive=\"stamp_grid\" data-icon=\"{icon}\">\
           <div class=\"holm-stamp-header\">\
             <h3 class=\"holm-section-title\">{heading}</h3>\
             <div class=\"holm-stamp-badges\">\
               <span class=\"holm-pill tone-positive\">{streak}</span>\
               <span class=\"holm-pill\">{progress}</span>\
             </div>\
           </div>\
           <div class=\"holm-stamp-matrix\">{grid_html}</div>\
         </section>",
        tone_cls = tone_class(tone),
        icon = escape_html(stamp_icon),
        heading = escape_html(heading),
        streak = escape_html(&streak_label),
        progress = escape_html(&progress_label),
    )
}

/// Renders a read-only offline `RandomPicker` preview showing the wheel or blind-box candidate pool.
#[must_use]
pub fn render_random_picker_html(
    title: Option<&str>,
    button_label: &str,
    style: PickerStyle,
    tone: Option<Tone>,
    candidates: &[PickerCandidate],
    is_en: bool,
) -> String {
    let heading = title.unwrap_or(if is_en {
        "Lucky Picker"
    } else {
        "随机抽签"
    });
    let style_tag = match style {
        PickerStyle::Wheel => "wheel",
        PickerStyle::BlindBox => "blind_box",
    };
    let mode_label = match (style, is_en) {
        (PickerStyle::Wheel, true) => "Wheel",
        (PickerStyle::Wheel, false) => "转盘",
        (PickerStyle::BlindBox, true) => "Blind Box",
        (PickerStyle::BlindBox, false) => "盲盒",
    };
    let preview_note = if is_en {
        format!(
            "{} choices · Open in Holm App to spin & save",
            candidates.len()
        )
    } else {
        format!(
            "共 {} 个候选 · 在 Holm App 内点击抽取并记录",
            candidates.len()
        )
    };

    let mut chips = String::new();
    for (idx, c) in candidates.iter().take(16).enumerate() {
        let active = if idx == 0 { " is-featured" } else { "" };
        chips.push_str(&format!(
            "<span class=\"holm-picker-chip{active}\">{}</span>",
            escape_html(&c.label)
        ));
    }
    if candidates.len() > 16 {
        let more = candidates.len() - 16;
        let more_label = if is_en {
            format!("+{more} more")
        } else {
            format!("其余 {more} 项")
        };
        chips.push_str(&format!(
            "<span class=\"holm-picker-chip is-more\">{}</span>",
            escape_html(&more_label)
        ));
    }

    format!(
        "<section class=\"holm-section holm-random-picker {tone_cls}\" data-primitive=\"random_picker\" data-picker-style=\"{style_tag}\">\
           <div class=\"holm-picker-header\">\
             <div>\
               <h3 class=\"holm-section-title\">{heading}</h3>\
               <div class=\"holm-metric-subtitle\">{note}</div>\
             </div>\
             <span class=\"holm-picker-mode\">{mode}</span>\
           </div>\
           <div class=\"holm-picker-stage\">\
             <div class=\"holm-picker-chips\">{chips}</div>\
             <div class=\"holm-picker-cta\" aria-disabled=\"true\">{cta}</div>\
           </div>\
         </section>",
        tone_cls = tone_class(tone),
        heading = escape_html(heading),
        note = escape_html(&preview_note),
        mode = escape_html(mode_label),
        cta = escape_html(button_label),
    )
}

/// Renders a responsive `MediaGallery` grid.
/// - In `TemplateSynthetic` mode, pass `inlined_uris = None` to guarantee **zero** personal images.
/// - In `FullArchive` mode, pass verified `data:image/jpeg;base64,...` URIs bounded by [`ArchiveMediaBudget`].
#[must_use]
pub fn render_media_gallery_html(
    columns: u8,
    items: &[MediaGalleryItem],
    inlined_uris: Option<&BTreeMap<String, String>>,
    budget_notice: Option<&str>,
    theme_style: ThemeStyle,
    is_en: bool,
) -> String {
    let cols = columns.clamp(2, 4);
    let mut cards = String::new();
    for (idx, item) in items.iter().enumerate() {
        let caption = item.caption.as_deref().unwrap_or("");
        let date = item.date_label.as_deref().unwrap_or("");
        let maybe_uri = inlined_uris
            .and_then(|map| item.attachment_id.as_deref().and_then(|id| map.get(id)))
            .filter(|uri| is_valid_jpeg_data_uri(uri));

        let media_html = if let Some(uri) = maybe_uri {
            format!(
                "<img class=\"holm-gallery-img\" src=\"{}\" alt=\"{}\" loading=\"lazy\">",
                escape_html(uri),
                escape_html(if caption.is_empty() {
                    if is_en {
                        "Local photo"
                    } else {
                        "本地照片"
                    }
                } else {
                    caption
                })
            )
        } else {
            let label = if !caption.is_empty() {
                caption
            } else if is_en {
                "Local photo placeholder"
            } else {
                "照片仅保存在原设备"
            };
            format!(
                "<div class=\"holm-gallery-placeholder\" data-seed=\"{}\" aria-label=\"{}\">{}</div>",
                idx % 6,
                escape_html(label),
                escape_html(label),
            )
        };

        let meta_html = if !caption.is_empty() || !date.is_empty() {
            format!(
                "<figcaption class=\"holm-gallery-meta\"><span class=\"holm-gallery-caption\">{}</span><span class=\"holm-gallery-date\">{}</span></figcaption>",
                escape_html(caption),
                escape_html(date),
            )
        } else {
            String::new()
        };

        cards.push_str(&format!(
            "<figure class=\"holm-gallery-card\">{media_html}{meta_html}</figure>"
        ));
    }

    let notice_html = budget_notice
        .map(|msg| format!("<p class=\"holm-gallery-notice\">{}</p>", escape_html(msg)))
        .unwrap_or_default();

    let style_hint = if theme_style == ThemeStyle::WashiJournal {
        " washi-polaroid"
    } else if theme_style == ThemeStyle::FilmStudio {
        " film-contact"
    } else {
        ""
    };

    format!(
        "<section class=\"holm-section holm-media-gallery{style_hint}\" data-primitive=\"media_gallery\" data-cols=\"{cols}\">\
           {notice_html}\
           <div class=\"holm-gallery-grid\" style=\"grid-template-columns:repeat({cols},minmax(0,1fr))\">{cards}</div>\
         </section>"
    )
}

/// Self-contained CSS rules for `StampGrid`, `RandomPicker`, and `MediaGallery` across all 12 themes.
pub const GAMIFY_MEDIA_CSS: &str = r#"
/* v0.4.0 WS-D: StampGrid, RandomPicker, MediaGallery */
.holm-stamp-header, .holm-picker-header { display:flex; align-items:flex-start; justify-content:space-between; gap:12px; margin-bottom:12px; flex-wrap:wrap; }
.holm-stamp-badges { display:flex; gap:6px; flex-wrap:wrap; }
.holm-pill { font-size:12px; padding:3px 9px; border-radius:var(--r-pill); background:var(--bg-subtle); color:var(--text-secondary); border:var(--border); }
.holm-pill.tone-positive { background:var(--tone-positive-soft); color:var(--tone-positive); border-color:transparent; font-weight:600; }
.holm-stamp-matrix { display:grid; grid-template-columns:repeat(auto-fill,minmax(44px,1fr)); gap:8px; }
.holm-stamp-cell { aspect-ratio:1/1; border-radius:var(--r-md); border:1.5px dashed var(--grid-line); display:flex; flex-direction:column; align-items:center; justify-content:center; gap:2px; background:var(--bg-card); color:var(--text-tertiary); }
.holm-stamp-cell.is-stamped { border-style:solid; border-color:var(--accent); background:var(--accent-soft); color:var(--accent); }
.holm-stamp-mark { font-size:16px; line-height:1; }
.holm-stamp-date { font-size:10px; font-family:var(--font-mono); opacity:.85; }
.holm-picker-mode { font-size:11px; font-weight:600; padding:3px 10px; border-radius:var(--r-pill); background:var(--accent-soft); color:var(--accent); }
.holm-picker-stage { background:var(--bg-card); border:var(--border); border-radius:var(--r-lg); padding:16px; display:flex; flex-direction:column; gap:14px; }
.holm-picker-chips { display:flex; flex-wrap:wrap; gap:8px; }
.holm-picker-chip { font-size:13px; padding:6px 12px; border-radius:var(--r-pill); background:var(--bg-subtle); color:var(--text-primary); border:var(--border); }
.holm-picker-chip.is-featured { background:var(--accent); color:var(--accent-fg); border-color:var(--accent); font-weight:600; }
.holm-picker-chip.is-more { color:var(--text-tertiary); font-style:italic; }
.holm-picker-cta { align-self:flex-start; font-size:13px; font-weight:600; padding:8px 16px; border-radius:var(--r-md); background:var(--accent-soft); color:var(--accent); }
.holm-gallery-grid { display:grid; gap:12px; }
.holm-gallery-card { margin:0; background:var(--bg-card); border:var(--border); border-radius:var(--r-md); overflow:hidden; display:flex; flex-direction:column; }
.holm-gallery-img { width:100%; aspect-ratio:4/3; object-fit:cover; display:block; }
.holm-gallery-placeholder { width:100%; aspect-ratio:4/3; display:flex; align-items:center; justify-content:center; padding:12px; text-align:center; font-size:12px; color:var(--text-secondary); background:var(--bg-subtle); }
.holm-gallery-meta { padding:8px 10px; display:flex; justify-content:space-between; gap:8px; font-size:12px; }
.holm-gallery-caption { color:var(--text-primary); font-weight:500; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.holm-gallery-date { color:var(--text-tertiary); font-family:var(--font-mono); white-space:nowrap; }
.holm-gallery-notice { font-size:12px; color:var(--tone-warning); background:var(--tone-warning-soft); border-radius:var(--r-sm); padding:6px 10px; margin:0 0 10px; }
.theme-eink-mono .holm-stamp-cell.is-stamped { background:var(--text-primary); color:var(--bg-card); border-color:var(--text-primary); }
.theme-washi-journal .holm-gallery-card { padding:6px 6px 2px; border-radius:4px; }
.theme-film-studio .holm-gallery-card { border-radius:2px; border-width:2px; }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    const TINY_JPEG: &[u8] = &[
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01,
    ];

    #[test]
    fn archive_media_budget_enforces_2mib_base64_limit_and_validates_jpeg() {
        let mut budget = ArchiveMediaBudget::new();
        assert!(budget.try_inline_jpeg(b"<svg></svg>").is_none());
        assert_eq!(budget.downgraded_count, 1);

        let uri = budget.try_inline_jpeg(TINY_JPEG).expect("valid tiny jpeg");
        assert!(is_valid_jpeg_data_uri(&uri));
        assert!(!is_valid_jpeg_data_uri(
            "data:image/svg+xml;base64,PHN2Zz4="
        ));
        assert!(!is_valid_jpeg_data_uri("https://evil.example/a.jpg"));

        // Large JPEG exceeding 2 MiB Base64 budget must downgrade gracefully
        let mut large_jpeg = vec![0xFFu8, 0xD8, 0xFF, 0xE0];
        large_jpeg.resize(1_600_000, 0x42); // ~2.13 MiB after Base64
        assert!(budget.try_inline_jpeg(&large_jpeg).is_none());
        assert!(budget.limit_reached);
        assert!(budget.used_base64_bytes <= MAX_FULL_ARCHIVE_MEDIA_BASE64_BYTES);
        assert!(budget.downgrade_notice(false).is_some());
        assert!(budget.downgrade_notice(true).is_some());
    }

    #[test]
    fn renderers_escape_user_content_and_omit_images_in_template_mode() {
        let cells = vec![
            StampCell {
                date_iso: "2026-01-01".to_string(),
                stamped: true,
                label: "01/01".to_string(),
            },
            StampCell {
                date_iso: "2026-01-02".to_string(),
                stamped: false,
                label: "01/02".to_string(),
            },
        ];
        let stamp_html = render_stamp_grid_html(
            Some("<script>x</script>"),
            30,
            1,
            3,
            "seal.fill",
            Some(Tone::Positive),
            &cells,
            false,
        );
        assert!(!stamp_html.contains("<script>"));
        assert!(stamp_html.contains("&lt;script&gt;"));
        assert!(stamp_html.contains("当前连击 1 天"));

        let cands = vec![PickerCandidate {
            id: "1".to_string(),
            label: "抹茶拿铁".to_string(),
            value: "抹茶拿铁".to_string(),
        }];
        let picker_html = render_random_picker_html(
            Some("今天喝什么"),
            "抽一杯",
            PickerStyle::BlindBox,
            Some(Tone::Accent),
            &cands,
            false,
        );
        assert!(picker_html.contains("data-picker-style=\"blind_box\""));
        assert!(picker_html.contains("抹茶拿铁"));

        let items = vec![MediaGalleryItem {
            record_id: "r1".to_string(),
            attachment_id: Some("a".repeat(64)),
            caption: Some("京都宇治".to_string()),
            date_label: Some("2026-01-01".to_string()),
            has_thumb: true,
            on_tap: None,
        }];
        let template_html =
            render_media_gallery_html(3, &items, None, None, ThemeStyle::WashiJournal, false);
        assert!(!template_html.contains("<img "));
        assert!(template_html.contains("holm-gallery-placeholder"));
        assert!(template_html.contains("washi-polaroid"));
    }
}
