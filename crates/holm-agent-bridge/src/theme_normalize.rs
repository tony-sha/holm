//! Deterministic theme synonym normalization and on-demand aesthetic guidance for Holm v0.3.0.
//!
//! This module is intentionally self-contained (zero coupling to `normalize.rs`, which is owned
//! by WS-F). Integrator can expose it from `crates/holm-agent-bridge/src/lib.rs` and invoke
//! [`normalize_theme_object`] inside `normalize.rs` when normalizing `theme` fields.

use holm_ir::{
    contrast_ratio_rgb, parse_hex_rgb, relative_luminance, CustomThemeDesign, ThemeAppearance,
    ThemeStyle, WCAG_AA_MIN_CONTRAST,
};
use serde_json::{Map, Value};

/// Curated accent names allowed inside `ThemeSpec::accent` (never arbitrary hex/CSS strings).
pub const CURATED_THEME_ACCENTS: &[&str] = &[
    "pine", "slate", "amber", "emerald", "indigo", "blue", "teal", "cyan", "mint", "green",
    "yellow", "orange", "red", "pink", "purple", "brown", "gray", "neutral",
];

/// Compact aesthetic selection guide injected only on demand into user prompts (0 tokens added to
/// `SHAPER_SYSTEM_PROMPT`, keeping it strictly `<= 1,385`, and `THEME_SELECTION_GUIDE <= 600`).
pub const THEME_SELECTION_GUIDE: &str = r##"主题审美选型（可选 `theme`）：
- 预设模式：`{"style": "native|editorial_paper|swiss_brutal|cyber_telemetry|bento_glass|eink_mono|washi_journal|retro_arcade|film_studio|botanical_zen|blueprint_arch|warm_clay", "accent"?: "<策展色板名>", "surface"?: "auto|clean|textured|glass|flat", "typography"?: "auto|sans|serif|mono|rounded", "density"?: "comfortable|compact", "banner"?: "none|horizon|grid|dots|wash"}`
- 场景映射：读书/笔记→`editorial_paper`；预算/账单/收支→`swiss_brutal`；健身/PR/指标→`cyber_telemetry`；咖啡因/饮品/情绪→`bento_glass`；习惯/专注/打卡→`eink_mono`；手账/日记→`washi_journal`；游戏/像素/打卡闯关→`retro_arcade`；摄影/电影/暗房→`film_studio`；茶饮/植物/冥想→`botanical_zen`；工程/建筑/计划→`blueprint_arch`；居家/器物/生活→`warm_clay`；通用/订阅→`native`。
- 自主定制模式（用户要求原创/自定义配色或风格时）：可用 `style` 为底稿并附加 `custom_design`（`set_theme` 传 `custom`）：`{"name"?: "主题名", "appearance"?: "light|dark|system", "canvas_bg": "#RRGGBB", "card_bg": "#RRGGBB", "ink_primary": "#RRGGBB", "ink_secondary"?: "#RRGGBB", "accent": "#RRGGBB", "accent_secondary"?: "#RRGGBB", "border_color"?: "#RRGGBB", "card_radius"?: 0..24, "border_width"?: 0..3}`；Rust 自动保证 WCAG AA >= 4.5:1。
- 增量 patch 模式使用 `{"op":"theme.update","patch":{...}}`。"##;

/// Returns `true` when the user instruction asks for a theme/style/restyle change.
#[must_use]
pub fn wants_theme_change(instruction: &str) -> bool {
    let lower = instruction.to_ascii_lowercase();
    const ASCII_KEYWORDS: &[&str] = &[
        "theme",
        "restyle",
        "skin",
        "paper",
        "editorial",
        "brutal",
        "swiss",
        "cyber",
        "terminal",
        "telemetry",
        "glass",
        "bento",
        "eink",
        "e-ink",
        "mono",
        "typography",
        "banner",
        "washi",
        "arcade",
        "retro",
        "film",
        "darkroom",
        "botanical",
        "zen",
        "blueprint",
        "arch",
        "clay",
        "ceramic",
    ];
    if ASCII_KEYWORDS.iter().any(|kw| lower.contains(kw)) {
        return true;
    }
    const CJK_KEYWORDS: &[&str] = &[
        "主题", "风格", "换肤", "外观", "皮肤", "纸墨", "野兽", "波普", "遥测", "暗夜", "终端",
        "玻璃", "柔光", "墨水", "头图", "密度", "字体", "和纸", "手账", "复古", "掌机", "像素",
        "胶片", "暗房", "森系", "茶室", "禅意", "蓝图", "建筑", "陶瓷", "陶釉", "温润",
    ];
    CJK_KEYWORDS.iter().any(|kw| instruction.contains(kw))
}

fn canonical_token(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .replace(['-', ' ', '/'], "_")
}

