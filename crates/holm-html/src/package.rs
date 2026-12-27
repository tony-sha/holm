use holm_ir::{IslandIr, IR_VERSION_V0_5, IR_VERSION_V1_0};
use holm_storage::{HolmStorage, IslandRow};
use holm_validator::{is_valid_identifier, validate_candidate, DiagnosticError};
use serde::{Deserialize, Serialize};

use crate::error::HtmlError;

/// Canonical format tag shared by `.holm.json` and embedded `<script id="holm-spec">`.
pub const PACKAGE_FORMAT: &str = "holm_island_package";
/// Current island package schema version.
pub const PACKAGE_VERSION: u32 = 1;
/// Hard DoS guard for imported `.html` / `.holm.json` payloads (4 MiB).
pub const MAX_IMPORT_BYTES: usize = 4 * 1024 * 1024;
/// Upper bound on automatic conflict-rename attempts (`1..=1000`).
pub const MAX_RENAME_ATTEMPTS: u32 = 1_000;
/// Explicit notice baked into `holm-spec` guaranteeing zero real records in embedded JSON.
pub const INCLUDED_RECORDS_NOTE: &str =
    "records are excluded from holm-spec; archive display is rendered statically in HTML only";

/// Export privacy mode (defaults to `TemplateSynthetic`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HtmlExportMode {
    /// Default share/template mode: 0 real user records, synthetic samples only.
    #[default]
    TemplateSynthetic,
    /// Optional full archive mode: renders active (non-deleted) records statically in HTML.
    /// Embedded `#holm-spec` JSON still excludes all real records.
    FullArchive,
}

/// Output locale for HTML chrome and optional non-destructive seed island display overlay.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HtmlLocale {
    #[serde(rename = "en")]
    En,
    #[default]
    #[serde(rename = "zh-Hans")]
    ZhHans,
}

impl HtmlLocale {
    /// Parses `"en"`, `"zh-Hans"`, `"zh"`, `"zh_CN"` (defaults to `ZhHans`).
    #[must_use]
    pub fn from_tag(tag: &str) -> Self {
        let lower = tag.trim().to_ascii_lowercase();
        if lower == "en" || lower.starts_with("en-") || lower.starts_with("en_") {
            Self::En
        } else {
            Self::ZhHans
        }
    }

    #[must_use]
    pub const fn bcp47(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhHans => "zh-Hans",
        }
    }
}

/// Options controlling single-file offline HTML export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HtmlExportOptions {
    pub mode: HtmlExportMode,
    pub locale: HtmlLocale,
    pub now_ms: i64,
    pub tz_offset_secs: i32,
}

impl HtmlExportOptions {
    #[must_use]
    pub const fn template(locale: HtmlLocale, now_ms: i64, tz_offset_secs: i32) -> Self {
        Self {
            mode: HtmlExportMode::TemplateSynthetic,
            locale,
            now_ms,
            tz_offset_secs,
        }
    }
}

/// Result returned by HTML export APIs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HtmlExportResult {
    pub suggested_file_name: String,
    pub html_content: String,
    pub mode: HtmlExportMode,
    pub byte_len: u64,
    pub included_record_count: u64,
}

/// Isomorphic package payload used for both `.holm.json` and embedded `<script id="holm-spec">`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HolmIslandPackage {
    pub format: String,
    pub package_version: u32,
    pub export_mode: HtmlExportMode,
    pub exported_at_ms: i64,
    pub ir: IslandIr,
    pub included_records_note: String,
}

impl HolmIslandPackage {
    #[must_use]
    pub fn new(ir: IslandIr, export_mode: HtmlExportMode, exported_at_ms: i64) -> Self {
        Self {
            format: PACKAGE_FORMAT.to_string(),
            package_version: PACKAGE_VERSION,
            export_mode,
            exported_at_ms,
            ir,
            included_records_note: INCLUDED_RECORDS_NOTE.to_string(),
        }
    }
}

