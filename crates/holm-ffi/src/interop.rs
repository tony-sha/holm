//! Flat UniFFI 0.29 bindings for Holm v0.5.0 WS-B:
//! - Bidirectional Markdown / Obsidian folder sync (`export_island_to_markdown_folder`,
//!   `sync_island_with_markdown_folder`)
//! - "Drop real data -> 10s island" deterministic inference, live preview with up to 20
//!   human-labeled rows, Gate 1–4 validation, and atomic <= 500-row island creation.
//!
//! Strictly flat records/enums, zero network, zero `serde_json::Value`.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use holm_ir::{EntitySpec, IslandIr};
use holm_runtime::ir_entity_binding;
use holm_runtime::markdown_interop::{
    export_records_to_markdown_folder, sync_markdown_folder, MarkdownConflictPolicy, MarkdownError,
    MarkdownSyncReport, SyncRecordData,
};
use holm_runtime::schema_infer::{
    infer_island_from_bytes, infer_island_from_markdown_folder, DataToIslandPlan, DropDataFormat,
    InferOptions, InferredField, PreviewTableRow, SchemaInferError,
};
use holm_validator::validate_candidate;

use crate::{
    format_diagnostics, FfiDataToIslandPreview, FfiInferredFieldSummary, FfiMarkdownConflictPolicy,
    FfiMarkdownSyncReport, HolmEngine, HolmFfiError,
};

/// Input data format selector for "drop real data -> 10s island".
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDropDataFormat {
    Auto,
    Csv,
    Tsv,
    JsonArray,
    MarkdownFolder,
}

impl From<FfiDropDataFormat> for DropDataFormat {
    fn from(v: FfiDropDataFormat) -> Self {
        match v {
            FfiDropDataFormat::Auto => Self::Auto,
            FfiDropDataFormat::Csv => Self::Csv,
            FfiDropDataFormat::Tsv => Self::Tsv,
            FfiDropDataFormat::JsonArray => Self::JsonArray,
            FfiDropDataFormat::MarkdownFolder => Self::MarkdownFolder,
        }
    }
}

impl From<DropDataFormat> for FfiDropDataFormat {
    fn from(v: DropDataFormat) -> Self {
        match v {
            DropDataFormat::Auto => Self::Auto,
            DropDataFormat::Csv => Self::Csv,
            DropDataFormat::Tsv => Self::Tsv,
            DropDataFormat::JsonArray => Self::JsonArray,
            DropDataFormat::MarkdownFolder => Self::MarkdownFolder,
        }
    }
}

impl From<FfiMarkdownConflictPolicy> for MarkdownConflictPolicy {
    fn from(v: FfiMarkdownConflictPolicy) -> Self {
        match v {
            FfiMarkdownConflictPolicy::PreferFile => Self::PreferFile,
            FfiMarkdownConflictPolicy::PreferHolm => Self::PreferHolm,
            FfiMarkdownConflictPolicy::Skip => Self::Skip,
        }
    }
}

impl From<MarkdownSyncReport> for FfiMarkdownSyncReport {
    fn from(v: MarkdownSyncReport) -> Self {
        Self {
            exported_count: v.exported_count,
            imported_count: v.imported_count,
            updated_count: v.updated_count,
            skipped_count: v.skipped_count,
            conflict_paths: v.conflict_paths,
            warnings: v.warnings,
        }
    }
}

impl From<InferredField> for FfiInferredFieldSummary {
    fn from(v: InferredField) -> Self {
        Self {
            field_name: v.field_name,
            display_label: v.display_label,
            field_type: v.field_type.into(),
            sample_values: v.sample_values,
        }
    }
}

/// One human-readable preview row (up to 20 rows) shown before committing a new island.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDropPreviewRow {
    pub row_index: u32,
    /// Keyed by original human-readable column header (e.g. `"金额"`, `"分类"`).
    pub display_cells: HashMap<String, String>,
}

impl From<PreviewTableRow> for FfiDropPreviewRow {
    fn from(v: PreviewTableRow) -> Self {
        Self {
            row_index: v.row_index,
            display_cells: v.display_cells.into_iter().collect(),
        }
    }
}