/// Deterministically maps common theme style synonyms to the 12 canonical `ThemeStyle` values.
#[must_use]
pub fn normalize_theme_style(raw: &str) -> Option<&'static str> {
    match canonical_token(raw).as_str() {
        "native" | "default" | "apple" | "apple_native" | "minimal" => Some("native"),
        "editorial_paper" | "editorial" | "paper" | "journal" | "ink_paper" | "book" | "serif" => {
            Some("editorial_paper")
        }
        "swiss_brutal" | "swiss" | "brutal" | "brutalist" | "neo_brutal" | "neobrutal"
        | "neobrutalism" | "pop" | "pop_brutal" => Some("swiss_brutal"),
        "cyber_telemetry" | "cyber" | "terminal" | "telemetry" | "hud" | "neon" | "hacker"
        | "matrix" | "cyberpunk" => Some("cyber_telemetry"),
        "bento_glass" | "bento" | "glass" | "frosted" | "glassmorphism" | "soft_glass" => {
            Some("bento_glass")
        }
        "eink_mono" | "eink" | "e_ink" | "mono" | "monochrome" | "kindle" | "bw"
        | "black_and_white" => Some("eink_mono"),
        "washi_journal" | "washi" | "washi_paper" | "japanese_paper" | "notebook"
        | "stationery" | "techo" => Some("washi_journal"),
        "retro_arcade" | "retro" | "arcade" | "pixel" | "gameboy" | "handheld" | "8bit"
        | "8_bit" | "crt" => Some("retro_arcade"),
        "film_studio" | "film" | "darkroom" | "analog" | "cinema" | "kodak" | "leica"
        | "halide" => Some("film_studio"),
        "botanical_zen" | "botanical" | "zen" | "tea" | "teahouse" | "forest" | "moss"
        | "matcha" | "nature" => Some("botanical_zen"),
        "blueprint_arch" | "blueprint" | "architect" | "architecture" | "cad" | "drafting"
        | "cyanotype" | "technical" => Some("blueprint_arch"),
        "warm_clay" | "clay" | "ceramic" | "terracotta" | "pottery" | "stoneware" | "porcelain" => {
            Some("warm_clay")
        }
        // Item109 P1-1 live run: bare shorthand "warm" / "warm tone" is the
        // same warm-clay family; without the alias it fell through to an
        // unknown ThemeStyle variant and rejected the whole island.
        "warm" | "warmth" | "warm_tone" | "warmtone" | "cozy" => Some("warm_clay"),
        _ => match raw.trim() {
            "原生" | "原生极简" | "原声" | "原声极简" | "极简" => Some("native"),
            "纸墨" | "纸墨志" | "报刊" => Some("editorial_paper"),
            "波普" | "野兽派" | "波普野兽派" | "瑞士野兽派" => Some("swiss_brutal"),
            "暗夜" | "遥测" | "暗夜遥测" | "终端" => Some("cyber_telemetry"),
            "柔光" | "玻璃" | "柔光玻璃" | "毛玻璃" => Some("bento_glass"),
            "墨水" | "墨水屏" | "黑白" => Some("eink_mono"),
            "和纸" | "和纸手账" | "手账" | "手帐" => Some("washi_journal"),
            "复古" | "掌机" | "复古掌机" | "像素" | "街机" => Some("retro_arcade"),
            "胶片" | "暗房" | "胶片暗房" | "银盐" => Some("film_studio"),
            "森系" | "茶室" | "森系茶室" | "禅意" | "苔绿" => Some("botanical_zen"),
            "蓝图" | "建筑" | "建筑蓝图" | "工程图" | "制图" => Some("blueprint_arch"),
            "陶瓷" | "温润陶瓷" | "陶土" | "赤陶" | "陶釉" => Some("warm_clay"),
            "温暖" | "暖" | "暖色" | "暖调" | "温润" => Some("warm_clay"),
            _ => None,
        },
    }
}

/// Item109 P1-1: lift a bare theme token string (`"theme": "warm"`) into the
/// strict [`holm_ir::ThemeSpec`] object `{"style": <canonical>}`. An unknown
/// token resolves to the curated `native` preset so a single creative adjective
/// cannot reject the whole IR; the caller records the lift in its repair log.
#[must_use]
pub fn lift_theme_string(raw: &str) -> Value {
    let style = normalize_theme_style(raw).unwrap_or("native");
    let mut obj = Map::new();
    obj.insert("style".to_string(), Value::String(style.to_string()));
    Value::Object(obj)
}

/// Deterministically maps common `surface` knob synonyms to canonical `ThemeSurface` values.
#[must_use]
pub fn normalize_theme_surface(raw: &str) -> Option<&'static str> {
    match canonical_token(raw).as_str() {
        "auto" | "default" => Some("auto"),
        "clean" | "solid" => Some("clean"),
        "textured" | "texture" | "paper" | "grain" => Some("textured"),
        "glass" | "frosted" | "blur" | "translucent" => Some("glass"),
        "flat" | "matte" => Some("flat"),
        _ => None,
    }
}

