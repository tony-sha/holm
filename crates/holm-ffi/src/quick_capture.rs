//! Flat UniFFI 0.29 bindings for offline deterministic quick-capture parsing,
//! untrusted draft validation (used by both Rust parser and Apple Foundation Models),
//! and read-only offline preference memory candidate extraction.

use std::collections::{BTreeMap, HashMap};

use holm_ir::{EntitySpec, IslandIr};
use holm_runtime::json_to_holm;
use holm_runtime::quick_capture::{
    extract_offline_memory_candidates as rt_extract_offline_memory_candidates,
    parse_quick_capture as rt_parse_quick_capture,
    validate_quick_capture_draft as rt_validate_quick_capture_draft, LocalRecordSample,
    OfflineMemoryCandidate, OfflineMemoryCategory, QuickCaptureDraft, QuickCaptureSource,
    QuickCaptureTokenMatch, QuickCaptureValidationResult, MAX_MEMORY_MINING_RECORDS,
};
use holm_storage::RecordFilter;

use crate::types::{ffi_map_to_holm_btree, holm_btree_to_ffi_map, FfiHolmValue};
use crate::{HolmEngine, HolmFfiError};

/// Origin of a quick-capture draft across FFI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiQuickCaptureSource {
    Deterministic,
    OnDeviceAi,
}

impl From<QuickCaptureSource> for FfiQuickCaptureSource {
    fn from(v: QuickCaptureSource) -> Self {
        match v {
            QuickCaptureSource::Deterministic => Self::Deterministic,
            QuickCaptureSource::OnDeviceAi => Self::OnDeviceAi,
        }
    }
}

/// Explanation of one field extracted from quick-capture text.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiQuickCaptureTokenMatch {
    pub field: String,
    pub matched_text: String,
    pub unit_hint: Option<String>,
    pub confidence: f64,
}

impl From<QuickCaptureTokenMatch> for FfiQuickCaptureTokenMatch {
    fn from(v: QuickCaptureTokenMatch) -> Self {
        Self {
            field: v.field,
            matched_text: v.matched_text,
            unit_hint: v.unit_hint,
            confidence: v.confidence,
        }
    }
}

/// Structured draft returned by `HolmEngine::parse_quick_capture`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiQuickCaptureDraft {
    pub entity: String,
    pub raw_input: String,
    pub fields: HashMap<String, FfiHolmValue>,
    pub matched_tokens: Vec<FfiQuickCaptureTokenMatch>,
    pub confidence: f64,
    pub missing_required: Vec<String>,
    pub warnings: Vec<String>,
    pub source: FfiQuickCaptureSource,
    pub latency_us: u64,
}

impl From<QuickCaptureDraft> for FfiQuickCaptureDraft {
    fn from(v: QuickCaptureDraft) -> Self {
        Self {
            entity: v.entity,
            raw_input: v.raw_input,
            fields: holm_btree_to_ffi_map(v.fields),
            matched_tokens: v.matched_tokens.into_iter().map(Into::into).collect(),
            confidence: v.confidence,
            missing_required: v.missing_required,
            warnings: v.warnings,
            source: v.source.into(),
            latency_us: v.latency_us,
        }
    }
}

/// Validation result returned by `HolmEngine::validate_quick_capture_draft`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiQuickCaptureValidationResult {
    pub entity: String,
    pub valid: bool,
    pub sanitized_fields: HashMap<String, FfiHolmValue>,
    pub field_errors: HashMap<String, String>,
    pub missing_required: Vec<String>,
    pub defaulted_fields: Vec<String>,
}

impl From<QuickCaptureValidationResult> for FfiQuickCaptureValidationResult {
    fn from(v: QuickCaptureValidationResult) -> Self {
        Self {
            entity: v.entity,
            valid: v.valid,
            sanitized_fields: holm_btree_to_ffi_map(v.sanitized_fields),
            field_errors: v.field_errors.into_iter().collect(),
            missing_required: v.missing_required,
            defaulted_fields: v.defaulted_fields,
        }
    }
}