/// Pre-commit preview produced by [`preview_import_island`].
#[derive(Debug, Clone, PartialEq)]
pub struct ImportPreview {
    pub original_island_id: String,
    pub resolved_island_id: String,
    pub renamed_due_to_conflict: bool,
    pub island_name: String,
    pub entity_count: u32,
    pub view_count: u32,
    pub diagnostics: Vec<DiagnosticError>,
    pub ir: IslandIr,
}

/// Serializes an `IslandIr` as a clean `.holm.json` template package (zero user records).
/// In `TemplateSynthetic` mode, unconditionally sanitizes the IR via blueprint privacy stripping
/// so `cover_attachment_id`, `base_attachment_id`, 64-hex attachment IDs, and base64 never leak.
pub fn export_island_package_json(
    ir: &IslandIr,
    mode: HtmlExportMode,
    exported_at_ms: i64,
) -> Result<String, HtmlError> {
    let clean_ir = if mode == HtmlExportMode::TemplateSynthetic {
        crate::blueprint::sanitize_ir_for_blueprint(ir, false).0
    } else {
        ir.clone()
    };
    let pkg = HolmIslandPackage::new(clean_ir, mode, exported_at_ms);
    Ok(serde_json::to_string_pretty(&pkg)?)
}

/// Serializes a stored island's head IR as a clean `.holm.json` template package (zero user records).
pub fn export_stored_island_package_json(
    storage: &HolmStorage,
    island_id: &str,
    exported_at_ms: i64,
) -> Result<String, HtmlError> {
    if storage.get_island(island_id)?.is_none() {
        return Err(HtmlError::IslandNotFound(island_id.to_string()));
    }
    let rev = storage.get_head_revision(island_id)?;
    let ir: IslandIr = serde_json::from_str(&rev.ir_json)?;
    export_island_package_json(&ir, HtmlExportMode::TemplateSynthetic, exported_at_ms)
}

/// Deterministically extracts the raw JSON text inside the first exact
/// `<script type="application/json" id="holm-spec">...</script>` block without regexes.
pub fn extract_holm_spec_json(html: &str) -> Result<&str, HtmlError> {
    if html.len() > MAX_IMPORT_BYTES {
        return Err(HtmlError::PayloadTooLarge {
            actual: html.len(),
            max: MAX_IMPORT_BYTES,
        });
    }

    let bytes = html.as_bytes();
    let mut cursor = 0;

    while let Some(rel_start) = find_ascii_case_insensitive(&bytes[cursor..], b"<script") {
        let tag_start = cursor + rel_start;
        let after_name = tag_start + 7;
        // Require whitespace or '>' right after `<script` to avoid matching `<scriptx`.
        let Some(&next_byte) = bytes.get(after_name) else {
            break;
        };
        if !next_byte.is_ascii_whitespace() && next_byte != b'>' {
            cursor = after_name;
            continue;
        }

        let Some(rel_gt) = find_byte(&bytes[after_name..], b'>') else {
            break;
        };
        let open_end = after_name + rel_gt;
        let attrs = &html[after_name..open_end];

        if is_holm_spec_script_attrs(attrs) {
            let content_start = open_end + 1;
            let Some(rel_close) = find_ascii_case_insensitive(&bytes[content_start..], b"</script")
            else {
                return Err(HtmlError::SpecBlockNotFound);
            };
            let close_start = content_start + rel_close;
            let raw = html[content_start..close_start].trim();
            if raw.is_empty() {
                return Err(HtmlError::SpecBlockNotFound);
            }
            return Ok(raw);
        }

        cursor = open_end + 1;
    }

    Err(HtmlError::SpecBlockNotFound)
}