/// Deterministically maps common `typography` knob synonyms to canonical `ThemeTypography` values.
#[must_use]
pub fn normalize_theme_typography(raw: &str) -> Option<&'static str> {
    match canonical_token(raw).as_str() {
        "auto" | "default" => Some("auto"),
        "sans" | "sans_serif" | "system" => Some("sans"),
        "serif" | "editorial" => Some("serif"),
        "mono" | "monospace" | "code" => Some("mono"),
        "rounded" | "round" | "soft" => Some("rounded"),
        _ => None,
    }
}

/// Deterministically maps common `density` knob synonyms to canonical `ThemeDensity` values.
#[must_use]
pub fn normalize_theme_density(raw: &str) -> Option<&'static str> {
    match canonical_token(raw).as_str() {
        "comfortable" | "normal" | "default" | "spacious" | "cozy" => Some("comfortable"),
        "compact" | "dense" | "tight" => Some("compact"),
        _ => None,
    }
}

/// Deterministically maps common `banner` knob synonyms to canonical `ThemeBanner` values.
#[must_use]
pub fn normalize_theme_banner(raw: &str) -> Option<&'static str> {
    match canonical_token(raw).as_str() {
        "none" | "off" | "empty" | "hidden" => Some("none"),
        "horizon" | "stripe" => Some("horizon"),
        "grid" | "graph" => Some("grid"),
        "dots" | "dot" | "halftone" => Some("dots"),
        "wash" | "glow" | "gradient" => Some("wash"),
        _ => None,
    }
}

/// Audit record describing a single deterministic normalization applied to a `theme` JSON object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeNormalizationEdit {
    pub field: &'static str,
    pub from: String,
    pub to: String,
}

/// Normalizes a JSON `theme` object in place, coercing known synonyms and stripping unsafe/unknown
/// `accent` strings (such as raw hex colors or CSS snippets).
///
/// Returns the list of applied edits for audit logging in `normalize.rs`.
pub fn normalize_theme_object(theme: &mut Value) -> Vec<ThemeNormalizationEdit> {
    let Some(map) = theme.as_object_mut() else {
        return Vec::new();
    };
    normalize_theme_map(map)
}

fn normalize_enum_field(
    map: &mut Map<String, Value>,
    field: &'static str,
    mapper: fn(&str) -> Option<&'static str>,
    edits: &mut Vec<ThemeNormalizationEdit>,
) {
    let Some(raw) = map.get(field).and_then(Value::as_str) else {
        return;
    };
    let original = raw.to_string();
    if let Some(canonical) = mapper(raw) {
        if original != canonical {
            map.insert(field.to_string(), Value::String(canonical.to_string()));
            edits.push(ThemeNormalizationEdit {
                field,
                from: original,
                to: canonical.to_string(),
            });
        }
    }
}

fn normalize_theme_map(map: &mut Map<String, Value>) -> Vec<ThemeNormalizationEdit> {
    let mut edits = Vec::new();

    // Map common LLM field aliases to canonical ThemeSpec keys.
    if let Some(val) = map.remove("accent_color") {
        if !map.contains_key("accent") {
            map.insert("accent".to_string(), val);
            edits.push(ThemeNormalizationEdit {
                field: "accent",
                from: "accent_color".to_string(),
                to: "accent".to_string(),
            });
        }
    }
    if let Some(val) = map.remove("font") {
        if !map.contains_key("typography") {
            map.insert("typography".to_string(), val);
            edits.push(ThemeNormalizationEdit {
                field: "typography",
                from: "font".to_string(),
                to: "typography".to_string(),
            });
        }
    }
    if let Some(removed) = map.remove("appearance") {
        edits.push(ThemeNormalizationEdit {
            field: "appearance",
            from: removed.to_string(),
            to: "<removed>".to_string(),
        });
    }

    normalize_enum_field(map, "style", normalize_theme_style, &mut edits);
    // Item109 P1-1 live run: models invent aesthetic tokens such as
    // `calm_blue`. Style is a closed enum and an unrecognized token must not
    // reject the whole island; fall back to the curated `native` preset and
    // record the edit. Known synonyms were already canonicalized above.
    if let Some(raw_style) = map.get("style").and_then(Value::as_str) {
        if parse_theme_style_enum(raw_style).is_none() {
            let original = raw_style.to_string();
            map.insert("style".to_string(), Value::String("native".to_string()));
            edits.push(ThemeNormalizationEdit {
                field: "style",
                from: original,
                to: "native".to_string(),
            });
        }
    }
    normalize_enum_field(map, "surface", normalize_theme_surface, &mut edits);
    normalize_enum_field(map, "typography", normalize_theme_typography, &mut edits);
    normalize_enum_field(map, "density", normalize_theme_density, &mut edits);
    normalize_enum_field(map, "banner", normalize_theme_banner, &mut edits);

    if let Some(raw_accent) = map.get("accent").and_then(Value::as_str) {
        let original = raw_accent.to_string();
        let lowered = raw_accent.trim().to_ascii_lowercase();
        if CURATED_THEME_ACCENTS.contains(&lowered.as_str()) {
            if original != lowered {
                map.insert("accent".to_string(), Value::String(lowered.clone()));
                edits.push(ThemeNormalizationEdit {
                    field: "accent",
                    from: original,
                    to: lowered,
                });
            }
        } else {
            // Never allow arbitrary hex codes or CSS strings into ThemeSpec::accent.
            map.remove("accent");
            edits.push(ThemeNormalizationEdit {
                field: "accent",
                from: original,
                to: "<removed>".to_string(),
            });
        }
    }

    // Normalize `"custom"` alias into canonical `"custom_design"`.
    if let Some(custom_alias) = map.remove("custom") {
        if !map.contains_key("custom_design") {
            map.insert("custom_design".to_string(), custom_alias);
            edits.push(ThemeNormalizationEdit {
                field: "custom_design",
                from: "custom".to_string(),
                to: "custom_design".to_string(),
            });
        }
    }
    if let Some(raw_custom) = map.get("custom_design").cloned() {
        let baseline = map
            .get("style")
            .and_then(Value::as_str)
            .and_then(parse_theme_style_enum)
            .unwrap_or(ThemeStyle::Native);
        if let Some(normalized_design) = normalize_custom_theme_design(&raw_custom, baseline) {
            if let Ok(val) = serde_json::to_value(&normalized_design) {
                if val != raw_custom {
                    map.insert("custom_design".to_string(), val);
                    edits.push(ThemeNormalizationEdit {
                        field: "custom_design",
                        from: "<raw_custom_design>".to_string(),
                        to: "<normalized_custom_design>".to_string(),
                    });
                }
            }
        } else {
            map.remove("custom_design");
            edits.push(ThemeNormalizationEdit {
                field: "custom_design",
                from: "<invalid_custom_design>".to_string(),
                to: "<removed>".to_string(),
            });
        }
    }

    edits
}

