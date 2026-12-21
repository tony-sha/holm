//! Offline HTML/CSS/SVG renderer and progressive-enhancement JS snippet for v0.5.0 WS-F
//! `TactileDial` primitive.
//!
//! Designed to be wired into `crates/holm-html/src/lib.rs`, `render.rs`, and `assets.rs`
//! by the Stage 2 Integrator (remember to recompute `STATIC_INLINE_JS_SHA256` and stay
//! `<= 6,144` bytes per INV-6!).
//!
//! Security & offline guarantees:
//! - Every dynamic text/attribute is escaped via [`escape_html`].
//! - Every numeric value is sanitized via [`sanitize_finite`] and quantized cleanly to `step`.
//! - Zero external URLs, zero `eval` / `new Function` / `innerHTML` / `fetch` / `localStorage`.
//! - Respects `@media (prefers-reduced-motion: reduce)` across all transitions.

use holm_ir::Tone;
use holm_runtime::primitives_tactile::{
    dial_fraction, dial_precision, format_dial_value, quantize_dial_value, resolve_dial_label,
    sanitize_dial_bounds,
};

use crate::security::{escape_html, sanitize_finite, tone_class};

/// Theme-aware CSS rules for `TactileDial`, bound to the active CSS variables in `assets.rs`.
pub const TACTILE_DIAL_CSS: &str = r#"
/* === WS-F TactileDial Primitive === */
.holm-tactile-dial {
  display: flex;
  flex-direction: column;
  gap: var(--sp-3, 12px);
  padding: var(--sp-4, 14px);
  background: var(--bg-card);
  border: var(--border);
  border-radius: var(--r-md, 12px);
  box-shadow: var(--shadow-card, none);
  color: var(--text-primary);
}
.holm-dial-header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--sp-2, 8px);
}
.holm-dial-title {
  margin: 0;
  font-size: 0.95rem;
  font-weight: 600;
  color: var(--text-primary);
}
.holm-dial-value-wrap {
  display: inline-flex;
  align-items: baseline;
  gap: 3px;
  font-variant-numeric: tabular-nums;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.holm-dial-readout {
  font-size: 1.25rem;
  font-weight: 700;
  color: var(--dial-accent, var(--accent));
}
.holm-dial-unit {
  font-size: 0.78rem;
  color: var(--text-secondary);
}
.holm-dial-track-box {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.holm-dial-ticks {
  display: block;
  width: 100%;
  height: 18px;
  color: var(--text-tertiary, var(--text-secondary));
}
.holm-dial-ticks line {
  stroke: currentColor;
  stroke-linecap: round;
  opacity: 0.45;
}
.holm-dial-ticks line.is-major {
  opacity: 0.8;
}
.holm-dial-ticks line.is-active {
  stroke: var(--dial-accent, var(--accent));
  opacity: 1;
}
.holm-dial-range {
  -webkit-appearance: none;
  appearance: none;
  width: 100%;
  height: 28px;
  margin: 0;
  background: transparent;
  cursor: pointer;
}
.holm-dial-range::-webkit-slider-runnable-track {
  height: 4px;
  border-radius: 999px;
  background: var(--bg-subtle, rgba(128,128,128,0.22));
}
.holm-dial-range::-webkit-slider-thumb {
  -webkit-appearance: none;
  appearance: none;
  width: 18px;
  height: 18px;
  margin-top: -7px;
  border-radius: 999px;
  background: var(--dial-accent, var(--accent));
  border: 2px solid var(--bg-card);
  box-shadow: 0 1px 3px rgba(0,0,0,0.24);
  transition: transform 120ms ease;
}
.holm-dial-range:focus-visible {
  outline: 2px solid var(--dial-accent, var(--accent));
  outline-offset: 2px;
  border-radius: 6px;
}
.holm-dial-range:active::-webkit-slider-thumb {
  transform: scale(1.12);
}
.holm-dial-bounds {
  display: flex;
  justify-content: space-between;
  font-size: 0.72rem;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-variant-numeric: tabular-nums;
  color: var(--text-secondary);
}
.holm-dial-hint {
  font-size: 0.72rem;
  color: var(--text-secondary);
}
.theme-swiss_brutal .holm-dial-range::-webkit-slider-thumb,
.theme-retro_arcade .holm-dial-range::-webkit-slider-thumb {
  border-radius: 2px;
}
.theme-eink_mono .holm-dial-readout {
  color: var(--text-primary);
}
.theme-eink_mono .holm-dial-range::-webkit-slider-thumb {
  background: var(--text-primary);
}
@media (prefers-reduced-motion: reduce) {
  .holm-dial-range::-webkit-slider-thumb {
    transition: none;
  }
  .holm-dial-range:active::-webkit-slider-thumb {
    transform: none;
  }
}
"#;

/// Ultra-compact progressive-enhancement JS snippet for `TactileDial` (safe under strict CSP).
///
/// Reuses the helper style of `STATIC_INLINE_JS` (`Q`, `q`, `A`, `E`). Keeps readout quantized
/// with zero floating-point tail noise when dragged or stepped via keyboard `ArrowLeft`/`ArrowRight`.
pub const TACTILE_DIAL_JS_SNIPPET: &str = r#"E(Q('[data-dial-id]'),function(el){var rg=q('[data-dial-range]',el),ro=q('[data-dial-readout]',el),mn=+A(el,'data-dial-min')||0,mx=+A(el,'data-dial-max')||10,sp=+A(el,'data-dial-step')||1,dc=+A(el,'data-dial-dec')||0;function fd(v){var n=Math.min(mx,Math.max(mn,mn+Math.round((v-mn)/sp)*sp));var r=Number(n.toFixed(dc));return r===0?(0).toFixed(dc):r.toFixed(dc);}if(rg&&ro){rg.addEventListener('input',function(){var f=fd(+rg.value);ro.textContent=f;S(rg,'aria-valuenow',f);S(rg,'aria-valuetext',f+(A(el,'data-dial-unit')||''));});}});"#;

/// Input parameters for [`render_tactile_dial_html`].
pub struct TactileDialHtmlInput<'a> {
    pub node_id: &'a str,
    pub field: Option<&'a str>,
    pub state_key: Option<&'a str>,
    pub label: &'a str,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub unit: Option<&'a str>,
    pub tone: Option<Tone>,
    pub has_on_change: bool,
    pub is_en: bool,
}

/// Renders an accessible, progressively enhanced offline HTML `TactileDial`.
#[must_use]
pub fn render_tactile_dial_html(input: TactileDialHtmlInput<'_>) -> String {
    let (safe_min, safe_max, safe_step) = sanitize_dial_bounds(
        sanitize_finite(input.min),
        sanitize_finite(input.max),
        sanitize_finite(input.step),
    );
    let decimals = dial_precision(safe_min, safe_max, safe_step);
    let quantized =
        quantize_dial_value(sanitize_finite(input.value), safe_min, safe_max, safe_step);
    let value_str = format_dial_value(quantized, safe_min, safe_max, safe_step);
    let min_str = format_dial_value(safe_min, safe_min, safe_max, safe_step);
    let max_str = format_dial_value(safe_max, safe_min, safe_max, safe_step);
    let step_str = format!("{safe_step}");
    let frac = dial_fraction(quantized, safe_min, safe_max);

    let heading = resolve_dial_label(input.label, input.field, input.state_key, input.is_en);
    let unit_trimmed = input.unit.map(str::trim).unwrap_or("");
    let unit_span = if unit_trimmed.is_empty() {
        String::new()
    } else {
        format!(
            "<span class=\"holm-dial-unit\">{}</span>",
            escape_html(unit_trimmed)
        )
    };
    let aria_valuetext = if unit_trimmed.is_empty() {
        value_str.clone()
    } else {
        format!("{value_str} {unit_trimmed}")
    };

    let field_attr = input
        .field
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|f| format!(" name=\"{}\"", escape_html(f)))
        .unwrap_or_default();
    let state_attr = input
        .state_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|k| format!(" data-state-key=\"{}\"", escape_html(k)))
        .unwrap_or_default();

    let readonly_hint = if input.has_on_change {
        let msg = if input.is_en {
            "Preview only · Open in Holm App to save dial changes"
        } else {
            "仅离线预览 · 在 Holm App 内调节可实时保存"
        };
        format!("<div class=\"holm-dial-hint\">{}</div>", escape_html(msg))
    } else {
        String::new()
    };

    // 25 crisp mechanical ruler ticks inside a responsive SVG.
    let tick_count = 24usize;
    let mut ticks_svg = String::new();
    for i in 0..=tick_count {
        let t = (i as f64) / (tick_count as f64);
        let x = 2.0 + t * 236.0;
        let is_major = i % 6 == 0;
        let is_active = t <= frac + 1e-6;
        let y1 = if is_major { 2.0 } else { 7.0 };
        let y2 = 16.0;
        let cls = match (is_major, is_active) {
            (true, true) => " class=\"is-major is-active\"",
            (true, false) => " class=\"is-major\"",
            (false, true) => " class=\"is-active\"",
            (false, false) => "",
        };
        ticks_svg.push_str(&format!(
            "<line x1=\"{x:.1}\" y1=\"{y1:.1}\" x2=\"{x:.1}\" y2=\"{y2:.1}\" stroke-width=\"{}\"{cls}/>",
            if is_major { "1.6" } else { "1.0" },
        ));
    }

    format!(
        "<section class=\"holm-section holm-tactile-dial {tone_cls}\" data-primitive=\"tactile_dial\" data-dial-id=\"{id}\" data-dial-min=\"{min_str}\" data-dial-max=\"{max_str}\" data-dial-step=\"{step_str}\" data-dial-dec=\"{decimals}\" data-dial-unit=\"{unit_attr}\"{state_attr}>\
           <div class=\"holm-dial-header\">\
             <h3 class=\"holm-dial-title\">{heading}</h3>\
             <div class=\"holm-dial-value-wrap\">\
               <span class=\"holm-dial-readout\" data-dial-readout>{value_str}</span>{unit_span}\
             </div>\
           </div>\
           <div class=\"holm-dial-track-box\">\
             <svg class=\"holm-dial-ticks\" viewBox=\"0 0 240 18\" preserveAspectRatio=\"none\" aria-hidden=\"true\">{ticks_svg}</svg>\
             <input class=\"holm-dial-range\" type=\"range\" data-dial-range{field_attr} min=\"{min_str}\" max=\"{max_str}\" step=\"{step_str}\" value=\"{value_str}\" aria-label=\"{aria_label}\" aria-valuemin=\"{min_str}\" aria-valuemax=\"{max_str}\" aria-valuenow=\"{value_str}\" aria-valuetext=\"{aria_vt}\" />\
           </div>\
           <div class=\"holm-dial-bounds\"><span>{min_str}</span><span>{max_str}</span></div>\
           {readonly_hint}\
         </section>",
        tone_cls = tone_class(input.tone),
        id = escape_html(input.node_id),
        unit_attr = escape_html(unit_trimmed),
        heading = escape_html(&heading),
        aria_label = escape_html(&heading),
        aria_vt = escape_html(&aria_valuetext),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_quantized_tactile_dial_and_escapes_xss() {
        let html = render_tactile_dial_html(TactileDialHtmlInput {
            node_id: "dial\"><script>alert(1)</script>",
            field: Some("caffeine_mg"),
            state_key: Some("goal_state"),
            label: "<img src=x onerror=alert(1)>",
            value: 4.300000000000001,
            min: 0.0,
            max: 10.0,
            step: 0.1,
            unit: Some("<b>mg</b>"),
            tone: Some(Tone::Accent),
            has_on_change: true,
            is_en: false,
        });

        assert!(html.contains("data-dial-readout>4.3</span>"));
        assert!(html.contains("aria-valuenow=\"4.3\""));
        assert!(html.contains("name=\"caffeine_mg\""));
        assert!(html.contains("data-state-key=\"goal_state\""));
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(!html.contains("<img src=x"));
        assert!(!html.contains("<b>mg</b>"));
        assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(html.contains("仅离线预览"));
    }

    #[test]
    fn clamps_and_humanizes_bare_field_fallback() {
        let html = render_tactile_dial_html(TactileDialHtmlInput {
            node_id: "d1",
            field: Some("daily_water_ml"),
            state_key: None,
            label: "   ",
            value: 9999.0,
            min: 0.0,
            max: 3000.0,
            step: 250.0,
            unit: Some("ml"),
            tone: None,
            has_on_change: false,
            is_en: true,
        });
        assert!(html.contains("Daily Water Ml"));
        assert!(html.contains("data-dial-readout>3000</span>"));
        assert!(html.contains("aria-valuetext=\"3000 ml\""));
    }

    #[test]
    fn inline_js_snippet_is_compact_and_csp_safe() {
        assert!(
            TACTILE_DIAL_JS_SNIPPET.len() < 600,
            "snippet too large: {} bytes",
            TACTILE_DIAL_JS_SNIPPET.len()
        );
        for forbidden in [
            "eval(",
            "new Function",
            "document.write",
            "innerHTML",
            "outerHTML",
            "fetch(",
            "localStorage",
        ] {
            assert!(
                !TACTILE_DIAL_JS_SNIPPET.contains(forbidden),
                "forbidden API in JS snippet: {forbidden}"
            );
        }
        assert!(TACTILE_DIAL_CSS.contains("@media (prefers-reduced-motion: reduce)"));
    }
}
