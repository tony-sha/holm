use holm_ir::{
    CustomThemeDesign, ThemeAppearance, ThemeBanner, ThemeDensity, ThemePackModePalette,
    ThemePackPalette, ThemeSpec, ThemeStyle, ThemeSurface, ThemeTypography, Tone,
};

use crate::error::HtmlError;

/// Escapes text or attribute content for safe insertion into HTML and SVG contexts.
#[must_use]
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escapes a serialized JSON string for safe embedding inside
/// `<script type="application/json" id="holm-spec">...</script>`.
///
/// Strictly follows RFC 8259 §7 using legal Unicode escape sequences only
/// (never emits illegal JSON escapes like `<\!--`):
/// - `<` -> `\u003c` (neutralizes `</`, `<!--`, case-insensitive `<script`, and any HTML tag)
/// - `>` -> `\u003e` (neutralizes `-->` and closing angle brackets)
/// - `&` -> `\u0026` (prevents entity-sniffing edge cases)
/// - `\u{2028}` -> `\u2028`
/// - `\u{2029}` -> `\u2029`
#[must_use]
pub fn escape_json_for_script(raw_json: &str) -> String {
    let mut out = String::with_capacity(raw_json.len());
    for ch in raw_json.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out
}

/// Ensures floating-point SVG coordinates/dimensions are finite; replaces `NaN`/`Inf` with `0.0`.
#[must_use]
pub fn sanitize_finite(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

/// Curated accent palette allowlist matching `holm-validator` Gate 1 and Apple `DesignTokens`.
pub const CURATED_ACCENTS: &[&str] = &[
    "pine", "slate", "amber", "emerald", "indigo", "blue", "teal", "cyan", "mint", "green",
    "yellow", "orange", "red", "pink", "purple", "brown", "gray", "neutral",
];

/// Returns `true` when `accent` is in the curated safe accent allowlist (case-insensitive).
#[must_use]
pub fn is_curated_accent(accent: &str) -> bool {
    let lower = accent.trim().to_ascii_lowercase();
    CURATED_ACCENTS.contains(&lower.as_str())
}

/// Maps an IR `meta.accent` string strictly via allowlist to a static CSS class name.
/// Never interpolates raw IR strings into CSS.
#[must_use]
pub fn accent_class(accent: &str) -> &'static str {
    match accent.to_ascii_lowercase().as_str() {
        "pine" => "accent-pine",
        "slate" => "accent-slate",
        "amber" => "accent-amber",
        "emerald" => "accent-emerald",
        "indigo" => "accent-indigo",
        "blue" => "accent-blue",
        "teal" => "accent-teal",
        "cyan" => "accent-cyan",
        "mint" => "accent-mint",
        "green" => "accent-green",
        "yellow" => "accent-yellow",
        "orange" => "accent-orange",
        "red" => "accent-red",
        "pink" => "accent-pink",
        "purple" => "accent-purple",
        "brown" => "accent-brown",
        "gray" => "accent-gray",
        "neutral" => "accent-neutral",
        _ => "accent-blue",
    }
}

/// Maps a curated [`ThemeStyle`] strictly via match to a static CSS class name.
#[must_use]
pub const fn theme_style_class(style: ThemeStyle) -> &'static str {
    match style {
        ThemeStyle::Native => "theme-native",
        ThemeStyle::EditorialPaper => "theme-editorial-paper",
        ThemeStyle::SwissBrutal => "theme-swiss-brutal",
        ThemeStyle::CyberTelemetry => "theme-cyber-telemetry",
        ThemeStyle::BentoGlass => "theme-bento-glass",
        ThemeStyle::EinkMono => "theme-eink-mono",
        ThemeStyle::WashiJournal => "theme-washi-journal",
        ThemeStyle::RetroArcade => "theme-retro-arcade",
        ThemeStyle::FilmStudio => "theme-film-studio",
        ThemeStyle::BotanicalZen => "theme-botanical-zen",
        ThemeStyle::BlueprintArch => "theme-blueprint-arch",
        ThemeStyle::WarmClay => "theme-warm-clay",
    }
}

/// Maps a [`ThemeSurface`] knob strictly via match to a static CSS class name.
#[must_use]
pub const fn theme_surface_class(surface: ThemeSurface) -> &'static str {
    match surface {
        ThemeSurface::Auto => "surface-auto",
        ThemeSurface::Clean => "surface-clean",
        ThemeSurface::Textured => "surface-textured",
        ThemeSurface::Glass => "surface-glass",
        ThemeSurface::Flat => "surface-flat",
    }
}

/// Maps a [`ThemeTypography`] knob strictly via match to a static CSS class name.
#[must_use]
pub const fn theme_typography_class(typography: ThemeTypography) -> &'static str {
    match typography {
        ThemeTypography::Auto => "typo-auto",
        ThemeTypography::Sans => "typo-sans",
        ThemeTypography::Serif => "typo-serif",
        ThemeTypography::Mono => "typo-mono",
        ThemeTypography::Rounded => "typo-rounded",
    }
}

