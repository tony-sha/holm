//! Pure Rust zero-network deterministic quick-capture engine and offline memory candidate extractor.
//!
//! Responsibilities:
//! 1. `parse_quick_capture`: extracts structured field drafts from Chinese/English natural language
//!    guided by the island's [`EntitySpec`] (field types, units, enum dictionary, defaults, time words).
//! 2. `validate_quick_capture_draft`: strictly validates ANY untrusted draft (deterministic or
//!    on-device AI such as Apple Foundation Models) through [`coerce_and_validate_field`].
//! 3. `extract_offline_memory_candidates`: derives human-readable preference memory suggestions
//!    from recent local record patterns without silently persisting anything.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, TimeZone, Timelike};
use holm_ir::{EntitySpec, FieldSpec, FieldType, HolmValue};
use serde::{Deserialize, Serialize};

use crate::error::RuntimeError;
use crate::value::coerce_and_validate_field;

/// Maximum input length accepted by [`parse_quick_capture`] (1,024 Unicode chars).
pub const MAX_QUICK_CAPTURE_CHARS: usize = 1024;

/// Maximum memory content length mirroring `holm-storage`'s `shaper_memories` limit.
pub const MAX_MEMORY_CANDIDATE_CONTENT_CHARS: usize = 240;

/// Maximum memory key slug length mirroring `holm-storage`'s `shaper_memories` limit.
pub const MAX_MEMORY_CANDIDATE_SLUG_CHARS: usize = 64;

/// Maximum number of records scanned when mining offline memory candidates.
pub const MAX_MEMORY_MINING_RECORDS: usize = 200;

/// Minimum repeated occurrences before proposing an offline memory candidate.
pub const MIN_CANDIDATE_EVIDENCE: u32 = 2;

/// Origin of a quick-capture draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickCaptureSource {
    Deterministic,
    OnDeviceAi,
}

/// Explanation of a single field extracted from user text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuickCaptureTokenMatch {
    pub field: String,
    pub matched_text: String,
    pub unit_hint: Option<String>,
    /// Confidence for this individual extraction in `[0.0, 1.0]`.
    pub confidence: f64,
}

/// Structured draft returned by [`parse_quick_capture`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuickCaptureDraft {
    pub entity: String,
    pub raw_input: String,
    pub fields: BTreeMap<String, HolmValue>,
    /// Human-readable Chinese display labels keyed by field name.
    #[serde(default)]
    pub field_labels: BTreeMap<String, String>,
    /// Human-readable English display labels keyed by field name.
    #[serde(default)]
    pub field_labels_en: BTreeMap<String, String>,
    pub matched_tokens: Vec<QuickCaptureTokenMatch>,
    /// Overall extraction confidence in `[0.0, 1.0]`.
    pub confidence: f64,
    pub missing_required: Vec<String>,
    pub warnings: Vec<String>,
    pub source: QuickCaptureSource,
    pub latency_us: u64,
}

/// Strict validation outcome returned by [`validate_quick_capture_draft`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuickCaptureValidationResult {
    pub entity: String,
    pub valid: bool,
    pub sanitized_fields: BTreeMap<String, HolmValue>,
    pub field_errors: BTreeMap<String, String>,
    pub missing_required: Vec<String>,
    pub defaulted_fields: Vec<String>,
}

/// Memory category mirroring `holm_storage::MemoryCategory` without creating a coupling cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineMemoryCategory {
    StyleLayout,
    UnitThreshold,
    FavoriteInstruction,
}

impl OfflineMemoryCategory {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StyleLayout => "style_layout",
            Self::UnitThreshold => "unit_threshold",
            Self::FavoriteInstruction => "favorite_instruction",
        }
    }
}

/// A read-only preference suggestion mined strictly on-device from recent records.
///
/// Candidates are NEVER written to storage automatically; the user must explicitly confirm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfflineMemoryCandidate {
    pub category: OfflineMemoryCategory,
    pub key_slug: String,
    /// Single-line Simplified Chinese content suitable for `shaper_memories.content`.
    pub content_zh: String,
    /// Single-line English content suitable for `shaper_memories.content`.
    pub content_en: String,
    /// Human-readable Chinese reason explaining what local pattern triggered this suggestion.
    pub reason_zh: String,
    /// Human-readable English reason explaining what local pattern triggered this suggestion.
    pub reason_en: String,
    pub evidence_count: u32,
    /// Suggestion confidence in `[0.0, 1.0]`.
    pub confidence: f64,
}

/// Minimal read-only snapshot of a local record fed into [`extract_offline_memory_candidates`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalRecordSample {
    pub entity: String,
    pub fields: BTreeMap<String, HolmValue>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone)]
struct ExtractedNumber {
    value: f64,
    unit: Option<UnitKind>,
    raw: String,
    start: usize,
    end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnitKind {
    Currency,
    Milligram,
    Milliliter,
    Liter,
    Gram,
    Kilogram,
    Kilometer,
    Meter,
    Minute,
    Hour,
    Page,
    Rating,
    Calorie,
    Count,
}

impl UnitKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Currency => "currency",
            Self::Milligram => "mg",
            Self::Milliliter => "ml",
            Self::Liter => "L",
            Self::Gram => "g",
            Self::Kilogram => "kg",
            Self::Kilometer => "km",
            Self::Meter => "m",
            Self::Minute => "min",
            Self::Hour => "h",
            Self::Page => "pages",
            Self::Rating => "score",
            Self::Calorie => "kcal",
            Self::Count => "count",
        }
    }
}

/// Deterministically parses a single line of Chinese or English text into a structured draft
/// guided by `entity_spec`. Zero network calls, typically completes in `< 0.5 ms`.
#[must_use]
pub fn parse_quick_capture(
    entity_name: &str,
    entity_spec: &EntitySpec,
    raw_input: &str,
    now_ms: i64,
    tz_offset_secs: i32,
) -> QuickCaptureDraft {
    let started = Instant::now();
    let trimmed = raw_input.trim();
    let clipped: String = trimmed.chars().take(MAX_QUICK_CAPTURE_CHARS).collect();
    let mut warnings = Vec::new();
    if trimmed.chars().count() > MAX_QUICK_CAPTURE_CHARS {
        warnings.push("输入过长，已自动截取前 1024 个字符进行识别".to_string());
    }

    let mut fields = BTreeMap::new();
    let mut matched_tokens = Vec::new();
    let mut used_ranges: Vec<(usize, usize)> = Vec::new();

    if clipped.is_empty() {
        let missing_required = collect_missing_required(entity_spec, &fields);
        let (field_labels, field_labels_en) =
            build_default_field_labels_bilingual(entity_spec, &BTreeMap::new());
        return QuickCaptureDraft {
            entity: entity_name.to_string(),
            raw_input: clipped,
            fields,
            field_labels,
            field_labels_en,
            matched_tokens,
            confidence: 0.0,
            missing_required,
            warnings: vec!["请输入要记录的内容".to_string()],
            source: QuickCaptureSource::Deterministic,
            latency_us: started.elapsed().as_micros() as u64,
        };
    }

    let active_fields: Vec<(&String, &FieldSpec)> = entity_spec
        .fields
        .iter()
        .filter(|(_, spec)| spec.deprecated_at.is_none() && !spec.system)
        .collect();

    // 1. Timestamp fields: recognize explicit dates, times, and relative Chinese/English words.
    let ts_fields: Vec<(&String, &FieldSpec)> = active_fields
        .iter()
        .copied()
        .filter(|(_, s)| s.field_type == FieldType::Timestamp)
        .collect();
    if let Some((field_name, _)) = pick_primary_timestamp_field(&ts_fields) {
        if let Some((ts_ms, raw_match, range, conf)) =
            extract_timestamp(&clipped, now_ms, tz_offset_secs)
        {
            fields.insert(field_name.clone(), HolmValue::TimestampMs(ts_ms));
            matched_tokens.push(QuickCaptureTokenMatch {
                field: field_name.clone(),
                matched_text: raw_match,
                unit_hint: Some("time".to_string()),
                confidence: conf,
            });
            used_ranges.push(range);
        } else {
            fields.insert(field_name.clone(), HolmValue::TimestampMs(now_ms));
            matched_tokens.push(QuickCaptureTokenMatch {
                field: field_name.clone(),
                matched_text: "现在".to_string(),
                unit_hint: Some("default_now".to_string()),
                confidence: 0.65,
            });
        }
    }

    // 2. Numeric fields: extract unit-tagged numbers first, then assign bare numbers to remaining fields.
    let number_fields: Vec<(&String, &FieldSpec)> = active_fields
        .iter()
        .copied()
        .filter(|(_, s)| s.field_type == FieldType::Number)
        .collect();
    let numbers = extract_numbers(&clipped, &used_ranges, &number_fields);
    assign_numbers_to_fields(
        &number_fields,
        &numbers,
        &mut fields,
        &mut matched_tokens,
        &mut used_ranges,
        &mut warnings,
    );

    // 3. Boolean fields: explicit completion/status phrases.
    let bool_fields: Vec<(&String, &FieldSpec)> = active_fields
        .iter()
        .copied()
        .filter(|(_, s)| s.field_type == FieldType::Bool)
        .collect();
    if let Some((bool_val, matched, range)) = extract_bool_hint(&clipped, &used_ranges) {
        if let Some((field_name, _)) = bool_fields.first() {
            fields.insert((*field_name).clone(), HolmValue::Bool(bool_val));
            matched_tokens.push(QuickCaptureTokenMatch {
                field: (*field_name).clone(),
                matched_text: matched,
                unit_hint: Some("bool".to_string()),
                confidence: 0.85,
            });
            used_ranges.push(range);
        }
    }

    // 4. Enum fields: match allowed enum values or bilingual semantic synonyms.
    let enum_fields: Vec<(&String, &FieldSpec)> = active_fields
        .iter()
        .copied()
        .filter(|(_, s)| s.field_type == FieldType::Enum)
        .collect();
    assign_enums_to_fields(
        &clipped,
        &enum_fields,
        &mut fields,
        &mut matched_tokens,
        &mut used_ranges,
    );

    // 4.5. Explicit trailing note extraction (e.g. "备注：加冰" / "note: iced").
    let text_fields: Vec<(&String, &FieldSpec)> = active_fields
        .iter()
        .copied()
        .filter(|(_, s)| s.field_type == FieldType::Text)
        .collect();
    if let Some((note_field, _)) = text_fields.iter().find(|(n, _)| {
        let l = n.to_lowercase();
        matches!(l.as_str(), "note" | "notes" | "memo" | "remark" | "comment")
    }) {
        if let Some((note_val, range)) = extract_explicit_note(&clipped, &used_ranges) {
            if !note_val.is_empty() {
                fields.insert((*note_field).clone(), HolmValue::Text(note_val.clone()));
                matched_tokens.push(QuickCaptureTokenMatch {
                    field: (*note_field).clone(),
                    matched_text: note_val,
                    unit_hint: Some("note".to_string()),
                    confidence: 0.90,
                });
                used_ranges.push(range);
            }
        }
    }

    // 5. Text fields: build clean title/name from unmatched residual text.
    let residual = build_residual_text(&clipped, &used_ranges);
    if !residual.is_empty() {
        if let Some((primary_text, _)) = pick_primary_text_field(&text_fields) {
            let cleaned_title = cleanup_title_text(&residual);
            if !cleaned_title.is_empty() {
                fields.insert(primary_text.clone(), HolmValue::Text(cleaned_title.clone()));
                matched_tokens.push(QuickCaptureTokenMatch {
                    field: primary_text.clone(),
                    matched_text: cleaned_title,
                    unit_hint: None,
                    confidence: 0.82,
                });
            }
        }
    }

    // 6. Smart domain inference for missing caffeine `mg` when a recognizable drink is present.
    infer_caffeine_mg_if_missing(
        &clipped,
        &number_fields,
        &mut fields,
        &mut matched_tokens,
        &mut warnings,
    );

    // 7. Fill explicit schema defaults for still-unset fields (never overrides extracted values).
    for (field_name, spec) in &active_fields {
        if !fields.contains_key(*field_name) {
            if let Some(default_val) = &spec.default {
                fields.insert((*field_name).clone(), default_val.clone());
            }
        }
    }

    // 8. Never emit empty-string or null optional preview fields (eliminates bare `note:` pills).
    fields.retain(|_, val| match val {
        HolmValue::Null => false,
        HolmValue::Text(s) => !s.trim().is_empty(),
        _ => true,
    });
    matched_tokens.retain(|tok| fields.contains_key(&tok.field));

    let missing_required = collect_missing_required(entity_spec, &fields);
    let mut confidence = compute_draft_confidence(
        &active_fields,
        &matched_tokens,
        &missing_required,
        !warnings.is_empty(),
    );

    // 9. Detect cross-domain semantic mismatch (e.g. "火锅 100" typed into a workout/habit island).
    if let Some(mismatch_warning) =
        detect_domain_mismatch(&clipped, &active_fields, &matched_tokens)
    {
        warnings.push(mismatch_warning);
        confidence = confidence.min(0.38);
    }

    let (field_labels, field_labels_en) =
        build_default_field_labels_bilingual(entity_spec, &BTreeMap::new());

    QuickCaptureDraft {
        entity: entity_name.to_string(),
        raw_input: clipped,
        fields,
        field_labels,
        field_labels_en,
        matched_tokens,
        confidence,
        missing_required,
        warnings,
        source: QuickCaptureSource::Deterministic,
        latency_us: started.elapsed().as_micros() as u64,
    }
}