/// Parses a canonical style string into [`ThemeStyle`].
#[must_use]
pub fn parse_theme_style_enum(raw: &str) -> Option<ThemeStyle> {
    match normalize_theme_style(raw)? {
        "native" => Some(ThemeStyle::Native),
        "editorial_paper" => Some(ThemeStyle::EditorialPaper),
        "swiss_brutal" => Some(ThemeStyle::SwissBrutal),
        "cyber_telemetry" => Some(ThemeStyle::CyberTelemetry),
        "bento_glass" => Some(ThemeStyle::BentoGlass),
        "eink_mono" => Some(ThemeStyle::EinkMono),
        "washi_journal" => Some(ThemeStyle::WashiJournal),
        "retro_arcade" => Some(ThemeStyle::RetroArcade),
        "film_studio" => Some(ThemeStyle::FilmStudio),
        "botanical_zen" => Some(ThemeStyle::BotanicalZen),
        "blueprint_arch" => Some(ThemeStyle::BlueprintArch),
        "warm_clay" => Some(ThemeStyle::WarmClay),
        _ => None,
    }
}

/// Strictly validates and normalizes `#RGB` (expanded to `#RRGGBB`) or `#RRGGBB` to uppercase.
/// Rejects any CSS snippets, semicolons, `url(`, whitespace, or non-hex input.
#[must_use]
pub fn normalize_hex_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.contains(';')
        || lower.contains("url(")
        || lower.contains("expression")
        || trimmed.chars().any(char::is_whitespace)
    {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() == 4 && bytes[0] == b'#' && bytes[1..].iter().all(|b| b.is_ascii_hexdigit()) {
        let r = (bytes[1] as char).to_ascii_uppercase();
        let g = (bytes[2] as char).to_ascii_uppercase();
        let b = (bytes[3] as char).to_ascii_uppercase();
        return Some(format!("#{r}{r}{g}{g}{b}{b}"));
    }
    if bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|b| b.is_ascii_hexdigit()) {
        return Some(trimmed.to_ascii_uppercase());
    }
    None
}

/// Sanitizes `custom_theme_name` to `<= 32` characters, stripping control and HTML tag characters.
#[must_use]
pub fn sanitize_custom_theme_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() && *c != '<' && *c != '>')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(32).collect();
    Some(truncated)
}

/// Canonicalizes `CustomThemeDesign::shadow_style` to one of the 5 closed tokens.
#[must_use]
pub fn normalize_custom_shadow_style(raw: &str) -> Option<&'static str> {
    match canonical_token(raw).as_str() {
        "none" | "flat" | "off" => Some("none"),
        "soft" | "soft_shadow" | "subtle" | "elevated" => Some("soft"),
        "hard" | "hard_offset" | "brutal" | "offset" => Some("hard"),
        "recessed" | "inset" | "sunken" => Some("recessed"),
        "frosted" | "glass" | "blur" => Some("frosted"),
        _ => None,
    }
}

