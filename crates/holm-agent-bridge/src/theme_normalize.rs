//! Deterministic theme synonym normalization and on-demand aesthetic guidance for Holm v0.3.0.
//!
//! This module is intentionally self-contained (zero coupling to `normalize.rs`, which is owned
//! by WS-F). Integrator can expose it from `crates/holm-agent-bridge/src/lib.rs` and invoke
//! [`normalize_theme_object`] inside `normalize.rs` when normalizing `theme` fields.

use serde_json::{Map, Value};

/// Curated accent names allowed inside `ThemeSpec::accent` (never arbitrary hex/CSS strings).
pub const CURATED_THEME_ACCENTS: &[&str] = &[
    "amber", "emerald", "indigo", "blue", "teal", "cyan", "mint", "green", "yellow", "orange",
    "red", "pink", "purple", "brown", "gray", "neutral",
];

/// Compact aesthetic selection guide injected only on demand into user prompts (0 tokens added to
/// `SHAPER_SYSTEM_PROMPT`, keeping it strictly `<= 1,385`).
pub const THEME_SELECTION_GUIDE: &str = r#"主题审美选型（可选 `theme`，禁止输出任意 CSS 或 Hex 色值）：
- `theme`: `{"style": "native|editorial_paper|swiss_brutal|cyber_telemetry|bento_glass|eink_mono|washi_journal|retro_arcade|film_studio|botanical_zen|blueprint_arch|warm_clay", "accent"?: "<策展色板名>", "surface"?: "auto|clean|textured|glass|flat", "typography"?: "auto|sans|serif|mono|rounded", "density"?: "comfortable|compact", "banner"?: "none|horizon|grid|dots|wash"}`
- 场景映射：读书/笔记→`editorial_paper`；预算/账单/收支→`swiss_brutal`；健身/PR/指标→`cyber_telemetry`；咖啡因/饮品/情绪→`bento_glass`；习惯/专注/打卡→`eink_mono`；手账/日记→`washi_journal`；游戏/像素/打卡闯关→`retro_arcade`；摄影/电影/暗房→`film_studio`；茶饮/植物/冥想→`botanical_zen`；工程/建筑/计划→`blueprint_arch`；居家/器物/生活→`warm_clay`；通用/订阅→`native`。
- 若用户提出换肤指令（如“改成波普野兽派”“换成建筑蓝图”），仅使用上述枚举值更新 `theme`；增量 patch 模式使用 `{"op":"theme.update","patch":{...}}`。"#;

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
            _ => None,
        },
    }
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

    edits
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