/// Strictly validates any untrusted quick-capture draft (deterministic or Apple Foundation Models)
/// against `entity_spec` via [`coerce_and_validate_field`].
#[must_use]
pub fn validate_quick_capture_draft(
    entity_name: &str,
    entity_spec: &EntitySpec,
    draft_fields: &BTreeMap<String, HolmValue>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> QuickCaptureValidationResult {
    let _ = tz_offset_secs; // Reserved for locale-aware coercion extensions.
    let mut sanitized_fields = BTreeMap::new();
    let mut field_errors = BTreeMap::new();
    let mut missing_required = Vec::new();
    let mut defaulted_fields = Vec::new();

    // Reject unknown field names explicitly so AI hallucinations cannot leak arbitrary keys.
    for key in draft_fields.keys() {
        match entity_spec.fields.get(key) {
            Some(spec) if spec.deprecated_at.is_none() => {}
            _ => {
                field_errors.insert(key.clone(), format!("字段「{key}」不在当前小岛结构中"));
            }
        }
    }

    for (field_name, spec) in &entity_spec.fields {
        if spec.deprecated_at.is_some() || spec.system {
            continue;
        }
        let raw_val = draft_fields
            .get(field_name)
            .cloned()
            .unwrap_or(HolmValue::Null);

        let is_empty_text = matches!(&raw_val, HolmValue::Text(s) if s.trim().is_empty());
        let effective_raw = if is_empty_text {
            HolmValue::Null
        } else {
            raw_val
        };

        if effective_raw.is_null() {
            if let Some(default_val) = &spec.default {
                // Never silently substitute a guessed/default number for a required numeric field.
                if !(spec.required && spec.field_type == FieldType::Number) {
                    sanitized_fields.insert(field_name.clone(), default_val.clone());
                    defaulted_fields.push(field_name.clone());
                    continue;
                }
            }
            if spec.field_type == FieldType::Timestamp && spec.required {
                sanitized_fields.insert(field_name.clone(), HolmValue::TimestampMs(now_ms));
                defaulted_fields.push(field_name.clone());
                continue;
            }
            if spec.required {
                missing_required.push(field_name.clone());
                let msg = if spec.field_type == FieldType::Number {
                    if field_name.eq_ignore_ascii_case("amount") {
                        "请输入有效数字金额，例如 28.5".to_string()
                    } else {
                        "请输入有效数字".to_string()
                    }
                } else {
                    "缺少必填项".to_string()
                };
                field_errors.insert(field_name.clone(), msg);
            }
            continue;
        }

        // Normalize string-wrapped booleans or trimmed text before strict core coercion.
        let prepped = match (spec.field_type, effective_raw) {
            (FieldType::Text, HolmValue::Text(s)) => HolmValue::Text(s.trim().to_string()),
            (FieldType::Enum, HolmValue::Text(s)) => {
                let t = s.trim();
                let canonical = spec
                    .enum_values
                    .as_ref()
                    .and_then(|allowed| {
                        allowed
                            .iter()
                            .find(|item| item.eq_ignore_ascii_case(t))
                            .cloned()
                            .or_else(|| {
                                spec.enum_labels.as_ref().and_then(|labels| {
                                    labels.iter().find_map(|(k, lbl)| {
                                        if (lbl.trim() == t || lbl.trim().eq_ignore_ascii_case(t))
                                            && allowed.iter().any(|a| a == k)
                                        {
                                            Some(k.clone())
                                        } else {
                                            None
                                        }
                                    })
                                })
                            })
                    })
                    .unwrap_or_else(|| t.to_string());
                HolmValue::Text(canonical)
            }
            (FieldType::Bool, HolmValue::Text(s)) => match s.trim().to_lowercase().as_str() {
                "true" | "yes" | "y" | "1" | "是" | "对" | "已完成" | "done" => {
                    HolmValue::Bool(true)
                }
                "false" | "no" | "n" | "0" | "否" | "错" | "未完成" => HolmValue::Bool(false),
                _ => HolmValue::Text(s),
            },
            (FieldType::Timestamp, HolmValue::Int(ms)) => HolmValue::TimestampMs(ms),
            (_, other) => other,
        };

        match coerce_and_validate_field(entity_name, field_name, spec, prepped) {
            Ok(validated) => {
                sanitized_fields.insert(field_name.clone(), validated);
            }
            Err(err) => {
                if matches!(err, RuntimeError::MissingRequiredField { .. }) {
                    missing_required.push(field_name.clone());
                }
                field_errors.insert(field_name.clone(), friendly_validation_error(&err, spec));
            }
        }
    }

    QuickCaptureValidationResult {
        entity: entity_name.to_string(),
        valid: field_errors.is_empty() && missing_required.is_empty(),
        sanitized_fields,
        field_errors,
        missing_required,
        defaulted_fields,
    }
}

/// Mines human-readable preference memory candidates from recent local record patterns.
///
/// Strictly read-only: never writes to SQLite and filters out anything resembling PII or secrets.
#[must_use]
pub fn extract_offline_memory_candidates(
    island_id: &str,
    island_name: &str,
    entity_specs: &BTreeMap<String, EntitySpec>,
    samples: &[LocalRecordSample],
    tz_offset_secs: i32,
    limit: usize,
) -> Vec<OfflineMemoryCandidate> {
    extract_offline_memory_candidates_with_labels(
        island_id,
        island_name,
        entity_specs,
        &BTreeMap::new(),
        samples,
        tz_offset_secs,
        limit,
    )
}

/// Variant of [`extract_offline_memory_candidates`] accepting optional create-form human labels
/// keyed by field name so numeric summary candidates never fall back to vague generic labels.
#[must_use]
pub fn extract_offline_memory_candidates_with_labels(
    island_id: &str,
    island_name: &str,
    entity_specs: &BTreeMap<String, EntitySpec>,
    form_labels: &BTreeMap<String, String>,
    samples: &[LocalRecordSample],
    tz_offset_secs: i32,
    limit: usize,
) -> Vec<OfflineMemoryCandidate> {
    if limit == 0 || samples.is_empty() {
        return Vec::new();
    }
    let slice = &samples[..samples.len().min(MAX_MEMORY_MINING_RECORDS)];
    let mut candidates = Vec::new();
    let island_slug = slugify_ascii(island_id);

    // 1. Dominant enum category / habit pattern.
    let mut enum_counts: BTreeMap<(String, String, String), u32> = BTreeMap::new();
    let mut entity_totals: BTreeMap<String, u32> = BTreeMap::new();
    for sample in slice {
        *entity_totals.entry(sample.entity.clone()).or_insert(0) += 1;
        if let Some(spec) = entity_specs.get(&sample.entity) {
            for (field_name, field_spec) in &spec.fields {
                if field_spec.field_type != FieldType::Enum {
                    continue;
                }
                if let Some(HolmValue::Text(val)) = sample.fields.get(field_name) {
                    let clean = val.trim();
                    if !clean.is_empty() {
                        *enum_counts
                            .entry((sample.entity.clone(), field_name.clone(), clean.to_string()))
                            .or_insert(0) += 1;
                    }
                }
            }
        }
    }

    let mut top_enum_per_field: BTreeMap<(String, String), (String, u32)> = BTreeMap::new();
    for ((entity, field, value), count) in enum_counts {
        let key = (entity, field);
        let replace = top_enum_per_field
            .get(&key)
            .is_none_or(|(_, prev)| count > *prev);
        if replace {
            top_enum_per_field.insert(key, (value, count));
        }
    }

    for ((entity, field), (top_val, count)) in top_enum_per_field {
        let total = entity_totals.get(&entity).copied().unwrap_or(count).max(1);
        let ratio = f64::from(count) / f64::from(total);
        if count >= MIN_CANDIDATE_EVIDENCE && ratio >= 0.5 {
            let key_slug = truncate_chars(
                &format!("{island_slug}_default_{}", slugify_ascii(&field)),
                MAX_MEMORY_CANDIDATE_SLUG_CHARS,
            );
            let content_zh =
                format!("在「{island_name}」中常用分类为「{top_val}」，可作为默认快捷项");
            let content_en = format!(
                "Frequently uses \"{top_val}\" in \"{island_name}\"; prefer as quick default"
            );
            let pct = (ratio * 100.0).round() as u32;
            let reason_zh =
                format!("近 {total} 条记录中有 {count} 条（{pct}%）选择了「{top_val}」");
            let reason_en =
                format!("{count} of {total} recent entries ({pct}%) used \"{top_val}\"");
            push_safe_candidate(
                &mut candidates,
                OfflineMemoryCandidate {
                    category: OfflineMemoryCategory::FavoriteInstruction,
                    key_slug,
                    content_zh,
                    content_en,
                    reason_zh,
                    reason_en,
                    evidence_count: count,
                    confidence: (0.55 + ratio * 0.4).clamp(0.0, 0.95),
                },
            );
        }
    }

    // 2. Typical numeric magnitude / unit habit (e.g. average mg, amount, km, minutes).
    let mut numeric_values: BTreeMap<(String, String), Vec<f64>> = BTreeMap::new();
    for sample in slice {
        if let Some(spec) = entity_specs.get(&sample.entity) {
            for (field_name, field_spec) in &spec.fields {
                if field_spec.field_type != FieldType::Number {
                    continue;
                }
                if let Some(num) = sample
                    .fields
                    .get(field_name)
                    .and_then(HolmValue::as_number_f64)
                    .filter(|v| v.is_finite() && *v > 0.0)
                {
                    numeric_values
                        .entry((sample.entity.clone(), field_name.clone()))
                        .or_default()
                        .push(num);
                }
            }
        }
    }

    for ((entity_name, field), values) in numeric_values {
        if values.len() < 3 {
            continue;
        }
        let field_spec = entity_specs
            .get(&entity_name)
            .and_then(|spec| spec.fields.get(&field));
        let unit = unit_label_for_field_spec(&field, field_spec);
        let avg = values.iter().sum::<f64>() / values.len() as f64;
        let max_val = values.iter().copied().fold(f64::MIN, f64::max);
        let rounded_avg = format_compact_number(avg);
        let rounded_max = format_compact_number(max_val);
        let (zh_label, en_label) = match entity_specs.get(&entity_name) {
            Some(spec) => {
                let (zh_map, en_map) = build_default_field_labels_bilingual(spec, form_labels);
                (
                    zh_map
                        .get(&field)
                        .cloned()
                        .unwrap_or_else(|| human_field_label(&field).0.to_string()),
                    en_map
                        .get(&field)
                        .cloned()
                        .unwrap_or_else(|| human_field_label(&field).1.to_string()),
                )
            }
            None => {
                let (z, e) = human_field_label(&field);
                (z.to_string(), e.to_string())
            }
        };
        let key_slug = truncate_chars(
            &format!("{island_slug}_unit_{}", slugify_ascii(&field)),
            MAX_MEMORY_CANDIDATE_SLUG_CHARS,
        );
        let (content_zh, content_en) = if let Some((u_zh, u_en)) = unit {
            (
                format!("「{island_name}」常用{zh_label}约 {rounded_avg}{u_zh}（常见峰值 {rounded_max}{u_zh}）"),
                format!("Typical {en_label} in \"{island_name}\" is ~{rounded_avg}{u_en} (peak {rounded_max}{u_en})"),
            )
        } else {
            (
                format!("「{island_name}」常用{zh_label}均值约 {rounded_avg}（常见峰值 {rounded_max}）"),
                format!("Typical {en_label} in \"{island_name}\" averages ~{rounded_avg} (peak {rounded_max})"),
            )
        };
        let count = values.len() as u32;
        push_safe_candidate(
            &mut candidates,
            OfflineMemoryCandidate {
                category: OfflineMemoryCategory::UnitThreshold,
                key_slug,
                content_zh,
                content_en,
                reason_zh: format!("基于近 {count} 条有效数值自动总结常用范围"),
                reason_en: format!("Derived from {count} recent numeric entries"),
                evidence_count: count,
                confidence: (0.58 + (count as f64 / 20.0).min(0.32)).clamp(0.0, 0.90),
            },
        );
    }

    // 3. Peak logging time window (morning / afternoon / evening).
    if slice.len() >= 3 {
        if let Some(offset) = FixedOffset::east_opt(tz_offset_secs) {
            let mut morning = 0u32;
            let mut afternoon = 0u32;
            let mut evening = 0u32;
            for sample in slice {
                if let Some(dt) = offset.timestamp_millis_opt(sample.created_at_ms).single() {
                    match dt.hour() {
                        5..=11 => morning += 1,
                        12..=17 => afternoon += 1,
                        _ => evening += 1,
                    }
                }
            }
            let total = (morning + afternoon + evening).max(1);
            let (bucket_zh, bucket_en, count, slug_suffix) =
                if morning >= afternoon && morning >= evening {
                    ("上午", "morning", morning, "morning")
                } else if afternoon >= evening {
                    ("下午", "afternoon", afternoon, "afternoon")
                } else {
                    ("晚上", "evening", evening, "evening")
                };
            let ratio = f64::from(count) / f64::from(total);
            if count >= 3 && ratio >= 0.55 {
                let pct = (ratio * 100.0).round() as u32;
                let key_slug = truncate_chars(
                    &format!("{island_slug}_rhythm_{slug_suffix}"),
                    MAX_MEMORY_CANDIDATE_SLUG_CHARS,
                );
                push_safe_candidate(
                    &mut candidates,
                    OfflineMemoryCandidate {
                        category: OfflineMemoryCategory::StyleLayout,
                        key_slug,
                        content_zh: format!("习惯在{bucket_zh}记录「{island_name}」，可优先展示今日快记"),
                        content_en: format!("Usually logs \"{island_name}\" in the {bucket_en}; highlight quick capture then"),
                        reason_zh: format!("近 {total} 次操作中有 {count} 次（{pct}%）发生在{bucket_zh}"),
                        reason_en: format!("{count} of {total} recent entries ({pct}%) were logged in the {bucket_en}"),
                        evidence_count: count,
                        confidence: (0.50 + ratio * 0.35).clamp(0.0, 0.85),
                    },
                );
            }
        }
    }

    // 4. Frequently repeated item/title text (excluding long digit runs or sensitive strings).
    let mut title_counts: BTreeMap<String, u32> = BTreeMap::new();
    for sample in slice {
        for (field_name, val) in &sample.fields {
            if let HolmValue::Text(s) = val {
                let clean = s.trim();
                if is_title_like_field(field_name)
                    && !clean.is_empty()
                    && clean.chars().count() <= 24
                    && !looks_sensitive(clean)
                {
                    *title_counts.entry(clean.to_string()).or_insert(0) += 1;
                }
            }
        }
    }
    if let Some((top_title, count)) = title_counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
    {
        if count >= 2 {
            let key_slug = truncate_chars(
                &format!("{island_slug}_preset_item"),
                MAX_MEMORY_CANDIDATE_SLUG_CHARS,
            );
            let ratio = (f64::from(count) / slice.len() as f64).clamp(0.0, 1.0);
            push_safe_candidate(
                &mut candidates,
                OfflineMemoryCandidate {
                    category: OfflineMemoryCategory::FavoriteInstruction,
                    key_slug,
                    content_zh: format!("在「{island_name}」中经常记录「{top_title}」，建议置顶为快捷按钮"),
                    content_en: format!("Often logs \"{top_title}\" in \"{island_name}\"; suggest pinning as a quick preset"),
                    reason_zh: format!("「{top_title}」近期重复出现 {count} 次"),
                    reason_en: format!("\"{top_title}\" appeared {count} times recently"),
                    evidence_count: count,
                    confidence: (0.55 + ratio * 0.35).clamp(0.0, 0.90),
                },
            );
        }
    }

    // Deduplicate by key_slug and sort deterministically.
    let mut seen = BTreeSet::new();
    candidates.retain(|c| seen.insert(c.key_slug.clone()));
    candidates.sort_by(|a, b| {
        b.confidence
            .total_cmp(&a.confidence)
            .then_with(|| b.evidence_count.cmp(&a.evidence_count))
            .then_with(|| a.key_slug.cmp(&b.key_slug))
    });
    candidates.truncate(limit);
    candidates
}

/// Infers the most fitting [`OfflineMemoryCategory`] from a natural-language preference sentence.
#[must_use]
pub fn infer_memory_category(content: &str) -> OfflineMemoryCategory {
    let lower = content.to_lowercase();
    if contains_any(
        &lower,
        &[
            "元",
            "人民币",
            "美元",
            "货币",
            "金额",
            "rmb",
            "cny",
            "usd",
            "mg",
            "ml",
            "公里",
            "km",
            "分钟",
            "小时",
            "24 小时",
            "24小时",
            "24h",
            "12h",
            "阈值",
            "上限",
            "目标",
            "单位",
            "unit",
            "threshold",
            "currency",
            "limit",
        ],
    ) {
        OfflineMemoryCategory::UnitThreshold
    } else if contains_any(
        &lower,
        &[
            "风格",
            "主题",
            "配色",
            "蓝图",
            "复古",
            "掌机",
            "和纸",
            "手账",
            "胶片",
            "暗房",
            "茶室",
            "森系",
            "暖陶",
            "极简",
            "水墨",
            "暗色",
            "深色",
            "浅色",
            "紧凑",
            "双列",
            "单列",
            "三列",
            "网格",
            "布局",
            "字体",
            "衬线",
            "少文字",
            "多图表",
            "图表",
            "卡片",
            "density",
            "compact",
            "layout",
            "theme",
            "dark",
            "light",
            "grid",
            "chart",
            "serif",
            "minimal",
            "blueprint",
            "retro",
            "washi",
            "film",
            "botanical",
            "clay",
            "eink",
        ],
    ) {
        OfflineMemoryCategory::StyleLayout
    } else {
        OfflineMemoryCategory::FavoriteInstruction
    }
}

/// Generates a deterministic, stable, privacy-safe ASCII `key_slug` (`<= 64` chars) from a
/// category and natural-language preference text so users never have to type identifiers.
#[must_use]
pub fn auto_memory_key_slug(category: OfflineMemoryCategory, content: &str) -> String {
    let normalized: String = content
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '，' | '。' | '、' | ',' | '.' | '！' | '!'))
        .collect();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in normalized.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let prefix = match category {
        OfflineMemoryCategory::StyleLayout => "style",
        OfflineMemoryCategory::UnitThreshold => "unit",
        OfflineMemoryCategory::FavoriteInstruction => "pref",
    };
    format!("{prefix}_{:012x}", hash & 0xFFFF_FFFF_FFFF)
}