fn is_holm_spec_script_attrs(attrs: &str) -> bool {
    let mut has_json_type = false;
    let mut has_holm_spec_id = false;
    let mut s = attrs;

    while !s.is_empty() {
        s = s.trim_start();
        if s.is_empty() {
            break;
        }
        let Some(eq_idx) = s.find(|c: char| c == '=' || c.is_ascii_whitespace()) else {
            break;
        };
        let name = s[..eq_idx].trim();
        let rest = s[eq_idx..].trim_start();
        if !rest.starts_with('=') {
            s = rest;
            continue;
        }
        let after_eq = rest[1..].trim_start();
        let (val, remainder) = if let Some(stripped) = after_eq.strip_prefix('"') {
            match stripped.find('"') {
                Some(end) => (&stripped[..end], &stripped[end + 1..]),
                None => break,
            }
        } else if let Some(stripped) = after_eq.strip_prefix('\'') {
            match stripped.find('\'') {
                Some(end) => (&stripped[..end], &stripped[end + 1..]),
                None => break,
            }
        } else {
            match after_eq.find(|c: char| c.is_ascii_whitespace()) {
                Some(end) => (&after_eq[..end], &after_eq[end..]),
                None => (after_eq, ""),
            }
        };

        if name.eq_ignore_ascii_case("type") && val.trim().eq_ignore_ascii_case("application/json")
        {
            has_json_type = true;
        } else if name.eq_ignore_ascii_case("id") && val.trim() == "holm-spec" {
            has_holm_spec_id = true;
        }
        s = remainder;
    }

    has_json_type && has_holm_spec_id
}

fn find_byte(haystack: &[u8], needle: u8) -> Option<usize> {
    haystack.iter().position(|&b| b == needle)
}

fn find_ascii_case_insensitive(haystack: &[u8], needle_lower: &[u8]) -> Option<usize> {
    if needle_lower.is_empty() || haystack.len() < needle_lower.len() {
        return None;
    }
    haystack
        .windows(needle_lower.len())
        .position(|w| w.eq_ignore_ascii_case(needle_lower))
}

/// Parses an imported `.html` or `.holm.json` (or bare `IslandIr` JSON) payload into a validated-version `IslandIr`.
///
/// Enforces `MAX_IMPORT_BYTES`, `package_version == 1`, and `ir_version == "0.5"`, `"1.0"`, or `"1.1"`.
pub fn parse_import_payload(raw_input: &str) -> Result<IslandIr, HtmlError> {
    if raw_input.len() > MAX_IMPORT_BYTES {
        return Err(HtmlError::PayloadTooLarge {
            actual: raw_input.len(),
            max: MAX_IMPORT_BYTES,
        });
    }

    let trimmed = raw_input.trim_start_matches('\u{feff}').trim();
    let json_text = if trimmed.starts_with('{') {
        trimmed
    } else if contains_holm_spec_hint(trimmed) {
        extract_holm_spec_json(trimmed)?
    } else {
        return Err(HtmlError::InvalidImportFormat);
    };

    let value: serde_json::Value = serde_json::from_str(json_text)?;
    let ir = if let Some(obj) = value.as_object() {
        if obj.contains_key("package_version") || obj.contains_key("format") {
            if let Some(fmt) = obj.get("format").and_then(serde_json::Value::as_str) {
                if fmt != PACKAGE_FORMAT {
                    return Err(HtmlError::UnsupportedPackageFormat(fmt.to_string()));
                }
            }
            let version = obj
                .get("package_version")
                .and_then(serde_json::Value::as_u64)
                .ok_or(HtmlError::UnsupportedPackageVersion(0))?;
            if version != u64::from(PACKAGE_VERSION) {
                return Err(HtmlError::UnsupportedPackageVersion(
                    u32::try_from(version).unwrap_or(u32::MAX),
                ));
            }
            let ir_val = obj
                .get("ir")
                .cloned()
                .ok_or(HtmlError::InvalidImportFormat)?;
            serde_json::from_value::<IslandIr>(ir_val)?
        } else {
            serde_json::from_value::<IslandIr>(value)?
        }
    } else {
        return Err(HtmlError::InvalidImportFormat);
    };

    if !matches!(
        ir.ir_version.as_str(),
        IR_VERSION_V0_5 | IR_VERSION_V1_0 | holm_ir::IR_VERSION_V1_1 | holm_ir::IR_VERSION_V1_2
    ) {
        return Err(HtmlError::UnsupportedIrVersion(ir.ir_version));
    }

    Ok(ir)
}

fn contains_holm_spec_hint(text: &str) -> bool {
    let bytes = text.as_bytes();
    find_ascii_case_insensitive(bytes, b"<script").is_some() && text.contains("holm-spec")
}