/// Canonicalizes `CustomThemeDesign::surface_pattern` to one of the 8 closed `NodePattern` tokens.
#[must_use]
pub fn normalize_custom_surface_pattern(raw: &str) -> Option<&'static str> {
    match canonical_token(raw).as_str() {
        "none" | "clean" | "off" => Some("none"),
        "dots" | "dot" => Some("dots"),
        "grid" | "graph" => Some("grid"),
        "diagonal" | "stripe" | "stripes" => Some("diagonal"),
        "paper_grain" | "paper" | "grain" | "washi" => Some("paper_grain"),
        "linen_weave" | "linen" | "fabric" | "weave" => Some("linen_weave"),
        "halftone_soft" | "halftone" => Some("halftone_soft"),
        "terrazzo_subtle" | "terrazzo" | "speckle" => Some("terrazzo_subtle"),
        _ => None,
    }
}

/// Canonicalizes `CustomThemeDesign::appearance`.
#[must_use]
pub fn normalize_custom_appearance(raw: &str) -> Option<ThemeAppearance> {
    match canonical_token(raw).as_str() {
        "light" | "day" => Some(ThemeAppearance::Light),
        "dark" | "night" => Some(ThemeAppearance::Dark),
        "system" | "auto" => Some(ThemeAppearance::System),
        _ => None,
    }
}

fn format_hex_rgb(rgb: (u8, u8, u8)) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

fn blend_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f64) -> (u8, u8, u8) {
    let clamped = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| -> u8 {
        let v = (x as f64) + ((y as f64) - (x as f64)) * clamped;
        v.round().clamp(0.0, 255.0) as u8
    };
    (lerp(a.0, b.0), lerp(a.1, b.1), lerp(a.2, b.2))
}

fn is_naturally_dark_style(style: ThemeStyle) -> bool {
    matches!(
        style,
        ThemeStyle::CyberTelemetry
            | ThemeStyle::RetroArcade
            | ThemeStyle::FilmStudio
            | ThemeStyle::BlueprintArch
    )
}

fn baseline_bg_pair(
    style: ThemeStyle,
    appearance: Option<ThemeAppearance>,
) -> ((u8, u8, u8), (u8, u8, u8)) {
    let dark = match appearance {
        Some(ThemeAppearance::Dark) => true,
        Some(ThemeAppearance::Light) => false,
        Some(ThemeAppearance::System) | None => is_naturally_dark_style(style),
    };
    if dark {
        ((0x14, 0x17, 0x1F), (0x1E, 0x23, 0x2E))
    } else {
        ((0xF7, 0xF6, 0xF2), (0xFF, 0xFF, 0xFF))
    }
}

fn shift_surface_rgb(rgb: (u8, u8, u8), toward_card: bool) -> (u8, u8, u8) {
    let is_light = relative_luminance(rgb) >= 0.35;
    if is_light {
        if toward_card {
            blend_rgb(rgb, (0xFF, 0xFF, 0xFF), 0.35)
        } else {
            blend_rgb(rgb, (0xE5, 0xE3, 0xDC), 0.18)
        }
    } else if toward_card {
        blend_rgb(rgb, (0xFF, 0xFF, 0xFF), 0.06)
    } else {
        blend_rgb(rgb, (0x00, 0x00, 0x00), 0.16)
    }
}

fn min_contrast_against(fg: (u8, u8, u8), bgs: &[(u8, u8, u8)]) -> f64 {
    bgs.iter()
        .map(|bg| contrast_ratio_rgb(fg, *bg))
        .fold(f64::INFINITY, f64::min)
}

/// Deterministically heals `fg` toward dark `#141413` or light `#F7F6F2` (preserving original hue
/// via 10-step binary search) until `min_contrast_against(fg, bgs) >= min_ratio`.
fn heal_fg_against_bgs(
    fg: (u8, u8, u8),
    bgs: &[(u8, u8, u8)],
    min_ratio: f64,
    target_ratio: f64,
) -> (u8, u8, u8) {
    if min_contrast_against(fg, bgs) >= min_ratio {
        return fg;
    }
    let avg_lum = bgs.iter().map(|bg| relative_luminance(*bg)).sum::<f64>() / (bgs.len() as f64);
    let preferred_anchor = if avg_lum >= 0.30 {
        (0x14, 0x14, 0x13)
    } else {
        (0xF7, 0xF6, 0xF2)
    };
    let fallback_anchor = if avg_lum >= 0.30 {
        (0x00, 0x00, 0x00)
    } else {
        (0xFF, 0xFF, 0xFF)
    };

    let anchor = if min_contrast_against(preferred_anchor, bgs) >= min_ratio {
        preferred_anchor
    } else if min_contrast_against(fallback_anchor, bgs) >= min_ratio {
        fallback_anchor
    } else {
        let c_black = min_contrast_against((0x00, 0x00, 0x00), bgs);
        let c_white = min_contrast_against((0xFF, 0xFF, 0xFF), bgs);
        if c_black >= c_white {
            (0x00, 0x00, 0x00)
        } else {
            (0xFF, 0xFF, 0xFF)
        }
    };

    let goal = if min_contrast_against(anchor, bgs) >= target_ratio {
        target_ratio
    } else {
        min_ratio
    };

    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut best = anchor;
    for _ in 0..10 {
        let mid = (lo + hi) * 0.5;
        let candidate = blend_rgb(fg, anchor, mid);
        if min_contrast_against(candidate, bgs) >= goal {
            best = candidate;
            hi = mid;
        } else {
            lo = mid;
        }
    }
    if min_contrast_against(best, bgs) < min_ratio {
        anchor
    } else {
        best
    }
}