/// Zero-network, sub-millisecond extractor identifying long-term preferences naturally stated
/// in a Shaper prompt (e.g. `"以后默认用建筑蓝图"`, `"金额用人民币元"`, `"紧凑双列"`).
/// Read-only: candidates must always be confirmed by the user before persisting.
#[must_use]
pub fn extract_memory_candidates_from_prompt(prompt: &str) -> Vec<OfflineMemoryCandidate> {
    let trimmed = prompt.trim();
    if trimmed.is_empty() || looks_sensitive(trimmed) {
        return Vec::new();
    }
    let lower = trimmed.to_lowercase();
    let mut candidates: Vec<OfflineMemoryCandidate> = Vec::new();
    let mut push_unique = |cat: OfflineMemoryCategory,
                           slug: &str,
                           zh: &str,
                           en: &str,
                           reason_zh: &str,
                           reason_en: &str,
                           conf: f64| {
        if candidates.iter().any(|c| c.key_slug == slug) {
            return;
        }
        push_safe_candidate(
            &mut candidates,
            OfflineMemoryCandidate {
                category: cat,
                key_slug: slug.to_string(),
                content_zh: zh.to_string(),
                content_en: en.to_string(),
                reason_zh: reason_zh.to_string(),
                reason_en: reason_en.to_string(),
                evidence_count: 1,
                confidence: conf,
            },
        );
    };

    const THEME_HINTS: &[(&[&str], &str, &str, &str)] = &[
        (
            &["默认现代", "系统现代", "native theme"],
            "pref_theme_native",
            "偏好「默认现代」视觉风格",
            "Prefer Native visual style",
        ),
        (
            &["纸本杂志", "杂志风", "editorial"],
            "pref_theme_editorial_paper",
            "偏好「纸本杂志」视觉风格",
            "Prefer Editorial Paper visual style",
        ),
        (
            &["瑞士粗野", "粗野主义", "swiss brutal"],
            "pref_theme_swiss_brutal",
            "偏好「瑞士粗野」视觉风格",
            "Prefer Swiss Brutal visual style",
        ),
        (
            &["赛博遥测", "遥测风", "cyber telemetry"],
            "pref_theme_cyber_telemetry",
            "偏好「赛博遥测」视觉风格",
            "Prefer Cyber Telemetry visual style",
        ),
        (
            &["便当玻璃", "玻璃拟态", "bento glass"],
            "pref_theme_bento_glass",
            "偏好「便当玻璃」视觉风格",
            "Prefer Bento Glass visual style",
        ),
        (
            &["墨水屏", "水墨", "e-ink", "eink"],
            "pref_theme_eink_mono",
            "偏好「墨水屏极简」视觉风格",
            "Prefer E-Ink Mono visual style",
        ),
        (
            &["和纸手账", "和纸", "washi"],
            "pref_theme_washi_journal",
            "偏好「和纸手账」视觉风格",
            "Prefer Washi Journal visual style",
        ),
        (
            &["复古掌机", "像素风", "retro arcade", "gameboy"],
            "pref_theme_retro_arcade",
            "偏好「复古掌机」视觉风格",
            "Prefer Retro Arcade visual style",
        ),
        (
            &["胶片暗房", "黑胶", "胶片风", "film studio"],
            "pref_theme_film_studio",
            "偏好「胶片暗房」视觉风格",
            "Prefer Film Studio visual style",
        ),
        (
            &["森系茶室", "森系", "茶室", "botanical"],
            "pref_theme_botanical_zen",
            "偏好「森系茶室」视觉风格",
            "Prefer Botanical Zen visual style",
        ),
        (
            &["建筑蓝图", "蓝图风格", "blueprint"],
            "pref_theme_blueprint_arch",
            "偏好「建筑蓝图」视觉风格",
            "Prefer Blueprint Arch visual style",
        ),
        (
            &["暖陶手作", "暖陶", "warm clay"],
            "pref_theme_warm_clay",
            "偏好「暖陶手作」视觉风格",
            "Prefer Warm Clay visual style",
        ),
    ];
    for (kws, slug, zh, en) in THEME_HINTS {
        if contains_any(&lower, kws) {
            push_unique(
                OfflineMemoryCategory::StyleLayout,
                slug,
                zh,
                en,
                "来自塑形对话",
                "From shaping prompt",
                0.86,
            );
        }
    }

    const TRAIT_HINTS: &[(&[&str], OfflineMemoryCategory, &str, &str, &str)] = &[
        (
            &[
                "紧凑双列",
                "双列紧凑",
                "compact two-column",
                "compact 2-column",
            ],
            OfflineMemoryCategory::StyleLayout,
            "pref_layout_compact_2col",
            "默认采用紧凑双列布局",
            "Default to compact two-column layout",
        ),
        (
            &[
                "优先暗色",
                "暗色模式",
                "深色模式",
                "prefer dark",
                "dark mode",
            ],
            OfflineMemoryCategory::StyleLayout,
            "pref_color_mode_dark",
            "优先使用暗色外观",
            "Prefer dark appearance",
        ),
        (
            &["少文字多图表", "多图表", "less text more charts"],
            OfflineMemoryCategory::StyleLayout,
            "pref_style_chart_first",
            "界面少文字、优先展示图表",
            "Prefer charts with concise copy",
        ),
        (
            &["人民币", "金额用元", "用元", "rmb", "cny"],
            OfflineMemoryCategory::UnitThreshold,
            "pref_unit_currency_cny",
            "金额单位默认使用人民币元（¥）",
            "Default currency to CNY (¥)",
        ),
        (
            &["用美元", "美元", "usd"],
            OfflineMemoryCategory::UnitThreshold,
            "pref_unit_currency_usd",
            "金额单位默认使用美元（$）",
            "Default currency to USD ($)",
        ),
        (
            &["24 小时制", "24小时制", "24h", "24-hour"],
            OfflineMemoryCategory::UnitThreshold,
            "pref_unit_time_24h",
            "时间显示使用 24 小时制",
            "Use 24-hour time format",
        ),
        (
            &[
                "标题简短",
                "简短标题",
                "标题短一点",
                "short title",
                "concise title",
            ],
            OfflineMemoryCategory::StyleLayout,
            "pref_copy_concise_titles",
            "标题保持简短精炼",
            "Keep titles short and concise",
        ),
        (
            &[
                "不要 emoji",
                "不要emoji",
                "不加 emoji",
                "不加emoji",
                "不要表情",
                "不用表情",
                "少用表情",
                "no emoji",
                "without emoji",
            ],
            OfflineMemoryCategory::StyleLayout,
            "pref_copy_no_emoji",
            "界面文案不使用表情符号",
            "Avoid emojis in interface copy",
        ),
        (
            &[
                "金额放最左边",
                "金额靠左",
                "金额在最左",
                "amount on left",
                "amount first",
            ],
            OfflineMemoryCategory::StyleLayout,
            "pref_layout_amount_left",
            "列表与卡片中金额优先放在左侧",
            "Place amount on the left side in rows and cards",
        ),
        (
            &[
                "图表放顶部",
                "图表放最上面",
                "图表置顶",
                "charts on top",
                "chart at top",
            ],
            OfflineMemoryCategory::StyleLayout,
            "pref_layout_charts_top",
            "图表优先放在页面顶部",
            "Place charts near the top of the page",
        ),
        (
            &[
                "优先浅色",
                "浅色模式",
                "亮色模式",
                "prefer light",
                "light mode",
            ],
            OfflineMemoryCategory::StyleLayout,
            "pref_color_mode_light",
            "优先使用浅色外观",
            "Prefer light appearance",
        ),
    ];
    for (kws, cat, slug, zh, en) in TRAIT_HINTS {
        if contains_any(&lower, kws) {
            push_unique(
                *cat,
                slug,
                zh,
                en,
                "来自塑形对话",
                "From shaping prompt",
                0.84,
            );
        }
    }

    const INTENT_PREFIXES: &[&str] = &[
        "以后默认",
        "以后都",
        "默认用",
        "我习惯",
        "我偏好",
        "以后尽量",
        "always default to ",
        "i prefer ",
        "prefer ",
    ];
    drop(push_unique);

    // Always scan explicit long-term intent clauses even if a theme/trait keyword matched,
    // so compound prompts like "偏好建筑蓝图，以后默认每周一复盘" keep both candidates.
    let matched_theme_or_trait = !candidates.is_empty();
    for prefix in INTENT_PREFIXES {
        if let Some(pos) = find_keyword_ci(trimmed, &lower, prefix) {
            let raw_clause: String = trimmed[pos..]
                .split(['\n', '。', '；', ';', '!', '，', ','])
                .next()
                .unwrap_or("")
                .trim()
                .chars()
                .take(MAX_MEMORY_CANDIDATE_CONTENT_CHARS)
                .collect();
            if raw_clause.chars().count() >= 5 && !looks_sensitive(&raw_clause) {
                let clause_lower = raw_clause.to_lowercase();
                let already_covered = matched_theme_or_trait
                    && THEME_HINTS
                        .iter()
                        .any(|(kws, _, _, _)| contains_any(&clause_lower, kws))
                    && raw_clause.chars().count() <= 14;
                if already_covered {
                    continue;
                }
                let cat = infer_memory_category(&raw_clause);
                let slug = auto_memory_key_slug(cat, &raw_clause);
                if !candidates
                    .iter()
                    .any(|c| c.key_slug == slug || c.content_zh == raw_clause)
                {
                    push_safe_candidate(
                        &mut candidates,
                        OfflineMemoryCandidate {
                            category: cat,
                            key_slug: slug,
                            content_zh: raw_clause.clone(),
                            content_en: raw_clause,
                            reason_zh: "来自塑形对话".to_string(),
                            reason_en: "From shaping prompt".to_string(),
                            evidence_count: 1,
                            confidence: 0.76,
                        },
                    );
                }
            }
        }
    }

    candidates
}

fn push_safe_candidate(out: &mut Vec<OfflineMemoryCandidate>, mut c: OfflineMemoryCandidate) {
    c.content_zh = truncate_chars(c.content_zh.trim(), MAX_MEMORY_CANDIDATE_CONTENT_CHARS);
    c.content_en = truncate_chars(c.content_en.trim(), MAX_MEMORY_CANDIDATE_CONTENT_CHARS);
    if c.key_slug.is_empty()
        || c.content_zh.is_empty()
        || c.content_en.is_empty()
        || looks_sensitive(&c.content_zh)
        || looks_sensitive(&c.content_en)
        || looks_sensitive(&c.key_slug)
    {
        return;
    }
    out.push(c);
}

// ---------------------------------------------------------------------------
// Timestamp Extraction
// ---------------------------------------------------------------------------

fn pick_primary_timestamp_field<'a>(
    ts_fields: &[(&'a String, &'a FieldSpec)],
) -> Option<(&'a String, &'a FieldSpec)> {
    const PRIORITY: &[&str] = &[
        "occurred_at",
        "spent_at",
        "taken_at",
        "logged_at",
        "checked_at",
        "recorded_at",
        "date",
        "time",
        "created_at",
    ];
    for key in PRIORITY {
        if let Some(pair) = ts_fields.iter().find(|(name, _)| name.as_str() == *key) {
            return Some(*pair);
        }
    }
    ts_fields
        .iter()
        .find(|(_, spec)| spec.required)
        .copied()
        .or_else(|| ts_fields.first().copied())
}

