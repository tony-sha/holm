//! Pure local, deterministic dominant-color extraction for Holm v0.5.0 WS-E.
//!
//! Zero network calls, zero heavy external image crates.
//! Operates on a `32×32` RGBA pixel buffer (or any RGBA8 buffer) using `4×4×4`
//! RGB bucket quantization while filtering extreme highlights, extreme shadows,
//! transparent pixels, and low-saturation grays.
//!
//! Fallbacks:
//! - Pure white, pure black, all gray, or empty/invalid input deterministically
//!   falls back to `default_accent_hex` (`fell_back_to_default = true`).
//! - When `eink_mode` is `true`, forces monochrome grayscale degradation
//!   (`grayscale_degraded = true`).
//! - Output foreground text color is guaranteed to satisfy WCAG AA (`>= 4.5:1`).

use holm_ir::{contrast_ratio_rgb, relative_luminance};

/// Default safe fallback accent when `default_accent_hex` itself is malformed.
pub const SAFE_DEFAULT_ACCENT_HEX: &str = "#3B82F6";

/// Number of quantization levels per RGB channel (`4 × 4 × 4 = 64` buckets).
const BUCKET_LEVELS: usize = 4;
const TOTAL_BUCKETS: usize = BUCKET_LEVELS * BUCKET_LEVELS * BUCKET_LEVELS;

/// Expected byte length for a `32×32` RGBA8 thumbnail buffer.
pub const RGBA_32X32_BYTES: usize = 32 * 32 * 4;

/// WCAG AA contrast threshold for normal text.
const WCAG_AA_RATIO: f64 = 4.5;

/// Extracted ambient color palette matching `FfiExtractedPalette` field-for-field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedPalette {
    pub accent_hex: String,
    pub foreground_hex: String,
    pub surface_tint_hex: String,
    pub fell_back_to_default: bool,
    pub grayscale_degraded: bool,
}

#[derive(Clone, Copy, Default)]
struct ColorBucket {
    weight: u64,
    r_sum: u64,
    g_sum: u64,
    b_sum: u64,
}

/// Extracts a deterministic, WCAG-AA-compliant ambient palette from an RGBA8 image buffer.
#[must_use]
pub fn extract_dominant_color(
    rgba_bytes: &[u8],
    default_accent_hex: &str,
    eink_mode: bool,
) -> ExtractedPalette {
    let fallback_rgb = parse_hex_rgb(default_accent_hex)
        .unwrap_or_else(|| parse_hex_rgb(SAFE_DEFAULT_ACCENT_HEX).expect("valid constant hex"));

    let dominant_rgb = find_dominant_chromatic_rgb(rgba_bytes);

    match dominant_rgb {
        Some(rgb) => {
            if eink_mode {
                let gray = to_eink_accent_gray(rgb);
                let accent = (gray, gray, gray);
                let fg = pick_accessible_foreground(accent);
                let tint = soft_gray_tint(gray);
                ExtractedPalette {
                    accent_hex: format_hex_rgb(accent),
                    foreground_hex: format_hex_rgb(fg),
                    surface_tint_hex: format_hex_rgb(tint),
                    fell_back_to_default: false,
                    grayscale_degraded: true,
                }
            } else {
                let (accent, fg) = ensure_accessible_accent_and_fg(rgb);
                let tint = blend_with_white(accent, 0.14);
                ExtractedPalette {
                    accent_hex: format_hex_rgb(accent),
                    foreground_hex: format_hex_rgb(fg),
                    surface_tint_hex: format_hex_rgb(tint),
                    fell_back_to_default: false,
                    grayscale_degraded: false,
                }
            }
        }
        None => {
            if eink_mode {
                let accent = (0x22, 0x22, 0x22);
                let fg = (0xFF, 0xFF, 0xFF);
                let tint = (0xF5, 0xF5, 0xF5);
                ExtractedPalette {
                    accent_hex: format_hex_rgb(accent),
                    foreground_hex: format_hex_rgb(fg),
                    surface_tint_hex: format_hex_rgb(tint),
                    fell_back_to_default: true,
                    grayscale_degraded: true,
                }
            } else {
                let (accent, fg) = ensure_accessible_accent_and_fg(fallback_rgb);
                let tint = blend_with_white(fallback_rgb, 0.12);
                ExtractedPalette {
                    accent_hex: format_hex_rgb(fallback_rgb),
                    foreground_hex: if contrast_ratio_rgb(fallback_rgb, fg) >= WCAG_AA_RATIO {
                        format_hex_rgb(fg)
                    } else {
                        format_hex_rgb(pick_accessible_foreground(accent))
                    },
                    surface_tint_hex: format_hex_rgb(tint),
                    fell_back_to_default: true,
                    grayscale_degraded: false,
                }
            }
        }
    }
}

