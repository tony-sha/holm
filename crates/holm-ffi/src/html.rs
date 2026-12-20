//! UniFFI bindings for zero-network single-file offline HTML export and validated import.

use holm_html::{
    commit_import_island, export_island_html as html_export_island,
    export_stored_island_package_json, preview_import_island, HtmlExportMode, HtmlExportOptions,
    HtmlLocale,
};
use holm_ir::IslandIr;

use crate::{FfiDiagnosticError, FfiIslandSummary, HolmEngine, HolmFfiError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHtmlExportMode {
    TemplateSynthetic,
    FullArchive,
}

impl From<FfiHtmlExportMode> for HtmlExportMode {
    fn from(v: FfiHtmlExportMode) -> Self {
        match v {
            FfiHtmlExportMode::TemplateSynthetic => Self::TemplateSynthetic,
            FfiHtmlExportMode::FullArchive => Self::FullArchive,
        }
    }
}

impl From<HtmlExportMode> for FfiHtmlExportMode {
    fn from(v: HtmlExportMode) -> Self {
        match v {
            HtmlExportMode::TemplateSynthetic => Self::TemplateSynthetic,
            HtmlExportMode::FullArchive => Self::FullArchive,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHtmlExportResult {
    pub suggested_file_name: String,
    pub html_content: String,
    pub mode: FfiHtmlExportMode,
    pub byte_len: u64,
    pub included_record_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiImportPreview {
    pub original_island_id: String,
    pub resolved_island_id: String,
    pub renamed_due_to_conflict: bool,
    pub island_name: String,
    pub entity_count: u32,
    pub view_count: u32,
    pub diagnostics: Vec<FfiDiagnosticError>,
}

#[uniffi::export]
impl HolmEngine {
    /// Compiles an island into a self-contained zero-network single-file HTML document.
    pub fn export_island_html(
        &self,
        island_id: String,
        mode: FfiHtmlExportMode,
        locale: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiHtmlExportResult, HolmFfiError> {
        let storage = self.lock_storage()?;
        let opts = HtmlExportOptions {
            mode: mode.into(),
            locale: HtmlLocale::from_tag(&locale),
            now_ms,
            tz_offset_secs,
        };
        let res = html_export_island(&storage, &island_id, opts)?;
        Ok(FfiHtmlExportResult {
            suggested_file_name: res.suggested_file_name,
            html_content: res.html_content,
            mode: res.mode.into(),
            byte_len: res.byte_len,
            included_record_count: res.included_record_count,
        })
    }

    /// Exports a pure `.holm.json` template package containing zero real user records.
    pub fn export_island_package_json(&self, island_id: String) -> Result<String, HolmFfiError> {
        let storage = self.lock_storage()?;
        let json =
            export_stored_island_package_json(&storage, &island_id, crate::current_unix_ms())?;
        Ok(json)
    }

    /// Parses and validates an `.html` or `.holm.json` island package without mutating storage.
    pub fn preview_import_island_file(
        &self,
        file_content: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiImportPreview, HolmFfiError> {
        let storage = self.lock_storage()?;
        let preview = preview_import_island(&file_content, &storage, now_ms, tz_offset_secs)?;
        Ok(FfiImportPreview {
            original_island_id: preview.original_island_id,
            resolved_island_id: preview.resolved_island_id,
            renamed_due_to_conflict: preview.renamed_due_to_conflict,
            island_name: preview.island_name,
            entity_count: preview.entity_count,
            view_count: preview.view_count,
            diagnostics: preview.diagnostics.into_iter().map(Into::into).collect(),
        })
    }

    /// Validates (Gates 1..=4), conflict-renames if needed, and commits an imported island package.
    pub fn commit_import_island_file(
        &self,
        file_content: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiIslandSummary, HolmFfiError> {
        let storage = self.lock_storage()?;
        let row = commit_import_island(&file_content, &storage, now_ms, tz_offset_secs)?;
        let head = storage.get_head_revision(&row.island_id)?;
        let ir: IslandIr =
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