/// Memory category mirrored for offline candidate suggestions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiOfflineMemoryCategory {
    StyleLayout,
    UnitThreshold,
    FavoriteInstruction,
}

impl From<OfflineMemoryCategory> for FfiOfflineMemoryCategory {
    fn from(v: OfflineMemoryCategory) -> Self {
        match v {
            OfflineMemoryCategory::StyleLayout => Self::StyleLayout,
            OfflineMemoryCategory::UnitThreshold => Self::UnitThreshold,
            OfflineMemoryCategory::FavoriteInstruction => Self::FavoriteInstruction,
        }
    }
}

/// Read-only preference suggestion derived strictly on-device from recent records.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiOfflineMemoryCandidate {
    pub category: FfiOfflineMemoryCategory,
    pub key_slug: String,
    pub content_zh: String,
    pub content_en: String,
    pub reason_zh: String,
    pub reason_en: String,
    pub evidence_count: u32,
    pub confidence: f64,
}

impl From<OfflineMemoryCandidate> for FfiOfflineMemoryCandidate {
    fn from(v: OfflineMemoryCandidate) -> Self {
        Self {
            category: v.category.into(),
            key_slug: v.key_slug,
            content_zh: v.content_zh,
            content_en: v.content_en,
            reason_zh: v.reason_zh,
            reason_en: v.reason_en,
            evidence_count: v.evidence_count,
            confidence: v.confidence,
        }
    }
}

fn load_island_ir_and_entity(
    engine: &HolmEngine,
    island_id: &str,
    entity: &str,
) -> Result<(IslandIr, EntitySpec), HolmFfiError> {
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
    Ok((ir, spec))
}