/// Finds the dominant chromatic RGB cluster from `rgba_bytes` using `4×4×4` bucket quantization.
/// Filters transparent, very dark, very bright, and low-saturation (gray) pixels.
fn find_dominant_chromatic_rgb(rgba_bytes: &[u8]) -> Option<(u8, u8, u8)> {
    let pixel_count = rgba_bytes.len() / 4;
    if pixel_count == 0 {
        return None;
    }

    let mut buckets = [ColorBucket::default(); TOTAL_BUCKETS];

    for chunk in rgba_bytes.as_chunks::<4>().0 {
        let r = chunk[0];
        let g = chunk[1];
        let b = chunk[2];
        let a = chunk[3];

        // Skip mostly transparent pixels.
        if a < 128 {
            continue;
        }

        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let chroma = max_c - min_c;

        // Filter pure black / extreme shadows and pure white / extreme highlights.
        if max_c < 28 || min_c > 228 {
            continue;
        }

        let lum = relative_luminance((r, g, b));
        if !(0.03..=0.92).contains(&lum) {
            continue;
        }

        // Filter low-saturation / near-gray pixels.
        let sat = if max_c == 0 {
            0.0
        } else {
            f64::from(chroma) / f64::from(max_c)
        };
        if chroma < 24 || sat < 0.16 {
            continue;
        }

        // Quantize into 4×4×4 RGB buckets.
        let bi = ((usize::from(r) >> 6) * 16) + ((usize::from(g) >> 6) * 4) + (usize::from(b) >> 6);
        let weight = 1 + u64::from(chroma / 32);
        let bucket = &mut buckets[bi];
        bucket.weight += weight;
        bucket.r_sum += u64::from(r) * weight;
        bucket.g_sum += u64::from(g) * weight;
        bucket.b_sum += u64::from(b) * weight;
    }

    let best = buckets
        .iter()
        .enumerate()
        .filter(|(_, b)| b.weight > 0)
        .max_by(|(ia, a), (ib, b)| a.weight.cmp(&b.weight).then_with(|| ib.cmp(ia)))
        .map(|(_, b)| b)?;

    // Require at least ~1% of valid pixels (minimum 1) to avoid single-pixel noise.
    let min_weight = (pixel_count as u64 / 100).max(1);
    if best.weight < min_weight {
        return None;
    }

    let r = (best.r_sum / best.weight).min(255) as u8;
    let g = (best.g_sum / best.weight).min(255) as u8;
    let b = (best.b_sum / best.weight).min(255) as u8;
    Some((r, g, b))
}

/// Converts an RGB color to a readable dark-gray accent value for `eink_mono` theme.
fn to_eink_accent_gray(rgb: (u8, u8, u8)) -> u8 {
    let lum = 0.2126 * f64::from(rgb.0) + 0.7152 * f64::from(rgb.1) + 0.0722 * f64::from(rgb.2);
    // Keep accent readable against white paper backgrounds (0x20..=0x58).
    let scaled = 32.0 + (lum / 255.0) * 56.0;
    scaled.round().clamp(32.0, 88.0) as u8
}

/// Produces a soft neutral tint for `eink_mono` ambient backgrounds.
fn soft_gray_tint(accent_gray: u8) -> (u8, u8, u8) {
    let tint = 238.0 + (f64::from(accent_gray) / 255.0) * 14.0;
    let g = tint.round().clamp(235.0, 248.0) as u8;
    (g, g, g)
}

/// Chooses pure white or deep slate foreground maximizing WCAG contrast against `bg`.
#[must_use]
pub fn pick_accessible_foreground(bg: (u8, u8, u8)) -> (u8, u8, u8) {
    let white = (0xFF, 0xFF, 0xFF);
    let dark = (0x11, 0x18, 0x27);
    if contrast_ratio_rgb(bg, white) >= contrast_ratio_rgb(bg, dark) {
        white
    } else {
        dark
    }
}

/// Returns `(accent, fg)` ensuring contrast ratio is strictly `>= 4.5:1`.
fn ensure_accessible_accent_and_fg(rgb: (u8, u8, u8)) -> ((u8, u8, u8), (u8, u8, u8)) {
    let white = (0xFF, 0xFF, 0xFF);
    let dark = (0x11, 0x18, 0x27);
    let cw = contrast_ratio_rgb(rgb, white);
    let cd = contrast_ratio_rgb(rgb, dark);
    if cw >= WCAG_AA_RATIO && cw >= cd {
        return (rgb, white);
    }
    if cd >= WCAG_AA_RATIO {
        return (rgb, dark);
    }
    // Mid-tone fallback: gently darken toward rich contrast with white text.
    let mut cur = rgb;
    for _ in 0..24 {
        cur = (
            (u16::from(cur.0) * 9 / 10) as u8,
            (u16::from(cur.1) * 9 / 10) as u8,
            (u16::from(cur.2) * 9 / 10) as u8,
        );
        if contrast_ratio_rgb(cur, white) >= WCAG_AA_RATIO {
            return (cur, white);
        }
    }
    (cur, white)
}

