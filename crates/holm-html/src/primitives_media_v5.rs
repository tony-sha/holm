//! Offline HTML/SVG renderers and shared 2 MiB `FullArchive` media budget enforcement
//! for v0.5.0 WS-E Rich Media Interaction v1 primitives:
//! - [`render_image_pinboard_html`]: normalized `[0, 1]` pins with inward edge-flip callouts
//! - [`render_filmstrip_html`]: date-sorted horizontal photo strip with graceful placeholders
//! - [`render_compare_slider_html`]: progressive-enhancement `<input type="range">` + `clip-path`
//!   before/after slider supporting both pair mode and dual-record preview mode
//! - [`MEDIA_V5_CSS`]: theme-aware CSS rules including `@media (prefers-reduced-motion: reduce)`
//!
//! Shares [`ArchiveMediaBudget`] and [`MAX_FULL_ARCHIVE_MEDIA_BASE64_BYTES`] (2 MiB) from
//! `crate::primitives_gamify` so offline HTML round-trip imports stay strictly under 4 MiB.
//! In `TemplateSynthetic` mode, callers pass `inlined_uris = None` so **zero** personal images,
//! **zero** 64-hex `attachment_id` digests, and **zero** personal coordinates leak.

use std::collections::BTreeMap;

use holm_ir::{ThemeStyle, Tone};
use holm_runtime::{ComparePairItem, FilmstripItem, PinboardPin};

use crate::primitives_gamify::{is_valid_jpeg_data_uri, MAX_FULL_ARCHIVE_MEDIA_BASE64_BYTES};
use crate::security::{escape_html, sanitize_finite, tone_class};

/// Re-exported shared offline archive media budget constant (2 MiB Base64).
pub const SHARED_MEDIA_V5_BASE64_BUDGET_BYTES: usize = MAX_FULL_ARCHIVE_MEDIA_BASE64_BYTES;

fn missing_photo_label(is_en: bool) -> &'static str {
    if is_en {
        "Stored on original device only"
    } else {
        "仅保存在原设备"
    }
}

fn pin_edge_class(x_norm: f64) -> &'static str {
    if x_norm < 0.15 {
        " is-edge-left"
    } else if x_norm > 0.85 {
        " is-edge-right"
    } else {
        ""
    }
}

/// Renders an `ImagePinboard` section.
/// - Pass `inlined_uris = None` in `TemplateSynthetic` mode (zero personal images or 64-hex IDs).
/// - Pass `inlined_uris = Some(...)` in `FullArchive` mode bounded by the shared 2 MiB budget.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn render_image_pinboard_html(
    title: Option<&str>,
    base_attachment_id: Option<&str>,
    pins: &[PinboardPin],
    inlined_uris: Option<&BTreeMap<String, String>>,
    budget_notice: Option<&str>,
    is_template_mode: bool,
    is_en: bool,
) -> String {
    let heading = title.unwrap_or(if is_en { "Pinboard" } else { "图钉标注板" });
    let maybe_uri = if is_template_mode {
        None
    } else {
        inlined_uris
            .and_then(|map| base_attachment_id.and_then(|id| map.get(id)))
            .filter(|uri| is_valid_jpeg_data_uri(uri))
    };

    let base_html = if let Some(uri) = maybe_uri {
        format!(
            "<img class=\"holm-pinboard-img\" src=\"{}\" alt=\"{}\" loading=\"lazy\">",
            escape_html(uri),
            escape_html(heading),
        )
    } else {
        let placeholder = if is_template_mode {
            if is_en {
                "Photo blueprint placeholder"
            } else {
                "底图蓝图占位"
            }
        } else {
            missing_photo_label(is_en)
        };
        format!(
            "<div class=\"holm-pinboard-placeholder\" role=\"img\" aria-label=\"{}\"><span>{}</span></div>",
            escape_html(placeholder),
            escape_html(placeholder),
        )
    };

    let mut pins_html = String::new();
    for (idx, pin) in pins.iter().enumerate() {
        let raw_x = sanitize_finite(pin.x_norm).clamp(0.0, 1.0);
        let raw_y = sanitize_finite(pin.y_norm).clamp(0.0, 1.0);
        // Template blueprints clamp synthetic pin coordinates strictly to [0.1, 0.9] (INV-7).
        let (x, y) = if is_template_mode {
            (raw_x.clamp(0.1, 0.9), raw_y.clamp(0.1, 0.9))
        } else {
            (raw_x, raw_y)
        };
        let edge_cls = pin_edge_class(x);
        let tone_cls = tone_class(pin.tone);
        let note_html = pin
            .note
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|n| format!("<span class=\"holm-pin-note\">{}</span>", escape_html(n)))
            .unwrap_or_default();

        pins_html.push_str(&format!(
            "<div class=\"holm-pin{edge_cls} {tone_cls}\" style=\"left:{lx:.2}%;top:{ly:.2}%\" data-pin-idx=\"{idx}\">\
               <button type=\"button\" class=\"holm-pin-dot\" aria-label=\"{aria}\">{num}</button>\
               <div class=\"holm-pin-bubble\"><strong class=\"holm-pin-label\">{label}</strong>{note_html}</div>\
             </div>",
            lx = x * 100.0,
            ly = y * 100.0,
            aria = escape_html(&pin.label),
            num = idx + 1,
            label = escape_html(&pin.label),
        ));
    }

    let notice_html = budget_notice
        .map(|msg| format!("<p class=\"holm-media-v5-notice\">{}</p>", escape_html(msg)))
        .unwrap_or_default();

    format!(
        "<section class=\"holm-section holm-image-pinboard\" data-primitive=\"image_pinboard\" data-pin-count=\"{count}\">\
           <div class=\"holm-media-v5-header\"><h3 class=\"holm-section-title\">{heading}</h3></div>\
           {notice_html}\
           <div class=\"holm-pinboard-stage\">{base_html}{pins_html}</div>\
         </section>",
        count = pins.len(),
        heading = escape_html(heading),
    )
}

