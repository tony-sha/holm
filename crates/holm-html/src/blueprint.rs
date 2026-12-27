//! Three-tier honest adaptive blueprint encoding, deterministic privacy stripping,
//! streaming Zip Bomb protection, and Gate 1–3 validated import orchestration.
//!
//! Pure Rust, zero network. Lives in `holm-html` (above both `holm-runtime` and
//! `holm-validator`) so external blueprint validation never introduces a Cargo cycle.

use std::collections::BTreeSet;
use std::io::{Read, Write};

use data_encoding::BASE64URL_NOPAD;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use holm_agent_bridge::redact_snippet_tokens;
use holm_ir::{
    ActionStep, HolmValue, IslandIr, MicroAtomNode, PageArchetype, ThemeStyle, ViewNode,
    ViewNodeKind, IR_VERSION_V0_5, IR_VERSION_V1_0,
};
use holm_storage::{HolmStorage, IslandRow};
use holm_validator::{is_whitelisted_accent, validate_candidate, DiagnosticError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::HtmlError;
use crate::package::{
    resolve_conflict_island_id, HtmlExportMode, HtmlExportOptions, HtmlExportResult, HtmlLocale,
    MAX_IMPORT_BYTES,
};
use crate::render::export_island_html_from_ir;

/// Blueprint wire protocol version embedded in `holm://blueprint?v=1&z=...`.
pub const BLUEPRINT_VERSION: u32 = 1;

/// Maximum URI length (bytes) eligible for an embedded QR code (~QR V29-M).
/// Payloads exceeding this threshold honestly downgrade to Tier 3 (file/clipboard)
/// rather than generating an unscannable high-density QR code.
pub const MAX_QR_URI_BYTES: usize = 1_400;

/// Hard streaming decompression ceiling (512 KiB) defending against Zip Bombs.
pub const MAX_BLUEPRINT_DECOMPRESSED_BYTES: usize = 512 * 1024;

/// URL scheme prefix for Tier 1 gallery template deep links.
pub const BLUEPRINT_GALLERY_URI_PREFIX: &str = "holm://gallery/";

/// URL scheme prefix for Tier 2 self-contained offline blueprint QR payloads.
pub const BLUEPRINT_URI_PREFIX: &str = "holm://blueprint?v=1&z=";

/// Clipboard text prefix for Tier 3 fallback / copy-paste cloning.
pub const BLUEPRINT_CLIPBOARD_PREFIX: &str = "holm-blueprint:";

/// Fixed deterministic UTC timestamp used when generating checked-in gallery HTML artifacts.
/// (2026-01-01T00:00:00Z)
pub const GALLERY_FIXED_NOW_MS: i64 = 1_767_225_600_000;

/// Keys stripped unconditionally from untrusted external JSON payloads prior to deserialization.
const FORBIDDEN_EXTERNAL_KEYS: &[&str] = &[
    "records",
    "shaper_memories",
    "sync_meta",
    "local_device_id",
    "device_id",
    "cross_island_grants",
    "grants",
    "reminder_fire_log",
    "authorizations",
    "permissions",
    "sync_key",
    "master_key",
];

/// Gallery catalog tier distinguishing the 6 starter IR v1.0 islands from the 12 classic templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GalleryTemplateTier {
    Starter,
    Classic,
}

impl GalleryTemplateTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starter => "starter",
            Self::Classic => "classic",
        }
    }
}

/// Curated gallery template metadata matching Design v3 §2.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GalleryTemplateMeta {
    pub slug: &'static str,
    pub tier: GalleryTemplateTier,
    pub ir_version: &'static str,
    pub archetype: PageArchetype,
    pub style: ThemeStyle,
    pub accent: &'static str,
    pub zh_name: &'static str,
    pub en_name: &'static str,
    pub zh_json: &'static str,
    pub en_json: &'static str,
}

