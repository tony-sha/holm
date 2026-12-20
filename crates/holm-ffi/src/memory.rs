//! UniFFI bindings for Shaper Memory CRUD, privacy validation, and island suggestion context.

use holm_ir::{FieldType, IslandIr, ViewNode, ViewNodeKind};
use holm_storage::{MemoryCategory, ShaperMemory};

use crate::{HolmEngine, HolmFfiError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMemoryCategory {
    StyleLayout,
    UnitThreshold,
    FavoriteInstruction,
}

impl From<FfiMemoryCategory> for MemoryCategory {
    fn from(v: FfiMemoryCategory) -> Self {
        match v {
            FfiMemoryCategory::StyleLayout => Self::StyleLayout,
            FfiMemoryCategory::UnitThreshold => Self::UnitThreshold,
            FfiMemoryCategory::FavoriteInstruction => Self::FavoriteInstruction,
        }
    }
}

impl From<MemoryCategory> for FfiMemoryCategory {
    fn from(v: MemoryCategory) -> Self {
        match v {
            MemoryCategory::StyleLayout => Self::StyleLayout,
            MemoryCategory::UnitThreshold => Self::UnitThreshold,
            MemoryCategory::FavoriteInstruction => Self::FavoriteInstruction,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiShaperMemory {
    pub memory_id: String,
    pub category: FfiMemoryCategory,
    pub key_slug: String,
    pub content: String,
    pub enabled: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl From<ShaperMemory> for FfiShaperMemory {
    fn from(v: ShaperMemory) -> Self {
        Self {
            memory_id: v.memory_id,
            category: v.category.into(),
            key_slug: v.key_slug,
            content: v.content,
            enabled: v.enabled,
            created_at_ms: v.created_at,
            updated_at_ms: v.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSuggestionContext {
    pub island_id: String,
    pub entity_count: u32,
    /// Coarse privacy-safe bucket: `"empty" | "low" | "medium" | "high"`.
    pub record_bucket: String,
    pub has_timestamp_field: bool,
    pub has_number_field: bool,
    pub has_enum_field: bool,
    pub has_chart: bool,
    pub has_search_bar: bool,
    pub has_segmented_control: bool,
    pub has_progress_bar: bool,
}

fn scan_view_features(node: &ViewNode, flags: &mut (bool, bool, bool, bool)) {
    match &node.kind {
        ViewNodeKind::Chart { .. } => flags.0 = true,
        ViewNodeKind::SearchBar { .. } => flags.1 = true,
        ViewNodeKind::SegmentedControl { .. } => flags.2 = true,
        ViewNodeKind::ProgressBar { .. } => flags.3 = true,
        _ => {}
    }
    match &node.kind {
        ViewNodeKind::Page {
            toolbar, children, ..
        } => {
            for c in toolbar.iter().chain(children.iter()) {
                scan_view_features(c, flags);
            }
        }
        ViewNodeKind::Section { children, .. }
        | ViewNodeKind::VStack { children, .. }
        | ViewNodeKind::HStack { children, .. }
        | ViewNodeKind::MetricGrid { children, .. }
        | ViewNodeKind::Form { children, .. } => {
            for c in children {
                scan_view_features(c, flags);
            }
        }
        ViewNodeKind::List { item_template, .. } => {
            scan_view_features(item_template, flags);
        }
        _ => {}
    }
}

#[uniffi::export]
impl HolmEngine {
    /// Lists persisted Shaper Memories (excluding soft-deleted rows).
    pub fn list_shaper_memories(
        &self,
        include_disabled: bool,
    ) -> Result<Vec<FfiShaperMemory>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let rows = storage.list_shaper_memories(include_disabled)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Creates or updates a Shaper Memory with privacy leak checks enforced in Rust.
    pub fn upsert_shaper_memory(
        &self,
        memory_id: Option<String>,
        category: FfiMemoryCategory,
        key_slug: String,
        content: String,
        enabled: bool,
        now_ms: i64,
    ) -> Result<FfiShaperMemory, HolmFfiError> {
        let storage = self.lock_storage()?;
        let row = storage.upsert_shaper_memory(
            memory_id.as_deref(),
            category.into(),
            &key_slug,
            &content,
            enabled,
            now_ms,
        )?;
        Ok(row.into())
    }

    /// Soft-deletes a Shaper Memory (syncable tombstone with HLC LWW).
    pub fn delete_shaper_memory(&self, memory_id: String, now_ms: i64) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        storage.delete_shaper_memory(&memory_id, now_ms)?;
        Ok(())
    }

    /// Computes a zero-PII structural summary of an island for local prompt recommendations.
    pub fn get_island_suggestion_context(
        &self,
        island_id: String,
    ) -> Result<FfiSuggestionContext, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;
        let record_counts = storage.count_active_records_by_island()?;
        let count = record_counts.get(&island_id).copied().unwrap_or(0);
        let record_bucket = match count {
            0 => "empty",
            1..=5 => "low",
            6..=30 => "medium",
            _ => "high",
        }
        .to_string();

        let mut has_timestamp_field = false;
        let mut has_number_field = false;
        let mut has_enum_field = false;
        for entity in ir.schema.entities.values() {
            for field in entity.fields.values() {
                match field.field_type {
                    FieldType::Timestamp => has_timestamp_field = true,
                    FieldType::Number => has_number_field = true,
                    FieldType::Enum => has_enum_field = true,
                    _ => {}
                }
            }
        }

        let mut view_flags = (false, false, false, false);
        for view in ir.views.values() {
            scan_view_features(view, &mut view_flags);
        }

        Ok(FfiSuggestionContext {
            island_id,
            entity_count: u32::try_from(ir.schema.entities.len()).unwrap_or(u32::MAX),
            record_bucket,
            has_timestamp_field,
            has_number_field,
            has_enum_field,
            has_chart: view_flags.0,
            has_search_bar: view_flags.1,
            has_segmented_control: view_flags.2,
            has_progress_bar: view_flags.3,
        })
    }
}