/// Renders a date-sorted horizontal `Filmstrip`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn render_filmstrip_html(
    title: Option<&str>,
    tone: Option<Tone>,
    items: &[FilmstripItem],
    inlined_uris: Option<&BTreeMap<String, String>>,
    budget_notice: Option<&str>,
    is_template_mode: bool,
    is_en: bool,
) -> String {
    let heading = title.unwrap_or(if is_en { "Filmstrip" } else { "时间胶片" });
    let mut frames_html = String::new();

    for (idx, item) in items.iter().enumerate() {
        let caption = item.caption.as_deref().unwrap_or("");
        let maybe_uri = if is_template_mode {
            None
        } else {
            inlined_uris
                .and_then(|map| item.attachment_id.as_deref().and_then(|id| map.get(id)))
                .filter(|uri| is_valid_jpeg_data_uri(uri))
        };

        let media_html = if let Some(uri) = maybe_uri {
            format!(
                "<img class=\"holm-filmstrip-img\" src=\"{}\" alt=\"{}\" loading=\"lazy\">",
                escape_html(uri),
                escape_html(if caption.is_empty() { heading } else { caption }),
            )
        } else {
            let ph = if is_template_mode {
                if is_en {
                    "Frame placeholder"
                } else {
                    "胶片占位"
                }
            } else {
                missing_photo_label(is_en)
            };
            format!(
                "<div class=\"holm-filmstrip-placeholder\" data-seed=\"{}\">{}</div>",
                idx % 6,
                escape_html(ph),
            )
        };

        let caption_html = if caption.is_empty() {
            String::new()
        } else {
            format!(
                "<span class=\"holm-filmstrip-caption\">{}</span>",
                escape_html(caption)
            )
        };
        let date_html = if item.date_label.is_empty() {
            String::new()
        } else {
            format!(
                "<time class=\"holm-filmstrip-date\">{}</time>",
                escape_html(&item.date_label)
            )
        };

        frames_html.push_str(&format!(
            "<figure class=\"holm-filmstrip-frame\">{media_html}<figcaption class=\"holm-filmstrip-meta\">{date_html}{caption_html}</figcaption></figure>"
        ));
    }

    let notice_html = budget_notice
        .map(|msg| format!("<p class=\"holm-media-v5-notice\">{}</p>", escape_html(msg)))
        .unwrap_or_default();

    format!(
        "<section class=\"holm-section holm-filmstrip {tone_cls}\" data-primitive=\"filmstrip\" data-item-count=\"{count}\">\
           <div class=\"holm-media-v5-header\"><h3 class=\"holm-section-title\">{heading}</h3></div>\
           {notice_html}\
           <div class=\"holm-filmstrip-track\">{frames_html}</div>\
         </section>",
        tone_cls = tone_class(tone),
        count = items.len(),
        heading = escape_html(heading),
    )
}