/// Deterministically guarantees WCAG AA (`>= 4.5:1`) contrast for all foreground/background pairs
/// on a [`CustomThemeDesign`] while preserving the author's hue as closely as possible.
pub fn heal_custom_theme_contrast(design: &mut CustomThemeDesign, baseline_style: ThemeStyle) {
    let (default_canvas, default_card) = baseline_bg_pair(baseline_style, design.appearance);
    let parsed_canvas = design.canvas_bg.as_deref().and_then(parse_hex_rgb);
    let parsed_card = design.card_bg.as_deref().and_then(parse_hex_rgb);

    let (canvas_rgb, mut card_rgb) = match (parsed_canvas, parsed_card) {
        (Some(cv), Some(cd)) => (cv, cd),
        (Some(cv), None) => {
            let derived = shift_surface_rgb(cv, true);
            design.card_bg = Some(format_hex_rgb(derived));
            (cv, derived)
        }
        (None, Some(cd)) => {
            let derived = shift_surface_rgb(cd, false);
            design.canvas_bg = Some(format_hex_rgb(derived));
            (derived, cd)
        }
        (None, None) => (default_canvas, default_card),
    };

    // If canvas_bg and card_bg have drastically opposing polarity such that neither pure black nor
    // pure white can satisfy 4.5:1 against both simultaneously, harmonize card_bg toward canvas_bg.
    let max_possible = min_contrast_against((0x00, 0x00, 0x00), &[canvas_rgb, card_rgb]).max(
        min_contrast_against((0xFF, 0xFF, 0xFF), &[canvas_rgb, card_rgb]),
    );
    if max_possible < WCAG_AA_MIN_CONTRAST {
        card_rgb = shift_surface_rgb(canvas_rgb, true);
        design.card_bg = Some(format_hex_rgb(card_rgb));
    }

    let bg_pair = [canvas_rgb, card_rgb];

    if let Some(ink_rgb) = design.ink_primary.as_deref().and_then(parse_hex_rgb) {
        let healed = heal_fg_against_bgs(ink_rgb, &bg_pair, WCAG_AA_MIN_CONTRAST, 7.0);
        design.ink_primary = Some(format_hex_rgb(healed));
    }

    if let Some(sec_rgb) = design.ink_secondary.as_deref().and_then(parse_hex_rgb) {
        let healed = heal_fg_against_bgs(sec_rgb, &bg_pair, WCAG_AA_MIN_CONTRAST, 5.0);
        design.ink_secondary = Some(format_hex_rgb(healed));
    }

    if let Some(accent_rgb) = design.accent.as_deref().and_then(parse_hex_rgb) {
        if let Some(afg_rgb) = design.accent_fg.as_deref().and_then(parse_hex_rgb) {
            let healed = heal_fg_against_bgs(afg_rgb, &[accent_rgb], WCAG_AA_MIN_CONTRAST, 5.5);
            design.accent_fg = Some(format_hex_rgb(healed));
        } else {
            let white = (0xFF, 0xFF, 0xFF);
            let dark = (0x14, 0x14, 0x13);
            let best =
                if contrast_ratio_rgb(white, accent_rgb) >= contrast_ratio_rgb(dark, accent_rgb) {
                    white
                } else {
                    dark
                };
            design.accent_fg = Some(format_hex_rgb(best));
        }
    }
}

fn is_grayscale_hex(hex: &str) -> bool {
    parse_hex_rgb(hex).is_some_and(|(r, g, b)| r == g && g == b)
}

/// Strips chromatic fields from a [`CustomThemeDesign`] when `ThemeStyle::EinkMono` is active,
/// preserving only monochrome paper/ink luminance and structural radius/border overrides.
pub fn enforce_eink_mono_custom_design(design: &mut CustomThemeDesign) {
    design.accent = None;
    design.accent_fg = None;
    design.accent_secondary = None;
    for slot in [
        &mut design.canvas_bg,
        &mut design.card_bg,
        &mut design.ink_primary,
        &mut design.ink_secondary,
        &mut design.border_color,
    ] {
        if let Some(hex) = slot.as_deref() {
            if !is_grayscale_hex(hex) {
                *slot = None;
            }
        }
    }
}

