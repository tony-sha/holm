//! Closed, safe community theme pack schema (`holm.theme-pack/v1`) and pure Rust WCAG AA validator.
//!
//! Only fixed `#RRGGBB` color slots are accepted — zero arbitrary CSS, URLs, `@import`, fonts, or JS.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Canonical schema identifier for Holm theme pack files.
pub const THEME_PACK_SCHEMA_VERSION: &str = "holm.theme-pack/v1";

/// Maximum accepted raw JSON byte size for a single theme pack file (`16 KiB`).
pub const MAX_THEME_PACK_BYTES: usize = 16 * 1024;

/// Minimum required WCAG AA contrast ratio for normal text and accent foreground pairs.
pub const WCAG_AA_MIN_CONTRAST: f64 = 4.5;

/// Fixed 6-slot color palette for one appearance mode (`light` or `dark`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemePackModePalette {
    pub bg_surface: String,
    pub bg_card: String,
    pub text_primary: String,
    pub text_secondary: String,
    pub accent: String,
    pub accent_fg: String,
}

impl ThemePackModePalette {
    /// Returns all 6 fixed slot `(name, value)` pairs in deterministic order.
    #[must_use]
    pub fn slots(&self) -> [(&'static str, &str); 6] {
        [
            ("bg_surface", self.bg_surface.as_str()),
            ("bg_card", self.bg_card.as_str()),
            ("text_primary", self.text_primary.as_str()),
            ("text_secondary", self.text_secondary.as_str()),
            ("accent", self.accent.as_str()),
            ("accent_fg", self.accent_fg.as_str()),
        ]
    }
}

/// Dual-mode closed palette stored on [`crate::ir::ThemeSpec::pack_palette`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemePackPalette {
    pub light: ThemePackModePalette,
    pub dark: ThemePackModePalette,
}

/// Closed theme pack file payload (`holm.theme-pack/v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemePack {
    pub schema_version: String,
    pub pack_id: String,
    pub name: String,
    pub name_en: String,
    pub author: String,
    pub palette: ThemePackPalette,
}

/// Structured validation error for a [`ThemePack`] or [`ThemePackPalette`].
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ThemePackError {
    #[error("theme pack exceeds maximum size of {max_bytes} bytes (got {actual_bytes})")]
    TooLarge {
        max_bytes: usize,
        actual_bytes: usize,
    },
    #[error("invalid theme pack JSON: {reason}")]
    InvalidJson { reason: String },
    #[error("unsupported theme pack schema_version '{found}', expected '{expected}'")]
    UnsupportedSchemaVersion { expected: String, found: String },
    #[error("invalid pack_id '{pack_id}': must match ^[a-z][a-z0-9_]{{1,47}}$")]
    InvalidPackId { pack_id: String },
    #[error("required theme pack metadata field '{field}' must not be blank")]
    BlankField { field: &'static str },
    #[error("invalid hex color for '{mode}.{slot}': '{value}' (expected #RRGGBB)")]
    InvalidHexColor {
        mode: &'static str,
        slot: &'static str,
        value: String,
    },
    #[error("contrast ratio for '{mode}.{fg_slot}' on '{mode}.{bg_slot}' is {ratio:.2}:1 (minimum {min:.1}:1 required)")]
    LowContrast {
        mode: &'static str,
        fg_slot: &'static str,
        bg_slot: &'static str,
        ratio: f64,
        min: f64,
    },
}

/// Checks whether `raw` is strictly a `#RRGGBB` 7-byte ASCII hex color string.
#[must_use]
pub fn is_valid_hex_color(raw: &str) -> bool {
    parse_hex_rgb(raw).is_some()
}

/// Parses a strict `#RRGGBB` color string into `(r, g, b)` bytes.
#[must_use]
pub fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let bytes = raw.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return None;
    }
    if !bytes[1..].iter().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&raw[1..3], 16).ok()?;
    let g = u8::from_str_radix(&raw[3..5], 16).ok()?;
    let b = u8::from_str_radix(&raw[5..7], 16).ok()?;
    Some((r, g, b))
}

