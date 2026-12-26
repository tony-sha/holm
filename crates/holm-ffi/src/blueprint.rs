//! UniFFI bindings for three-tier adaptive blueprint encoding, gallery template loading,
//! and Gate 1–3 validated blueprint import orchestration.

use holm_html::blueprint::{
    commit_import_blueprint as core_commit_import_blueprint, encode_stored_island_blueprint,
    preview_import_blueprint as core_preview_import_blueprint, BlueprintTier, EncodedBlueprint,
    GALLERY_TEMPLATES,
};
use holm_html::HtmlLocale;

use crate::{FfiDiagnosticError, FfiIslandSummary, HolmEngine, HolmFfiError};

/// Honest three-tier adaptive blueprint distribution level exposed over UniFFI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiBlueprintTier {
    Tier1Gallery,
    Tier2CompactQr,
    Tier3Fallback,
}

impl From<BlueprintTier> for FfiBlueprintTier {
    fn from(v: BlueprintTier) -> Self {
        match v {
            BlueprintTier::Tier1Gallery => Self::Tier1Gallery,
            BlueprintTier::Tier2CompactQr => Self::Tier2CompactQr,
            BlueprintTier::Tier3Fallback => Self::Tier3Fallback,
        }
    }
}

/// Curated gallery template entry exposed over UniFFI.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiGalleryTemplateInfo {
    pub slug: String,
    pub style: String,
    pub accent: String,
    pub zh_name: String,
    pub en_name: String,
}

/// Encoded adaptive blueprint bundle ready for poster rendering or clipboard clone.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiEncodedBlueprint {
    pub tier: FfiBlueprintTier,
    pub island_id: String,
    pub island_name: String,
    pub theme_style: String,
    pub accent: String,
    pub qr_payload: Option<String>,
    pub clipboard_payload: String,
    pub uri_byte_len: u64,
    pub compressed_byte_len: u64,
    pub uncompressed_byte_len: u64,
    pub redacted_strings: u32,
    pub stripped_cross_island_writes: u32,
}

impl From<EncodedBlueprint> for FfiEncodedBlueprint {
    fn from(v: EncodedBlueprint) -> Self {
        Self {
            tier: v.tier.into(),
            island_id: v.island_id,
            island_name: v.island_name,
            theme_style: v.theme_style.as_str().to_string(),
            accent: v.accent,
            qr_payload: v.qr_payload,
            clipboard_payload: v.clipboard_payload,
            uri_byte_len: v.uri_byte_len as u64,
            compressed_byte_len: v.compressed_byte_len as u64,
            uncompressed_byte_len: v.uncompressed_byte_len as u64,
            redacted_strings: v.sanitize_report.redacted_strings,
            stripped_cross_island_writes: v.sanitize_report.stripped_cross_island_writes,
        }
    }
}

/// Pre-commit validation preview for an external blueprint link or clipboard payload.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBlueprintImportPreview {
    pub original_island_id: String,
    pub resolved_island_id: String,
    pub renamed_due_to_conflict: bool,
    pub island_name: String,
    pub theme_style: String,
    pub accent: String,
    pub entity_count: u32,
    pub view_count: u32,
    pub reminder_count: u32,
    pub has_cross_island_refs: bool,
    pub cross_island_write_count: u32,
    pub referenced_island_ids: Vec<String>,
    pub colliding_local_island_ids: Vec<String>,
    pub stripped_external_keys: Vec<String>,
    pub diagnostics: Vec<FfiDiagnosticError>,
}

#[uniffi::export]
impl HolmEngine {
    /// Lists the curated built-in gallery templates (18 templates: 6 starter 1.0 + 12 classic).
    pub fn list_gallery_templates(&self) -> Vec<FfiGalleryTemplateInfo> {
        GALLERY_TEMPLATES
            .iter()
            .map(|t| FfiGalleryTemplateInfo {
                slug: t.slug.to_string(),
                style: t.style.as_str().to_string(),
                accent: t.accent.to_string(),
                zh_name: t.zh_name.to_string(),
                en_name: t.en_name.to_string(),
            })
            .collect()
    }

    /// Encodes a stored island into a sanitized three-tier adaptive blueprint.
    /// Never reads user records, memories, device IDs, sync keys, or cross-island grants.
    pub fn encode_island_blueprint(
        &self,
        island_id: String,
        gallery_slug: Option<String>,
        strip_cross_island_writes: bool,
    ) -> Result<FfiEncodedBlueprint, HolmFfiError> {
        let storage = self.lock_storage()?;
        let encoded = encode_stored_island_blueprint(
            &storage,
            &island_id,
            gallery_slug.as_deref(),
            strip_cross_island_writes,
        )?;
        Ok(encoded.into())
    }

    /// Parses, strips embedded grant state, and validates an external blueprint payload (Gate 1–3+4)
    /// without mutating local storage.
    pub fn preview_import_blueprint(
        &self,
        payload: String,
        locale: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiBlueprintImportPreview, HolmFfiError> {
        let storage = self.lock_storage()?;
        let preview = core_preview_import_blueprint(
            &payload,
            &storage,
            HtmlLocale::from_tag(&locale),
            now_ms,
            tz_offset_secs,
        )?;
        Ok(FfiBlueprintImportPreview {
            original_island_id: preview.original_island_id,
            resolved_island_id: preview.resolved_island_id,
            renamed_due_to_conflict: preview.renamed_due_to_conflict,
            island_name: preview.island_name,
            theme_style: preview.theme_style.as_str().to_string(),
            accent: preview.accent,
            entity_count: preview.entity_count,
            view_count: preview.view_count,
            reminder_count: preview.reminder_count,
            has_cross_island_refs: preview.has_cross_island_refs,
            cross_island_write_count: preview.cross_island_write_count,
            referenced_island_ids: preview.referenced_island_ids,
            colliding_local_island_ids: preview.colliding_local_island_ids,
            stripped_external_keys: preview.stripped_external_keys,
            diagnostics: preview.diagnostics.into_iter().map(Into::into).collect(),
        })
    }

    /// Validates and commits an imported blueprint with all cross-island write grants forced OFF.
    pub fn commit_import_blueprint(
        &self,
        payload: String,
        locale: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiIslandSummary, HolmFfiError> {
        let storage = self.lock_storage()?;
        let (row, _preview) = core_commit_import_blueprint(
            &payload,
            &storage,
            HtmlLocale::from_tag(&locale),
            now_ms,
            tz_offset_secs,
        )?;
        let head = storage.get_head_revision(&row.island_id)?;
        let ir: holm_ir::IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;
        Ok(FfiIslandSummary {
            island_id: row.island_id,
            name: ir.meta.name,
            description: ir.meta.description,
            icon: ir.meta.icon,
            accent: ir.meta.accent,
            head_rev_id: row.head_rev_id,
            schema_rev: head.schema_rev,
            record_count: 0,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}
