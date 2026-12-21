//! UniFFI bindings for zero-network single-file offline HTML export and validated import.

use std::collections::BTreeMap;

use holm_html::{
    commit_import_island, export_island_html as html_export_island,
    export_island_html_from_ir_with_media, export_stored_island_package_json,
    preview_import_island, HtmlExportMode, HtmlExportOptions, HtmlLocale,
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
        let res = match opts.mode {
            HtmlExportMode::TemplateSynthetic => html_export_island(&storage, &island_id, opts)?,
            HtmlExportMode::FullArchive => {
                if storage.get_island(&island_id)?.is_none() {
                    return Err(HolmFfiError::NotFound {
                        message: format!("island not found: {island_id}"),
                    });
                }
                let rev = storage.get_head_revision(&island_id)?;
                let ir: IslandIr =
                    serde_json::from_str(&rev.ir_json).map_err(|e| HolmFfiError::Runtime {
                        message: format!("invalid head IR JSON: {e}"),
                    })?;
                let mut raw_jpeg_thumbs = BTreeMap::new();
                if let Some(root) = storage.attachments_root() {
                    let att_ids = storage.list_island_attachment_ids(&island_id)?;
                    for att_id in att_ids {
                        if let Ok(Some((bytes, _mime))) =
                            storage.read_media_attachment_bytes(root, &att_id, true)
                        {
                            raw_jpeg_thumbs.insert(att_id, bytes);
                        }
                    }
                }
                export_island_html_from_ir_with_media(
                    &ir,
                    Some(&storage),
                    opts,
                    Some(&raw_jpeg_thumbs),
                )?
            }
        };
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

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    const MIN_JPEG: &[u8] = &[
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01,
    ];

    #[test]
    fn full_archive_inlines_local_jpeg_thumb_and_template_excludes_it() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base_dir = std::env::temp_dir().join(format!("holm_ffi_html_archive_{nanos}"));
        std::fs::create_dir_all(&base_dir).unwrap();
        let db_path = base_dir.join("holm.sqlite");
        let engine = HolmEngine::open(db_path.to_string_lossy().into_owned()).unwrap();

        let saved = engine
            .save_media_attachment(
                base_dir.to_string_lossy().into_owned(),
                MIN_JPEG.to_vec(),
                MIN_JPEG.to_vec(),
                320,
                240,
                1_766_200_000_000,
            )
            .unwrap();
        let att_id = saved.attachment_id;

        let ir_json = serde_json::json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "pinboard_archive_test",
                "name": "户型图归档",
                "icon": "house",
                "accent": "blue"
            },
            "schema": {
                "entities": {
                    "pins": {
                        "fields": {
                            "title": { "field_type": "text", "required": true },
                            "px": { "field_type": "number", "required": true, "min": 0.0, "max": 1.0 },
                            "py": { "field_type": "number", "required": true, "min": 0.0, "max": 1.0 }
                        }
                    }
                }
            },
            "state": {},
            "queries": {
                "all_pins": {
                    "entity": "pins",
                    "aggregate": {},
                    "compute": {}
                }
            },
            "actions": {},
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "户型图",
                    "children": [
                        {
                            "id": "pinboard_main",
                            "type": "image_pinboard",
                            "data": "queries.all_pins",
                            "base_attachment_id": att_id,
                            "x_field": "px",
                            "y_field": "py",
                            "label": "{{item.title}}",
                            "title": "客厅标注"
                        }
                    ]
                }
            }
        })
        .to_string();

        {
            let storage = engine.lock_storage().unwrap();
            storage
                .create_island(
                    "pinboard_archive_test",
                    "户型图归档",
                    &ir_json,
                    "seed",
                    1_766_200_000_000,
                )
                .unwrap();
        }

        let archive = engine
            .export_island_html(
                "pinboard_archive_test".to_string(),
                FfiHtmlExportMode::FullArchive,
                "zh-Hans".to_string(),
                1_766_200_000_000,
                8 * 3600,
            )
            .unwrap();
        assert!(
            archive.html_content.contains("data:image/jpeg;base64,"),
            "FullArchive export must inline local JPEG thumbnail bytes via shared budget"
        );

        let template = engine
            .export_island_html(
                "pinboard_archive_test".to_string(),
                FfiHtmlExportMode::TemplateSynthetic,
                "zh-Hans".to_string(),
                1_766_200_000_000,
                8 * 3600,
            )
            .unwrap();
        assert!(
            !template.html_content.contains("data:image/jpeg;base64,"),
            "TemplateSynthetic export must never inline local thumbnails"
        );
        assert_eq!(
            template.html_content.matches(&att_id).count(),
            0,
            "TemplateSynthetic export must not leak 64-hex attachment ID"
        );

        let _ = std::fs::remove_dir_all(&base_dir);
    }
}