#[uniffi::export]
impl HolmEngine {
    /// Parses Chinese/English natural-language quick capture text into a structured draft
    /// guided by the island's schema (zero network, zero API key).
    pub fn parse_quick_capture(
        &self,
        island_id: String,
        entity: String,
        input_text: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiQuickCaptureDraft, HolmFfiError> {
        let (_, spec) = load_island_ir_and_entity(self, &island_id, &entity)?;
        let draft = rt_parse_quick_capture(&entity, &spec, &input_text, now_ms, tz_offset_secs);
        Ok(draft.into())
    }

    /// Strongly validates any untrusted quick-capture draft (deterministic or Apple Foundation Models)
    /// against the island's schema before persistence.
    pub fn validate_quick_capture_draft(
        &self,
        island_id: String,
        entity: String,
        draft_fields: HashMap<String, FfiHolmValue>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiQuickCaptureValidationResult, HolmFfiError> {
        let (_, spec) = load_island_ir_and_entity(self, &island_id, &entity)?;
        let fields = ffi_map_to_holm_btree(draft_fields);
        let result =
            rt_validate_quick_capture_draft(&entity, &spec, &fields, now_ms, tz_offset_secs);
        Ok(result.into())
    }

    /// Mines human-readable offline preference memory candidates from recent local records.
    /// Read-only: never writes into `shaper_memories` without explicit user confirmation.
    pub fn extract_offline_memory_candidates(
        &self,
        island_id: String,
        limit: u32,
        tz_offset_secs: i32,
    ) -> Result<Vec<FfiOfflineMemoryCandidate>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;

        let mut samples = Vec::new();
        for (entity_name, entity_spec) in &ir.schema.entities {
            if samples.len() >= MAX_MEMORY_MINING_RECORDS {
                break;
            }
            let remaining = MAX_MEMORY_MINING_RECORDS - samples.len();
            let filter = RecordFilter {
                include_deleted: false,
                limit: Some(remaining),
                ..RecordFilter::default()
            };
            let rows = storage.list_records(&island_id, entity_name, Some(&filter))?;
            for row in rows {
                let mut fields = BTreeMap::new();
                for (k, v) in &row.payload {
                    let hint = entity_spec.fields.get(k).map(|f| f.field_type);
                    if let Ok(hv) = json_to_holm(v, entity_name, k, hint) {
                        fields.insert(k.clone(), hv);
                    }
                }
                samples.push(LocalRecordSample {
                    entity: entity_name.clone(),
                    fields,
                    created_at_ms: row.created_at,
                });
            }
        }

        // Most recent entries first so heuristics reflect current habits.
        samples.sort_by_key(|a| std::cmp::Reverse(a.created_at_ms));
        let capped_limit = usize::try_from(limit).unwrap_or(usize::MAX).min(12);
        let candidates = rt_extract_offline_memory_candidates(
            &island_id,
            &ir.meta.name,
            &ir.schema.entities,
            &samples,
            tz_offset_secs,
            capped_limit,
        );
        Ok(candidates.into_iter().map(Into::into).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_ir::{FieldSpec, FieldType, IslandMeta, SchemaSpec, ViewNode, ViewNodeKind};

    const NOW_MS: i64 = 1_797_739_200_000;
    const TZ_UTC8: i32 = 8 * 3600;

    fn test_island_json() -> String {
        let mut fields = BTreeMap::new();
        fields.insert(
            "drink".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                index_slot: None,
                deprecated_at: None,
            },
        );
        fields.insert(
            "mg".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: true,
                default: None,
                min: Some(1.0),
                max: Some(1000.0),
                enum_values: None,
                index_slot: None,
                deprecated_at: None,
            },
        );
        fields.insert(
            "taken_at".to_string(),
            FieldSpec {
                field_type: FieldType::Timestamp,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                index_slot: None,
                deprecated_at: None,
            },
        );
        let mut entities = BTreeMap::new();
        entities.insert(
            "entry".to_string(),
            EntitySpec {
                label: Some("咖啡因记录".to_string()),
                fields,
            },
        );
        let mut views = BTreeMap::new();
        views.insert(
            "home".to_string(),
            ViewNode {
                id: "home_page".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "咖啡因".to_string(),
                    subtitle: None,
                    desktop_layout: None,
                    toolbar: Vec::new(),
                    children: Vec::new(),
                },
            },
        );
        let ir = IslandIr {
            ir_version: holm_ir::IR_VERSION_V0_5.to_string(),
            meta: IslandMeta {
                island_id: "caffeine_qc_test".to_string(),
                name: "咖啡因测试岛".to_string(),
                description: None,
                icon: "cup.and.saucer.fill".to_string(),
                accent: "amber".to_string(),
                capabilities: vec!["local_storage".to_string()],
            },
            schema: SchemaSpec { entities },
            state: BTreeMap::new(),
            queries: BTreeMap::new(),
            views,
            actions: BTreeMap::new(),
            integrations: None,
            theme: None,
            reminders: Vec::new(),
        };
        serde_json::to_string(&ir).unwrap()
    }

    #[test]
    fn ffi_parse_validate_and_memory_candidates_roundtrip() {
        let engine = HolmEngine::open_in_memory().unwrap();
        let island_id = engine.install_seed_if_empty(test_island_json()).unwrap();

        let draft = engine
            .parse_quick_capture(
                island_id.clone(),
                "entry".to_string(),
                "Iced latte 120mg".to_string(),
                NOW_MS,
                TZ_UTC8,
            )
            .unwrap();
        assert_eq!(draft.source, FfiQuickCaptureSource::Deterministic);
        assert!(draft.missing_required.is_empty());

        let validation = engine
            .validate_quick_capture_draft(
                island_id.clone(),
                "entry".to_string(),
                draft.fields.clone(),
                NOW_MS,
                TZ_UTC8,
            )
            .unwrap();
        assert!(validation.valid, "errors: {:?}", validation.field_errors);

        let mut bad_fields = draft.fields;
        bad_fields.insert("mg".to_string(), FfiHolmValue::Int { value: 5000 });
        let bad_validation = engine
            .validate_quick_capture_draft(
                island_id.clone(),
                "entry".to_string(),
                bad_fields,
                NOW_MS,
                TZ_UTC8,
            )
            .unwrap();
        assert!(!bad_validation.valid);
        assert!(bad_validation.field_errors.contains_key("mg"));

        let empty_candidates = engine
            .extract_offline_memory_candidates(island_id, 5, TZ_UTC8)
            .unwrap();
        assert!(empty_candidates.is_empty());
    }
}
