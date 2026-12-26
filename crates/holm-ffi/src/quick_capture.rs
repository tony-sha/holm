//! Flat UniFFI 0.29 bindings for offline deterministic quick-capture parsing,
//! untrusted draft validation (used by both Rust parser and Apple Foundation Models),
//! and read-only offline preference memory candidate extraction.

use std::collections::{BTreeMap, HashMap};

use holm_ir::{EntitySpec, FormMode, IslandIr, ViewNode, ViewNodeKind};
use holm_runtime::json_to_holm;
use holm_runtime::quick_capture::{
    auto_memory_key_slug as rt_auto_memory_key_slug, build_default_field_labels_bilingual,
    extract_memory_candidates_from_prompt as rt_extract_memory_candidates_from_prompt,
    extract_offline_memory_candidates_with_labels as rt_extract_offline_memory_candidates_with_labels,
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
    pub field_labels: HashMap<String, String>,
    pub field_labels_en: HashMap<String, String>,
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
            field_labels: v.field_labels.into_iter().collect(),
            field_labels_en: v.field_labels_en.into_iter().collect(),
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

impl From<FfiOfflineMemoryCategory> for OfflineMemoryCategory {
    fn from(v: FfiOfflineMemoryCategory) -> Self {
        match v {
            FfiOfflineMemoryCategory::StyleLayout => Self::StyleLayout,
            FfiOfflineMemoryCategory::UnitThreshold => Self::UnitThreshold,
            FfiOfflineMemoryCategory::FavoriteInstruction => Self::FavoriteInstruction,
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

fn collect_form_labels_in_node(
    node: &ViewNode,
    target_entity: &str,
    prefer_create: bool,
    out: &mut BTreeMap<String, String>,
) {
    match &node.kind {
        ViewNodeKind::Form {
            entity,
            mode,
            children,
            ..
        } => {
            if entity == target_entity && (!prefer_create || *mode == FormMode::Create) {
                collect_field_input_labels(children, out);
            }
        }
        ViewNodeKind::Page {
            children, toolbar, ..
        } => {
            for c in children.iter().chain(toolbar.iter()) {
                collect_form_labels_in_node(c, target_entity, prefer_create, out);
            }
        }
        ViewNodeKind::Section { children, .. }
        | ViewNodeKind::VStack { children, .. }
        | ViewNodeKind::HStack { children, .. }
        | ViewNodeKind::MetricGrid { children, .. } => {
            for c in children {
                collect_form_labels_in_node(c, target_entity, prefer_create, out);
            }
        }
        _ => {}
    }
}

fn collect_field_input_labels(nodes: &[ViewNode], out: &mut BTreeMap<String, String>) {
    for node in nodes {
        match &node.kind {
            ViewNodeKind::FieldInput { field, label, .. } => {
                let trimmed = label.trim();
                if !trimmed.is_empty() && !out.contains_key(field) {
                    out.insert(field.clone(), trimmed.to_string());
                }
            }
            ViewNodeKind::Section { children, .. }
            | ViewNodeKind::VStack { children, .. }
            | ViewNodeKind::HStack { children, .. } => {
                collect_field_input_labels(children, out);
            }
            _ => {}
        }
    }
}

fn collect_form_field_labels(ir: &IslandIr, entity: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for root in ir.views.values() {
        collect_form_labels_in_node(root, entity, true, &mut out);
    }
    for root in ir.views.values() {
        collect_form_labels_in_node(root, entity, false, &mut out);
    }
    out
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
        let (ir, spec) = load_island_ir_and_entity(self, &island_id, &entity)?;
        let mut draft = rt_parse_quick_capture(&entity, &spec, &input_text, now_ms, tz_offset_secs);
        let form_labels = collect_form_field_labels(&ir, &entity);
        let (zh_labels, en_labels) = build_default_field_labels_bilingual(&spec, &form_labels);
        draft.field_labels = zh_labels;
        draft.field_labels_en = en_labels;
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
        let mut form_labels = BTreeMap::new();
        for entity_name in ir.schema.entities.keys() {
            for (k, v) in collect_form_field_labels(&ir, entity_name) {
                form_labels.entry(k).or_insert(v);
            }
        }
        let candidates = rt_extract_offline_memory_candidates_with_labels(
            &island_id,
            &ir.meta.name,
            &ir.schema.entities,
            &form_labels,
            &samples,
            tz_offset_secs,
            capped_limit,
        );
        Ok(candidates.into_iter().map(Into::into).collect())
    }

    /// Scans all local islands (recent records + repeated theme/density choices) for offline
    /// preference memory candidates, deduplicating and filtering already-saved memories.
    pub fn extract_all_offline_memory_candidates(
        &self,
        limit: u32,
        tz_offset_secs: i32,
    ) -> Result<Vec<FfiOfflineMemoryCandidate>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let existing_slugs: std::collections::BTreeSet<String> = storage
            .list_shaper_memories(true)?
            .into_iter()
            .map(|m| m.key_slug)
            .collect();
        let islands = storage.list_islands()?;
        let capped_limit = usize::try_from(limit).unwrap_or(usize::MAX).min(12);
        let mut results: Vec<OfflineMemoryCandidate> = Vec::new();
        let mut theme_counts: BTreeMap<String, u32> = BTreeMap::new();
        let mut compact_count: u32 = 0;

        for summary in &islands {
            let Ok(head) = storage.get_head_revision(&summary.island_id) else {
                continue;
            };
            let Ok(ir) = serde_json::from_str::<IslandIr>(&head.ir_json) else {
                continue;
            };
            if let Some(theme) = &ir.theme {
                let style_key = theme.style.as_str().to_string();
                *theme_counts.entry(style_key).or_insert(0) += 1;
                if theme.density == holm_ir::ThemeDensity::Compact {
                    compact_count += 1;
                }
            }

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
                if let Ok(rows) =
                    storage.list_records(&summary.island_id, entity_name, Some(&filter))
                {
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
            }
            samples.sort_by_key(|a| std::cmp::Reverse(a.created_at_ms));
            let mut form_labels = BTreeMap::new();
            for entity_name in ir.schema.entities.keys() {
                for (k, v) in collect_form_field_labels(&ir, entity_name) {
                    form_labels.entry(k).or_insert(v);
                }
            }
            for cand in rt_extract_offline_memory_candidates_with_labels(
                &summary.island_id,
                &ir.meta.name,
                &ir.schema.entities,
                &form_labels,
                &samples,
                tz_offset_secs,
                4,
            ) {
                if !existing_slugs.contains(&cand.key_slug)
                    && !results.iter().any(|r| r.key_slug == cand.key_slug)
                {
                    results.push(cand);
                }
            }
        }

        // Cross-island repeated visual theme choice (>= 2 islands), using canonical snake_case slugs.
        if let Some((top_style, count)) = theme_counts.into_iter().max_by_key(|(_, c)| *c) {
            if count >= 2 {
                let slug = format!("pref_theme_{top_style}");
                let (zh_name, en_name) = match top_style.as_str() {
                    "native" => ("默认现代", "Native"),
                    "editorial_paper" => ("纸本杂志", "Editorial Paper"),
                    "swiss_brutal" => ("瑞士粗野", "Swiss Brutal"),
                    "cyber_telemetry" => ("赛博遥测", "Cyber Telemetry"),
                    "bento_glass" => ("便当玻璃", "Bento Glass"),
                    "eink_mono" => ("墨水屏", "E-Ink Mono"),
                    "washi_journal" => ("和纸手账", "Washi Journal"),
                    "retro_arcade" => ("复古掌机", "Retro Arcade"),
                    "film_studio" => ("胶片暗房", "Film Studio"),
                    "botanical_zen" => ("森系茶室", "Botanical Zen"),
                    "blueprint_arch" => ("建筑蓝图", "Blueprint Arch"),
                    "warm_clay" => ("暖陶手作", "Warm Clay"),
                    _ => ("默认现代", "Native"),
                };
                if !existing_slugs.contains(&slug) && !results.iter().any(|r| r.key_slug == slug) {
                    results.push(OfflineMemoryCandidate {
                        category: OfflineMemoryCategory::StyleLayout,
                        key_slug: slug,
                        content_zh: format!("常用「{zh_name}」视觉风格（已在 {count} 座小岛使用）"),
                        content_en: format!(
                            "Often uses \"{en_name}\" visual theme ({count} islands)"
                        ),
                        reason_zh: "来自外观偏好".to_string(),
                        reason_en: "From appearance choices".to_string(),
                        evidence_count: count,
                        confidence: 0.85,
                    });
                }
            }
        }
        if compact_count >= 2 {
            let slug = "pref_layout_compact_2col".to_string();
            if !existing_slugs.contains(&slug) && !results.iter().any(|r| r.key_slug == slug) {
                results.push(OfflineMemoryCandidate {
                    category: OfflineMemoryCategory::StyleLayout,
                    key_slug: slug,
                    content_zh: "新建小岛默认采用紧凑布局".to_string(),
                    content_en: "Prefer compact density for new islands".to_string(),
                    reason_zh: "来自外观偏好".to_string(),
                    reason_en: "From appearance choices".to_string(),
                    evidence_count: compact_count,
                    confidence: 0.82,
                });
            }
        }

        results.sort_by(|a, b| {
            b.confidence
                .partial_cmp(&a.confidence)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        results.truncate(capped_limit);
        Ok(results.into_iter().map(Into::into).collect())
    }

    /// Zero-network extraction of long-term preference candidates from a Shaper prompt.
    pub fn extract_memory_candidates_from_prompt(
        &self,
        prompt: String,
    ) -> Vec<FfiOfflineMemoryCandidate> {
        rt_extract_memory_candidates_from_prompt(&prompt)
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// Deterministic stable ASCII `key_slug` generated from category + natural-language content.
    pub fn auto_memory_key_slug(
        &self,
        category: FfiOfflineMemoryCategory,
        content: String,
    ) -> String {
        rt_auto_memory_key_slug(category.into(), &content)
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
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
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
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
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
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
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
                    archetype: None,
                    layout_explicit: false,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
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
                cover_attachment_id: None,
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

        let prompt_candidates =
            engine.extract_memory_candidates_from_prompt("偏好建筑蓝图，紧凑双列".to_string());
        assert!(prompt_candidates
            .iter()
            .any(|c| c.key_slug == "pref_theme_blueprint_arch"));
        let auto_slug = engine.auto_memory_key_slug(
            FfiOfflineMemoryCategory::StyleLayout,
            "偏好建筑蓝图".to_string(),
        );
        assert!(auto_slug.starts_with("style_"));

        let all_candidates = engine
            .extract_all_offline_memory_candidates(5, TZ_UTC8)
            .unwrap();
        // Verify dedup/filtering once a matching slug is saved.
        if let Some(first) = all_candidates.first() {
            engine
                .upsert_shaper_memory(
                    None,
                    crate::memory::FfiMemoryCategory::StyleLayout,
                    first.key_slug.clone(),
                    first.content_zh.clone(),
                    true,
                    NOW_MS,
                )
                .unwrap();
            let after = engine
                .extract_all_offline_memory_candidates(5, TZ_UTC8)
                .unwrap();
            assert!(!after.iter().any(|c| c.key_slug == first.key_slug));
        }
    }
}