fn extract_timestamp(
    input: &str,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Option<(i64, String, (usize, usize), f64)> {
    let offset = FixedOffset::east_opt(tz_offset_secs)?;
    let now_dt: DateTime<FixedOffset> = offset.timestamp_millis_opt(now_ms).single()?;
    let today = now_dt.date_naive();

    // 1. ISO / explicit date: YYYY-MM-DD, YYYY/MM/DD, YYYY.MM.DD
    if let Some((date, start, end)) = find_full_date(input) {
        let mut range_end = end;
        let (hour, minute) = if let Some((h, m, ts, te)) = find_clock_time(&input[end..]) {
            if ts <= 2 {
                range_end = end + te;
                (h, m)
            } else {
                (now_dt.hour(), now_dt.minute())
            }
        } else {
            (now_dt.hour(), now_dt.minute())
        };
        let ndt = date.and_hms_opt(hour, minute, 0)?;
        let ts = offset
            .from_local_datetime(&ndt)
            .earliest()?
            .timestamp_millis();
        return Some((
            ts,
            input[start..range_end].trim().to_string(),
            (start, range_end),
            0.96,
        ));
    }

    // 2. Chinese short date: M月D日 / M月D号
    if let Some((month, day, start, end)) = find_cn_month_day(input) {
        let date = NaiveDate::from_ymd_opt(today.year(), month, day)?;
        let (hour, minute, range_end) = if let Some((h, m, ts, te)) = find_clock_time(&input[end..])
        {
            if ts <= 2 {
                (h, m, end + te)
            } else {
                (now_dt.hour(), now_dt.minute(), end)
            }
        } else {
            (now_dt.hour(), now_dt.minute(), end)
        };
        let ndt = date.and_hms_opt(hour, minute, 0)?;
        let ts = offset
            .from_local_datetime(&ndt)
            .earliest()?
            .timestamp_millis();
        return Some((
            ts,
            input[start..range_end].trim().to_string(),
            (start, range_end),
            0.92,
        ));
    }

    // 3. Relative words: 刚刚/刚才/刚刚好/今天/昨天/前天/today/yesterday/now/just now
    let lower = input.to_lowercase();
    const REL_KEYWORDS: &[(&str, i64, bool, f64)] = &[
        ("前天", -2, false, 0.92),
        ("昨晚", -1, false, 0.92),
        ("昨天", -1, false, 0.92),
        ("昨日", -1, false, 0.92),
        ("今早", 0, false, 0.90),
        ("今晚", 0, false, 0.90),
        ("今天", 0, false, 0.90),
        ("今日", 0, false, 0.90),
        ("刚才", 0, true, 0.88),
        ("刚刚", 0, true, 0.88),
        ("day before yesterday", -2, false, 0.90),
        ("last night", -1, false, 0.90),
        ("yesterday", -1, false, 0.90),
        ("today", 0, false, 0.88),
        ("just now", 0, true, 0.88),
        ("now", 0, true, 0.84),
    ];

    for (kw, day_delta, is_now, conf) in REL_KEYWORDS {
        if let Some(pos) = find_keyword_ci(input, &lower, kw) {
            let mut end = pos + kw.len();
            if *is_now {
                return Some((now_ms, input[pos..end].to_string(), (pos, end), *conf));
            }
            let target_date = today + Duration::days(*day_delta);
            let mut hour = match *kw {
                "昨晚" | "last night" => 21,
                "今早" => 8,
                "今晚" => 20,
                _ => now_dt.hour(),
            };
            let mut minute = match *kw {
                "昨晚" | "last night" | "今早" | "今晚" => 0,
                _ => now_dt.minute(),
            };

            // Optional period qualifier immediately following the day keyword.
            let tail = &input[end..];
            if let Some((ph, pm, plen)) = match_period_prefix(tail) {
                hour = ph;
                minute = pm;
                end += plen;
            }
            if let Some((h, m, ts, te)) = find_clock_time(&input[end..]) {
                if ts <= 2 {
                    let adjusted = adjust_hour_for_period(h, &input[pos..end]);
                    hour = adjusted;
                    minute = m;
                    end += te;
                }
            }
            let ndt = target_date.and_hms_opt(hour, minute, 0)?;
            let ts = offset
                .from_local_datetime(&ndt)
                .earliest()?
                .timestamp_millis();
            return Some((ts, input[pos..end].trim().to_string(), (pos, end), *conf));
        }
    }

    // 4. Standalone time-of-day phrases (e.g. "早上 8 点半", "下午3点", "14:30").
    if let Some((ph, pm, start, end)) = find_standalone_period_and_time(input) {
        let ndt = today.and_hms_opt(ph, pm, 0)?;
        let ts = offset
            .from_local_datetime(&ndt)
            .earliest()?
            .timestamp_millis();
        return Some((ts, input[start..end].trim().to_string(), (start, end), 0.86));
    }

    None
}

fn find_keyword_ci(orig: &str, lower: &str, kw: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = lower[offset..].find(kw) {
        let start = offset + rel;
        let end = start + kw.len();
        let is_ascii_kw = kw.is_ascii();
        if !is_ascii_kw || (is_word_boundary_left(orig, start) && is_word_boundary_right(orig, end))
        {
            return Some(start);
        }
        offset = start + kw.len();
    }
    None
}

fn is_word_boundary_left(s: &str, byte_idx: usize) -> bool {
    if byte_idx == 0 {
        return true;
    }
    s[..byte_idx]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
}

fn is_word_boundary_right(s: &str, byte_idx: usize) -> bool {
    if byte_idx >= s.len() {
        return true;
    }
    s[byte_idx..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
}

fn find_full_date(input: &str) -> Option<(NaiveDate, usize, usize)> {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i + 8 <= bytes.len() {
        if bytes[i].is_ascii_digit()
            && is_word_boundary_left(input, i)
            && bytes[i..].len() >= 8
            && bytes[i..i + 4].iter().all(u8::is_ascii_digit)
        {
            let sep = bytes[i + 4];
            if matches!(sep, b'-' | b'/' | b'.') {
                let mut j = i + 5;
                while j < bytes.len() && bytes[j].is_ascii_digit() && j < i + 7 {
                    j += 1;
                }
                if j > i + 5 && j < bytes.len() && bytes[j] == sep {
                    let m_str = &input[i + 5..j];
                    let d_start = j + 1;
                    let mut d_end = d_start;
                    while d_end < bytes.len()
                        && bytes[d_end].is_ascii_digit()
                        && d_end < d_start + 2
                    {
                        d_end += 1;
                    }
                    if d_end > d_start && is_word_boundary_right(input, d_end) {
                        let y: i32 = input[i..i + 4].parse().ok()?;
                        let m: u32 = m_str.parse().ok()?;
                        let d: u32 = input[d_start..d_end].parse().ok()?;
                        if let Some(date) = NaiveDate::from_ymd_opt(y, m, d) {
                            return Some((date, i, d_end));
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn find_cn_month_day(input: &str) -> Option<(u32, u32, usize, usize)> {
    let mut chars = input.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        if !ch.is_ascii_digit() {
            continue;
        }
        let mut m_end = start + ch.len_utf8();
        while let Some((idx, c)) = chars.peek().copied() {
            if c.is_ascii_digit() && idx - start < 2 {
                m_end = idx + c.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
        if let Some((_, '月')) = chars.peek().copied() {
            let month: u32 = input[start..m_end].parse().ok()?;
            chars.next(); // consume '月'
            let d_start = chars.peek().map(|(i, _)| *i)?;
            let mut d_end = d_start;
            while let Some((idx, c)) = chars.peek().copied() {
                if c.is_ascii_digit() && idx - d_start < 2 {
                    d_end = idx + c.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            if d_end > d_start {
                if let Some((end_idx, end_ch)) = chars.peek().copied() {
                    if end_ch == '日' || end_ch == '号' {
                        let day: u32 = input[d_start..d_end].parse().ok()?;
                        if (1..=12).contains(&month) && (1..=31).contains(&day) {
                            return Some((month, day, start, end_idx + end_ch.len_utf8()));
                        }
                    }
                }
            }
        }
    }
    None
}

fn match_period_prefix(tail: &str) -> Option<(u32, u32, usize)> {
    let trimmed_offset = tail.len() - tail.trim_start().len();
    let s = &tail[trimmed_offset..];
    const PERIODS: &[(&str, u32, u32)] = &[
        ("早上", 8, 0),
        ("早晨", 8, 0),
        ("上午", 10, 0),
        ("中午", 12, 0),
        ("下午", 15, 0),
        ("傍晚", 18, 0),
        ("晚上", 20, 0),
        ("凌晨", 2, 0),
        ("morning", 8, 0),
        ("noon", 12, 0),
        ("afternoon", 15, 0),
        ("evening", 19, 0),
        ("night", 21, 0),
        ("tonight", 21, 0),
    ];
    let lower = s.to_lowercase();
    for (kw, h, m) in PERIODS {
        if lower.starts_with(kw) {
            return Some((*h, *m, trimmed_offset + kw.len()));
        }
    }
    None
}

fn adjust_hour_for_period(hour: u32, prefix: &str) -> u32 {
    let lower = prefix.to_lowercase();
    if (lower.contains("下午")
        || lower.contains("晚上")
        || lower.contains("傍晚")
        || lower.contains("afternoon")
        || lower.contains("evening")
        || lower.contains("night"))
        && (1..=11).contains(&hour)
    {
        hour + 12
    } else {
        hour
    }
}

fn find_clock_time(s: &str) -> Option<(u32, u32, usize, usize)> {
    let leading = s.len() - s.trim_start().len();
    let slice = &s[leading..];
    let bytes = slice.as_bytes();
    // HH:mm
    if bytes.len() >= 4 {
        let mut h_end = 0;
        while h_end < bytes.len() && bytes[h_end].is_ascii_digit() && h_end < 2 {
            h_end += 1;
        }
        if h_end > 0 && h_end < bytes.len() && bytes[h_end] == b':' {
            let m_start = h_end + 1;
            let mut m_end = m_start;
            while m_end < bytes.len() && bytes[m_end].is_ascii_digit() && m_end < m_start + 2 {
                m_end += 1;
            }
            if m_end == m_start + 2 {
                let h: u32 = slice[..h_end].parse().ok()?;
                let m: u32 = slice[m_start..m_end].parse().ok()?;
                if h <= 23 && m <= 59 {
                    return Some((h, m, leading, leading + m_end));
                }
            }
        }
    }
    // Chinese: "3 点半" / "3点15" / "15点"
    let mut chars = slice.char_indices().peekable();
    let mut h_end = 0;
    while let Some((idx, c)) = chars.peek().copied() {
        if c.is_ascii_digit() && idx < 2 {
            h_end = idx + c.len_utf8();
            chars.next();
        } else {
            break;
        }
    }
    if h_end > 0 {
        // Allow optional whitespace between hour digits and "点"/"时", e.g. "3 点半".
        while let Some((_, c)) = chars.peek().copied() {
            if c.is_whitespace() {
                chars.next();
            } else {
                break;
            }
        }
        if let Some((dot_idx, dot_ch)) = chars.peek().copied() {
            if dot_ch == '点' || dot_ch == '时' {
                let h: u32 = slice[..h_end].parse().ok()?;
                if h <= 23 {
                    chars.next();
                    let mut end = dot_idx + dot_ch.len_utf8();
                    let mut m = 0u32;
                    if let Some((next_idx, next_ch)) = chars.peek().copied() {
                        if next_ch == '半' {
                            m = 30;
                            end = next_idx + next_ch.len_utf8();
                        } else if next_ch.is_ascii_digit() {
                            let m_start = next_idx;
                            let mut m_end = m_start;
                            while let Some((mi, mc)) = chars.peek().copied() {
                                if mc.is_ascii_digit() && mi - m_start < 2 {
                                    m_end = mi + mc.len_utf8();
                                    chars.next();
                                } else {
                                    break;
                                }
                            }
                            if let Ok(parsed_m) = slice[m_start..m_end].parse::<u32>() {
                                if parsed_m <= 59 {
                                    m = parsed_m;
                                    end = m_end;
                                    if let Some((fi, '分')) = chars.peek().copied() {
                                        end = fi + '分'.len_utf8();
                                    }
                                }
                            }
                        }
                    }
                    return Some((h, m, leading, leading + end));
                }
            }
        }
    }
    None
}

fn find_standalone_period_and_time(input: &str) -> Option<(u32, u32, usize, usize)> {
    let lower = input.to_lowercase();
    const PERIODS: &[(&str, u32, u32)] = &[
        ("早上", 8, 0),
        ("上午", 10, 0),
        ("中午", 12, 0),
        ("下午", 15, 0),
        ("傍晚", 18, 0),
        ("晚上", 20, 0),
        ("凌晨", 2, 0),
        ("morning", 8, 0),
        ("afternoon", 15, 0),
        ("evening", 19, 0),
        ("tonight", 21, 0),
    ];
    for (kw, dh, dm) in PERIODS {
        if let Some(pos) = find_keyword_ci(input, &lower, kw) {
            let mut end = pos + kw.len();
            let mut h = *dh;
            let mut m = *dm;
            if let Some((ch, cm, ts, te)) = find_clock_time(&input[end..]) {
                if ts <= 2 {
                    h = adjust_hour_for_period(ch, kw);
                    m = cm;
                    end += te;
                }
            }
            return Some((h, m, pos, end));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Numeric Extraction & Field Assignment
// ---------------------------------------------------------------------------

fn overlaps(ranges: &[(usize, usize)], start: usize, end: usize) -> bool {
    ranges.iter().any(|&(rs, re)| start < re && end > rs)
}

fn extract_numbers(
    input: &str,
    used_ranges: &[(usize, usize)],
    number_fields: &[(&String, &FieldSpec)],
) -> Vec<ExtractedNumber> {
    let has_rating_field = number_fields.iter().any(|(n, _)| is_rating_field(n));
    let has_duration_field = number_fields.iter().any(|(n, _)| is_duration_field(n));
    let mut results = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        let starts_num = b.is_ascii_digit()
            || (b == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit());
        if !starts_num {
            i += 1;
            continue;
        }
        // Check for leading currency prefix (e.g. ¥32, $18.5, USD 45, RMB 32).
        let (span_start, has_leading_currency) = find_leading_currency_prefix(input, i);

        // Parse numeric body (supports thousand separators and one decimal dot).
        let mut j = i;
        if bytes[j] == b'-' {
            j += 1;
        }
        let mut seen_dot = false;
        while j < bytes.len() {
            let c = bytes[j];
            if c.is_ascii_digit() {
                j += 1;
            } else if c == b'.' && !seen_dot && j + 1 < bytes.len() && bytes[j + 1].is_ascii_digit()
            {
                seen_dot = true;
                j += 1;
            } else if c == b','
                && j + 3 < bytes.len()
                && bytes[j + 1..j + 4].iter().all(u8::is_ascii_digit)
            {
                j += 1;
            } else {
                break;
            }
        }

        if overlaps(used_ranges, span_start, j) {
            i = j;
            continue;
        }

        let cleaned = input[i..j].replace(',', "");
        let Ok(value) = cleaned.parse::<f64>() else {
            i = j;
            continue;
        };
        if !value.is_finite() {
            i = j;
            continue;
        }

        let mut span_end = j;
        let unit = if has_leading_currency {
            Some(UnitKind::Currency)
        } else if let Some((u, ulen)) =
            match_unit_suffix(&input[j..], has_rating_field, has_duration_field)
        {
            span_end = j + ulen;
            Some(u)
        } else {
            None
        };

        if !overlaps(used_ranges, span_start, span_end) {
            results.push(ExtractedNumber {
                value,
                unit,
                raw: input[span_start..span_end].trim().to_string(),
                start: span_start,
                end: span_end,
            });
        }
        i = span_end;
    }

    results
}

fn find_leading_currency_prefix(input: &str, num_start: usize) -> (usize, bool) {
    let prefix = &input[..num_start];
    let trimmed = prefix.trim_end();
    let trimmed_end = trimmed.len();
    for sym in ["US$", "HK$", "NT$", "¥", "￥", "$", "€", "£"] {
        if let Some(rest) = trimmed.strip_suffix(sym) {
            return (rest.len(), true);
        }
    }
    let lower = trimmed.to_lowercase();
    for code in ["cny", "rmb", "usd", "eur", "gbp", "jpy", "hkd", "twd"] {
        if lower.ends_with(code) {
            let start = trimmed_end - code.len();
            if is_word_boundary_left(trimmed, start) {
                return (start, true);
            }
        }
    }
    (num_start, false)
}

fn match_unit_suffix(
    tail: &str,
    has_rating_field: bool,
    has_duration_field: bool,
) -> Option<(UnitKind, usize)> {
    let leading_ws = tail.len() - tail.trim_start().len();
    let s = &tail[leading_ws..];
    let lower = s.to_lowercase();

    const UNITS: &[(&str, UnitKind, bool)] = &[
        // (suffix, kind, ascii_needs_boundary)
        ("块钱", UnitKind::Currency, false),
        ("人民币", UnitKind::Currency, false),
        ("美元", UnitKind::Currency, false),
        ("元", UnitKind::Currency, false),
        ("块", UnitKind::Currency, false),
        ("cny", UnitKind::Currency, true),
        ("rmb", UnitKind::Currency, true),
        ("usd", UnitKind::Currency, true),
        ("eur", UnitKind::Currency, true),
        ("gbp", UnitKind::Currency, true),
        ("jpy", UnitKind::Currency, true),
        ("hkd", UnitKind::Currency, true),
        ("毫克", UnitKind::Milligram, false),
        ("mg", UnitKind::Milligram, true),
        ("毫升", UnitKind::Milliliter, false),
        ("ml", UnitKind::Milliliter, true),
        ("公斤", UnitKind::Kilogram, false),
        ("千克", UnitKind::Kilogram, false),
        ("kg", UnitKind::Kilogram, true),
        ("公里", UnitKind::Kilometer, false),
        ("千米", UnitKind::Kilometer, false),
        ("km", UnitKind::Kilometer, true),
        ("千卡", UnitKind::Calorie, false),
        ("大卡", UnitKind::Calorie, false),
        ("kcal", UnitKind::Calorie, true),
        ("cal", UnitKind::Calorie, true),
        ("minutes", UnitKind::Minute, true),
        ("minute", UnitKind::Minute, true),
        ("分钟", UnitKind::Minute, false),
        ("mins", UnitKind::Minute, true),
        ("min", UnitKind::Minute, true),
        ("hours", UnitKind::Hour, true),
        ("hour", UnitKind::Hour, true),
        ("小时", UnitKind::Hour, false),
        ("hrs", UnitKind::Hour, true),
        ("hr", UnitKind::Hour, true),
        ("pages", UnitKind::Page, true),
        ("page", UnitKind::Page, true),
        ("页", UnitKind::Page, false),
        ("章", UnitKind::Page, false),
        ("stars", UnitKind::Rating, true),
        ("star", UnitKind::Rating, true),
        ("星", UnitKind::Rating, false),
        ("颗星", UnitKind::Rating, false),
        ("/5", UnitKind::Rating, false),
        ("/10", UnitKind::Rating, false),
        ("克", UnitKind::Gram, false),
        ("g", UnitKind::Gram, true),
        ("升", UnitKind::Liter, false),
        ("l", UnitKind::Liter, true),
        ("米", UnitKind::Meter, false),
        ("m", UnitKind::Meter, true),
        ("h", UnitKind::Hour, true),
        ("p", UnitKind::Page, true),
        ("次", UnitKind::Count, false),
        ("组", UnitKind::Count, false),
        ("杯", UnitKind::Count, false),
        ("个", UnitKind::Count, false),
    ];

    for (suffix, kind, needs_boundary) in UNITS {
        if lower.starts_with(suffix) {
            let end = suffix.len();
            if !needs_boundary || is_word_boundary_right(s, end) {
                return Some((*kind, leading_ws + end));
            }
        }
    }

    // Ambiguous single character "分": rating vs duration depending on schema.
    if s.starts_with('分') && !s.starts_with("分钟") && !s.starts_with("份") {
        let len = '分'.len_utf8();
        if has_rating_field && !has_duration_field {
            return Some((UnitKind::Rating, leading_ws + len));
        }
        if has_duration_field && !has_rating_field {
            return Some((UnitKind::Minute, leading_ws + len));
        }
        // Prefer rating for "5 分" / "4.5 分" when both exist.
        return Some((UnitKind::Rating, leading_ws + len));
    }

    None
}

fn assign_numbers_to_fields(
    number_fields: &[(&String, &FieldSpec)],
    numbers: &[ExtractedNumber],
    fields: &mut BTreeMap<String, HolmValue>,
    matched_tokens: &mut Vec<QuickCaptureTokenMatch>,
    used_ranges: &mut Vec<(usize, usize)>,
    warnings: &mut Vec<String>,
) {
    let mut used_numbers = BTreeSet::new();

    // Pass 1: match unit-tagged numbers to their strongest matching schema field.
    for (idx, num) in numbers.iter().enumerate() {
        let Some(unit) = num.unit else {
            continue;
        };
        if let Some((field_name, spec, normalized_val)) =
            best_field_for_unit(number_fields, fields, unit, num.value)
        {
            if !number_within_soft_bounds(spec, normalized_val) {
                warnings.push(format!(
                    "提取的「{field_name}」数值 {} 超出范围，请确认后保存",
                    format_compact_number(normalized_val)
                ));
            }
            fields.insert(field_name.clone(), number_to_holm(normalized_val));
            matched_tokens.push(QuickCaptureTokenMatch {
                field: field_name.clone(),
                matched_text: num.raw.clone(),
                unit_hint: Some(unit.label().to_string()),
                confidence: 0.95,
            });
            used_ranges.push((num.start, num.end));
            used_numbers.insert(idx);
        }
    }

    // Pass 2: assign bare numbers only to remaining required (or sole) numeric fields.
    let remaining_fields: Vec<(&String, &FieldSpec)> = number_fields
        .iter()
        .copied()
        .filter(|(name, _)| !fields.contains_key(*name))
        .collect();

    for (idx, num) in numbers.iter().enumerate() {
        if used_numbers.contains(&idx) || num.unit.is_some() {
            continue;
        }
        let target = remaining_fields
            .iter()
            .find(|(name, spec)| !fields.contains_key(*name) && spec.required)
            .or_else(|| {
                if number_fields.len() == 1 {
                    remaining_fields
                        .iter()
                        .find(|(name, _)| !fields.contains_key(*name))
                } else {
                    None
                }
            });
        if let Some((field_name, spec)) = target {
            if !number_within_soft_bounds(spec, num.value) {
                warnings.push(format!(
                    "提取的「{field_name}」数值 {} 超出范围，请确认后保存",
                    format_compact_number(num.value)
                ));
            }
            fields.insert((*field_name).clone(), number_to_holm(num.value));
            matched_tokens.push(QuickCaptureTokenMatch {
                field: (*field_name).clone(),
                matched_text: num.raw.clone(),
                unit_hint: None,
                confidence: 0.72,
            });
            used_ranges.push((num.start, num.end));
            used_numbers.insert(idx);
        }
    }
}

fn best_field_for_unit<'a>(
    number_fields: &[(&'a String, &'a FieldSpec)],
    already_set: &BTreeMap<String, HolmValue>,
    unit: UnitKind,
    value: f64,
) -> Option<(&'a String, &'a FieldSpec, f64)> {
    let mut best: Option<(u8, &'a String, &'a FieldSpec, f64)> = None;
    for (name, spec) in number_fields {
        if already_set.contains_key(*name) {
            continue;
        }
        let lower = name.to_lowercase();
        let candidate = match unit {
            UnitKind::Currency => {
                if contains_any(
                    &lower,
                    &[
                        "amount", "price", "cost", "fee", "money", "spend", "expense", "total",
                    ],
                ) {
                    Some((10, value))
                } else {
                    None
                }
            }
            UnitKind::Milligram => {
                if contains_any(&lower, &["mg", "caffeine", "dose", "milligram"]) {
                    Some((10, value))
                } else if contains_any(&lower, &["gram", "weight"]) {
                    Some((6, value / 1000.0))
                } else {
                    None
                }
            }
            UnitKind::Milliliter => {
                if contains_any(&lower, &["ml", "size_ml", "volume", "water", "drink_ml"]) {
                    Some((10, value))
                } else if contains_any(&lower, &["liter", "litre"]) {
                    Some((6, value / 1000.0))
                } else {
                    None
                }
            }
            UnitKind::Liter => {
                if contains_any(&lower, &["liter", "litre"]) {
                    Some((10, value))
                } else if contains_any(&lower, &["ml", "volume", "water"]) {
                    Some((9, value * 1000.0))
                } else {
                    None
                }
            }
            UnitKind::Kilogram => {
                if contains_any(&lower, &["kg", "weight", "mass"]) {
                    Some((10, value))
                } else {
                    None
                }
            }
            UnitKind::Gram => {
                if contains_any(
                    &lower,
                    &["gram", "weight", "protein", "carbs", "sugar", "fat", "g"],
                ) {
                    Some((9, value))
                } else {
                    None
                }
            }
            UnitKind::Kilometer => {
                if contains_any(&lower, &["km", "distance", "dist", "mileage"]) {
                    Some((10, value))
                } else if contains_any(&lower, &["meter", "meters"]) {
                    Some((7, value * 1000.0))
                } else {
                    None
                }
            }
            UnitKind::Meter => {
                if contains_any(&lower, &["meter", "meters"]) {
                    Some((10, value))
                } else if contains_any(&lower, &["km", "distance", "dist"]) {
                    Some((8, value / 1000.0))
                } else {
                    None
                }
            }
            UnitKind::Minute => {
                if contains_any(
                    &lower,
                    &["duration", "min", "minute", "time_min", "elapsed"],
                ) {
                    Some((10, value))
                } else if contains_any(&lower, &["hour", "hours"]) {
                    Some((7, value / 60.0))
                } else {
                    None
                }
            }
            UnitKind::Hour => {
                if contains_any(&lower, &["hour", "hours", "sleep"]) {
                    Some((10, value))
                } else if contains_any(&lower, &["duration", "min", "minute"]) {
                    Some((9, value * 60.0))
                } else {
                    None
                }
            }
            UnitKind::Page => {
                if contains_any(&lower, &["page", "pages", "progress"]) {
                    Some((10, value))
                } else {
                    None
                }
            }
            UnitKind::Rating => {
                if contains_any(
                    &lower,
                    &["rating", "score", "star", "mood", "grade", "level"],
                ) {
                    Some((10, value))
                } else {
                    None
                }
            }
            UnitKind::Calorie => {
                if contains_any(&lower, &["cal", "kcal", "energy"]) {
                    Some((10, value))
                } else {
                    None
                }
            }
            UnitKind::Count => {
                if contains_any(
                    &lower,
                    &["count", "qty", "quantity", "reps", "sets", "cups", "times"],
                ) {
                    Some((9, value))
                } else {
                    None
                }
            }
        };

        if let Some((rank, converted)) = candidate {
            if best.is_none_or(|(prev_rank, _, _, _)| rank > prev_rank) {
                best = Some((rank, *name, *spec, converted));
            }
        }
    }
    best.map(|(_, name, spec, val)| (name, spec, val))
}

fn number_within_soft_bounds(spec: &FieldSpec, val: f64) -> bool {
    if let Some(min) = spec.min {
        if val < min {
            return false;
        }
    }
    if let Some(max) = spec.max {
        if val > max {
            return false;
        }
    }
    true
}

fn number_to_holm(val: f64) -> HolmValue {
    if val.fract() == 0.0 && val >= i64::MIN as f64 && val <= i64::MAX as f64 {
        HolmValue::Int(val as i64)
    } else {
        HolmValue::Float(val)
    }
}

// ---------------------------------------------------------------------------
// Boolean & Enum Matching
// ---------------------------------------------------------------------------

fn extract_bool_hint(
    input: &str,
    used_ranges: &[(usize, usize)],
) -> Option<(bool, String, (usize, usize))> {
    let lower = input.to_lowercase();
    const FALSE_HINTS: &[&str] = &[
        "未完成",
        "没完成",
        "还没",
        "not done",
        "unfinished",
        "pending",
    ];
    for kw in FALSE_HINTS {
        if let Some(start) = find_keyword_ci(input, &lower, kw) {
            let end = start + kw.len();
            if !overlaps(used_ranges, start, end) {
                return Some((false, input[start..end].to_string(), (start, end)));
            }
        }
    }
    const TRUE_HINTS: &[&str] = &[
        "已完成",
        "完成了",
        "搞定",
        "completed",
        "finished",
        "done",
        "✔",
        "✓",
    ];
    for kw in TRUE_HINTS {
        if let Some(start) = find_keyword_ci(input, &lower, kw) {
            let end = start + kw.len();
            if !overlaps(used_ranges, start, end) {
                return Some((true, input[start..end].to_string(), (start, end)));
            }
        }
    }
    None
}

fn assign_enums_to_fields(
    input: &str,
    enum_fields: &[(&String, &FieldSpec)],
    fields: &mut BTreeMap<String, HolmValue>,
    matched_tokens: &mut Vec<QuickCaptureTokenMatch>,
    used_ranges: &mut Vec<(usize, usize)>,
) {
    let lower = input.to_lowercase();

    for (field_name, spec) in enum_fields {
        let Some(allowed) = &spec.enum_values else {
            continue;
        };
        if allowed.is_empty() {
            continue;
        }

        // Pass 1: direct mention of an allowed enum value or its localized enum_label in user text.
        let mut matched: Option<(String, String, (usize, usize), f64)> = None;
        for val in allowed {
            let val_lower = val.to_lowercase();
            if !val_lower.is_empty() {
                if let Some(start) = find_keyword_ci(input, &lower, &val_lower) {
                    let end = start + val.len();
                    let is_better = matched
                        .as_ref()
                        .is_none_or(|(_, prev, _, _)| val.len() > prev.len());
                    if is_better {
                        matched = Some((
                            val.clone(),
                            input[start..end].to_string(),
                            (start, end),
                            0.94,
                        ));
                    }
                }
            }
            if let Some(lbl) = spec.enum_labels.as_ref().and_then(|m| m.get(val)) {
                let lbl_trim = lbl.trim();
                let lbl_lower = lbl_trim.to_lowercase();
                if !lbl_lower.is_empty() {
                    if let Some(start) = find_keyword_ci(input, &lower, &lbl_lower) {
                        let end = start + lbl_trim.len();
                        let is_better = matched
                            .as_ref()
                            .is_none_or(|(_, prev, _, _)| lbl_trim.len() > prev.len());
                        if is_better {
                            matched = Some((
                                val.clone(),
                                input[start..end].to_string(),
                                (start, end),
                                0.93,
                            ));
                        }
                    }
                }
            }
        }

        // Pass 2: bilingual semantic synonym lookup for enum values (does NOT consume title range!).
        if matched.is_none() {
            if let Some((canonical, clue, conf)) = match_enum_synonym(&lower, allowed) {
                matched = Some((canonical, clue, (0, 0), conf));
            }
        }

        if let Some((canonical, clue, range, conf)) = matched {
            fields.insert((*field_name).clone(), HolmValue::Text(canonical));
            matched_tokens.push(QuickCaptureTokenMatch {
                field: (*field_name).clone(),
                matched_text: clue,
                unit_hint: Some("enum".to_string()),
                confidence: conf,
            });
            if range.1 > range.0 {
                used_ranges.push(range);
            }
        }
    }
}

fn match_enum_synonym(lower_input: &str, allowed: &[String]) -> Option<(String, String, f64)> {
    const GROUPS: &[(&[&str], &[&str])] = &[
        (
            &["rhythm", "作息与精力", "作息"],
            &[
                "作息", "起床", "睡眠", "早起", "晚睡", "精力", "节奏", "上午", "下午", "安静",
            ],
        ),
        (
            &["communication", "沟通方式", "沟通"],
            &[
                "沟通", "对话", "讨论", "反馈", "消息", "边界", "文字", "同步", "会议",
            ],
        ),
        (
            &["focus", "专注与工作", "专注"],
            &["专注", "深度工作", "打扰", "工作", "高效", "沉浸", "免打扰"],
        ),
        (
            &["recharge", "恢复与充电", "恢复"],
            &["恢复", "独处", "充电", "休息", "放松", "散步", "冥想"],
        ),
        (
            &["coffee", "咖啡", "饮品"],
            &[
                "美式",
                "拿铁",
                "浓缩",
                "卡布奇诺",
                "冷萃",
                "澳白",
                "摩卡",
                "手冲",
                "espresso",
                "americano",
                "latte",
                "cappuccino",
                "cold brew",
                "flat white",
                "mocha",
                "coffee",
            ],
        ),
        (
            &["tea", "茶"],
            &[
                "抹茶", "绿茶", "红茶", "乌龙", "奶茶", "普洱", "matcha", "oolong", "tea",
            ],
        ),
        (
            &["energy", "功能饮料"],
            &["红牛", "魔爪", "monster", "red bull", "energy drink"],
        ),
        (
            &["餐饮", "food", "dining", "meal"],
            &[
                "咖啡",
                "美式",
                "拿铁",
                "奶茶",
                "午饭",
                "午餐",
                "晚饭",
                "晚餐",
                "早饭",
                "早餐",
                "外卖",
                "饭",
                "火锅",
                "面",
                "coffee",
                "latte",
                "lunch",
                "dinner",
                "breakfast",
            ],
        ),
        (
            &["交通", "transport", "transit", "commute"],
            &[
                "地铁", "公交", "打车", "滴滴", "高铁", "火车", "机票", "加油", "uber", "taxi",
                "subway", "bus",
            ],
        ),
        (
            &["读书", "阅读", "reading", "read", "done", "已读", "完成"],
            &["读完", "看完", "finished", "read"],
        ),
        (
            &["expense", "支出"],
            &[
                "买了", "花了", "消费", "付了", "spent", "paid", "bought", "元", "¥", "$",
            ],
        ),
        (
            &["income", "收入"],
            &[
                "收到", "到账", "工资", "报销", "退款", "salary", "income", "earned", "refund",
            ],
        ),
        (
            &["娱乐", "entertainment"],
            &[
                "电影", "游戏", "演出", "订阅", "movie", "game", "netflix", "concert",
            ],
        ),
        (
            &["居家", "home", "housing", "生活"],
            &[
                "房租",
                "水电",
                "日用",
                "超市",
                "rent",
                "utility",
                "groceries",
            ],
        ),
    ];

    for (targets, clues) in GROUPS {
        let matched_allowed = allowed.iter().find(|val| {
            let vl = val.to_lowercase();
            targets.iter().any(|t| vl == *t)
        });
        let Some(canonical) = matched_allowed else {
            continue;
        };
        for clue in *clues {
            if lower_input.contains(clue) {
                return Some((canonical.clone(), (*clue).to_string(), 0.78));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Title Residual & Domain Inference
// ---------------------------------------------------------------------------

fn pick_primary_text_field<'a>(
    text_fields: &[(&'a String, &'a FieldSpec)],
) -> Option<(&'a String, &'a FieldSpec)> {
    const PRIORITY: &[&str] = &[
        "title", "drink", "habit", "book", "name", "item", "activity", "merchant", "label", "note",
    ];
    for key in PRIORITY {
        if let Some(pair) = text_fields.iter().find(|(name, _)| name.as_str() == *key) {
            return Some(*pair);
        }
    }
    text_fields
        .iter()
        .find(|(_, spec)| spec.required)
        .copied()
        .or_else(|| text_fields.first().copied())
}

fn build_residual_text(input: &str, used_ranges: &[(usize, usize)]) -> String {
    let mut keep = vec![true; input.len()];
    for &(start, end) in used_ranges {
        let s = start.min(input.len());
        let e = end.min(input.len());
        for byte_flag in &mut keep[s..e] {
            *byte_flag = false;
        }
    }
    let mut out = String::with_capacity(input.len());
    for (idx, ch) in input.char_indices() {
        let ok = keep.get(idx).copied().unwrap_or(false);
        if ok {
            out.push(ch);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

fn cleanup_title_text(raw: &str) -> String {
    let mut s = raw
        .trim()
        .trim_matches(|c: char| {
            matches!(
                c,
                ',' | '，' | '.' | '。' | ';' | '；' | ':' | '：' | '-' | '/' | '、' | '·'
            )
        })
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    // Strip conversational Chinese lead-in verbs so "刚喝了杯冰美式" -> "冰美式".
    const CN_PREFIXES: &[&str] = &[
        "刚刚喝了一杯",
        "刚喝了一杯",
        "刚喝了杯",
        "喝了一杯",
        "喝了杯",
        "喝了",
        "刚刚吃了",
        "刚吃了",
        "吃了",
        "刚刚买了",
        "刚买了",
        "买了",
        "花了",
        "读完了",
        "读完",
        "看完了",
        "看完",
        "记录了",
        "记录",
        "打卡了",
        "打卡",
        "跑了",
    ];
    let mut stripped_run = false;
    for prefix in CN_PREFIXES {
        if let Some(rest) = s.strip_prefix(prefix) {
            if *prefix == "跑了" {
                stripped_run = true;
            }
            s = rest.trim().to_string();
            break;
        }
    }
    if stripped_run && s.is_empty() {
        return "跑步".to_string();
    }
    s.trim_matches(|c: char| matches!(c, ',' | '，' | '。' | '、' | '-' | ':'))
        .trim()
        .to_string()
}

fn infer_caffeine_mg_if_missing(
    input: &str,
    number_fields: &[(&String, &FieldSpec)],
    fields: &mut BTreeMap<String, HolmValue>,
    matched_tokens: &mut Vec<QuickCaptureTokenMatch>,
    warnings: &mut Vec<String>,
) {
    let Some((mg_field, _)) = number_fields
        .iter()
        .find(|(name, _)| matches!(name.to_lowercase().as_str(), "mg" | "caffeine"))
    else {
        return;
    };
    if fields.contains_key(*mg_field) {
        return;
    }
    let lower = input.to_lowercase();
    const DRINK_DEFAULTS: &[(&[&str], i64, &str)] = &[
        (&["双份浓缩", "double espresso", "doppio"], 150, "双份浓缩"),
        (&["浓缩", "espresso"], 75, "浓缩咖啡"),
        (&["冷萃", "cold brew"], 200, "冷萃咖啡"),
        (&["冰美式", "美式", "americano"], 150, "美式咖啡"),
        (&["手冲", "pour over"], 140, "手冲咖啡"),
        (
            &[
                "拿铁",
                "latte",
                "澳白",
                "flat white",
                "卡布奇诺",
                "cappuccino",
            ],
            100,
            "拿铁",
        ),
        (&["抹茶", "matcha"], 60, "抹茶"),
        (&["红牛", "red bull"], 80, "红牛"),
    ];
    for (clues, mg, label) in DRINK_DEFAULTS {
        if clues.iter().any(|c| lower.contains(c)) {
            fields.insert((*mg_field).clone(), HolmValue::Int(*mg));
            matched_tokens.push(QuickCaptureTokenMatch {
                field: (*mg_field).clone(),
                matched_text: format!("约 {mg}mg（{label}）"),
                unit_hint: Some("estimated_mg".to_string()),
                confidence: 0.68,
            });
            warnings.push(format!(
                "未填写具体毫克数，已按常见「{label}」估算为 {mg}mg，可随时调整"
            ));
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// Confidence & Helpers
// ---------------------------------------------------------------------------

fn collect_missing_required(
    entity_spec: &EntitySpec,
    fields: &BTreeMap<String, HolmValue>,
) -> Vec<String> {
    entity_spec
        .fields
        .iter()
        .filter(|(name, spec)| {
            spec.deprecated_at.is_none()
                && !spec.system
                && spec.required
                && spec.default.is_none()
                && spec.field_type != FieldType::Timestamp
                && !fields.contains_key(*name)
        })
        .map(|(name, _)| name.clone())
        .collect()
}

fn compute_draft_confidence(
    active_fields: &[(&String, &FieldSpec)],
    matched_tokens: &[QuickCaptureTokenMatch],
    missing_required: &[String],
    has_warnings: bool,
) -> f64 {
    if matched_tokens.is_empty() {
        return 0.0;
    }
    let avg_token =
        matched_tokens.iter().map(|t| t.confidence).sum::<f64>() / matched_tokens.len() as f64;
    let total_req = active_fields
        .iter()
        .filter(|(_, s)| s.required && s.default.is_none())
        .count()
        .max(1);
    let penalty = (missing_required.len() as f64 / total_req as f64) * 0.45
        + if has_warnings { 0.06 } else { 0.0 };
    (avg_token - penalty).clamp(0.1, 0.99)
}

fn friendly_validation_error(err: &RuntimeError, spec: &FieldSpec) -> String {
    match err {
        RuntimeError::MissingRequiredField { .. } => "缺少必填项".to_string(),
        RuntimeError::FieldTypeMismatch { expected, .. } => match *expected {
            "number" => "请输入有效数字".to_string(),
            "bool" => "需要填写是或否".to_string(),
            "timestamp" => "时间格式无效".to_string(),
            "enum" => "请选择列表中的有效选项".to_string(),
            _ => "格式不正确".to_string(),
        },
        RuntimeError::ConstraintViolation { code, message, .. } => match *code {
            "enum_mismatch" => {
                if let Some(allowed) = &spec.enum_values {
                    let preview = if allowed.len() > 6 {
                        format!("{} 等 {} 项", allowed[..6].join("、"), allowed.len())
                    } else {
                        allowed.join("、")
                    };
                    format!("不在可选范围内（可选：{preview}）")
                } else {
                    "选项不合法".to_string()
                }
            }
            "below_min" => format!("数值不能小于最小限制（{message}）"),
            "above_max" => format!("数值不能超过最大限制（{message}）"),
            "non_finite_float" => "数字无效".to_string(),
            _ => message.clone(),
        },
        other => other.to_string(),
    }
}

fn is_rating_field(name: &str) -> bool {
    contains_any(&name.to_lowercase(), &["rating", "score", "star", "grade"])
}

fn is_duration_field(name: &str) -> bool {
    contains_any(
        &name.to_lowercase(),
        &["duration", "min", "minute", "elapsed"],
    )
}

fn is_title_like_field(name: &str) -> bool {
    contains_any(
        &name.to_lowercase(),
        &[
            "title", "drink", "habit", "name", "item", "activity", "book",
        ],
    )
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn unit_label_for_field_spec(
    field: &str,
    spec: Option<&FieldSpec>,
) -> Option<(&'static str, &'static str)> {
    let lower = field.to_lowercase();
    let is_small_rating_scale = spec
        .and_then(|s| s.max)
        .is_some_and(|m| m.is_finite() && m <= 10.0);
    if contains_any(&lower, &["mg", "caffeine"]) {
        Some(("mg", "mg"))
    } else if contains_any(&lower, &["ml", "volume"]) {
        Some(("ml", "ml"))
    } else if contains_any(&lower, &["km", "distance"]) {
        Some((" 公里", " km"))
    } else if contains_any(&lower, &["duration", "min"]) {
        Some((" 分钟", " min"))
    } else if contains_any(&lower, &["page"]) {
        Some((" 页", " pages"))
    } else if contains_any(&lower, &["amount", "price", "budget"])
        || (contains_any(&lower, &["cost"]) && !is_small_rating_scale)
    {
        Some((" 元", ""))
    } else {
        None
    }
}

fn human_field_label(field: &str) -> (&'static str, &'static str) {
    let lower = field.to_lowercase();
    match lower.as_str() {
        "checked_at" | "checkin_at" => ("打卡时间", "Check-in Time"),
        "spent_at" | "paid_at" => ("消费时间", "Spent At"),
        "taken_at" | "drank_at" => ("饮用时间", "Time"),
        "logged_at" | "recorded_at" | "created_at" | "updated_at" | "date" | "day" => {
            ("时间", "Time")
        }
        "duration_min" | "duration_minutes" | "minutes" | "duration" | "elapsed_min" => {
            ("时长(分钟)", "Duration (min)")
        }
        "amount" | "price" | "fee" | "money" | "total" | "budget" => ("金额", "Amount"),
        "cost" => ("投入成本", "Cost"),
        "effort" => ("投入成本", "Effort"),
        "impact" => ("影响力", "Impact"),
        "priority" => ("优先级", "Priority"),
        "urgency" => ("紧迫度", "Urgency"),
        "importance" => ("重要度", "Importance"),
        "mg" | "caffeine_mg" | "dose_mg" => ("咖啡因(mg)", "Caffeine (mg)"),
        "ml" | "volume_ml" | "size_ml" => ("容量(ml)", "Volume (ml)"),
        "habit" => ("习惯", "Habit"),
        "drink" | "beverage" => ("饮品", "Drink"),
        "title" | "item" | "activity" => ("标题", "Title"),
        "name" => ("名称", "Name"),
        "book" => ("书名", "Book"),
        "album" => ("专辑", "Album"),
        "artist" => ("歌手/作者", "Artist"),
        "category" | "cat" => ("分类", "Category"),
        "kind" | "type" => ("类型", "Type"),
        "status" | "state" => ("状态", "Status"),
        "rating" | "stars" => ("评分", "Rating"),
        "mood_score" => ("心情分", "Mood"),
        "score" => ("分数", "Score"),
        "progress" => ("进度", "Progress"),
        "pages" | "page" | "page_count" => ("页数", "Pages"),
        "distance_km" | "km" | "distance" => ("距离(km)", "Distance (km)"),
        "calories" | "kcal" => ("热量(kcal)", "Calories"),
        "note" | "notes" | "memo" | "remark" | "comment" => ("备注", "Note"),
        "summary" | "description" | "desc" => ("描述", "Description"),
        "tags" | "tag" => ("标签", "Tags"),
        "completed" | "done" | "is_done" => ("已完成", "Done"),
        _ => {
            if contains_any(&lower, &["mg", "caffeine"]) {
                ("咖啡因(mg)", "Caffeine (mg)")
            } else if contains_any(&lower, &["amount", "price", "cost"]) {
                ("金额", "Amount")
            } else if contains_any(&lower, &["duration", "min"]) {
                ("时长", "Duration")
            } else if contains_any(&lower, &["km", "distance"]) {
                ("距离", "Distance")
            } else if contains_any(&lower, &["page"]) {
                ("页数", "Pages")
            } else if lower.ends_with("_at") || lower.contains("date") || lower.contains("time") {
                ("时间", "Time")
            } else if contains_any(&lower, &["note", "memo"]) {
                ("备注", "Note")
            } else {
                ("内容", "Value")
            }
        }
    }
}

/// Converts non-CJK snake_case labels (e.g. `custom_field`) into readable Title Case
/// (`Custom Field`) while leaving already-humanized phrases untouched.
fn title_case_snake_en(raw: &str) -> String {
    if raw.contains('_')
        && !raw.contains(' ')
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        let titled = raw
            .split(['_', '-'])
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => {
                        let mut word = String::with_capacity(part.len());
                        word.push(first.to_ascii_uppercase());
                        word.push_str(&chars.as_str().to_ascii_lowercase());
                        word
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        if !titled.is_empty() {
            return titled;
        }
    }
    raw.to_string()
}

/// Builds bilingual `(zh, en)` human-readable field label maps for every active field in
/// `entity_spec`. Explicit `form_labels` override the built-in Chinese dictionary when present
/// (and override English only when the form label contains no CJK characters).
#[must_use]
pub fn build_default_field_labels_bilingual(
    entity_spec: &EntitySpec,
    form_labels: &BTreeMap<String, String>,
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let mut zh_labels = BTreeMap::new();
    let mut en_labels = BTreeMap::new();
    for (field_name, spec) in &entity_spec.fields {
        if spec.deprecated_at.is_some() || spec.system {
            continue;
        }
        let (zh_fallback, en_fallback) = human_field_label(field_name);
        let default_en = if en_fallback == "Value" && field_name.contains('_') {
            title_case_snake_en(field_name)
        } else {
            en_fallback.to_string()
        };
        if let Some(form_label) = form_labels.get(field_name) {
            let trimmed = form_label.trim();
            if !trimmed.is_empty() {
                let has_cjk = trimmed
                    .chars()
                    .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
                if has_cjk {
                    zh_labels.insert(field_name.clone(), trimmed.to_string());
                    en_labels.insert(field_name.clone(), default_en);
                } else {
                    zh_labels.insert(field_name.clone(), zh_fallback.to_string());
                    en_labels.insert(field_name.clone(), title_case_snake_en(trimmed));
                }
                continue;
            }
        }
        zh_labels.insert(field_name.clone(), zh_fallback.to_string());
        en_labels.insert(field_name.clone(), default_en);
    }
    (zh_labels, en_labels)
}

/// Builds a map of human-readable Chinese field labels for every active field in `entity_spec`.
/// Priority: explicit `form_labels` (from the island's create form) > built-in friendly dictionary.
#[must_use]
pub fn build_default_field_labels(
    entity_spec: &EntitySpec,
    form_labels: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    build_default_field_labels_bilingual(entity_spec, form_labels).0
}

fn extract_explicit_note(
    input: &str,
    used_ranges: &[(usize, usize)],
) -> Option<(String, (usize, usize))> {
    let lower = input.to_lowercase();
    for marker in ["备注：", "备注:", "note:", "note：", "memo:", "memo："] {
        if let Some(pos) = find_keyword_ci(input, &lower, marker) {
            let start = pos;
            let content_start = pos + marker.len();
            if overlaps(used_ranges, start, content_start) {
                continue;
            }
            let content = input[content_start..].trim().to_string();
            if !content.is_empty() {
                return Some((content, (start, input.len())));
            }
        }
    }
    None
}

fn detect_domain_mismatch(
    input: &str,
    active_fields: &[(&String, &FieldSpec)],
    matched_tokens: &[QuickCaptureTokenMatch],
) -> Option<String> {
    let lower = input.to_lowercase();
    let has_money_or_dining_cue = contains_any(
        &lower,
        &[
            "火锅",
            "烧烤",
            "午饭",
            "午餐",
            "晚饭",
            "晚餐",
            "早饭",
            "早餐",
            "夜宵",
            "外卖",
            "聚餐",
            "买菜",
            "消费",
            "花了",
            "买了",
            "付款",
            "报销",
            "元",
            "块",
            "¥",
            "￥",
            "$",
            "rmb",
            "cny",
            "usd",
            "lunch",
            "dinner",
            "breakfast",
            "hotpot",
            "spent",
            "paid",
            "bought",
            "takeout",
        ],
    );
    let has_currency_field = active_fields.iter().any(|(name, _)| {
        let l = name.to_lowercase();
        contains_any(
            &l,
            &[
                "amount", "price", "cost", "fee", "money", "spend", "expense", "total",
            ],
        )
    });
    let looks_like_fitness_or_habit = active_fields.iter().any(|(name, _)| {
        let l = name.to_lowercase();
        contains_any(
            &l,
            &[
                "habit", "duration", "reps", "sets", "workout", "exercise", "distance", "km",
                "pages",
            ],
        )
    });
    let bare_number_assigned_to_duration = matched_tokens.iter().any(|t| {
        let l = t.field.to_lowercase();
        t.unit_hint.is_none() && contains_any(&l, &["duration", "min", "minute", "km", "page"])
    });

    if has_money_or_dining_cue
        && !has_currency_field
        && (looks_like_fitness_or_habit || bare_number_assigned_to_duration)
    {
        return Some(
            "这段内容更像餐饮或消费记录，建议改记到记账小岛或点 AI 语义解析。".to_string(),
        );
    }
    None
}

fn format_compact_number(val: f64) -> String {
    if (val - val.round()).abs() < 0.05 {
        format!("{:.0}", val.round())
    } else {
        format!("{val:.1}")
    }
}

fn slugify_ascii(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == '_' || ch == '-' || ch == ' ') && !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "island".to_string()
    } else {
        trimmed
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// Lightweight local privacy guard mirroring `holm-storage::memory` rules (zero PII / secrets).
fn looks_sensitive(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_live_",
        "ghp_",
        "gho_",
        "akia",
        "aiza",
        "bearer ",
        "xoxb-",
        "xoxp-",
        "hf_",
        "eyj",
        "-----begin ",
        "token=",
        "api_key=",
        "apikey=",
    ];
    if PREFIXES.iter().any(|p| lower.contains(p)) {
        return true;
    }
    if text.contains('@')
        && text
            .split_whitespace()
            .any(|t| t.contains('@') && t.contains('.'))
    {
        return true;
    }
    let mut run = 0usize;
    for b in text.bytes() {
        if b.is_ascii_digit() {
            run += 1;
            if run >= 8 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const NOW_MS: i64 = 1_797_739_200_000; // 2026-12-20 12:00:00 +08:00
    const TZ_UTC8: i32 = 8 * 3600;

    fn field(field_type: FieldType, required: bool) -> FieldSpec {
        FieldSpec {
            field_type,
            required,
            default: None,
            min: None,
            max: None,
            enum_values: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        }
    }

    fn caffeine_spec() -> EntitySpec {
        let mut fields = BTreeMap::new();
        fields.insert("drink".to_string(), field(FieldType::Text, true));
        let mut mg = field(FieldType::Number, true);
        mg.min = Some(1.0);
        mg.max = Some(1200.0);
        fields.insert("mg".to_string(), mg);
        fields.insert("size_ml".to_string(), field(FieldType::Number, false));
        let mut cat = field(FieldType::Enum, false);
        cat.enum_values = Some(vec![
            "coffee".to_string(),
            "tea".to_string(),
            "energy".to_string(),
        ]);
        fields.insert("category".to_string(), cat);
        fields.insert("taken_at".to_string(), field(FieldType::Timestamp, true));
        EntitySpec {
            label: Some("咖啡因记录".to_string()),
            fields,
        }
    }

    fn ledger_spec() -> EntitySpec {
        let mut fields = BTreeMap::new();
        fields.insert("title".to_string(), field(FieldType::Text, true));
        let mut amount = field(FieldType::Number, true);
        amount.min = Some(0.01);
        amount.max = Some(1_000_000.0);
        fields.insert("amount".to_string(), amount);
        let mut cat = field(FieldType::Enum, false);
        cat.enum_values = Some(vec![
            "餐饮".to_string(),
            "交通".to_string(),
            "娱乐".to_string(),
            "居家".to_string(),
            "其他".to_string(),
        ]);
        fields.insert("category".to_string(), cat);
        fields.insert("occurred_at".to_string(), field(FieldType::Timestamp, true));
        EntitySpec {
            label: Some("账目".to_string()),
            fields,
        }
    }

    fn run_spec() -> EntitySpec {
        let mut fields = BTreeMap::new();
        fields.insert("activity".to_string(), field(FieldType::Text, true));
        fields.insert("distance_km".to_string(), field(FieldType::Number, true));
        fields.insert("duration_min".to_string(), field(FieldType::Number, false));
        fields.insert("completed".to_string(), field(FieldType::Bool, false));
        fields.insert("logged_at".to_string(), field(FieldType::Timestamp, true));
        EntitySpec {
            label: Some("运动记录".to_string()),
            fields,
        }
    }

    fn book_spec() -> EntitySpec {
        let mut fields = BTreeMap::new();
        fields.insert("title".to_string(), field(FieldType::Text, true));
        fields.insert("pages".to_string(), field(FieldType::Number, true));
        let mut rating = field(FieldType::Number, false);
        rating.min = Some(1.0);
        rating.max = Some(5.0);
        fields.insert("rating".to_string(), rating);
        let mut status = field(FieldType::Enum, false);
        status.enum_values = Some(vec![
            "想读".to_string(),
            "在读".to_string(),
            "已读".to_string(),
        ]);
        fields.insert("status".to_string(), status);
        fields.insert("logged_at".to_string(), field(FieldType::Timestamp, true));
        EntitySpec {
            label: Some("阅读记录".to_string()),
            fields,
        }
    }

    #[test]
    fn parses_chinese_coffee_expense_with_currency_and_category() {
        let draft = parse_quick_capture(
            "transaction",
            &ledger_spec(),
            "刚喝了杯冰美式 32 元",
            NOW_MS,
            TZ_UTC8,
        );
        assert_eq!(
            draft.fields.get("title"),
            Some(&HolmValue::Text("冰美式".to_string()))
        );
        assert_eq!(draft.fields.get("amount"), Some(&HolmValue::Int(32)));
        assert_eq!(
            draft.fields.get("category"),
            Some(&HolmValue::Text("餐饮".to_string()))
        );
        assert!(draft.missing_required.is_empty());
        assert!(draft.confidence >= 0.75);
        assert!(draft.latency_us < 5_000);
    }

    #[test]
    fn parses_english_caffeine_with_mg_and_ml_units() {
        let draft = parse_quick_capture(
            "entry",
            &caffeine_spec(),
            "Iced latte 120mg 350ml",
            NOW_MS,
            TZ_UTC8,
        );
        assert_eq!(
            draft.fields.get("drink"),
            Some(&HolmValue::Text("Iced latte".to_string()))
        );
        assert_eq!(draft.fields.get("mg"), Some(&HolmValue::Int(120)));
        assert_eq!(draft.fields.get("size_ml"), Some(&HolmValue::Int(350)));
        assert_eq!(
            draft.fields.get("category"),
            Some(&HolmValue::Text("coffee".to_string()))
        );
        assert!(draft.missing_required.is_empty());
        assert!(draft.warnings.is_empty());
    }

    #[test]
    fn parses_running_distance_and_duration() {
        let draft = parse_quick_capture(
            "workout",
            &run_spec(),
            "跑了 5.2 公里 28 分钟 已完成",
            NOW_MS,
            TZ_UTC8,
        );
        assert_eq!(
            draft.fields.get("distance_km"),
            Some(&HolmValue::Float(5.2))
        );
        assert_eq!(draft.fields.get("duration_min"), Some(&HolmValue::Int(28)));
        assert_eq!(draft.fields.get("completed"), Some(&HolmValue::Bool(true)));
        assert_eq!(
            draft.fields.get("activity"),
            Some(&HolmValue::Text("跑步".to_string()))
        );
        assert!(draft.missing_required.is_empty());
    }

    #[test]
    fn parses_reading_pages_rating_and_status() {
        let draft = parse_quick_capture(
            "book",
            &book_spec(),
            "读完小王子 96 页 5 分",
            NOW_MS,
            TZ_UTC8,
        );
        assert_eq!(
            draft.fields.get("title"),
            Some(&HolmValue::Text("小王子".to_string()))
        );
        assert_eq!(draft.fields.get("pages"), Some(&HolmValue::Int(96)));
        assert_eq!(draft.fields.get("rating"), Some(&HolmValue::Int(5)));
        assert_eq!(
            draft.fields.get("status"),
            Some(&HolmValue::Text("已读".to_string()))
        );
        assert!(draft.missing_required.is_empty());
    }

    #[test]
    fn infers_caffeine_mg_with_warning_when_omitted() {
        let draft =
            parse_quick_capture("entry", &caffeine_spec(), "刚喝了杯冰美式", NOW_MS, TZ_UTC8);
        assert_eq!(draft.fields.get("mg"), Some(&HolmValue::Int(150)));
        assert!(!draft.warnings.is_empty());
        assert!(draft.missing_required.is_empty());
    }

    #[test]
    fn parses_relative_yesterday_afternoon_timestamp() {
        let draft = parse_quick_capture(
            "transaction",
            &ledger_spec(),
            "昨天下午 3 点半买书 $18.50",
            NOW_MS,
            TZ_UTC8,
        );
        assert_eq!(draft.fields.get("amount"), Some(&HolmValue::Float(18.5)));
        let ts = match draft.fields.get("occurred_at") {
            Some(HolmValue::TimestampMs(v)) => *v,
            other => panic!("expected timestamp, got {other:?}"),
        };
        let offset = FixedOffset::east_opt(TZ_UTC8).unwrap();
        let dt = offset.timestamp_millis_opt(ts).unwrap();
        assert_eq!(dt.day(), 19);
        assert_eq!(dt.hour(), 15);
        assert_eq!(dt.minute(), 30);
    }

    #[test]
    fn validator_rejects_hallucinated_fields_out_of_range_and_bad_enums() {
        let mut draft = BTreeMap::new();
        draft.insert("drink".to_string(), HolmValue::Text("Espresso".to_string()));
        draft.insert("mg".to_string(), HolmValue::Int(9999)); // exceeds max 1200
        draft.insert("category".to_string(), HolmValue::Text("soda".to_string())); // not in enum
        draft.insert(
            "secret_field".to_string(),
            HolmValue::Text("oops".to_string()),
        );

        let res = validate_quick_capture_draft("entry", &caffeine_spec(), &draft, NOW_MS, TZ_UTC8);
        assert!(!res.valid);
        assert!(res.field_errors.contains_key("mg"));
        assert!(res.field_errors.contains_key("category"));
        assert!(res.field_errors.contains_key("secret_field"));
    }

    #[test]
    fn validator_accepts_case_insensitive_enum_and_defaults_required_timestamp() {
        let mut draft = BTreeMap::new();
        draft.insert(
            "drink".to_string(),
            HolmValue::Text("  Matcha  ".to_string()),
        );
        draft.insert("mg".to_string(), HolmValue::Text("60".to_string()));
        draft.insert("category".to_string(), HolmValue::Text("TEA".to_string()));

        let res = validate_quick_capture_draft("entry", &caffeine_spec(), &draft, NOW_MS, TZ_UTC8);
        assert!(res.valid, "errors: {:?}", res.field_errors);
        assert_eq!(
            res.sanitized_fields.get("drink"),
            Some(&HolmValue::Text("Matcha".to_string()))
        );
        assert_eq!(res.sanitized_fields.get("mg"), Some(&HolmValue::Int(60)));
        assert_eq!(
            res.sanitized_fields.get("category"),
            Some(&HolmValue::Text("tea".to_string()))
        );
        assert_eq!(
            res.sanitized_fields.get("taken_at"),
            Some(&HolmValue::TimestampMs(NOW_MS))
        );
        assert!(res.defaulted_fields.contains(&"taken_at".to_string()));
    }

    #[test]
    fn empty_input_reports_missing_required_fields() {
        let draft = parse_quick_capture("entry", &caffeine_spec(), "   ", NOW_MS, TZ_UTC8);
        assert_eq!(draft.confidence, 0.0);
        assert!(draft.missing_required.contains(&"drink".to_string()));
        assert!(draft.missing_required.contains(&"mg".to_string()));
    }

    #[test]
    fn extracts_memory_candidates_and_filters_sensitive_values() {
        let mut entity_specs = BTreeMap::new();
        entity_specs.insert("entry".to_string(), caffeine_spec());
        let samples = vec![
            LocalRecordSample {
                entity: "entry".to_string(),
                fields: BTreeMap::from([
                    ("drink".to_string(), HolmValue::Text("美式咖啡".to_string())),
                    ("mg".to_string(), HolmValue::Int(150)),
                    (
                        "category".to_string(),
                        HolmValue::Text("coffee".to_string()),
                    ),
                ]),
                created_at_ms: NOW_MS - 3 * 3_600_000, // 09:00
            },
            LocalRecordSample {
                entity: "entry".to_string(),
                fields: BTreeMap::from([
                    ("drink".to_string(), HolmValue::Text("美式咖啡".to_string())),
                    ("mg".to_string(), HolmValue::Int(140)),
                    (
                        "category".to_string(),
                        HolmValue::Text("coffee".to_string()),
                    ),
                ]),
                created_at_ms: NOW_MS - 2 * 3_600_000, // 10:00
            },
            LocalRecordSample {
                entity: "entry".to_string(),
                fields: BTreeMap::from([
                    (
                        "drink".to_string(),
                        HolmValue::Text("sk-secret123456789".to_string()),
                    ),
                    ("mg".to_string(), HolmValue::Int(160)),
                    (
                        "category".to_string(),
                        HolmValue::Text("coffee".to_string()),
                    ),
                ]),
                created_at_ms: NOW_MS - 3_600_000, // 11:00
            },
        ];

        let candidates = extract_offline_memory_candidates(
            "caffeine_tracker",
            "咖啡因雷达",
            &entity_specs,
            &samples,
            TZ_UTC8,
            5,
        );
        assert!(!candidates.is_empty());
        assert!(candidates
            .iter()
            .all(|c| !c.content_zh.contains("sk-") && !c.content_en.contains("sk-")));
        assert!(candidates
            .iter()
            .any(|c| c.category == OfflineMemoryCategory::UnitThreshold));
        assert!(candidates.iter().any(|c| c.content_zh.contains("上午")));
    }

    #[test]
    fn parse_completes_under_5ms() {
        let start = Instant::now();
        for _ in 0..20 {
            let _ = parse_quick_capture(
                "transaction",
                &ledger_spec(),
                "昨天下午 3 点半买咖啡 ¥32.50 餐饮",
                NOW_MS,
                TZ_UTC8,
            );
        }
        let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / 20.0;
        assert!(avg_ms < 5.0, "expected avg parse < 5ms, got {avg_ms:.3}ms");
    }

    #[test]
    fn field_labels_hide_empty_note_extract_note_and_detect_domain_mismatch() {
        let mut fields = BTreeMap::new();
        fields.insert(
            "habit".to_string(),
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
            "duration_min".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: false,
                default: None,
                min: Some(1.0),
                max: Some(600.0),
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "checked_at".to_string(),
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
        fields.insert(
            "note".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: false,
                default: Some(HolmValue::Text(String::new())),
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        let habit_spec = EntitySpec {
            label: Some("习惯打卡".to_string()),
            fields,
        };

        // Empty default `note` must not appear; friendly labels must be populated.
        let workout = parse_quick_capture(
            "habits",
            &habit_spec,
            "昨晚 力量训练 45 分钟 备注：状态不错",
            NOW_MS,
            TZ_UTC8,
        );
        assert_eq!(
            workout.field_labels.get("checked_at").map(String::as_str),
            Some("打卡时间")
        );
        assert_eq!(
            workout.field_labels.get("duration_min").map(String::as_str),
            Some("时长(分钟)")
        );
        assert_eq!(
            workout.field_labels.get("habit").map(String::as_str),
            Some("习惯")
        );
        assert_eq!(
            workout.fields.get("duration_min"),
            Some(&HolmValue::Int(45))
        );
        assert_eq!(
            workout.fields.get("note"),
            Some(&HolmValue::Text("状态不错".to_string()))
        );

        // Empty note is stripped even when schema has default "".
        let no_note = parse_quick_capture("habits", &habit_spec, "晨跑 30 分钟", NOW_MS, TZ_UTC8);
        assert!(!no_note.fields.contains_key("note"));

        // Semantic mismatch: "火锅 100" inside habit/workout island lowers confidence & warns.
        let mismatch = parse_quick_capture("habits", &habit_spec, "火锅 100", NOW_MS, TZ_UTC8);
        assert!(
            mismatch.confidence <= 0.40,
            "expected low confidence, got {}",
            mismatch.confidence
        );
        assert!(mismatch
            .warnings
            .iter()
            .any(|w| w.contains("餐饮") || w.contains("消费")));
        assert!(!mismatch.fields.contains_key("note"));

        // Form labels override built-in dictionary.
        let mut form_labels = BTreeMap::new();
        form_labels.insert("duration_min".to_string(), "训练时长".to_string());
        let merged = build_default_field_labels(&habit_spec, &form_labels);
        assert_eq!(
            merged.get("duration_min").map(String::as_str),
            Some("训练时长")
        );
    }

    #[test]
    fn prompt_memory_extraction_auto_slug_and_category_inference() {
        let extracted = extract_memory_candidates_from_prompt(
            "帮我新建阅读岛，以后偏好建筑蓝图，金额用人民币元，紧凑双列",
        );
        assert!(extracted
            .iter()
            .any(|c| c.key_slug == "pref_theme_blueprint_arch"));
        assert!(extracted
            .iter()
            .any(|c| c.key_slug == "pref_unit_currency_cny"));
        assert!(extracted
            .iter()
            .any(|c| c.key_slug == "pref_layout_compact_2col"));
        assert!(extracted.iter().all(|c| c.reason_zh == "来自塑形对话"));

        // Explicit habit clause fallback
        let custom = extract_memory_candidates_from_prompt("我习惯每周一复盘工作进度。");
        assert_eq!(custom.len(), 1);
        assert!(custom[0].key_slug.starts_with("pref_"));
        assert!(custom[0].content_zh.contains("每周一复盘"));

        // Secret/PII prompt must produce zero candidates
        let fake_secret = format!("以后默认用 {}00000000000000000000", "sk-");
        assert!(extract_memory_candidates_from_prompt(&fake_secret).is_empty());

        // Stable auto slug without user input
        let cat = infer_memory_category("默认用建筑蓝图风格");
        assert_eq!(cat, OfflineMemoryCategory::StyleLayout);
        let slug1 = auto_memory_key_slug(cat, "默认用建筑蓝图风格");
        let slug2 = auto_memory_key_slug(cat, " 默认用建筑蓝图风格。");
        assert_eq!(slug1, slug2);
        assert!(slug1.starts_with("style_"));
        assert!(slug1.len() <= MAX_MEMORY_CANDIDATE_SLUG_CHARS);
        assert_eq!(
            infer_memory_category("金额用人民币元"),
            OfflineMemoryCategory::UnitThreshold
        );

        // Compound prompt keeps BOTH theme preference AND custom habit clause!
        let compound =
            extract_memory_candidates_from_prompt("偏好赛博遥测风格，我习惯每周五晚整理复盘笔记。");
        assert!(compound
            .iter()
            .any(|c| c.key_slug == "pref_theme_cyber_telemetry"));
        assert!(compound
            .iter()
            .any(|c| c.content_zh.contains("每周五晚整理复盘笔记")));

        // Verify all 12 canonical ThemeStyle slugs resolve via prompt extractor.
        let theme_probes = [
            ("native theme", "pref_theme_native"),
            ("纸本杂志", "pref_theme_editorial_paper"),
            ("瑞士粗野", "pref_theme_swiss_brutal"),
            ("赛博遥测", "pref_theme_cyber_telemetry"),
            ("便当玻璃", "pref_theme_bento_glass"),
            ("墨水屏", "pref_theme_eink_mono"),
            ("和纸手账", "pref_theme_washi_journal"),
            ("复古掌机", "pref_theme_retro_arcade"),
            ("胶片暗房", "pref_theme_film_studio"),
            ("森系茶室", "pref_theme_botanical_zen"),
            ("建筑蓝图", "pref_theme_blueprint_arch"),
            ("暖陶手作", "pref_theme_warm_clay"),
        ];
        for (phrase, expected_slug) in theme_probes {
            let got = extract_memory_candidates_from_prompt(phrase);
            assert!(
                got.iter().any(|c| c.key_slug == expected_slug),
                "missing {expected_slug} for phrase {phrase}: {got:?}"
            );
        }

        // Bilingual field labels never leak Chinese into English map.
        let mut fields = BTreeMap::new();
        fields.insert(
            "duration_min".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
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
            "custom_field".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: false,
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
            "snake_from_form".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: false,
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
        let spec = EntitySpec {
            label: None,
            fields,
        };
        let mut form_labels = BTreeMap::new();
        form_labels.insert("duration_min".to_string(), "训练时长".to_string());
        form_labels.insert("snake_from_form".to_string(), "focus_score_tag".to_string());
        let (zh_map, en_map) = build_default_field_labels_bilingual(&spec, &form_labels);
        assert_eq!(
            zh_map.get("duration_min").map(String::as_str),
            Some("训练时长")
        );
        assert_eq!(
            en_map.get("duration_min").map(String::as_str),
            Some("Duration (min)")
        );
        assert_eq!(
            en_map.get("custom_field").map(String::as_str),
            Some("Custom Field")
        );
        assert_eq!(
            en_map.get("snake_from_form").map(String::as_str),
            Some("Focus Score Tag")
        );

        // Rating-scale `cost` (max <= 10) must never carry currency unit "元",
        // and `impact` must never fall back to generic "内容".
        let mut p_fields = BTreeMap::new();
        p_fields.insert(
            "cost".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: false,
                default: None,
                min: Some(1.0),
                max: Some(10.0),
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        p_fields.insert(
            "impact".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: false,
                default: None,
                min: Some(1.0),
                max: Some(10.0),
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        let mut entity_specs = BTreeMap::new();
        entity_specs.insert(
            "project".to_string(),
            EntitySpec {
                label: None,
                fields: p_fields,
            },
        );
        let mut p_form_labels = BTreeMap::new();
        p_form_labels.insert("cost".to_string(), "投入成本（1-10）".to_string());
        let samples: Vec<LocalRecordSample> = [4_i64, 6, 8]
            .into_iter()
            .enumerate()
            .map(|(i, v)| {
                let mut m = BTreeMap::new();
                m.insert("cost".to_string(), HolmValue::Int(v));
                m.insert("impact".to_string(), HolmValue::Int(v));
                LocalRecordSample {
                    entity: "project".to_string(),
                    fields: m,
                    created_at_ms: 1_700_000_000_000 + i as i64 * 1000,
                }
            })
            .collect();
        let mem_cands = extract_offline_memory_candidates_with_labels(
            "creative_studio",
            "全能创意工作室",
            &entity_specs,
            &p_form_labels,
            &samples,
            28_800,
            6,
        );
        let cost_cand = mem_cands
            .iter()
            .find(|c| c.key_slug.ends_with("_unit_cost"))
            .expect("cost candidate");
        assert!(cost_cand.content_zh.contains("投入成本（1-10）"));
        assert!(!cost_cand.content_zh.contains("元"));
        assert!(!cost_cand.content_zh.contains("金额"));
        let impact_cand = mem_cands
            .iter()
            .find(|c| c.key_slug.ends_with("_unit_impact"))
            .expect("impact candidate");
        assert!(impact_cand.content_zh.contains("影响力"));
        assert!(!impact_cand.content_zh.contains("内容"));
    }
}