/// Renders a progressive-enhancement `CompareSlider` using `<input type="range">` and CSS `clip-path`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn render_compare_slider_html(
    title: Option<&str>,
    before_label: Option<&str>,
    after_label: Option<&str>,
    dual_record_mode: bool,
    pairs: &[ComparePairItem],
    inlined_uris: Option<&BTreeMap<String, String>>,
    budget_notice: Option<&str>,
    theme_style: ThemeStyle,
    is_template_mode: bool,
    is_en: bool,
) -> String {
    let heading = title.unwrap_or(if is_en {
        "Before & After"
    } else {
        "前后对比"
    });
    let lbl_before = before_label.unwrap_or(if is_en { "Before" } else { "之前" });
    let lbl_after = after_label.unwrap_or(if is_en { "After" } else { "之后" });

    let first_pair = pairs.first();
    let has_text_pair = first_pair.is_some_and(|p| {
        p.before_attachment_id.is_none()
            && p.after_attachment_id.is_none()
            && (p
                .before_text
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                || p.after_text
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()))
    });

    let (before_html, after_html, mode_badge, text_cls) = if has_text_pair {
        let pair = first_pair.expect("checked has_text_pair");
        let empty_before = if is_en {
            "No notes recorded yet"
        } else {
            "暂未写下当时判断"
        };
        let empty_after = if is_en {
            "Waiting for check-in"
        } else {
            "等待回看写下实际结果"
        };
        let b_txt = pair.before_text.as_deref().unwrap_or(empty_before);
        let a_txt = pair.after_text.as_deref().unwrap_or(empty_after);
        let pair_title_html = pair
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|t| {
                format!(
                    "<div class=\"holm-compare-text-title\">{}</div>",
                    escape_html(t)
                )
            })
            .unwrap_or_default();
        let b_html = format!(
            "<div class=\"holm-compare-text-pane is-before\">{pair_title_html}<p class=\"holm-compare-text-body\">{}</p></div>",
            escape_html(b_txt)
        );
        let a_html = format!(
            "<div class=\"holm-compare-text-pane is-after\">{pair_title_html}<p class=\"holm-compare-text-body\">{}</p></div>",
            escape_html(a_txt)
        );
        let badge = if is_en {
            "Then vs Now"
        } else {
            "当时 vs 现在"
        };
        (b_html, a_html, badge, " is-text-mode")
    } else {
        let (before_id, after_id) = if dual_record_mode {
            let first = pairs.first().and_then(|p| {
                p.after_attachment_id
                    .as_deref()
                    .or(p.before_attachment_id.as_deref())
            });
            let last = pairs.last().and_then(|p| {
                p.after_attachment_id
                    .as_deref()
                    .or(p.before_attachment_id.as_deref())
            });
            (first, if pairs.len() > 1 { last } else { first })
        } else {
            (
                first_pair.and_then(|p| p.before_attachment_id.as_deref()),
                first_pair.and_then(|p| p.after_attachment_id.as_deref()),
            )
        };

        let resolve_img = |maybe_id: Option<&str>, alt: &str, cls: &str| -> String {
            let maybe_uri = if is_template_mode {
                None
            } else {
                inlined_uris
                    .and_then(|map| maybe_id.and_then(|id| map.get(id)))
                    .filter(|uri| is_valid_jpeg_data_uri(uri))
            };
            if let Some(uri) = maybe_uri {
                format!(
                    "<img class=\"holm-compare-img {cls}\" src=\"{}\" alt=\"{}\" loading=\"lazy\">",
                    escape_html(uri),
                    escape_html(alt),
                )
            } else {
                let ph = if is_template_mode {
                    alt
                } else {
                    missing_photo_label(is_en)
                };
                format!(
                    "<div class=\"holm-compare-placeholder {cls}\"><span>{}</span></div>",
                    escape_html(ph),
                )
            }
        };

        let b_html = resolve_img(before_id, lbl_before, "is-before");
        let a_html = resolve_img(after_id, lbl_after, "is-after");
        let badge = if dual_record_mode {
            if is_en {
                "Dual-record"
            } else {
                "双记录对比"
            }
        } else if is_en {
            "Pair compare"
        } else {
            "单记录双图"
        };
        (b_html, a_html, badge, "")
    };

    let notice_html = budget_notice
        .map(|msg| format!("<p class=\"holm-media-v5-notice\">{}</p>", escape_html(msg)))
        .unwrap_or_default();

    let style_cls = if theme_style == ThemeStyle::EinkMono {
        " is-eink"
    } else {
        ""
    };

    format!(
        "<section class=\"holm-section holm-compare-slider{style_cls}{text_cls}\" data-primitive=\"compare_slider\" data-pair-count=\"{count}\" data-dual-mode=\"{dual}\">\
           <div class=\"holm-media-v5-header\">\
             <h3 class=\"holm-section-title\">{heading}</h3>\
             <span class=\"holm-pill\">{mode_badge}</span>\
           </div>\
           {notice_html}\
           <div class=\"holm-compare-stage\" style=\"--split:50%\">\
             <div class=\"holm-compare-layer is-after-layer\">{after_html}</div>\
             <div class=\"holm-compare-layer is-before-layer\">{before_html}</div>\
             <div class=\"holm-compare-divider\" aria-hidden=\"true\"><span class=\"holm-compare-knob\">↔</span></div>\
             <span class=\"holm-compare-tag is-left\">{lbl_before}</span>\
             <span class=\"holm-compare-tag is-right\">{lbl_after}</span>\
             <input class=\"holm-compare-range\" type=\"range\" min=\"0\" max=\"100\" value=\"50\" aria-label=\"{range_aria}\">\
           </div>\
         </section>",
        count = pairs.len(),
        dual = if dual_record_mode { "true" } else { "false" },
        heading = escape_html(heading),
        mode_badge = escape_html(mode_badge),
        lbl_before = escape_html(lbl_before),
        lbl_after = escape_html(lbl_after),
        range_aria = escape_html(heading),
    )
}