/// Linearly blends `rgb` with white at weight `alpha ∈ [0, 1]`.
fn blend_with_white(rgb: (u8, u8, u8), alpha: f64) -> (u8, u8, u8) {
    let a = alpha.clamp(0.0, 1.0);
    let mix = |c: u8| -> u8 {
        (f64::from(c) * a + 255.0 * (1.0 - a))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (mix(rgb.0), mix(rgb.1), mix(rgb.2))
}

/// Parses a strict `#RRGGBB` string into `(r, g, b)`.
#[must_use]
pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let trimmed = hex.trim();
    let raw = trimmed.strip_prefix('#')?;
    if raw.len() != 6 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
    let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
    let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Formats `(r, g, b)` as uppercase `#RRGGBB`.
#[must_use]
pub fn format_hex_rgb(rgb: (u8, u8, u8)) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_buffer(r: u8, g: u8, b: u8, a: u8) -> Vec<u8> {
        let mut buf = Vec::with_capacity(RGBA_32X32_BYTES);
        for _ in 0..(32 * 32) {
            buf.extend_from_slice(&[r, g, b, a]);
        }
        buf
    }

    #[test]
    fn extracts_warm_orange_deterministically_with_aa_contrast() {
        let mut buf = solid_buffer(255, 255, 255, 255);
        // Paint 40% warm orange pixels.
        for i in 0..410 {
            let base = i * 4;
            buf[base] = 232;
            buf[base + 1] = 112;
            buf[base + 2] = 42;
            buf[base + 3] = 255;
        }
        let first = extract_dominant_color(&buf, "#3B82F6", false);
        let second = extract_dominant_color(&buf, "#3B82F6", false);
        assert_eq!(first, second);
        assert!(!first.fell_back_to_default);
        assert!(!first.grayscale_degraded);

        let accent = parse_hex_rgb(&first.accent_hex).expect("valid accent hex");
        let fg = parse_hex_rgb(&first.foreground_hex).expect("valid fg hex");
        assert!(
            accent.0 > accent.1 && accent.1 > accent.2,
            "should remain warm orange: {accent:?}"
        );
        assert!(contrast_ratio_rgb(accent, fg) >= 4.5);
    }

    #[test]
    fn falls_back_to_default_accent_for_white_black_gray_and_empty() {
        for buf in [
            Vec::new(),
            solid_buffer(255, 255, 255, 255),
            solid_buffer(0, 0, 0, 255),
            solid_buffer(128, 128, 128, 255),
            solid_buffer(200, 50, 50, 0),
        ] {
            let out = extract_dominant_color(&buf, "#10B981", false);
            assert!(
                out.fell_back_to_default,
                "expected fallback for buffer len={}",
                buf.len()
            );
            assert!(!out.grayscale_degraded);
            assert_eq!(out.accent_hex, "#10B981");
        }
    }

    #[test]
    fn eink_mode_forces_grayscale_degradation() {
        let orange = solid_buffer(230, 120, 40, 255);
        let out = extract_dominant_color(&orange, "#3B82F6", true);
        assert!(!out.fell_back_to_default);
        assert!(out.grayscale_degraded);
        let (r, g, b) = parse_hex_rgb(&out.accent_hex).expect("hex");
        assert_eq!(r, g);
        assert_eq!(g, b);
        let fg = parse_hex_rgb(&out.foreground_hex).expect("hex");
        assert!(contrast_ratio_rgb((r, g, b), fg) >= 4.5);

        let white = solid_buffer(255, 255, 255, 255);
        let out_white = extract_dominant_color(&white, "#3B82F6", true);
        assert!(out_white.fell_back_to_default);
        assert!(out_white.grayscale_degraded);
        assert_eq!(out_white.accent_hex, "#222222");
    }

    #[test]
    fn handles_malformed_default_accent_gracefully() {
        let gray = solid_buffer(100, 100, 100, 255);
        let out = extract_dominant_color(&gray, "not-a-color", false);
        assert!(out.fell_back_to_default);
        assert_eq!(out.accent_hex, SAFE_DEFAULT_ACCENT_HEX);
    }
}