/// Curated zero-backend gallery templates (6 starter IR v1.0 islands + 12 classic templates).
/// Order strictly matches `site/gallery/catalog.json`.
pub const GALLERY_TEMPLATES: &[GalleryTemplateMeta] = &[
    GalleryTemplateMeta {
        slug: "life_lab",
        tier: GalleryTemplateTier::Starter,
        ir_version: IR_VERSION_V1_0,
        archetype: PageArchetype::JourneyPath,
        style: ThemeStyle::BlueprintArch,
        accent: "blue",
        zh_name: "生活试验台",
        en_name: "Life Lab",
        zh_json: include_str!("../../../site/gallery/specs/life_lab.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/life_lab.en.json"),
    },
    GalleryTemplateMeta {
        slug: "weekend_handoff",
        tier: GalleryTemplateTier::Starter,
        ir_version: IR_VERSION_V1_0,
        archetype: PageArchetype::ArtifactCard,
        style: ThemeStyle::BentoGlass,
        accent: "indigo",
        zh_name: "交接岛",
        en_name: "Weekend Handoff",
        zh_json: include_str!("../../../site/gallery/specs/weekend_handoff.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/weekend_handoff.en.json"),
    },
    GalleryTemplateMeta {
        slug: "decision_journal",
        tier: GalleryTemplateTier::Starter,
        ir_version: IR_VERSION_V1_0,
        archetype: PageArchetype::EditorialMagazine,
        style: ThemeStyle::EditorialPaper,
        accent: "brown",
        zh_name: "选择日志",
        en_name: "Decision Journal",
        zh_json: include_str!("../../../site/gallery/specs/decision_journal.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/decision_journal.en.json"),
    },
    GalleryTemplateMeta {
        slug: "object_afterlife",
        tier: GalleryTemplateTier::Starter,
        ir_version: IR_VERSION_V1_0,
        archetype: PageArchetype::EditorialMagazine,
        style: ThemeStyle::FilmStudio,
        accent: "red",
        zh_name: "物品余生",
        en_name: "Object Afterlife",
        zh_json: include_str!("../../../site/gallery/specs/object_afterlife.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/object_afterlife.en.json"),
    },
    GalleryTemplateMeta {
        slug: "temp_rule_lab",
        tier: GalleryTemplateTier::Starter,
        ir_version: IR_VERSION_V1_0,
        archetype: PageArchetype::ArtifactCard,
        style: ThemeStyle::SwissBrutal,
        accent: "orange",
        zh_name: "小型规则试行",
        en_name: "Temporary Rule Lab",
        zh_json: include_str!("../../../site/gallery/specs/temp_rule_lab.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/temp_rule_lab.en.json"),
    },
    GalleryTemplateMeta {
        slug: "user_manual",
        tier: GalleryTemplateTier::Starter,
        ir_version: IR_VERSION_V1_0,
        archetype: PageArchetype::EditorialMagazine,
        style: ThemeStyle::WashiJournal,
        accent: "amber",
        zh_name: "个人说明书",
        en_name: "User Manual of Me",
        zh_json: include_str!("../../../site/gallery/specs/user_manual.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/user_manual.en.json"),
    },
    GalleryTemplateMeta {
        slug: "reading_notes",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::EditorialPaper,
        accent: "brown",
        zh_name: "纸墨志读书笔记",
        en_name: "Reading Notes",
        zh_json: include_str!("../../../site/gallery/specs/reading_notes.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/reading_notes.en.json"),
    },
    GalleryTemplateMeta {
        slug: "monthly_budget",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::SwissBrutal,
        accent: "orange",
        zh_name: "波普野兽派月度预算",
        en_name: "Monthly Budget",
        zh_json: include_str!("../../../site/gallery/specs/monthly_budget.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/monthly_budget.en.json"),
    },
    GalleryTemplateMeta {
        slug: "fitness_pr",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::CyberTelemetry,
        accent: "teal",
        zh_name: "暗夜遥测健身 PR",
        en_name: "Fitness PR Tracker",
        zh_json: include_str!("../../../site/gallery/specs/fitness_pr.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/fitness_pr.en.json"),
    },
    GalleryTemplateMeta {
        slug: "caffeine_rhythm",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::BentoGlass,
        accent: "indigo",
        zh_name: "柔光玻璃咖啡因追踪",
        en_name: "Caffeine Rhythm",
        zh_json: include_str!("../../../site/gallery/specs/caffeine_rhythm.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/caffeine_rhythm.en.json"),
    },
    GalleryTemplateMeta {
        slug: "minimal_habits",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::EinkMono,
        accent: "neutral",
        zh_name: "墨水屏极简习惯打卡",
        en_name: "Minimal Habits",
        zh_json: include_str!("../../../site/gallery/specs/minimal_habits.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/minimal_habits.en.json"),
    },
    GalleryTemplateMeta {
        slug: "sub_manager",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::Native,
        accent: "blue",
        zh_name: "原生极简订阅管家",
        en_name: "Subscription Manager",
        zh_json: include_str!("../../../site/gallery/specs/sub_manager.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/sub_manager.en.json"),
    },
    GalleryTemplateMeta {
        slug: "mood_pixels",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::BotanicalZen,
        accent: "green",
        zh_name: "心情像素年历",
        en_name: "Mood Pixel Calendar",
        zh_json: include_str!("../../../site/gallery/specs/mood_pixels.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/mood_pixels.en.json"),
    },
    GalleryTemplateMeta {
        slug: "focus_pomodoro",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::WarmClay,
        accent: "orange",
        zh_name: "番茄专注时钟",
        en_name: "Focus Pomodoro",
        zh_json: include_str!("../../../site/gallery/specs/focus_pomodoro.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/focus_pomodoro.en.json"),
    },
    GalleryTemplateMeta {
        slug: "quarterly_board",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::BlueprintArch,
        accent: "blue",
        zh_name: "季度项目看板",
        en_name: "Quarterly Project Board",
        zh_json: include_str!("../../../site/gallery/specs/quarterly_board.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/quarterly_board.en.json"),
    },
    GalleryTemplateMeta {
        slug: "dinner_wheel",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::WashiJournal,
        accent: "amber",
        zh_name: "今天吃什么盲盒",
        en_name: "Dinner Blind Box",
        zh_json: include_str!("../../../site/gallery/specs/dinner_wheel.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/dinner_wheel.en.json"),
    },
    GalleryTemplateMeta {
        slug: "vinyl_shelf",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::FilmStudio,
        accent: "red",
        zh_name: "黑胶与书架陈列",
        en_name: "Vinyl & Book Shelf",
        zh_json: include_str!("../../../site/gallery/specs/vinyl_shelf.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/vinyl_shelf.en.json"),
    },
    GalleryTemplateMeta {
        slug: "retro_photo_log",
        tier: GalleryTemplateTier::Classic,
        ir_version: IR_VERSION_V0_5,
        archetype: PageArchetype::HeroCockpit,
        style: ThemeStyle::RetroArcade,
        accent: "green",
        zh_name: "复古像素随手拍",
        en_name: "Retro Photo Log",
        zh_json: include_str!("../../../site/gallery/specs/retro_photo_log.zh.json"),
        en_json: include_str!("../../../site/gallery/specs/retro_photo_log.en.json"),
    },
];

/// Honest three-tier adaptive blueprint distribution level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlueprintTier {
    /// Official / gallery template short deep link (~60 B, QR Version 4).
    Tier1Gallery,
    /// Compact custom island whose URI fits within `<= 1,400 B` for scannable offline QR.
    Tier2CompactQr,
    /// Complex custom island (`> 1,400 B`): honestly omits QR code and guides file/clipboard clone.
    Tier3Fallback,
}

/// Summary of deterministic privacy & authorization stripping applied to a blueprint IR.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizeReport {
    pub redacted_strings: u32,
    pub stripped_cross_island_writes: u32,
    pub stripped_external_keys: Vec<String>,
    pub referenced_island_ids: Vec<String>,
}

/// Encoded adaptive blueprint bundle ready for poster rendering, QR display, or clipboard sharing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncodedBlueprint {
    pub tier: BlueprintTier,
    pub island_id: String,
    pub island_name: String,
    pub theme_style: ThemeStyle,
    pub accent: String,
    /// Scannable QR payload (present only for Tier 1 and Tier 2; guaranteed `None` for Tier 3).
    pub qr_payload: Option<String>,
    /// Clipboard clone payload (`holm-blueprint:<base64url>` for Tier 2/3, deep link for Tier 1).
    pub clipboard_payload: String,
    /// Byte length of the full `holm://blueprint?v=1&z=...` URI (or Tier 1 URI length).
    pub uri_byte_len: usize,
    /// Byte length of the raw deflate payload before base64url encoding.
    pub compressed_byte_len: usize,
    /// Byte length of the canonical sanitized JSON before compression.
    pub uncompressed_byte_len: usize,
    pub sanitize_report: SanitizeReport,
}

/// Parsed external blueprint link or clipboard payload before validation.
#[derive(Debug, Clone, PartialEq)]
pub enum ParsedBlueprintInput {
    /// Tier 1 gallery deep link (`holm://gallery/<slug>?theme=...&accent=...`).
    Gallery {
        slug: String,
        theme_override: Option<ThemeStyle>,
        accent_override: Option<String>,
    },
    /// Tier 2/3 self-contained deflated IR (`holm://blueprint?v=1&z=...` or `holm-blueprint:...`).
    Blueprint {
        ir: Box<IslandIr>,
        stripped_external_keys: Vec<String>,
        uncompressed_byte_len: usize,
    },
}