/// Maps a [`ThemeDensity`] knob strictly via match to a static CSS class name.
#[must_use]
pub const fn theme_density_class(density: ThemeDensity) -> &'static str {
    match density {
        ThemeDensity::Comfortable => "density-comfortable",
        ThemeDensity::Compact => "density-compact",
    }
}

/// Maps a [`ThemeBanner`] knob strictly via match to a static CSS class name.
#[must_use]
pub const fn theme_banner_class(banner: ThemeBanner) -> &'static str {
    match banner {
        ThemeBanner::None => "banner-none",
        ThemeBanner::Horizon => "banner-horizon",
        ThemeBanner::Grid => "banner-grid",
        ThemeBanner::Dots => "banner-dots",
        ThemeBanner::Wash => "banner-wash",
    }
}

/// Builds the complete allowlisted CSS class list for the root `<html>` element from `meta.accent`
/// and optional [`ThemeSpec`]. Zero raw IR strings are ever emitted.
#[must_use]
pub fn build_root_theme_classes(meta_accent: &str, theme: Option<&ThemeSpec>) -> String {
    let resolved = theme.cloned().unwrap_or_default();
    let mut classes = vec![
        theme_style_class(resolved.style),
        theme_surface_class(resolved.surface),
        theme_typography_class(resolved.typography),
        theme_density_class(resolved.density),
        theme_banner_class(resolved.banner),
    ];

    if resolved.style != ThemeStyle::EinkMono {
        if let Some(theme_accent) = resolved
            .accent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            classes.push(accent_class(theme_accent));
        } else if resolved.style == ThemeStyle::Native {
            classes.push(accent_class(meta_accent));
        }
    }

    if let Some(custom) = resolved.custom_design.as_ref() {
        if let Some(shadow) = custom.shadow_style.as_deref() {
            if let Some(cls) = custom_shadow_class(shadow) {
                classes.push(cls);
            }
        }
        if let Some(pattern) = custom.surface_pattern.as_deref() {
            if let Some(cls) = custom_surface_pattern_class(pattern) {
                classes.push(cls);
            }
        }
    }

    classes.join(" ")
}

fn custom_shadow_class(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" => Some("custom-shadow-none"),
        "soft" => Some("custom-shadow-soft"),
        "hard" => Some("custom-shadow-hard"),
        "recessed" => Some("custom-shadow-recessed"),
        "frosted" => Some("custom-shadow-frosted"),
        _ => None,
    }
}

fn custom_surface_pattern_class(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" => Some("custom-pattern-none"),
        "dots" => Some("custom-pattern-dots"),
        "grid" => Some("custom-pattern-grid"),
        "diagonal" => Some("custom-pattern-diagonal"),
        "paper_grain" => Some("custom-pattern-paper-grain"),
        "linen_weave" => Some("custom-pattern-linen-weave"),
        "halftone_soft" => Some("custom-pattern-halftone-soft"),
        "terrazzo_subtle" => Some("custom-pattern-terrazzo-subtle"),
        _ => None,
    }
}

/// Maps an IR `Tone` strictly via match to a static CSS class name.
/// Note: IR `Tone::Danger` maps to `.tone-danger` (aligned with SwiftUI `.critical`).
#[must_use]
pub fn tone_class(tone: Option<Tone>) -> &'static str {
    match tone {
        None | Some(Tone::Neutral) => "tone-neutral",
        Some(Tone::Accent) => "tone-accent",
        Some(Tone::Positive) => "tone-positive",
        Some(Tone::Warning) => "tone-warning",
        Some(Tone::Danger) => "tone-danger",
    }
}

/// Computes the Base64-encoded SHA-256 hash of `script` for use in a CSP `script-src` directive.
#[must_use]
pub fn csp_script_sha256(script: &str) -> String {
    let digest = sha256_digest(script.as_bytes());
    base64_encode(&digest)
}

/// Builds the strict Content-Security-Policy `<meta>` tag pinning the single static inline JS hash.
#[must_use]
pub fn build_csp_meta(script_sha256: &str) -> String {
    format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-{hash}'; img-src data:; base-uri 'none'; form-action 'none';\">",
        hash = escape_html(script_sha256)
    )
}

fn validate_strict_hex_rgb(slot: &str, value: &str) -> Result<String, HtmlError> {
    let trimmed = value.trim();
    let bytes = trimmed.as_bytes();
    let ok =
        bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|b| b.is_ascii_hexdigit());
    if !ok {
        return Err(HtmlError::InvalidThemeColor {
            slot: slot.to_string(),
            value: value.to_string(),
        });
    }
    Ok(trimmed.to_ascii_uppercase())
}