fn srgb_channel_to_linear(channel: u8) -> f64 {
    let c = (channel as f64) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Computes WCAG 2.x relative luminance in `[0.0, 1.0]` for an sRGB triplet.
#[must_use]
pub fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    let r = srgb_channel_to_linear(rgb.0);
    let g = srgb_channel_to_linear(rgb.1);
    let b = srgb_channel_to_linear(rgb.2);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Computes WCAG 2.x contrast ratio in `[1.0, 21.0]` between two sRGB triplets.
#[must_use]
pub fn contrast_ratio_rgb(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (lighter, darker) = if la >= lb { (la, lb) } else { (lb, la) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Computes WCAG 2.x contrast ratio between two `#RRGGBB` hex colors.
#[must_use]
pub fn contrast_ratio_hex(a: &str, b: &str) -> Option<f64> {
    Some(contrast_ratio_rgb(parse_hex_rgb(a)?, parse_hex_rgb(b)?))
}

fn is_valid_pack_id(id: &str) -> bool {
    let len = id.len();
    if !(2..=48).contains(&len) {
        return false;
    }
    let mut bytes = id.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn validate_mode_palette(
    mode: &'static str,
    palette: &ThemePackModePalette,
    errors: &mut Vec<ThemePackError>,
) {
    let mut parsed = [None; 6];
    for (idx, (slot, value)) in palette.slots().into_iter().enumerate() {
        match parse_hex_rgb(value) {
            Some(rgb) => parsed[idx] = Some(rgb),
            None => errors.push(ThemePackError::InvalidHexColor {
                mode,
                slot,
                value: value.to_string(),
            }),
        }
    }

    // Indices match `ThemePackModePalette::slots`:
    // 0=bg_surface, 1=bg_card, 2=text_primary, 3=text_secondary, 4=accent, 5=accent_fg
    let checks: [(&'static str, usize, &'static str, usize); 4] = [
        ("text_primary", 2, "bg_card", 1),
        ("text_primary", 2, "bg_surface", 0),
        ("text_secondary", 3, "bg_card", 1),
        ("accent_fg", 5, "accent", 4),
    ];

    for (fg_slot, fg_idx, bg_slot, bg_idx) in checks {
        if let (Some(fg), Some(bg)) = (parsed[fg_idx], parsed[bg_idx]) {
            let ratio = contrast_ratio_rgb(fg, bg);
            if ratio < WCAG_AA_MIN_CONTRAST {
                errors.push(ThemePackError::LowContrast {
                    mode,
                    fg_slot,
                    bg_slot,
                    ratio,
                    min: WCAG_AA_MIN_CONTRAST,
                });
            }
        }
    }
}

/// Validates a dual-mode [`ThemePackPalette`] for strict `#RRGGBB` formatting and WCAG AA `>= 4.5:1`.
///
/// Returns `Ok(())` when all 12 colors and all 8 contrast pairs (4 light + 4 dark) pass.
pub fn validate_theme_pack_palette(palette: &ThemePackPalette) -> Result<(), Vec<ThemePackError>> {
    let mut errors = Vec::new();
    validate_mode_palette("light", &palette.light, &mut errors);
    validate_mode_palette("dark", &palette.dark, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Validates a full [`ThemePack`] (schema version, ID, metadata, and dual-mode palette).
pub fn validate_theme_pack(pack: &ThemePack) -> Result<(), Vec<ThemePackError>> {
    let mut errors = Vec::new();
    if pack.schema_version != THEME_PACK_SCHEMA_VERSION {
        errors.push(ThemePackError::UnsupportedSchemaVersion {
            expected: THEME_PACK_SCHEMA_VERSION.to_string(),
            found: pack.schema_version.clone(),
        });
    }
    if !is_valid_pack_id(&pack.pack_id) {
        errors.push(ThemePackError::InvalidPackId {
            pack_id: pack.pack_id.clone(),
        });
    }
    if pack.name.trim().is_empty() {
        errors.push(ThemePackError::BlankField { field: "name" });
    }
    if pack.name_en.trim().is_empty() {
        errors.push(ThemePackError::BlankField { field: "name_en" });
    }
    if pack.author.trim().is_empty() {
        errors.push(ThemePackError::BlankField { field: "author" });
    }
    validate_mode_palette("light", &pack.palette.light, &mut errors);
    validate_mode_palette("dark", &pack.palette.dark, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Parses and validates a raw `holm.theme-pack/v1` JSON string (`<= 16 KiB`, `deny_unknown_fields`).
pub fn parse_and_validate_theme_pack(raw_json: &str) -> Result<ThemePack, Vec<ThemePackError>> {
    if raw_json.len() > MAX_THEME_PACK_BYTES {
        return Err(vec![ThemePackError::TooLarge {
            max_bytes: MAX_THEME_PACK_BYTES,
            actual_bytes: raw_json.len(),
        }]);
    }
    let pack: ThemePack = serde_json::from_str(raw_json).map_err(|err| {
        vec![ThemePackError::InvalidJson {
            reason: err.to_string(),
        }]
    })?;
    validate_theme_pack(&pack)?;
    Ok(pack)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_kyoto_matcha_json() -> String {
        serde_json::json!({
            "schema_version": "holm.theme-pack/v1",
            "pack_id": "kyoto_matcha",
            "name": "京都抹茶",
            "name_en": "Kyoto Matcha",
            "author": "Holm Community",
            "palette": {
                "light": {
                    "bg_surface": "#F4F6F0",
                    "bg_card": "#FFFFFF",
                    "text_primary": "#1D261C",
                    "text_secondary": "#4A5947",
                    "accent": "#2E6A43",
                    "accent_fg": "#FFFFFF"
                },
                "dark": {
                    "bg_surface": "#121712",
                    "bg_card": "#1A211A",
                    "text_primary": "#ECF2EA",
                    "text_secondary": "#A7B8A3",
                    "accent": "#76C48D",
                    "accent_fg": "#0F1B12"
                }
            }
        })
        .to_string()
    }

    #[test]
    fn valid_theme_pack_passes_wcag_aa_both_modes() {
        let pack = parse_and_validate_theme_pack(&sample_kyoto_matcha_json())
            .expect("kyoto_matcha should pass WCAG AA");
        assert_eq!(pack.pack_id, "kyoto_matcha");
        assert!(contrast_ratio_hex("#000000", "#FFFFFF").unwrap() > 20.9);
        assert!(contrast_ratio_hex("#FFFFFF", "#FFFFFF").unwrap() < 1.01);
    }

    #[test]
    fn low_contrast_palette_reports_measured_ratio() {
        let json = serde_json::json!({
            "schema_version": "holm.theme-pack/v1",
            "pack_id": "bad_contrast",
            "name": "低对比",
            "name_en": "Bad Contrast",
            "author": "Test",
            "palette": {
                "light": {
                    "bg_surface": "#FFFFFF",
                    "bg_card": "#FFFFFF",
                    "text_primary": "#999999",
                    "text_secondary": "#4A5947",
                    "accent": "#2E6A43",
                    "accent_fg": "#FFFFFF"
                },
                "dark": {
                    "bg_surface": "#121712",
                    "bg_card": "#1A211A",
                    "text_primary": "#ECF2EA",
                    "text_secondary": "#A7B8A3",
                    "accent": "#76C48D",
                    "accent_fg": "#0F1B12"
                }
            }
        })
        .to_string();
        let errs = parse_and_validate_theme_pack(&json).unwrap_err();
        assert!(errs.iter().any(|e| matches!(
            e,
            ThemePackError::LowContrast {
                mode: "light",
                fg_slot: "text_primary",
                ratio,
                ..
            } if *ratio < 4.5
        )));
    }

    #[test]
    fn rejects_unknown_fields_css_injection_and_oversized_payload() {
        let with_unknown = serde_json::json!({
            "schema_version": "holm.theme-pack/v1",
            "pack_id": "inject_test",
            "name": "Inject",
            "name_en": "Inject",
            "author": "Test",
            "custom_css": "body { background: url(<external-url>); }",
            "palette": {
                "light": {
                    "bg_surface": "#F4F6F0",
                    "bg_card": "#FFFFFF",
                    "text_primary": "#1D261C",
                    "text_secondary": "#4A5947",
                    "accent": "#2E6A43",
                    "accent_fg": "#FFFFFF"
                },
                "dark": {
                    "bg_surface": "#121712",
                    "bg_card": "#1A211A",
                    "text_primary": "#ECF2EA",
                    "text_secondary": "#A7B8A3",
                    "accent": "#76C48D",
                    "accent_fg": "#0F1B12"
                }
            }
        })
        .to_string();
        assert!(matches!(
            parse_and_validate_theme_pack(&with_unknown).unwrap_err()[0],
            ThemePackError::InvalidJson { .. }
        ));

        let with_url = sample_kyoto_matcha_json().replace("#2E6A43", "url(<external-url>)");
        let errs = parse_and_validate_theme_pack(&with_url).unwrap_err();
        assert!(errs.iter().any(|e| matches!(
            e,
            ThemePackError::InvalidHexColor {
                mode: "light",
                slot: "accent",
                ..
            }
        )));

        let oversized = " ".repeat(MAX_THEME_PACK_BYTES + 1);
        assert!(matches!(
            parse_and_validate_theme_pack(&oversized).unwrap_err()[0],
            ThemePackError::TooLarge { .. }
        ));
    }
}