/// Self-contained CSS rules for `ImagePinboard`, `Filmstrip`, and `CompareSlider`.
pub const MEDIA_V5_CSS: &str = r#"
/* v0.5.0 WS-E: ImagePinboard, Filmstrip, CompareSlider */
.holm-media-v5-header { display:flex; align-items:center; justify-content:space-between; gap:10px; margin-bottom:10px; flex-wrap:wrap; }
.holm-media-v5-notice { font-size:12px; color:var(--tone-warning); background:var(--tone-warning-soft); border-radius:var(--r-sm); padding:6px 10px; margin:0 0 10px; }
.holm-pinboard-stage { position:relative; width:100%; aspect-ratio:4/3; border-radius:var(--r-md); overflow:hidden; background:var(--bg-subtle); border:var(--border); }
.holm-pinboard-img { width:100%; height:100%; object-fit:cover; display:block; }
.holm-pinboard-placeholder { width:100%; height:100%; display:flex; align-items:center; justify-content:center; color:var(--text-secondary); font-size:13px; padding:16px; text-align:center; }
.holm-pin { position:absolute; transform:translate(-50%,-50%); z-index:2; }
.holm-pin-dot { width:24px; height:24px; border-radius:999px; border:2px solid var(--bg-card); background:var(--accent); color:var(--accent-fg); font-size:11px; font-weight:700; display:flex; align-items:center; justify-content:center; cursor:pointer; box-shadow:0 2px 6px rgba(0,0,0,.22); }
.holm-pin-bubble { position:absolute; bottom:calc(100% + 6px); left:50%; transform:translateX(-50%); min-width:96px; max-width:180px; padding:5px 8px; border-radius:var(--r-sm); background:var(--bg-card); color:var(--text-primary); border:var(--border); box-shadow:0 4px 12px rgba(0,0,0,.14); font-size:11px; line-height:1.35; display:none; flex-direction:column; gap:2px; pointer-events:none; }
.holm-pin:hover .holm-pin-bubble, .holm-pin:focus-within .holm-pin-bubble, .holm-pin.is-open .holm-pin-bubble { display:flex; }
.holm-pin.is-edge-left .holm-pin-bubble { left:0; transform:translateX(0); }
.holm-pin.is-edge-right .holm-pin-bubble { left:auto; right:0; transform:translateX(0); }
.holm-pin-note { color:var(--text-secondary); }
.holm-filmstrip-track { display:flex; gap:10px; overflow-x:auto; padding-bottom:6px; scroll-snap-type:x proximity; }
.holm-filmstrip-frame { flex:0 0 180px; margin:0; scroll-snap-align:start; background:var(--bg-card); border:var(--border); border-radius:var(--r-md); overflow:hidden; display:flex; flex-direction:column; }
.holm-filmstrip-img { width:100%; aspect-ratio:4/3; object-fit:cover; display:block; }
.holm-filmstrip-placeholder { width:100%; aspect-ratio:4/3; display:flex; align-items:center; justify-content:center; text-align:center; padding:10px; font-size:12px; color:var(--text-secondary); background:var(--bg-subtle); }
.holm-filmstrip-meta { padding:7px 9px; display:flex; flex-direction:column; gap:2px; font-size:11px; }
.holm-filmstrip-date { font-family:var(--font-mono); color:var(--text-tertiary); }
.holm-filmstrip-caption { color:var(--text-primary); font-weight:500; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.holm-compare-stage { position:relative; width:100%; aspect-ratio:4/3; border-radius:var(--r-md); overflow:hidden; background:var(--bg-subtle); border:var(--border); user-select:none; }
.holm-compare-layer { position:absolute; inset:0; }
.holm-compare-layer.is-before-layer { clip-path:inset(0 calc(100% - var(--split,50%)) 0 0); }
.holm-compare-img { width:100%; height:100%; object-fit:cover; display:block; }
.holm-compare-placeholder { width:100%; height:100%; display:flex; align-items:flex-end; font-size:12px; color:var(--text-secondary); background:var(--bg-subtle); padding:14px 12px; box-sizing:border-box; }
.holm-compare-placeholder.is-before { background:var(--accent-soft); color:var(--accent); justify-content:flex-start; text-align:left; }
.holm-compare-placeholder.is-after { justify-content:flex-end; text-align:right; }
.holm-compare-placeholder span { max-width:44%; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.holm-compare-divider { position:absolute; top:0; bottom:0; left:var(--split,50%); width:2px; background:var(--bg-card); transform:translateX(-1px); pointer-events:none; box-shadow:0 0 0 1px rgba(0,0,0,.18); }
.holm-compare-knob { position:absolute; top:50%; left:50%; transform:translate(-50%,-50%); width:28px; height:28px; border-radius:999px; background:var(--bg-card); color:var(--text-primary); border:var(--border); display:flex; align-items:center; justify-content:center; font-size:12px; font-weight:700; box-shadow:0 2px 6px rgba(0,0,0,.2); }
.holm-compare-tag { position:absolute; top:10px; max-width:44%; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; padding:2px 8px; border-radius:var(--r-pill); font-size:11px; font-weight:600; background:rgba(15,23,42,.68); color:#fff; pointer-events:none; }
.holm-compare-tag.is-left { left:10px; }
.holm-compare-tag.is-right { right:10px; }
.holm-compare-range { position:absolute; inset:0; width:100%; height:100%; opacity:0; cursor:ew-resize; margin:0; }
.holm-compare-slider.is-eink .holm-compare-placeholder.is-before { background:var(--bg-card); color:var(--text-primary); }
.holm-compare-slider.is-text-mode .holm-compare-stage { aspect-ratio:auto; min-height:176px; background:var(--bg-card); }
.holm-compare-text-pane { width:100%; height:100%; padding:40px 18px 18px; box-sizing:border-box; display:flex; flex-direction:column; gap:6px; font-family:var(--font-serif, Georgia, serif); }
.holm-compare-text-pane.is-before { background:var(--bg-card); color:var(--text-primary); }
.holm-compare-text-pane.is-after { background:var(--bg-subtle); color:var(--text-primary); }
.holm-compare-text-title { font-size:13px; font-weight:700; color:var(--text-secondary); }
.holm-compare-text-body { margin:0; font-size:14px; line-height:1.6; white-space:pre-wrap; }
.holm-compare-slider.is-text-mode .holm-compare-divider { width:2.5px; background:#B43B2E; box-shadow:none; }
.holm-compare-slider.is-text-mode .holm-compare-knob { background:#B43B2E; color:#FCF9F2; border-color:#FCF9F2; }
.holm-compare-slider.is-text-mode .holm-compare-tag { background:rgba(34,29,24,.78); color:#FCF9F2; }
@media (prefers-reduced-motion: reduce) { .holm-pin-bubble, .holm-compare-layer { transition:none; } }
"#;

/// Compact inline JS enhancement (strictly zero `eval`, `innerHTML`, `fetch`, or `localStorage`).
/// Integrator appends this into `STATIC_INLINE_JS` and updates `STATIC_INLINE_JS_SHA256`.
pub const MEDIA_V5_INLINE_JS: &str = r#"document.querySelectorAll('.holm-compare-range').forEach(function(r){var s=r.closest('.holm-compare-stage');if(!s)return;r.addEventListener('input',function(){s.style.setProperty('--split',r.value+'%');});});document.querySelectorAll('.holm-pin-dot').forEach(function(b){b.addEventListener('click',function(){var p=b.closest('.holm-pin');if(p)p.classList.toggle('is-open');});});"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives_gamify::ArchiveMediaBudget;

    const TINY_JPEG: &[u8] = &[
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01,
    ];

    #[test]
    fn template_mode_leaks_zero_personal_images_hex_ids_or_extreme_coords() {
        let secret_hex = "f".repeat(64);
        let mut budget = ArchiveMediaBudget::new();
        let uri = budget.try_inline_jpeg(TINY_JPEG).unwrap();
        let mut map = BTreeMap::new();
        map.insert(secret_hex.clone(), uri);

        let pins = vec![
            PinboardPin {
                record_id: "p1".into(),
                label: "左角".into(),
                note: Some("备注".into()),
                x_norm: 0.02,
                y_norm: 0.99,
                tone: Some(Tone::Accent),
                on_tap: None,
            },
            PinboardPin {
                record_id: "p2".into(),
                label: "右角".into(),
                note: None,
                x_norm: 0.98,
                y_norm: 0.01,
                tone: None,
                on_tap: None,
            },
        ];

        let tpl = render_image_pinboard_html(
            Some("空间标注"),
            Some(&secret_hex),
            &pins,
            Some(&map),
            None,
            true,
            false,
        );
        assert!(!tpl.contains("data:image/jpeg"));
        assert!(!tpl.contains(&secret_hex));
        assert!(tpl.contains("left:10.00%;top:90.00%"));
        assert!(tpl.contains("left:90.00%;top:10.00%"));

        // Non-template mode keeps exact edge coordinates and flips bubble inward.
        let full = render_image_pinboard_html(
            Some("空间标注"),
            Some(&secret_hex),
            &pins,
            Some(&map),
            None,
            false,
            false,
        );
        assert!(full.contains("data:image/jpeg;base64,"));
        assert!(full.contains("is-edge-left"));
        assert!(full.contains("is-edge-right"));
    }

    #[test]
    fn filmstrip_and_compare_slider_render_cleanly_and_escape_xss() {
        let frames = vec![FilmstripItem {
            record_id: "r1".into(),
            attachment_id: Some("a".repeat(64)),
            date_label: "2026-06-01".into(),
            caption: Some("<script>x</script>".into()),
            has_thumb: false,
            on_tap: None,
        }];
        let fs_html = render_filmstrip_html(Some("胶片"), None, &frames, None, None, false, false);
        assert!(!fs_html.contains("<script>"));
        assert!(fs_html.contains("&lt;script&gt;"));
        assert!(fs_html.contains("仅保存在原设备"));

        let pairs = vec![ComparePairItem {
            record_id: "c1".into(),
            before_attachment_id: Some("a".repeat(64)),
            after_attachment_id: Some("b".repeat(64)),
            before_text: None,
            after_text: None,
            date_label: Some("2026-06-02".into()),
            title: Some("对比".into()),
        }];
        let cmp_html = render_compare_slider_html(
            Some("前后对比"),
            Some("前"),
            Some("后"),
            false,
            &pairs,
            None,
            None,
            ThemeStyle::EinkMono,
            false,
            false,
        );
        assert!(cmp_html.contains("type=\"range\""));
        assert!(cmp_html.contains("is-eink"));

        let text_pairs = vec![ComparePairItem {
            record_id: "dj1".into(),
            before_attachment_id: None,
            after_attachment_id: None,
            before_text: Some("预计两周理顺 <script>bad</script>".into()),
            after_text: Some("实际三周平稳落地".into()),
            date_label: Some("2026-06-15".into()),
            title: Some("跨团队重构".into()),
        }];
        let text_html = render_compare_slider_html(
            Some("当时 vs 现在"),
            Some("当时判断"),
            Some("实际结果"),
            false,
            &text_pairs,
            None,
            None,
            ThemeStyle::EditorialPaper,
            false,
            false,
        );
        assert!(text_html.contains("is-text-mode"));
        assert!(text_html.contains("预计两周理顺 &lt;script&gt;bad&lt;/script&gt;"));
        assert!(text_html.contains("实际三周平稳落地"));
        assert!(!text_html.contains("<script>"));
        assert!(!MEDIA_V5_INLINE_JS.contains("innerHTML"));
        assert!(!MEDIA_V5_INLINE_JS.contains("eval("));
        assert!(!MEDIA_V5_INLINE_JS.contains("fetch("));
    }

    #[test]
    fn shared_media_budget_constant_matches_2mib() {
        assert_eq!(SHARED_MEDIA_V5_BASE64_BUDGET_BYTES, 2 * 1024 * 1024);
    }
}