/// Detailed live preview including human-labeled columns, first 20 rows, and validated IR JSON.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDataToIslandDetailedPreview {
    pub detected_format: FfiDropDataFormat,
    pub suggested_name: String,
    pub suggested_theme: String,
    pub suggested_primitive: String,
    pub row_count: u32,
    pub column_headers: Vec<String>,
    pub fields: Vec<FfiInferredFieldSummary>,
    pub preview_rows: Vec<FfiDropPreviewRow>,
    pub draft_ir_json: String,
    pub warnings: Vec<String>,
}

/// Result returned after atomically creating an island and inserting its records.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDataToIslandCommitResult {
    pub island_id: String,
    pub island_name: String,
    pub head_rev_id: String,
    pub inserted_count: u32,
    pub warnings: Vec<String>,
}

fn map_md_err(err: MarkdownError) -> HolmFfiError {
    HolmFfiError::InvalidInput {
        message: err.to_string(),
    }
}

fn map_infer_err(err: SchemaInferError) -> HolmFfiError {
    HolmFfiError::InvalidInput {
        message: err.to_string(),
    }
}

fn load_island_entity(
    engine: &HolmEngine,
    island_id: &str,
    entity: &str,
) -> Result<(i64, IslandIr, EntitySpec), HolmFfiError> {
    let storage = engine.lock_storage()?;
    let head = storage.get_head_revision(island_id)?;
    let ir: IslandIr = serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
        message: format!("invalid head IR JSON: {e}"),
    })?;
    let spec = ir
        .schema
        .entities
        .get(entity)
        .cloned()
        .ok_or_else(|| HolmFfiError::NotFound {
            message: format!("entity '{entity}' not found in island '{island_id}'"),
        })?;
    Ok((head.schema_rev, ir, spec))
}