fn is_custom_design_empty(d: &CustomThemeDesign) -> bool {
    d.custom_theme_name.is_none()
        && d.appearance.is_none()
        && d.canvas_bg.is_none()
        && d.card_bg.is_none()
        && d.ink_primary.is_none()
        && d.ink_secondary.is_none()
        && d.accent.is_none()
        && d.accent_fg.is_none()
        && d.accent_secondary.is_none()
        && d.border_color.is_none()
        && d.card_radius.is_none()
        && d.border_width.is_none()
        && d.shadow_style.is_none()
        && d.surface_pattern.is_none()
}

/// Normalizes an untrusted LLM JSON object into a safe, WCAG-AA-healed [`CustomThemeDesign`].
/// Accepts both `"custom_theme_name"` and `"name"` aliases and clamps `card_radius` to `0..=24`
/// and `border_width` to `0..=3`.
#[must_use]
pub fn normalize_custom_theme_design(
    raw: &Value,
    baseline_style: ThemeStyle,
) -> Option<CustomThemeDesign> {
    let obj = raw.as_object()?;
    let mut design = CustomThemeDesign::default();

    if let Some(name) = obj
        .get("custom_theme_name")
        .or_else(|| obj.get("name"))
        .and_then(Value::as_str)
    {
        design.custom_theme_name = sanitize_custom_theme_name(name);
    }
    if let Some(app) = obj.get("appearance").and_then(Value::as_str) {
        design.appearance = normalize_custom_appearance(app);
    }
    if let Some(v) = obj.get("canvas_bg").and_then(Value::as_str) {
        design.canvas_bg = normalize_hex_color(v);
    }
    if let Some(v) = obj.get("card_bg").and_then(Value::as_str) {
        design.card_bg = normalize_hex_color(v);
    }
    if let Some(v) = obj.get("ink_primary").and_then(Value::as_str) {
        design.ink_primary = normalize_hex_color(v);
    }
    if let Some(v) = obj.get("ink_secondary").and_then(Value::as_str) {
        design.ink_secondary = normalize_hex_color(v);
    }
    if let Some(v) = obj.get("accent").and_then(Value::as_str) {
        design.accent = normalize_hex_color(v);
    }
    if let Some(v) = obj.get("accent_fg").and_then(Value::as_str) {
        design.accent_fg = normalize_hex_color(v);
    }
    if let Some(v) = obj.get("accent_secondary").and_then(Value::as_str) {
        design.accent_secondary = normalize_hex_color(v);
    }
    if let Some(v) = obj.get("border_color").and_then(Value::as_str) {
        design.border_color = normalize_hex_color(v);
    }
    if let Some(r) = obj.get("card_radius").and_then(Value::as_u64) {
        design.card_radius = Some(r.min(24) as u8);
    }
    if let Some(w) = obj.get("border_width").and_then(Value::as_u64) {
        design.border_width = Some(w.min(3) as u8);
    }
    if let Some(s) = obj.get("shadow_style").and_then(Value::as_str) {
        design.shadow_style = normalize_custom_shadow_style(s).map(str::to_string);
    }
    if let Some(p) = obj.get("surface_pattern").and_then(Value::as_str) {
        design.surface_pattern = normalize_custom_surface_pattern(p).map(str::to_string);
    }

    if baseline_style == ThemeStyle::EinkMono {
        enforce_eink_mono_custom_design(&mut design);
    }

    if is_custom_design_empty(&design) {
        return None;
    }

    heal_custom_theme_contrast(&mut design, baseline_style);
    if baseline_style == ThemeStyle::EinkMono {
        enforce_eink_mono_custom_design(&mut design);
    }
    Some(design)
}