/// Resolves `island_id` collisions by appending `_2`, `_3`, ... with safe truncation:
/// - Strips trailing underscores after truncation (`trim_end_matches('_')`) to prevent `__2` or trailing `_`
/// - Guarantees total length ≤ 48 and `^[a-z][a-z0-9_]{1,47}$`
/// - Bounds attempts strictly to `1..=1000` (`MAX_RENAME_ATTEMPTS`).
pub fn resolve_conflict_island_id(
    original_id: &str,
    storage: &HolmStorage,
) -> Result<(String, bool), HtmlError> {
    if !is_valid_identifier(original_id) {
        return Err(HtmlError::InvalidIslandId(original_id.to_string()));
    }
    if storage.get_island(original_id)?.is_none() {
        return Ok((original_id.to_string(), false));
    }

    for attempt in 1..=MAX_RENAME_ATTEMPTS {
        let num = attempt + 1;
        let candidate = build_suffixed_island_id(original_id, num)?;
        if is_valid_identifier(&candidate) && storage.get_island(&candidate)?.is_none() {
            return Ok((candidate, true));
        }
    }

    Err(HtmlError::IslandIdConflictExhausted {
        original: original_id.to_string(),
        attempts: MAX_RENAME_ATTEMPTS,
    })
}

/// Pure helper constructing a valid suffixed island ID within 48 chars without double/trailing underscores.
#[must_use = "use the resolved candidate island_id"]
pub fn build_suffixed_island_id(base_id: &str, suffix_num: u32) -> Result<String, HtmlError> {
    let suffix = format!("_{suffix_num}");
    let max_base_len = 48usize.saturating_sub(suffix.len());
    let truncated = if base_id.len() > max_base_len {
        &base_id[..max_base_len]
    } else {
        base_id
    };
    let clean_base = truncated.trim_end_matches('_');
    if clean_base.is_empty() {
        return Err(HtmlError::InvalidIslandId(base_id.to_string()));
    }
    Ok(format!("{clean_base}{suffix}"))
}

/// Parses an `.html` or `.holm.json` payload, resolves any `island_id` conflict safely,
/// and runs all 4 `holm-validator` gates without mutating `storage`.
pub fn preview_import_island(
    raw_input: &str,
    storage: &HolmStorage,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<ImportPreview, HtmlError> {
    let mut ir = parse_import_payload(raw_input)?;
    let original_island_id = ir.meta.island_id.clone();

    let (resolved_island_id, renamed_due_to_conflict) =
        resolve_conflict_island_id(&original_island_id, storage)?;
    ir.meta.island_id = resolved_island_id.clone();

    let report = validate_candidate(None, &ir, Some(storage), now_ms, tz_offset_secs);
    let entity_count = u32::try_from(ir.schema.entities.len()).unwrap_or(u32::MAX);
    let view_count = u32::try_from(ir.views.len()).unwrap_or(u32::MAX);

    Ok(ImportPreview {
        original_island_id,
        resolved_island_id,
        renamed_due_to_conflict,
        island_name: ir.meta.name.clone(),
        entity_count,
        view_count,
        diagnostics: report.errors,
        ir,
    })
}

/// Parses, conflict-renames, runs full Gates 1..=4 validation, and commits an imported island to `storage`.
pub fn commit_import_island(
    raw_input: &str,
    storage: &HolmStorage,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<IslandRow, HtmlError> {
    let preview = preview_import_island(raw_input, storage, now_ms, tz_offset_secs)?;
    if !preview.diagnostics.is_empty() {
        return Err(HtmlError::ValidationFailed {
            diagnostics: preview.diagnostics,
        });
    }

    let ir_json = serde_json::to_string(&preview.ir)?;
    let summary = if preview.renamed_due_to_conflict {
        format!(
            "Imported from package (renamed from {})",
            preview.original_island_id
        )
    } else {
        "Imported from package".to_string()
    };

    storage.create_island(
        &preview.resolved_island_id,
        &preview.ir.meta.name,
        &ir_json,
        &summary,
        now_ms,
    )?;

    storage
        .get_island(&preview.resolved_island_id)?
        .ok_or(HtmlError::IslandNotFound(preview.resolved_island_id))
}