fn format_pack_vars(prefix: &str, mode: &ThemePackModePalette) -> Result<String, HtmlError> {
    let bg_surface = validate_strict_hex_rgb(&format!("{prefix}.bg_surface"), &mode.bg_surface)?;
    let bg_card = validate_strict_hex_rgb(&format!("{prefix}.bg_card"), &mode.bg_card)?;
    let text_primary =
        validate_strict_hex_rgb(&format!("{prefix}.text_primary"), &mode.text_primary)?;
    let text_secondary =
        validate_strict_hex_rgb(&format!("{prefix}.text_secondary"), &mode.text_secondary)?;
    let accent = validate_strict_hex_rgb(&format!("{prefix}.accent"), &mode.accent)?;
    let accent_fg = validate_strict_hex_rgb(&format!("{prefix}.accent_fg"), &mode.accent_fg)?;
    Ok(format!(
        "--bg-surface:{bg_surface};--bg-card:{bg_card};--text-primary:{text_primary};--text-secondary:{text_secondary};--accent:{accent};--accent-fg:{accent_fg};"
    ))
}

/// Validates and serializes a [`ThemePackPalette`] into a `<style id="holm-pack-palette">` block
/// emitting ONLY the 6 fixed CSS custom properties for `light` and `dark` modes.
/// Rejects any non-`#RRGGBB` string so arbitrary CSS, URLs, `@import`, or scripts can never enter HTML.
pub fn build_pack_palette_style(palette: &ThemePackPalette) -> Result<String, HtmlError> {
    let light_vars = format_pack_vars("light", &palette.light)?;
    let dark_vars = format_pack_vars("dark", &palette.dark)?;
    Ok(format!(
        "<style id=\"holm-pack-palette\">:root{{{light_vars}}}@media (prefers-color-scheme: dark){{:root:not([data-theme=\"light\"]){{{dark_vars}}}}}[data-theme=\"dark\"]{{{dark_vars}}}</style>"
    ))
}

/// Validates and serializes an Agent-authored [`CustomThemeDesign`] into an inline
/// `<style id="holm-custom-theme">` block emitting ONLY strict `#RRGGBB` color and bounded integer
/// CSS custom properties (zero external URLs, zero `@import`, zero arbitrary CSS).
pub fn build_custom_theme_style(design: &CustomThemeDesign) -> Result<String, HtmlError> {
    let mut vars = String::new();
    let color_slots: [(&str, &str, Option<&str>); 8] = [
        ("canvas_bg", "--bg-surface", design.canvas_bg.as_deref()),
        ("card_bg", "--bg-card", design.card_bg.as_deref()),
        (
            "ink_primary",
            "--text-primary",
            design.ink_primary.as_deref(),
        ),
        (
            "ink_secondary",
            "--text-secondary",
            design.ink_secondary.as_deref(),
        ),
        ("accent", "--accent", design.accent.as_deref()),
        ("accent_fg", "--accent-fg", design.accent_fg.as_deref()),
        (
            "accent_secondary",
            "--accent-secondary",
            design.accent_secondary.as_deref(),
        ),
        (
            "border_color",
            "--border-color",
            design.border_color.as_deref(),
        ),
    ];

    for (slot_name, css_var, raw) in color_slots {
        if let Some(val) = raw {
            let clean = validate_strict_hex_rgb(&format!("custom_design.{slot_name}"), val)?;
            vars.push_str(css_var);
            vars.push(':');
            vars.push_str(&clean);
            vars.push(';');
        }
    }

    if let Some(radius) = design.card_radius {
        let clamped = radius.min(24);
        vars.push_str(&format!("--card-radius:{clamped}px;"));
    }
    if let Some(width) = design.border_width {
        let clamped = width.min(3);
        vars.push_str(&format!("--border-width:{clamped}px;"));
    }

    if vars.is_empty() {
        return Ok(String::new());
    }

    let css = match design.appearance.unwrap_or(ThemeAppearance::System) {
        ThemeAppearance::Light => format!(
            ":root,:root[data-theme=\"light\"]{{{vars}}}@media (prefers-color-scheme: dark){{:root:not([data-theme=\"dark\"]){{{vars}}}}}"
        ),
        ThemeAppearance::Dark => format!(
            ":root,:root[data-theme=\"dark\"]{{{vars}}}@media (prefers-color-scheme: light){{:root:not([data-theme=\"light\"]){{{vars}}}}}"
        ),
        ThemeAppearance::System => format!(":root{{{vars}}}"),
    };
    Ok(format!("<style id=\"holm-custom-theme\">{css}</style>"))
}

/// Pure-Rust FIPS 180-4 SHA-256 (zero external crate dependencies).
#[must_use]
pub fn sha256_digest(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.as_chunks::<64>().0 {
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Standard RFC 4648 Base64 encoding (zero external crate dependencies).
#[must_use]
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };

        let n = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