/// Validates, normalizes, and WCAG-AA-heals a typed [`CustomThemeDesign`] (used by FFI `set_island_theme`).
/// Rejects explicitly supplied unrecoverable non-hex color strings.
pub fn normalize_custom_theme_struct(
    design: &mut CustomThemeDesign,
    baseline_style: ThemeStyle,
) -> Result<(), String> {
    if let Some(name) = design.custom_theme_name.as_deref() {
        design.custom_theme_name = sanitize_custom_theme_name(name);
    }

    let color_slots: [(&str, &mut Option<String>); 8] = [
        ("canvas_bg", &mut design.canvas_bg),
        ("card_bg", &mut design.card_bg),
        ("ink_primary", &mut design.ink_primary),
        ("ink_secondary", &mut design.ink_secondary),
        ("accent", &mut design.accent),
        ("accent_fg", &mut design.accent_fg),
        ("accent_secondary", &mut design.accent_secondary),
        ("border_color", &mut design.border_color),
    ];
    for (name, slot) in color_slots {
        if let Some(raw) = slot.as_deref() {
            match normalize_hex_color(raw) {
                Some(clean) => *slot = Some(clean),
                None => {
                    return Err(format!(
                        "invalid custom_design.{name} color '{raw}' (expected #RRGGBB)"
                    ));
                }
            }
        }
    }

    if let Some(r) = design.card_radius {
        design.card_radius = Some(r.min(24));
    }
    if let Some(w) = design.border_width {
        design.border_width = Some(w.min(3));
    }
    if let Some(s) = design.shadow_style.as_deref() {
        design.shadow_style = normalize_custom_shadow_style(s).map(str::to_string);
    }
    if let Some(p) = design.surface_pattern.as_deref() {
        design.surface_pattern = normalize_custom_surface_pattern(p).map(str::to_string);
    }

    if baseline_style == ThemeStyle::EinkMono {
        enforce_eink_mono_custom_design(design);
    }
    heal_custom_theme_contrast(design, baseline_style);
    if baseline_style == ThemeStyle::EinkMono {
        enforce_eink_mono_custom_design(design);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_all_required_theme_style_synonyms() {
        let cases = [
            ("native", "native"),
            ("Apple", "native"),
            ("原生极简", "native"),
            ("原声极简", "native"),
            ("paper", "editorial_paper"),
            ("Editorial", "editorial_paper"),
            ("纸墨志", "editorial_paper"),
            ("brutalist", "swiss_brutal"),
            ("swiss", "swiss_brutal"),
            ("波普野兽派", "swiss_brutal"),
            ("terminal", "cyber_telemetry"),
            ("cyber", "cyber_telemetry"),
            ("暗夜遥测", "cyber_telemetry"),
            ("glass", "bento_glass"),
            ("Bento", "bento_glass"),
            ("柔光玻璃", "bento_glass"),
            ("eink", "eink_mono"),
            ("e-ink", "eink_mono"),
            ("mono", "eink_mono"),
            ("墨水屏", "eink_mono"),
            ("washi_journal", "washi_journal"),
            ("washi", "washi_journal"),
            ("techo", "washi_journal"),
            ("和纸手账", "washi_journal"),
            ("retro_arcade", "retro_arcade"),
            ("arcade", "retro_arcade"),
            ("gameboy", "retro_arcade"),
            ("复古掌机", "retro_arcade"),
            ("film_studio", "film_studio"),
            ("darkroom", "film_studio"),
            ("analog", "film_studio"),
            ("胶片暗房", "film_studio"),
            ("botanical_zen", "botanical_zen"),
            ("botanical", "botanical_zen"),
            ("teahouse", "botanical_zen"),
            ("森系茶室", "botanical_zen"),
            ("blueprint_arch", "blueprint_arch"),
            ("blueprint", "blueprint_arch"),
            ("cyanotype", "blueprint_arch"),
            ("建筑蓝图", "blueprint_arch"),
            ("warm_clay", "warm_clay"),
            ("terracotta", "warm_clay"),
            ("ceramic", "warm_clay"),
            ("温润陶瓷", "warm_clay"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_theme_style(input),
                Some(expected),
                "input={input:?}"
            );
        }
        assert_eq!(normalize_theme_style("unknown_style"), None);
    }

    #[test]
    fn normalizes_knobs_and_strips_raw_hex_or_css_accent() {
        let mut theme = json!({
            "style": "brutalist",
            "surface": "Frosted",
            "typography": "monospace",
            "density": "dense",
            "banner": "gradient",
            "accent": "#ff0000; background: url(evil)"
        });
        let edits = normalize_theme_object(&mut theme);
        assert_eq!(theme["style"], "swiss_brutal");
        assert_eq!(theme["surface"], "glass");
        assert_eq!(theme["typography"], "mono");
        assert_eq!(theme["density"], "compact");
        assert_eq!(theme["banner"], "wash");
        assert!(theme.get("accent").is_none());
        assert_eq!(edits.len(), 6);

        // Curated accent is preserved and lowercased
        let mut clean = json!({
            "style": "paper",
            "accent": "Amber"
        });
        let clean_edits = normalize_theme_object(&mut clean);
        assert_eq!(clean["style"], "editorial_paper");
        assert_eq!(clean["accent"], "amber");
        assert_eq!(clean_edits.len(), 2);

        // Idempotent on second pass
        assert!(normalize_theme_object(&mut clean).is_empty());
    }

    #[test]
    fn detects_theme_change_intent_in_zh_and_en() {
        assert!(wants_theme_change("改成波普野兽派"));
        assert!(wants_theme_change("换一个纸墨风格主题"));
        assert!(wants_theme_change("switch to glass theme"));
        assert!(wants_theme_change("use terminal telemetry look"));
        assert!(wants_theme_change("换成建筑蓝图风格"));
        assert!(wants_theme_change("switch to washi journal"));
        assert!(wants_theme_change("复古掌机像素风"));
        assert!(!wants_theme_change("把卡片标题改成今日支出"));
        assert!(!wants_theme_change("调整色调为警告色"));
    }
}