fn validate_plan_ir(
    plan: &DataToIslandPlan,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<String, HolmFfiError> {
    let report = validate_candidate(None, &plan.draft_ir, None, now_ms, tz_offset_secs);
    if !report.is_valid() {
        return Err(HolmFfiError::ValidationFailed {
            message: format_diagnostics(&report.errors),
        });
    }
    serde_json::to_string(&plan.draft_ir).map_err(|e| HolmFfiError::Runtime {
        message: format!("draft IR serialization failed: {e}"),
    })
}

fn plan_to_summary_preview(
    plan: DataToIslandPlan,
    draft_ir_json: String,
) -> FfiDataToIslandPreview {
    FfiDataToIslandPreview {
        suggested_name: plan.suggested_name,
        suggested_theme: plan.suggested_theme.as_str().to_string(),
        suggested_primitive: plan.suggested_primitive,
        row_count: plan.row_count,
        fields: plan.fields.into_iter().map(Into::into).collect(),
        draft_ir_json,
        warnings: plan.warnings,
    }
}

fn plan_to_detailed_preview(
    plan: DataToIslandPlan,
    draft_ir_json: String,
) -> FfiDataToIslandDetailedPreview {
    let column_headers = plan
        .fields
        .iter()
        .map(|f| f.display_label.clone())
        .collect();
    FfiDataToIslandDetailedPreview {
        detected_format: plan.detected_format.into(),
        suggested_name: plan.suggested_name,
        suggested_theme: plan.suggested_theme.as_str().to_string(),
        suggested_primitive: plan.suggested_primitive,
        row_count: plan.row_count,
        column_headers,
        fields: plan.fields.into_iter().map(Into::into).collect(),
        preview_rows: plan.preview_rows.into_iter().map(Into::into).collect(),
        draft_ir_json,
        warnings: plan.warnings,
    }
}

fn commit_plan_to_storage(
    engine: &HolmEngine,
    mut plan: DataToIslandPlan,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<FfiDataToIslandCommitResult, HolmFfiError> {
    let storage = engine.lock_storage()?;

    // Guarantee unique island_id if multiple drops happen within the same millisecond.
    let base_id = plan.island_id.clone();
    let mut candidate_id = base_id.clone();
    let mut counter = 2u32;
    while storage.get_island(&candidate_id)?.is_some() {
        candidate_id = format!("{}_{}", &base_id[..base_id.len().min(40)], counter);
        counter += 1;
        if counter > 1000 {
            return Err(HolmFfiError::Runtime {
                message: "无法生成唯一的小岛 ID".to_string(),
            });
        }
    }
    plan.island_id = candidate_id.clone();
    plan.draft_ir.meta.island_id = candidate_id.clone();

    let report = validate_candidate(None, &plan.draft_ir, None, now_ms, tz_offset_secs);
    if !report.is_valid() {
        return Err(HolmFfiError::ValidationFailed {
            message: format_diagnostics(&report.errors),
        });
    }
    let ir_json = serde_json::to_string(&plan.draft_ir).map_err(|e| HolmFfiError::Runtime {
        message: format!("draft IR serialization failed: {e}"),
    })?;

    let rev = storage.create_island(
        &candidate_id,
        &plan.suggested_name,
        &ir_json,
        "从真实数据一键生成小岛",
        now_ms,
    )?;

    let binding = ir_entity_binding(&plan.draft_ir, &plan.entity_id);
    let inserted = match storage.insert_records_batch(
        &candidate_id,
        &plan.entity_id,
        rev.schema_rev,
        plan.storage_payloads,
        &binding,
        now_ms,
    ) {
        Ok(rows) => rows,
        Err(err) => {
            // Thoroughly remove half-created island rows & orphans so no tombstone remains.
            let _ = storage.delete_island_with_orphans(&candidate_id, now_ms);
            return Err(err.into());
        }
    };

    Ok(FfiDataToIslandCommitResult {
        island_id: candidate_id,
        island_name: plan.suggested_name,
        head_rev_id: rev.rev_id,
        inserted_count: u32::try_from(inserted.len()).unwrap_or(u32::MAX),
        warnings: plan.warnings,
    })
}

#[uniffi::export]
impl HolmEngine {
    /// Export an island entity's active records into a local Markdown/Obsidian folder.
    pub fn export_island_to_markdown_folder(
        &self,
        island_id: String,
        entity: String,
        folder_path: String,
        now_ms: i64,
    ) -> Result<FfiMarkdownSyncReport, HolmFfiError> {
        let (_, _, spec) = load_island_entity(self, &island_id, &entity)?;
        let stored_records = {
            let storage = self.lock_storage()?;
            storage.list_records(&island_id, &entity, None)?
        };
        let sync_records: Vec<SyncRecordData> = stored_records
            .into_iter()
            .map(|r| SyncRecordData {
                record_id: r.record_id,
                updated_at: r.updated_at,
                fields: r.payload,
            })
            .collect();

        let report = export_records_to_markdown_folder(
            Path::new(&folder_path),
            &island_id,
            &entity,
            &spec,
            &sync_records,
            now_ms,
        )
        .map_err(map_md_err)?;
        Ok(report.into())
    }

    /// Perform 3-way bidirectional sync between an island entity and a Markdown/Obsidian folder.
    pub fn sync_island_with_markdown_folder(
        &self,
        island_id: String,
        entity: String,
        folder_path: String,
        policy: FfiMarkdownConflictPolicy,
        now_ms: i64,
    ) -> Result<FfiMarkdownSyncReport, HolmFfiError> {
        let (schema_rev, ir, spec) = load_island_entity(self, &island_id, &entity)?;
        let stored_records = {
            let storage = self.lock_storage()?;
            storage.list_records(&island_id, &entity, None)?
        };
        let sync_records: Vec<SyncRecordData> = stored_records
            .into_iter()
            .map(|r| SyncRecordData {
                record_id: r.record_id,
                updated_at: r.updated_at,
                fields: r.payload,
            })
            .collect();

        let outcome = sync_markdown_folder(
            Path::new(&folder_path),
            &island_id,
            &entity,
            &spec,
            &sync_records,
            policy.into(),
            now_ms,
        )
        .map_err(map_md_err)?;

        if !outcome.upserts_to_holm.is_empty() {
            let binding = ir_entity_binding(&ir, &entity);
            let storage = self.lock_storage()?;
            let mut sys_counters = BTreeMap::new();
            for upsert in outcome.upserts_to_holm {
                let mut payload: BTreeMap<String, serde_json::Value> = upsert.fields;
                if let Some(rec_id) = upsert.existing_record_id {
                    if spec
                        .fields
                        .get("updated_at")
                        .is_some_and(|f| f.system && f.field_type == holm_ir::FieldType::Timestamp)
                        && !payload.contains_key("updated_at")
                    {
                        payload.insert("updated_at".to_string(), serde_json::json!(now_ms));
                    }
                    storage.update_record(
                        &island_id, &entity, &rec_id, schema_rev, payload, &binding, now_ms,
                    )?;
                } else {
                    holm_runtime::fill_system_fields_json_for_insert(
                        &storage,
                        &island_id,
                        &entity,
                        &spec,
                        &mut payload,
                        now_ms,
                        &mut sys_counters,
                    )?;
                    storage.insert_record(
                        &island_id, &entity, schema_rev, payload, &binding, now_ms,
                    )?;
                }
            }
        }

        Ok(outcome.report.into())
    }

    /// Deterministically infer schema and return a Gate 1–4 validated preview (0 DB writes).
    #[allow(clippy::too_many_arguments)]
    pub fn preview_data_to_island(
        &self,
        raw_bytes: Vec<u8>,
        format: FfiDropDataFormat,
        title_hint: Option<String>,
        theme_override: Option<String>,
        primitive_override: Option<String>,
        island_name_override: Option<String>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiDataToIslandPreview, HolmFfiError> {
        let plan = infer_island_from_bytes(
            &raw_bytes,
            format.into(),
            &InferOptions {
                title_hint,
                theme_override,
                primitive_override,
                island_name_override,
            },
            now_ms,
            tz_offset_secs,
        )
        .map_err(map_infer_err)?;
        let ir_json = validate_plan_ir(&plan, now_ms, tz_offset_secs)?;
        Ok(plan_to_summary_preview(plan, ir_json))
    }

    /// Detailed preview including first 20 human-labeled rows for Apple/Android sheets (0 DB writes).
    #[allow(clippy::too_many_arguments)]
    pub fn preview_data_to_island_with_rows(
        &self,
        raw_bytes: Vec<u8>,
        format: FfiDropDataFormat,
        title_hint: Option<String>,
        theme_override: Option<String>,
        primitive_override: Option<String>,
        island_name_override: Option<String>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiDataToIslandDetailedPreview, HolmFfiError> {
        let plan = infer_island_from_bytes(
            &raw_bytes,
            format.into(),
            &InferOptions {
                title_hint,
                theme_override,
                primitive_override,
                island_name_override,
            },
            now_ms,
            tz_offset_secs,
        )
        .map_err(map_infer_err)?;
        let ir_json = validate_plan_ir(&plan, now_ms, tz_offset_secs)?;
        Ok(plan_to_detailed_preview(plan, ir_json))
    }

    /// Detailed preview generated from a local Markdown / Obsidian folder (0 DB writes).
    #[allow(clippy::too_many_arguments)]
    pub fn preview_markdown_folder_to_island(
        &self,
        folder_path: String,
        theme_override: Option<String>,
        primitive_override: Option<String>,
        island_name_override: Option<String>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiDataToIslandDetailedPreview, HolmFfiError> {
        let plan = infer_island_from_markdown_folder(
            Path::new(&folder_path),
            &InferOptions {
                title_hint: None,
                theme_override,
                primitive_override,
                island_name_override,
            },
            now_ms,
            tz_offset_secs,
        )
        .map_err(map_infer_err)?;
        let ir_json = validate_plan_ir(&plan, now_ms, tz_offset_secs)?;
        Ok(plan_to_detailed_preview(plan, ir_json))
    }

    /// Validate Gate 1–4 and atomically create a new island + insert up to 500 records.
    #[allow(clippy::too_many_arguments)]
    pub fn create_island_from_data(
        &self,
        raw_bytes: Vec<u8>,
        format: FfiDropDataFormat,
        title_hint: Option<String>,
        theme_override: Option<String>,
        primitive_override: Option<String>,
        island_name_override: Option<String>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiDataToIslandCommitResult, HolmFfiError> {
        let plan = infer_island_from_bytes(
            &raw_bytes,
            format.into(),
            &InferOptions {
                title_hint,
                theme_override,
                primitive_override,
                island_name_override,
            },
            now_ms,
            tz_offset_secs,
        )
        .map_err(map_infer_err)?;
        commit_plan_to_storage(self, plan, now_ms, tz_offset_secs)
    }

    /// Validate Gate 1–4 and atomically create a new island from a Markdown / Obsidian folder.
    #[allow(clippy::too_many_arguments)]
    pub fn create_island_from_markdown_folder(
        &self,
        folder_path: String,
        theme_override: Option<String>,
        primitive_override: Option<String>,
        island_name_override: Option<String>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiDataToIslandCommitResult, HolmFfiError> {
        let plan = infer_island_from_markdown_folder(
            Path::new(&folder_path),
            &InferOptions {
                title_hint: None,
                theme_override,
                primitive_override,
                island_name_override,
            },
            now_ms,
            tz_offset_secs,
        )
        .map_err(map_infer_err)?;
        commit_plan_to_storage(self, plan, now_ms, tz_offset_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    const NOW_MS: i64 = 1_766_200_000_000;
    const TZ_UTC8: i32 = 8 * 3600;

    #[test]
    fn tc_v050_13_14_preview_zero_writes_then_atomic_commit_50_rows() {
        let engine = HolmEngine::open_in_memory().unwrap();
        let mut csv = String::from("日期,商户,分类,金额,可报销\n");
        for i in 0..50 {
            csv.push_str(&format!(
                "2026-12-{:02},商户{i},{},{:.2},{}\n",
                (i % 28) + 1,
                if i % 2 == 0 { "餐饮" } else { "交通" },
                15.0 + i as f64,
                if i % 2 == 0 { "是" } else { "否" }
            ));
        }

        // Preview MUST pass Gate 1–4 and leave islands table untouched.
        let preview = engine
            .preview_data_to_island_with_rows(
                csv.as_bytes().to_vec(),
                FfiDropDataFormat::Auto,
                Some("十二月收支".to_string()),
                None,
                None,
                None,
                NOW_MS,
                TZ_UTC8,
            )
            .unwrap();
        assert_eq!(preview.suggested_theme, "swiss_brutal");
        assert_eq!(preview.row_count, 50);
        assert_eq!(preview.preview_rows.len(), 20);
        assert!(engine.list_islands().unwrap().is_empty());

        // Commit atomically writes island + rev 1 + 50 records with projected index slots.
        let committed = engine
            .create_island_from_data(
                csv.as_bytes().to_vec(),
                FfiDropDataFormat::Auto,
                Some("十二月收支".to_string()),
                None,
                None,
                None,
                NOW_MS,
                TZ_UTC8,
            )
            .unwrap();
        assert_eq!(committed.inserted_count, 50);
        let islands = engine.list_islands().unwrap();
        assert_eq!(islands.len(), 1);
        assert_eq!(islands[0].record_count, 50);

        // Export to Markdown folder and sync back via FFI.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("holm_ffi_interop_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let exp = engine
            .export_island_to_markdown_folder(
                committed.island_id.clone(),
                "record".to_string(),
                dir.to_string_lossy().to_string(),
                NOW_MS,
            )
            .unwrap();
        assert_eq!(exp.exported_count, 50);

        let sync = engine
            .sync_island_with_markdown_folder(
                committed.island_id,
                "record".to_string(),
                dir.to_string_lossy().to_string(),
                FfiMarkdownConflictPolicy::Skip,
                NOW_MS + 1000,
            )
            .unwrap();
        assert_eq!(sync.exported_count, 0);
        assert_eq!(sync.imported_count, 0);
        assert!(sync.conflict_paths.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