/// Pre-commit validation preview for an external blueprint import.
#[derive(Debug, Clone, PartialEq)]
pub struct BlueprintImportPreview {
    pub original_island_id: String,
    pub resolved_island_id: String,
    pub renamed_due_to_conflict: bool,
    pub island_name: String,
    pub theme_style: ThemeStyle,
    pub accent: String,
    pub entity_count: u32,
    pub view_count: u32,
    pub reminder_count: u32,
    pub has_cross_island_refs: bool,
    pub cross_island_write_count: u32,
    pub referenced_island_ids: Vec<String>,
    pub colliding_local_island_ids: Vec<String>,
    pub stripped_external_keys: Vec<String>,
    pub diagnostics: Vec<DiagnosticError>,
    pub ir: IslandIr,
}

/// Looks up metadata for a curated gallery template by slug.
#[must_use]
pub fn find_gallery_template(slug: &str) -> Option<&'static GalleryTemplateMeta> {
    GALLERY_TEMPLATES.iter().find(|item| item.slug == slug)
}

/// Parses a `ThemeStyle` token strictly against the curated 12-style allowlist.
#[must_use]
pub fn parse_theme_style(raw: &str) -> Option<ThemeStyle> {
    match raw.trim().to_ascii_lowercase().as_str() {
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

/// Loads a curated gallery template IR for the given locale with optional validated theme/accent overrides.
pub fn load_gallery_template_ir(
    slug: &str,
    locale: HtmlLocale,
    theme_override: Option<ThemeStyle>,
    accent_override: Option<&str>,
) -> Result<IslandIr, HtmlError> {
    let meta = find_gallery_template(slug)
        .ok_or_else(|| HtmlError::IslandNotFound(format!("gallery template '{slug}'")))?;
    let raw = match locale {
        HtmlLocale::En => meta.en_json,
        HtmlLocale::ZhHans => meta.zh_json,
    };
    let mut ir: IslandIr = serde_json::from_str(raw)?;
    if let Some(style) = theme_override {
        let mut theme = ir.theme.unwrap_or_default();
        theme.style = style;
        ir.theme = Some(theme);
    }
    if let Some(accent) = accent_override {
        let normalized = accent.trim().to_ascii_lowercase();
        if is_whitelisted_accent(&normalized) {
            ir.meta.accent = normalized.clone();
            let mut theme = ir.theme.unwrap_or_default();
            theme.accent = Some(normalized);
            ir.theme = Some(theme);
        }
    }
    Ok(ir)
}

/// Deterministically renders one curated gallery template into standalone offline HTML
/// using the fixed gallery timestamp (`GALLERY_FIXED_NOW_MS`, UTC offset 0).
pub fn render_gallery_template_html(
    slug: &str,
    locale: HtmlLocale,
) -> Result<HtmlExportResult, HtmlError> {
    let ir = load_gallery_template_ir(slug, locale, None, None)?;
    export_island_html_from_ir(
        &ir,
        None,
        HtmlExportOptions {
            mode: HtmlExportMode::TemplateSynthetic,
            locale,
            now_ms: GALLERY_FIXED_NOW_MS,
            tz_offset_secs: 0,
        },
    )
}

/// Deterministically sanitizes an `IslandIr` for safe public blueprint sharing:
/// - Redacts email addresses, credentials, API keys, and 6+ digit tokens via `redact_snippet_tokens`.
/// - Optionally strips cross-island write steps (`DispatchIslandAction`, `InsertCrossIslandRecord`).
/// - Collects all referenced external `island_id`s so callers can warn on import.
pub fn sanitize_ir_for_blueprint(
    ir: &IslandIr,
    strip_cross_island_writes: bool,
) -> (IslandIr, SanitizeReport) {
    let mut clean = ir.clone();
    let mut report = SanitizeReport::default();
    let mut refs = BTreeSet::new();

    redact_in_place(&mut clean.meta.name, &mut report.redacted_strings);
    clean.meta.cover_attachment_id = None;
    redact_opt_in_place(&mut clean.meta.description, &mut report.redacted_strings);

    for entity in clean.schema.entities.values_mut() {
        redact_opt_in_place(&mut entity.label, &mut report.redacted_strings);
        for field in entity.fields.values_mut() {
            if let Some(HolmValue::Text(s)) = field.default.as_mut() {
                redact_in_place(s, &mut report.redacted_strings);
            }
        }
    }

    for state_field in clean.state.values_mut() {
        if let HolmValue::Text(s) = &mut state_field.default {
            redact_in_place(s, &mut report.redacted_strings);
        }
    }

    for query in clean.queries.values_mut() {
        if let Some(source_id) = &query.source_island_id {
            if !source_id.trim().is_empty() {
                refs.insert(source_id.clone());
            }
        }
        redact_opt_in_place(
            &mut query.fallback_empty_label,
            &mut report.redacted_strings,
        );
    }

    for reminder in &mut clean.reminders {
        redact_in_place(&mut reminder.title, &mut report.redacted_strings);
        redact_opt_in_place(&mut reminder.body, &mut report.redacted_strings);
    }

    for view in clean.views.values_mut() {
        sanitize_view_node(view, &mut report.redacted_strings);
    }

    for action in clean.actions.values_mut() {
        if let Some(confirm) = action.confirm.as_mut() {
            redact_in_place(&mut confirm.title, &mut report.redacted_strings);
            redact_opt_in_place(&mut confirm.message, &mut report.redacted_strings);
            redact_opt_in_place(&mut confirm.confirm_label, &mut report.redacted_strings);
            redact_opt_in_place(&mut confirm.cancel_label, &mut report.redacted_strings);
        }
        sanitize_action_steps(
            &mut action.steps,
            strip_cross_island_writes,
            &mut report,
            &mut refs,
        );
    }

    report.referenced_island_ids = refs.into_iter().collect();
    (clean, report)
}

fn redact_in_place(target: &mut String, counter: &mut u32) {
    if contains_sha256_or_local_media_path(target) {
        *target = String::new();
        *counter = counter.saturating_add(1);
        return;
    }
    let redacted = redact_snippet_tokens(target);
    if redacted != *target {
        *target = redacted;
        *counter = counter.saturating_add(1);
    }
}

fn redact_opt_in_place(target: &mut Option<String>, counter: &mut u32) {
    if let Some(text) = target.as_mut() {
        redact_in_place(text, counter);
    }
}

fn sanitize_view_node(node: &mut ViewNode, counter: &mut u32) {
    match &mut node.kind {
        ViewNodeKind::Page {
            title,
            subtitle,
            toolbar,
            children,
            ..
        } => {
            redact_in_place(title, counter);
            redact_opt_in_place(subtitle, counter);
            for child in toolbar.iter_mut().chain(children.iter_mut()) {
                sanitize_view_node(child, counter);
            }
        }
        ViewNodeKind::Section {
            title,
            subtitle,
            children,
            ..
        } => {
            redact_opt_in_place(title, counter);
            redact_opt_in_place(subtitle, counter);
            for child in children {
                sanitize_view_node(child, counter);
            }
        }
        ViewNodeKind::VStack { children, .. }
        | ViewNodeKind::HStack { children, .. }
        | ViewNodeKind::MetricGrid { children, .. } => {
            for child in children {
                sanitize_view_node(child, counter);
            }
        }
        ViewNodeKind::ActionChips {
            children,
            custom_label,
            custom_form,
        } => {
            redact_opt_in_place(custom_label, counter);
            for child in children {
                sanitize_view_node(child, counter);
            }
            if let Some(cf) = custom_form.as_deref_mut() {
                sanitize_view_node(cf, counter);
            }
        }
        ViewNodeKind::Form {
            submit_label,
            trigger_label,
            ai_assist_label,
            sample_prompts,
            children,
            ..
        } => {
            redact_opt_in_place(submit_label, counter);
            redact_opt_in_place(trigger_label, counter);
            redact_opt_in_place(ai_assist_label, counter);
            if let Some(prompts) = sample_prompts.as_mut() {
                for prompt in prompts {
                    redact_in_place(prompt, counter);
                }
            }
            for child in children {
                sanitize_view_node(child, counter);
            }
        }
        ViewNodeKind::List {
            item_template,
            empty_state,
            card_layout,
            ..
        } => {
            sanitize_view_node(item_template, counter);
            sanitize_view_node(empty_state, counter);
            if let Some(atom) = card_layout.as_mut() {
                sanitize_micro_atom(atom, counter);
            }
        }
        ViewNodeKind::MetricCard {
            label,
            value,
            subtitle,
            ..
        } => {
            redact_in_place(label, counter);
            redact_in_place(value, counter);
            redact_opt_in_place(subtitle, counter);
        }
        ViewNodeKind::Chart {
            title,
            y_label,
            threshold_line,
            ..
        } => {
            redact_opt_in_place(title, counter);
            redact_opt_in_place(y_label, counter);
            if let Some(th) = threshold_line.as_mut() {
                redact_opt_in_place(&mut th.label, counter);
            }
        }
        ViewNodeKind::RecordRow {
            title,
            subtitle,
            trailing,
            badge,
            card_layout,
            ..
        } => {
            redact_in_place(title, counter);
            redact_opt_in_place(subtitle, counter);
            redact_opt_in_place(trailing, counter);
            redact_opt_in_place(badge, counter);
            if let Some(atom) = card_layout.as_mut() {
                sanitize_micro_atom(atom, counter);
            }
        }
        ViewNodeKind::EmptyState {
            title,
            subtitle,
            action_label,
            starter_prompts,
            ..
        } => {
            redact_in_place(title, counter);
            redact_opt_in_place(subtitle, counter);
            redact_opt_in_place(action_label, counter);
            if let Some(items) = starter_prompts.as_mut() {
                for item in items {
                    redact_opt_in_place(&mut item.badge, counter);
                    redact_in_place(&mut item.title, counter);
                    redact_opt_in_place(&mut item.hint, counter);
                }
            }
        }
        ViewNodeKind::Text { content, .. } => {
            redact_in_place(content, counter);
        }
        ViewNodeKind::ChipItem { label, .. }
        | ViewNodeKind::Button { label, .. }
        | ViewNodeKind::IconButton { label, .. } => {
            redact_in_place(label, counter);
        }
        ViewNodeKind::SearchBar { placeholder, .. } => {
            redact_opt_in_place(placeholder, counter);
        }
        ViewNodeKind::ProgressBar {
            label, subtitle, ..
        } => {
            redact_opt_in_place(label, counter);
            redact_opt_in_place(subtitle, counter);
        }
        ViewNodeKind::SegmentedControl { label, options, .. } => {
            redact_opt_in_place(label, counter);
            for opt in options {
                redact_in_place(&mut opt.label, counter);
            }
        }
        ViewNodeKind::FieldInput {
            label, placeholder, ..
        } => {
            redact_in_place(label, counter);
            redact_opt_in_place(placeholder, counter);
        }
        // --- v0.4.0 creative primitives: redact text + strip any local media paths/SHA-256 refs ---
        ViewNodeKind::HeatmapGrid { title, .. } => {
            redact_opt_media_and_text(title, counter);
        }
        ViewNodeKind::LiveTimer { title, .. } => {
            redact_opt_media_and_text(title, counter);
        }
        ViewNodeKind::Timeline {
            title,
            subtitle,
            badge,
            media_field,
            card_layout,
            empty_state,
            ..
        } => {
            redact_media_and_text(title, counter);
            redact_opt_media_and_text(subtitle, counter);
            redact_opt_media_and_text(badge, counter);
            strip_literal_media_ref_opt(media_field);
            if let Some(atom) = card_layout.as_mut() {
                sanitize_micro_atom(atom, counter);
            }
            if let Some(empty) = empty_state.as_mut() {
                sanitize_view_node(empty, counter);
            }
        }
        ViewNodeKind::CoverShelf {
            title,
            subtitle,
            cover_field,
            badge,
            card_layout,
            empty_state,
            ..
        } => {
            redact_media_and_text(title, counter);
            redact_opt_media_and_text(subtitle, counter);
            redact_opt_media_and_text(badge, counter);
            strip_literal_media_ref_opt(cover_field);
            if let Some(atom) = card_layout.as_mut() {
                sanitize_micro_atom(atom, counter);
            }
            if let Some(empty) = empty_state.as_mut() {
                sanitize_view_node(empty, counter);
            }
        }
        ViewNodeKind::KanbanBoard {
            title,
            subtitle,
            trailing,
            card_layout,
            ..
        } => {
            redact_media_and_text(title, counter);
            redact_opt_media_and_text(subtitle, counter);
            redact_opt_media_and_text(trailing, counter);
            if let Some(atom) = card_layout.as_mut() {
                sanitize_micro_atom(atom, counter);
            }
        }
        ViewNodeKind::QuadrantBoard {
            label,
            quadrant_labels,
            ..
        } => {
            redact_media_and_text(label, counter);
            if let Some(labels) = quadrant_labels.as_mut() {
                for l in labels {
                    redact_media_and_text(l, counter);
                }
            }
        }
        ViewNodeKind::StampGrid { title, .. } => {
            redact_opt_media_and_text(title, counter);
        }
        ViewNodeKind::RandomPicker {
            title,
            button_label,
            options,
            ..
        } => {
            redact_opt_media_and_text(title, counter);
            redact_opt_media_and_text(button_label, counter);
            if let Some(opts) = options.as_mut() {
                for opt in opts {
                    redact_media_and_text(opt, counter);
                }
            }
        }
        ViewNodeKind::MediaGallery {
            media_field,
            caption,
            empty_state,
            ..
        } => {
            strip_literal_media_ref(media_field);
            redact_opt_media_and_text(caption, counter);
            if let Some(empty) = empty_state.as_mut() {
                sanitize_view_node(empty, counter);
            }
        }
        ViewNodeKind::ImagePinboard {
            base_media_field,
            base_attachment_id,
            label,
            note_field,
            title,
            on_pin_tap,
            on_pin_add,
            ..
        } => {
            *base_attachment_id = None;
            if let Some(mf) = base_media_field.as_mut() {
                strip_literal_media_ref(mf);
            }
            redact_media_and_text(label, counter);
            redact_opt_media_and_text(note_field, counter);
            redact_opt_media_and_text(title, counter);
            if let Some(b) = on_pin_tap.as_mut() {
                b.params.clear();
            }
            if let Some(b) = on_pin_add.as_mut() {
                b.params.clear();
            }
        }
        ViewNodeKind::Filmstrip {
            media_field,
            caption,
            title,
            ..
        } => {
            strip_literal_media_ref(media_field);
            redact_opt_media_and_text(caption, counter);
            redact_opt_media_and_text(title, counter);
        }
        ViewNodeKind::CompareSlider {
            media_field,
            before_media_field,
            after_media_field,
            before_label,
            after_label,
            title,
            ..
        } => {
            if let Some(mf) = media_field.as_mut() {
                strip_literal_media_ref(mf);
            }
            if let Some(bf) = before_media_field.as_mut() {
                strip_literal_media_ref(bf);
            }
            if let Some(af) = after_media_field.as_mut() {
                strip_literal_media_ref(af);
            }
            redact_opt_media_and_text(before_label, counter);
            redact_opt_media_and_text(after_label, counter);
            redact_opt_media_and_text(title, counter);
        }
        ViewNodeKind::TactileDial { label, unit, .. } => {
            redact_media_and_text(label, counter);
            redact_opt_media_and_text(unit, counter);
        }
        ViewNodeKind::LayoutFrame {
            tabs,
            lenses,
            card_layout,
            children,
            ..
        } => {
            for tab in tabs {
                redact_media_and_text(&mut tab.label, counter);
            }
            for lens in lenses {
                redact_media_and_text(&mut lens.label, counter);
                redact_opt_media_and_text(&mut lens.title, counter);
                redact_opt_media_and_text(&mut lens.subtitle, counter);
                redact_opt_media_and_text(&mut lens.badge, counter);
                strip_literal_media_ref_opt(&mut lens.cover_field);
            }
            if let Some(atom) = card_layout.as_mut() {
                sanitize_micro_atom(atom, counter);
            }
            for child in children {
                sanitize_view_node(child, counter);
            }
        }
        ViewNodeKind::VisualPlot {
            title,
            y_label,
            reference_lines,
            annotations,
            ..
        } => {
            redact_opt_media_and_text(title, counter);
            redact_opt_media_and_text(y_label, counter);
            for line in reference_lines {
                redact_opt_media_and_text(&mut line.label, counter);
            }
            for ann in annotations {
                match ann {
                    holm_ir::PlotAnnotation::Peak { label, .. }
                    | holm_ir::PlotAnnotation::Trough { label, .. }
                    | holm_ir::PlotAnnotation::Anomaly { label, .. } => {
                        redact_opt_media_and_text(label, counter);
                    }
                    holm_ir::PlotAnnotation::PointIndex { label, .. } => {
                        redact_media_and_text(label, counter);
                    }
                }
            }
        }
        ViewNodeKind::PebbleJar { title, .. } => {
            redact_opt_media_and_text(title, counter);
        }
        ViewNodeKind::LivingScene { title, caption, .. } => {
            redact_opt_media_and_text(title, counter);
            redact_opt_media_and_text(caption, counter);
        }
        ViewNodeKind::CreativeCanvas {
            media_field,
            base_attachment_id,
            title,
            on_save_sketch,
            on_move_item,
            ..
        } => {
            *base_attachment_id = None;
            strip_literal_media_ref_opt(media_field);
            redact_opt_media_and_text(title, counter);
            if let Some(b) = on_save_sketch.as_mut() {
                b.params.clear();
            }
            if let Some(b) = on_move_item.as_mut() {
                b.params.clear();
            }
        }
        ViewNodeKind::CodeDiff {
            title,
            file_path,
            diff_text,
            before_text,
            after_text,
            ..
        } => {
            redact_opt_media_and_text(title, counter);
            redact_opt_media_and_text(file_path, counter);
            redact_opt_media_and_text(diff_text, counter);
            redact_opt_media_and_text(before_text, counter);
            redact_opt_media_and_text(after_text, counter);
        }
        ViewNodeKind::LogStream {
            title,
            raw_log,
            entries,
            ..
        } => {
            redact_opt_media_and_text(title, counter);
            redact_opt_media_and_text(raw_log, counter);
            for e in entries.iter_mut() {
                redact_opt_media_and_text(&mut e.detail, counter);
            }
        }
        ViewNodeKind::JsonTree {
            title, json_text, ..
        } => {
            redact_opt_media_and_text(title, counter);
            redact_opt_media_and_text(json_text, counter);
        }
        ViewNodeKind::ArtifactCanvas {
            title,
            items,
            checks,
            ..
        } => {
            redact_opt_media_and_text(title, counter);
            for item in items.iter_mut() {
                item.attachment_id = None;
                item.before_attachment_id = None;
                item.local_image_path = None;
                item.before_local_image_path = None;
                redact_opt_media_and_text(&mut item.caption, counter);
            }
            for chk in checks.iter_mut() {
                redact_opt_media_and_text(&mut chk.detail, counter);
            }
        }
        ViewNodeKind::NodeGraph {
            title,
            nodes,
            edges,
            ..
        } => {
            redact_opt_media_and_text(title, counter);
            for n in nodes.iter_mut() {
                redact_opt_media_and_text(&mut n.subtitle, counter);
                redact_opt_media_and_text(&mut n.detail, counter);
            }
            for e in edges.iter_mut() {
                redact_opt_media_and_text(&mut e.label, counter);
            }
        }
        ViewNodeKind::IntervalTrack {
            title, intervals, ..
        } => {
            redact_opt_media_and_text(title, counter);
            for entry in intervals.iter_mut() {
                redact_opt_media_and_text(&mut entry.detail, counter);
            }
        }
    }
}

fn sanitize_micro_atom(atom: &mut MicroAtomNode, counter: &mut u32) {
    match atom {
        MicroAtomNode::Row { children, .. } | MicroAtomNode::Col { children, .. } => {
            for child in children {
                sanitize_micro_atom(child, counter);
            }
        }
        MicroAtomNode::MicroText { value, .. } => {
            redact_media_and_text(value, counter);
        }
        MicroAtomNode::MicroBadge { label, .. } => {
            redact_media_and_text(label, counter);
        }
        MicroAtomNode::MicroThumb { field, .. } => {
            strip_literal_media_ref(field);
        }
        MicroAtomNode::MicroMeter { .. }
        | MicroAtomNode::MicroSpark { .. }
        | MicroAtomNode::MicroSpacer { .. } => {}
    }
}

fn contains_sha256_or_local_media_path(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    if lower.contains("attachments/")
        || lower.contains("holm-media://")
        || lower.contains("file://")
        || lower.contains(".thumb.jpg")
        || lower.contains("/users/")
        || lower.contains("c:\\")
        || lower.contains("data:image/")
        || lower.contains(";base64,")
    {
        return true;
    }
    // Check for any standalone 64-char hex digest token.
    s.split(|c: char| !c.is_ascii_hexdigit())
        .any(|tok| tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn strip_literal_media_ref(field: &mut String) {
    if contains_sha256_or_local_media_path(field) {
        *field = "media".to_string();
    }
}

fn strip_literal_media_ref_opt(field: &mut Option<String>) {
    if let Some(f) = field.as_mut() {
        if contains_sha256_or_local_media_path(f) {
            *field = None;
        }
    }
}

fn redact_media_and_text(target: &mut String, counter: &mut u32) {
    if contains_sha256_or_local_media_path(target) {
        *target = String::new();
        *counter += 1;
    } else {
        redact_in_place(target, counter);
    }
}

fn redact_opt_media_and_text(target: &mut Option<String>, counter: &mut u32) {
    if let Some(text) = target.as_mut() {
        if contains_sha256_or_local_media_path(text) {
            *target = None;
            *counter += 1;
        } else {
            redact_in_place(text, counter);
        }
    }
}

fn sanitize_action_steps(
    steps: &mut Vec<ActionStep>,
    strip_cross_island_writes: bool,
    report: &mut SanitizeReport,
    refs: &mut BTreeSet<String>,
) {
    let mut kept = Vec::with_capacity(steps.len());
    for mut step in steps.drain(..) {
        match &mut step {
            ActionStep::Validate { message, .. } | ActionStep::Toast { message, .. } => {
                redact_in_place(message, &mut report.redacted_strings);
                kept.push(step);
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                sanitize_action_steps(then, strip_cross_island_writes, report, refs);
                sanitize_action_steps(else_steps, strip_cross_island_writes, report, refs);
                kept.push(step);
            }
            ActionStep::NavigateIsland {
                target_island_id, ..
            } => {
                if !target_island_id.trim().is_empty() {
                    refs.insert(target_island_id.clone());
                }
                kept.push(step);
            }
            ActionStep::DispatchIslandAction {
                target_island_id, ..
            }
            | ActionStep::InsertCrossIslandRecord {
                target_island_id, ..
            } => {
                if strip_cross_island_writes {
                    report.stripped_cross_island_writes =
                        report.stripped_cross_island_writes.saturating_add(1);
                } else {
                    if !target_island_id.trim().is_empty() {
                        refs.insert(target_island_id.clone());
                    }
                    kept.push(step);
                }
            }
            _ => kept.push(step),
        }
    }
    *steps = kept;
}

/// Builds a Tier 1 short deep link (`holm://gallery/<slug>?theme=<style>&accent=<accent>`).
pub fn encode_gallery_tier1_link(
    slug: &str,
    style: ThemeStyle,
    accent: &str,
) -> Result<EncodedBlueprint, HtmlError> {
    let meta = find_gallery_template(slug)
        .ok_or_else(|| HtmlError::IslandNotFound(format!("gallery template '{slug}'")))?;
    let safe_accent = {
        let lower = accent.trim().to_ascii_lowercase();
        if is_whitelisted_accent(&lower) {
            lower
        } else {
            meta.accent.to_string()
        }
    };
    let uri = format!(
        "{BLUEPRINT_GALLERY_URI_PREFIX}{slug}?theme={}&accent={safe_accent}",
        style.as_str()
    );
    let uri_len = uri.len();
    Ok(EncodedBlueprint {
        tier: BlueprintTier::Tier1Gallery,
        island_id: slug.to_string(),
        island_name: meta.zh_name.to_string(),
        theme_style: style,
        accent: safe_accent,
        qr_payload: Some(uri.clone()),
        clipboard_payload: uri,
        uri_byte_len: uri_len,
        compressed_byte_len: 0,
        uncompressed_byte_len: 0,
        sanitize_report: SanitizeReport::default(),
    })
}

/// Encodes an `IslandIr` using the honest three-tier adaptive blueprint strategy.
///
/// - If `gallery_slug` is provided and matches a curated template, emits Tier 1 (~60 B).
/// - Otherwise deterministically sanitizes the IR (stripping PII tokens and cross-island write
///   grants by default), compresses via raw deflate level 9 + `BASE64URL_NOPAD`:
///   - `<= 1,400 B` URI → Tier 2 (`qr_payload = Some("holm://blueprint?v=1&z=...")`)
///   - `> 1,400 B` URI → Tier 3 (`qr_payload = None`, `clipboard_payload = "holm-blueprint:..."`)
pub fn encode_island_blueprint(
    ir: &IslandIr,
    gallery_slug: Option<&str>,
    strip_cross_island_writes: bool,
) -> Result<EncodedBlueprint, HtmlError> {
    let style = ir.theme.as_ref().map(|t| t.style).unwrap_or_default();
    let accent = ir
        .theme
        .as_ref()
        .and_then(|t| t.accent.as_deref())
        .filter(|a| is_whitelisted_accent(&a.to_ascii_lowercase()))
        .unwrap_or(&ir.meta.accent)
        .to_ascii_lowercase();

    if let Some(slug) = gallery_slug {
        if find_gallery_template(slug).is_some() {
            return encode_gallery_tier1_link(slug, style, &accent);
        }
    }

    let (clean_ir, sanitize_report) = sanitize_ir_for_blueprint(ir, strip_cross_island_writes);
    let canonical_json = serde_json::to_vec(&clean_ir)?;
    let uncompressed_byte_len = canonical_json.len();

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&canonical_json).map_err(|e| {
        HtmlError::Storage(holm_storage::StorageError::InvalidArgument(format!(
            "deflate encode failed: {e}"
        )))
    })?;
    let compressed = encoder.finish().map_err(|e| {
        HtmlError::Storage(holm_storage::StorageError::InvalidArgument(format!(
            "deflate finish failed: {e}"
        )))
    })?;
    let compressed_byte_len = compressed.len();

    let encoded_z = BASE64URL_NOPAD.encode(&compressed);
    let full_uri = format!("{BLUEPRINT_URI_PREFIX}{encoded_z}");
    let clipboard_payload = format!("{BLUEPRINT_CLIPBOARD_PREFIX}{encoded_z}");
    let uri_byte_len = full_uri.len();

    let (tier, qr_payload) = if uri_byte_len <= MAX_QR_URI_BYTES {
        (BlueprintTier::Tier2CompactQr, Some(full_uri))
    } else {
        (BlueprintTier::Tier3Fallback, None)
    };

    Ok(EncodedBlueprint {
        tier,
        island_id: clean_ir.meta.island_id,
        island_name: clean_ir.meta.name,
        theme_style: style,
        accent,
        qr_payload,
        clipboard_payload,
        uri_byte_len,
        compressed_byte_len,
        uncompressed_byte_len,
        sanitize_report,
    })
}

/// Encodes a stored island's head IR into an adaptive blueprint.
/// Physically never reads `records`, `shaper_memories`, `sync_meta`, `local_device_id`,
/// `cross_island_grants`, or `reminder_fire_log`.
pub fn encode_stored_island_blueprint(
    storage: &HolmStorage,
    island_id: &str,
    gallery_slug: Option<&str>,
    strip_cross_island_writes: bool,
) -> Result<EncodedBlueprint, HtmlError> {
    if storage.get_island(island_id)?.is_none() {
        return Err(HtmlError::IslandNotFound(island_id.to_string()));
    }
    let rev = storage.get_head_revision(island_id)?;
    let ir: IslandIr = serde_json::from_str(&rev.ir_json)?;
    encode_island_blueprint(&ir, gallery_slug, strip_cross_island_writes)
}

/// Parses and safely inflates an untrusted `holm://gallery/...`, `holm://blueprint?v=1&z=...`,
/// or `holm-blueprint:...` input string.
///
/// Enforces streaming Zip Bomb protection (`<= 512 KiB`) via `DeflateDecoder::take(limit + 1)`.
/// Unconditionally strips forbidden authorization/privacy keys from the decoded JSON object.
pub fn parse_blueprint_input(raw_input: &str) -> Result<ParsedBlueprintInput, HtmlError> {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() {
        return Err(HtmlError::InvalidImportFormat);
    }
    if trimmed.len() > MAX_IMPORT_BYTES {
        return Err(HtmlError::PayloadTooLarge {
            actual: trimmed.len(),
            max: MAX_IMPORT_BYTES,
        });
    }

    if let Some(rest) = trimmed.strip_prefix(BLUEPRINT_GALLERY_URI_PREFIX) {
        return parse_gallery_uri_tail(rest);
    }

    let b64_payload = if let Some(rest) = trimmed.strip_prefix(BLUEPRINT_CLIPBOARD_PREFIX) {
        rest.trim()
    } else if let Some(rest) = trimmed.strip_prefix("holm://blueprint") {
        extract_blueprint_z_param(rest)?
    } else {
        return Err(HtmlError::InvalidImportFormat);
    };

    if b64_payload.is_empty() {
        return Err(HtmlError::InvalidImportFormat);
    }

    let compressed = BASE64URL_NOPAD
        .decode(b64_payload.as_bytes())
        .map_err(|_| HtmlError::InvalidImportFormat)?;

    let decompressed = decompress_bounded(&compressed, MAX_BLUEPRINT_DECOMPRESSED_BYTES)?;
    let uncompressed_byte_len = decompressed.len();

    let mut value: Value = serde_json::from_slice(&decompressed)?;
    let mut stripped_external_keys = Vec::new();
    strip_forbidden_keys(&mut value, &mut stripped_external_keys);

    let ir: IslandIr = serde_json::from_value(value)?;
    if !matches!(
        ir.ir_version.as_str(),
        IR_VERSION_V0_5 | IR_VERSION_V1_0 | holm_ir::IR_VERSION_V1_1 | holm_ir::IR_VERSION_V1_2
    ) {
        return Err(HtmlError::UnsupportedIrVersion(ir.ir_version));
    }

    Ok(ParsedBlueprintInput::Blueprint {
        ir: Box::new(ir),
        stripped_external_keys,
        uncompressed_byte_len,
    })
}

fn parse_gallery_uri_tail(rest: &str) -> Result<ParsedBlueprintInput, HtmlError> {
    let (slug_part, query_part) = match rest.split_once('?') {
        Some((s, q)) => (s.trim_end_matches('/'), Some(q)),
        None => (rest.trim_end_matches('/'), None),
    };
    if find_gallery_template(slug_part).is_none() {
        return Err(HtmlError::IslandNotFound(format!(
            "gallery template '{slug_part}'"
        )));
    }
    let mut theme_override = None;
    let mut accent_override = None;
    if let Some(query) = query_part {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                match k {
                    "theme" => theme_override = parse_theme_style(v),
                    "accent" => {
                        let lower = v.trim().to_ascii_lowercase();
                        if is_whitelisted_accent(&lower) {
                            accent_override = Some(lower);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(ParsedBlueprintInput::Gallery {
        slug: slug_part.to_string(),
        theme_override,
        accent_override,
    })
}

fn extract_blueprint_z_param(rest: &str) -> Result<&str, HtmlError> {
    let query = rest
        .strip_prefix('?')
        .ok_or(HtmlError::InvalidImportFormat)?;
    let mut version_ok = false;
    let mut z_val: Option<&str> = None;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "v" => {
                    let parsed = v
                        .parse::<u32>()
                        .map_err(|_| HtmlError::InvalidImportFormat)?;
                    if parsed != BLUEPRINT_VERSION {
                        return Err(HtmlError::UnsupportedPackageVersion(parsed));
                    }
                    version_ok = true;
                }
                "z" => z_val = Some(v),
                _ => {}
            }
        }
    }
    if !version_ok {
        return Err(HtmlError::InvalidImportFormat);
    }
    z_val.ok_or(HtmlError::InvalidImportFormat)
}

/// Strictly bounded streaming raw-deflate decompression (`take(max_bytes + 1)`).
/// Never buffers unbounded data into memory before checking size.
pub fn decompress_bounded(compressed: &[u8], max_bytes: usize) -> Result<Vec<u8>, HtmlError> {
    let decoder = DeflateDecoder::new(compressed);
    let cap = (max_bytes as u64).saturating_add(1);
    let mut limited = decoder.take(cap);
    let mut out = Vec::new();
    limited
        .read_to_end(&mut out)
        .map_err(|_| HtmlError::InvalidImportFormat)?;
    if out.len() > max_bytes {
        return Err(HtmlError::PayloadTooLarge {
            actual: out.len(),
            max: max_bytes,
        });
    }
    Ok(out)
}

fn strip_forbidden_keys(value: &mut Value, stripped: &mut Vec<String>) {
    if let Some(obj) = value.as_object_mut() {
        for &key in FORBIDDEN_EXTERNAL_KEYS {
            if obj.remove(key).is_some() && !stripped.iter().any(|k| k == key) {
                stripped.push(key.to_string());
            }
        }
    }
}

fn collect_cross_island_stats(ir: &IslandIr) -> (Vec<String>, u32) {
    let mut refs = BTreeSet::new();
    let mut write_count = 0u32;

    for query in ir.queries.values() {
        if let Some(src) = &query.source_island_id {
            if !src.trim().is_empty() {
                refs.insert(src.clone());
            }
        }
    }
    for action in ir.actions.values() {
        collect_steps_cross_island(&action.steps, &mut refs, &mut write_count);
    }

    (refs.into_iter().collect(), write_count)
}

fn collect_steps_cross_island(
    steps: &[ActionStep],
    refs: &mut BTreeSet<String>,
    write_count: &mut u32,
) {
    for step in steps {
        match step {
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                collect_steps_cross_island(then, refs, write_count);
                collect_steps_cross_island(else_steps, refs, write_count);
            }
            ActionStep::NavigateIsland {
                target_island_id, ..
            } => {
                if !target_island_id.trim().is_empty() {
                    refs.insert(target_island_id.clone());
                }
            }
            ActionStep::DispatchIslandAction {
                target_island_id, ..
            }
            | ActionStep::InsertCrossIslandRecord {
                target_island_id, ..
            } => {
                *write_count = write_count.saturating_add(1);
                if !target_island_id.trim().is_empty() {
                    refs.insert(target_island_id.clone());
                }
            }
            _ => {}
        }
    }
}

/// Parses an external blueprint link/clipboard payload (or gallery deep link),
/// strips any embedded grants, checks local `island_id` collisions, and runs
/// Gate 1–3(+4) validation **without mutating storage**.
pub fn preview_import_blueprint(
    raw_input: &str,
    storage: &HolmStorage,
    locale: HtmlLocale,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<BlueprintImportPreview, HtmlError> {
    let parsed = parse_blueprint_input(raw_input)?;
    let (mut ir, stripped_external_keys) = match parsed {
        ParsedBlueprintInput::Gallery {
            slug,
            theme_override,
            accent_override,
        } => {
            let ir = load_gallery_template_ir(
                &slug,
                locale,
                theme_override,
                accent_override.as_deref(),
            )?;
            (ir, Vec::new())
        }
        ParsedBlueprintInput::Blueprint {
            ir,
            stripped_external_keys,
            ..
        } => (*ir, stripped_external_keys),
    };

    let original_island_id = ir.meta.island_id.clone();
    let (resolved_island_id, renamed_due_to_conflict) =
        resolve_conflict_island_id(&original_island_id, storage)?;
    ir.meta.island_id = resolved_island_id.clone();

    let (referenced_island_ids, cross_island_write_count) = collect_cross_island_stats(&ir);
    let mut colliding_local_island_ids = Vec::new();
    for ref_id in &referenced_island_ids {
        if storage.get_island(ref_id)?.is_some() {
            colliding_local_island_ids.push(ref_id.clone());
        }
    }

    let report = validate_candidate(None, &ir, Some(storage), now_ms, tz_offset_secs);
    let theme_style = ir.theme.as_ref().map(|t| t.style).unwrap_or_default();
    let accent = ir
        .theme
        .as_ref()
        .and_then(|t| t.accent.clone())
        .unwrap_or_else(|| ir.meta.accent.clone());

    Ok(BlueprintImportPreview {
        original_island_id,
        resolved_island_id,
        renamed_due_to_conflict,
        island_name: ir.meta.name.clone(),
        theme_style,
        accent,
        entity_count: u32::try_from(ir.schema.entities.len()).unwrap_or(u32::MAX),
        view_count: u32::try_from(ir.views.len()).unwrap_or(u32::MAX),
        reminder_count: u32::try_from(ir.reminders.len()).unwrap_or(u32::MAX),
        has_cross_island_refs: !referenced_island_ids.is_empty(),
        cross_island_write_count,
        referenced_island_ids,
        colliding_local_island_ids,
        stripped_external_keys,
        diagnostics: report.errors,
        ir,
    })
}

/// Validates (Gate 1–3+4), strips all authorization state (never inserts into
/// `cross_island_grants`), resolves ID collisions, and commits an imported blueprint.
pub fn commit_import_blueprint(
    raw_input: &str,
    storage: &HolmStorage,
    locale: HtmlLocale,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<(IslandRow, BlueprintImportPreview), HtmlError> {
    let preview = preview_import_blueprint(raw_input, storage, locale, now_ms, tz_offset_secs)?;
    if !preview.diagnostics.is_empty() {
        return Err(HtmlError::ValidationFailed {
            diagnostics: preview.diagnostics,
        });
    }

    let ir_json = serde_json::to_string(&preview.ir)?;
    let summary = if preview.renamed_due_to_conflict {
        format!(
            "Imported from blueprint (renamed from {})",
            preview.original_island_id
        )
    } else {
        "Imported from blueprint".to_string()
    };

    storage.create_island(
        &preview.resolved_island_id,
        &preview.ir.meta.name,
        &ir_json,
        &summary,
        now_ms,
    )?;

    let row = storage
        .get_island(&preview.resolved_island_id)?
        .ok_or_else(|| HtmlError::IslandNotFound(preview.resolved_island_id.clone()))?;
    Ok((row, preview))
}
