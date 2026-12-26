//! Smart Form Fill contract for Holm v0.5.0 (Design v3 §3.6).
//!
//! Purely synchronous, zero-network, never auto-submits, never reads clipboard.
//! Preserves non-empty manual fields silently (`Manual`), marks `Extracted` vs `Estimated`,
//! clamps numeric values and quick-adjustment suggestions against schema `min`/`max`, and
//! leaves the single optional self-heal retry to the host layer (`HolmAgentCore`).

use std::collections::BTreeMap;

use holm_ir::{EntitySpec, FieldType};
use holm_runtime::quick_capture::parse_quick_capture;
use holm_storage::ShaperMemory;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::context::estimate_tokens;

/// Hard token cap for preference memories injected into smart form fill prompts.
pub const SMART_FORM_MEMORY_TOKEN_LIMIT: usize = 150;

/// Smart form fill invocation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartFormMode {
    FromText,
    CompleteEmpty,
    FromImage,
}

/// Provenance tag attached to each form field after filling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartFormFieldSource {
    Manual,
    Extracted,
    Estimated,
}

/// Quick adjustment chip clamped against schema `min`/`max`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmartFormQuickAdjustment {
    pub field: String,
    pub label: String,
    pub value: Value,
}

/// Validated smart form fill result returned to Apple/Android UIs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmartFormFillResult {
    pub fields: BTreeMap<String, Value>,
    pub sources: BTreeMap<String, SmartFormFieldSource>,
    pub estimation_notes: BTreeMap<String, String>,
    pub quick_adjustments: Vec<SmartFormQuickAdjustment>,
    pub diagnostics: Vec<String>,
    pub is_offline_fallback: bool,
}

/// Builds a minimal privacy-safe prompt payload containing ONLY current form schema,
/// current non-empty field values, local time, and `<= 150` est tokens of preference memories.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_smart_form_prompt_context(
    entity_name: &str,
    entity_spec: &EntitySpec,
    mode: SmartFormMode,
    user_input: &str,
    current_values: &BTreeMap<String, Value>,
    memories: &[ShaperMemory],
    now_ms: i64,
    tz_offset_secs: i32,
) -> String {
    let mut mem_lines = Vec::new();
    let mut used_tokens = 0usize;
    for mem in memories {
        if !mem.enabled || mem.deleted_at.is_some() {
            continue;
        }
        let line = format!("- {}", mem.content);
        let cost = estimate_tokens(&line);
        if used_tokens + cost > SMART_FORM_MEMORY_TOKEN_LIMIT {
            break;
        }
        used_tokens += cost;
        mem_lines.push(line);
    }

    let fields_schema: BTreeMap<String, Value> = entity_spec
        .fields
        .iter()
        .filter(|(_, spec)| !spec.system && spec.deprecated_at.is_none())
        .map(|(name, spec)| {
            let mut obj = json!({
                "type": spec.field_type,
                "required": spec.required,
                "values": spec.enum_values,
                "min": spec.min,
                "max": spec.max,
            });
            if let Some(labels) = &spec.enum_labels {
                if !labels.is_empty() {
                    obj["enum_labels"] = json!(labels);
                }
            }
            (name.clone(), obj)
        })
        .collect();

    let payload = json!({
        "entity": entity_name,
        "mode": mode,
        "now_ms": now_ms,
        "tz_offset_secs": tz_offset_secs,
        "schema": fields_schema,
        "current_values": current_values,
        "user_input": user_input,
        "prefs": mem_lines,
        "instructions": "Return JSON {\"fields\":{...},\"estimated\":[...],\"notes\":{...},\"quick_adjustments\":[{\"field\":\"...\",\"label\":\"...\",\"value\":...}]}. Never overwrite non-empty current_values. Never guess or invent default values for required numeric fields (such as amount) when the input contains no valid number. IMPORTANT: write all notes and quick_adjustments labels strictly in the same language as user_input and schema field names (if Chinese, write strictly in Chinese — never mix English)."
    });
    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())
}

fn strip_numeric_unit(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stripped = trimmed
        .trim_start_matches(['¥', '￥', '$', '€', '£', '+'])
        .trim_start();
    let mut num = String::new();
    let mut seen_dot = false;
    for (idx, ch) in stripped.char_indices() {
        if ch.is_ascii_digit() || (ch == '-' && idx == 0) {
            num.push(ch);
        } else if ch == ',' && !num.is_empty() && !seen_dot {
            // Support thousands separators such as "1,200" -> 1200.0 (P2-3).
            continue;
        } else if ch == '.' && !seen_dot && !num.is_empty() {
            seen_dot = true;
            num.push(ch);
        } else if num.is_empty() {
            // Reject leading garbage such as "abc" or "abc123".
            return None;
        } else {
            break;
        }
    }
    num.parse::<f64>().ok().filter(|f| f.is_finite())
}

fn clamp_number(v: f64, min: Option<f64>, max: Option<f64>) -> f64 {
    let mut out = v;
    if let Some(lo) = min {
        if out < lo {
            out = lo;
        }
    }
    if let Some(hi) = max {
        if out > hi {
            out = hi;
        }
    }
    out
}

fn is_empty_value(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        _ => false,
    }
}

/// Validates and merges raw model JSON output with existing `current_values`.
/// - Silently protects non-empty manual values (`SmartFormFieldSource::Manual`).
/// - Coerces numbers with units and clamps against `min`/`max`.
/// - Drops invalid fields/enums and collects `diagnostics` so the host layer can retry once.
#[must_use]
pub fn validate_and_merge_smart_form_fill(
    entity_spec: &EntitySpec,
    current_values: &BTreeMap<String, Value>,
    raw_model_json: &str,
) -> SmartFormFillResult {
    let mut fields = current_values.clone();
    let mut sources = BTreeMap::new();
    let mut estimation_notes = BTreeMap::new();
    let mut quick_adjustments = Vec::new();
    let mut diagnostics = Vec::new();

    for (k, v) in current_values {
        if !is_empty_value(Some(v)) {
            sources.insert(k.clone(), SmartFormFieldSource::Manual);
        }
    }

    let parsed: Value = match serde_json::from_str(raw_model_json) {
        Ok(v) => v,
        Err(e) => {
            diagnostics.push(format!("invalid JSON: {e}"));
            return SmartFormFillResult {
                fields,
                sources,
                estimation_notes,
                quick_adjustments,
                diagnostics,
                is_offline_fallback: false,
            };
        }
    };

    let estimated_set: Vec<String> = parsed
        .get("estimated")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    if let Some(notes_obj) = parsed.get("notes").and_then(Value::as_object) {
        for (k, v) in notes_obj {
            if let Some(s) = v.as_str() {
                estimation_notes.insert(k.clone(), s.to_string());
            }
        }
    }

    if let Some(raw_fields) = parsed.get("fields").and_then(Value::as_object) {
        for (fname, fval) in raw_fields {
            let Some(spec) = entity_spec.fields.get(fname) else {
                diagnostics.push(format!("unknown field dropped: {fname}"));
                continue;
            };
            if spec.system {
                // Never allow model output to write engine-managed system fields.
                continue;
            }
            // Silently protect non-empty manual values.
            if !is_empty_value(current_values.get(fname)) {
                continue;
            }
            let coerced = match spec.field_type {
                FieldType::Number => {
                    let num = fval
                        .as_f64()
                        .filter(|f| f.is_finite())
                        .or_else(|| fval.as_str().and_then(strip_numeric_unit));
                    match num {
                        Some(n)
                            if spec.required && spec.min.is_some_and(|lo| lo > 0.0) && n <= 0.0 =>
                        {
                            diagnostics.push(format!(
                                "non-positive number {n} rejected for required positive field '{fname}'"
                            ));
                            None
                        }
                        Some(n) => {
                            let clamped = clamp_number(n, spec.min, spec.max);
                            Some(json!(clamped))
                        }
                        None => {
                            diagnostics.push(format!("invalid number for '{fname}'"));
                            None
                        }
                    }
                }
                FieldType::Enum => match fval.as_str() {
                    Some(s) => match resolve_enum_key_or_label(spec, s) {
                        Some(canonical) => Some(Value::String(canonical)),
                        None => {
                            diagnostics.push(format!("invalid enum '{s}' for '{fname}'"));
                            None
                        }
                    },
                    None => {
                        diagnostics.push(format!("enum '{fname}' must be a string"));
                        None
                    }
                },
                FieldType::Bool => match fval.as_bool() {
                    Some(b) => Some(Value::Bool(b)),
                    None => {
                        diagnostics.push(format!("invalid bool for '{fname}'"));
                        None
                    }
                },
                FieldType::Timestamp => match fval {
                    Value::Number(n) => Some(Value::Number(n.clone())),
                    Value::String(s) => s.parse::<i64>().ok().map(|ms| json!(ms)),
                    _ => {
                        diagnostics.push(format!("invalid timestamp for '{fname}'"));
                        None
                    }
                },
                FieldType::Text => match fval.as_str() {
                    Some(s) => Some(Value::String(s.trim().to_string())),
                    None => {
                        diagnostics.push(format!("invalid text for '{fname}'"));
                        None
                    }
                },
            };

            if let Some(val) = coerced {
                fields.insert(fname.clone(), val);
                let src = if estimated_set.iter().any(|e| e == fname) {
                    SmartFormFieldSource::Estimated
                } else {
                    SmartFormFieldSource::Extracted
                };
                sources.insert(fname.clone(), src);
            }
        }
    }

    if let Some(adjustments) = parsed.get("quick_adjustments").and_then(Value::as_array) {
        for adj in adjustments {
            let Some(field) = adj.get("field").and_then(Value::as_str) else {
                continue;
            };
            let Some(label) = adj.get("label").and_then(Value::as_str) else {
                continue;
            };
            let Some(spec) = entity_spec.fields.get(field) else {
                continue;
            };
            if spec.system {
                continue;
            }
            let Some(raw_val) = adj.get("value") else {
                continue;
            };
            let clamped_val = match spec.field_type {
                FieldType::Number => raw_val
                    .as_f64()
                    .or_else(|| raw_val.as_str().and_then(strip_numeric_unit))
                    .map(|n| json!(clamp_number(n, spec.min, spec.max))),
                FieldType::Enum => raw_val
                    .as_str()
                    .and_then(|s| resolve_enum_key_or_label(spec, s))
                    .map(Value::String),
                _ => Some(raw_val.clone()),
            };
            if let Some(value) = clamped_val {
                let display_label = normalize_quick_adjustment_label(field, label, &value);
                quick_adjustments.push(SmartFormQuickAdjustment {
                    field: field.to_string(),
                    label: display_label,
                    value,
                });
            }
        }
    }

    SmartFormFillResult {
        fields,
        sources,
        estimation_notes,
        quick_adjustments,
        diagnostics,
        is_offline_fallback: false,
    }
}

fn format_adjustment_value(value: &Value) -> String {
    match value {
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if f.is_finite() && (f - f.round()).abs() < 1e-9 {
                    format!("{}", f.round() as i64)
                } else {
                    let s = format!("{f:.2}");
                    s.trim_end_matches('0').trim_end_matches('.').to_string()
                }
            } else {
                n.to_string()
            }
        }
        Value::String(s) => s.trim().to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn infer_unit_from_field_or_label(field: &str, label: &str) -> Option<&'static str> {
    let lower_label = label.to_ascii_lowercase();
    let lower_field = field.to_ascii_lowercase();
    const KNOWN_UNITS: &[(&str, &str)] = &[
        ("kcal", "kcal"),
        ("mg", "mg"),
        ("ml", "ml"),
        ("kg", "kg"),
        ("km", "km"),
        ("min", "min"),
        ("hrs", "hrs"),
        ("hr", "h"),
        ("g", "g"),
    ];
    for (token, unit) in KNOWN_UNITS {
        if lower_label.contains(&format!("({token})"))
            || lower_label.contains(&format!("（{token}）"))
            || lower_field.ends_with(&format!("_{token}"))
        {
            return Some(*unit);
        }
    }
    None
}

fn normalize_quick_adjustment_label(field: &str, raw_label: &str, value: &Value) -> String {
    let trimmed = raw_label.trim();
    let val_str = format_adjustment_value(value);
    if val_str.is_empty() {
        return trimmed.to_string();
    }
    let unit = infer_unit_from_field_or_label(field, trimmed);
    let formatted_with_unit = match unit {
        Some(u) => format!("{val_str} {u}"),
        None => val_str.clone(),
    };
    let same_as_field =
        trimmed.is_empty() || trimmed.eq_ignore_ascii_case(field.trim()) || trimmed == field.trim();
    if same_as_field {
        return formatted_with_unit;
    }
    if trimmed.contains(&val_str) {
        return trimmed.to_string();
    }
    format!("{trimmed} · {formatted_with_unit}")
}

/// Resolves a raw string against `spec.enum_values` (exact or ASCII case-insensitive) or
/// reverse-maps a localized display label in `spec.enum_labels` back to its canonical enum key.
fn resolve_enum_key_or_label(spec: &holm_ir::FieldSpec, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let allowed = spec.enum_values.as_deref()?;
    if let Some(exact) = allowed.iter().find(|v| v.as_str() == trimmed) {
        return Some(exact.clone());
    }
    if let Some(ci) = allowed.iter().find(|v| v.eq_ignore_ascii_case(trimmed)) {
        return Some(ci.clone());
    }
    if let Some(labels) = &spec.enum_labels {
        if let Some(key) = labels.iter().find_map(|(k, lbl)| {
            let l = lbl.trim();
            if (l == trimmed || l.eq_ignore_ascii_case(trimmed)) && allowed.iter().any(|a| a == k) {
                Some(k.clone())
            } else {
                None
            }
        }) {
            return Some(key);
        }
    }
    None
}

fn collapse_whitespace_single_line(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn infer_offline_enum_for_field(spec: &holm_ir::FieldSpec, raw_text: &str) -> Option<String> {
    let allowed = spec.enum_values.as_deref()?;
    if allowed.is_empty() {
        return None;
    }
    let lower = raw_text.to_lowercase();

    // 1. Direct match on enum_values or enum_labels.
    for key in allowed {
        if !key.is_empty() && lower.contains(&key.to_lowercase()) {
            return Some(key.clone());
        }
        if let Some(lbl) = spec.enum_labels.as_ref().and_then(|m| m.get(key)) {
            let l = lbl.trim().to_lowercase();
            if !l.is_empty() && lower.contains(&l) {
                return Some(key.clone());
            }
        }
    }

    // 2. Deterministic keyword inference table (Item 99 A5).
    const KEYWORD_RULES: &[(&[&str], &[&str])] = &[
        (
            &["rhythm"],
            &[
                "作息", "起床", "睡眠", "早起", "晚睡", "精力", "节奏", "上午", "下午", "安静",
            ],
        ),
        (
            &["communication"],
            &[
                "沟通", "对话", "讨论", "反馈", "消息", "边界", "文字", "同步", "会议",
            ],
        ),
        (
            &["focus"],
            &["专注", "深度工作", "打扰", "工作", "沉浸", "免打扰"],
        ),
        (
            &["recharge"],
            &["恢复", "独处", "充电", "休息", "放松", "散步", "冥想"],
        ),
        (
            &["餐饮", "food", "dining"],
            &[
                "餐饮", "午饭", "晚饭", "早饭", "咖啡", "奶茶", "拉面", "火锅", "外卖", "零食",
            ],
        ),
        (
            &["交通", "transport", "commute"],
            &[
                "地铁", "打车", "公交", "交通", "高铁", "滴滴", "油费", "停车",
            ],
        ),
    ];
    for (targets, keywords) in KEYWORD_RULES {
        if let Some(canonical) = allowed
            .iter()
            .find(|val| targets.iter().any(|t| val.eq_ignore_ascii_case(t)))
        {
            if keywords.iter().any(|kw| lower.contains(kw)) {
                return Some(canonical.clone());
            }
        }
    }
    None
}

/// Pure local offline fallback reusing `holm_runtime::quick_capture`.
#[must_use]
pub fn extract_smart_form_offline(
    entity_name: &str,
    entity_spec: &EntitySpec,
    current_values: &BTreeMap<String, Value>,
    raw_text: &str,
    now_ms: i64,
    tz_offset_secs: i32,
) -> SmartFormFillResult {
    let mut fields = current_values.clone();
    let mut sources = BTreeMap::new();
    for (k, v) in current_values {
        if !is_empty_value(Some(v)) {
            sources.insert(k.clone(), SmartFormFieldSource::Manual);
        }
    }

    let draft = parse_quick_capture(entity_name, entity_spec, raw_text, now_ms, tz_offset_secs);
    let matched_field_names: std::collections::BTreeSet<&str> = draft
        .matched_tokens
        .iter()
        .map(|t| t.field.as_str())
        .collect();
    for (k, hv) in draft.fields {
        if entity_spec.fields.get(&k).is_some_and(|s| s.system) {
            continue;
        }
        if !is_empty_value(current_values.get(&k)) {
            continue;
        }
        if let Ok(val) = holm_runtime::holm_to_storage_json(&hv) {
            if !is_empty_value(Some(&val)) {
                fields.insert(k.clone(), val);
                sources.insert(k, SmartFormFieldSource::Extracted);
            }
        }
    }

    // Deterministic offline title + enum inference for InlineComposer / CompleteEmpty (Item 99 A5).
    let collapsed = collapse_whitespace_single_line(raw_text);
    if !collapsed.is_empty() {
        let title_field = ["title", "name"]
            .into_iter()
            .find(|cand| {
                entity_spec.fields.get(*cand).is_some_and(|s| {
                    !s.system && s.deprecated_at.is_none() && s.field_type == FieldType::Text
                })
            })
            .map(str::to_string)
            .or_else(|| {
                entity_spec
                    .fields
                    .iter()
                    .find(|(_, s)| {
                        !s.system
                            && s.deprecated_at.is_none()
                            && s.required
                            && s.field_type == FieldType::Text
                    })
                    .map(|(name, _)| name.clone())
            });

        if let Some(tf) = title_field {
            if is_empty_value(current_values.get(&tf)) {
                let needs_14char_summary = match fields.get(&tf).and_then(Value::as_str) {
                    None => true,
                    Some(existing) => existing.trim().is_empty() || existing.chars().count() > 14,
                };
                if needs_14char_summary {
                    let short_title: String = collapsed.chars().take(14).collect();
                    if !short_title.is_empty() {
                        fields.insert(tf.clone(), Value::String(short_title));
                        sources.insert(tf, SmartFormFieldSource::Estimated);
                    }
                }
            }
        }

        // Deterministic enum matching using enum_values, enum_labels, and keywords.
        for (fname, spec) in &entity_spec.fields {
            if spec.system || spec.deprecated_at.is_some() || spec.field_type != FieldType::Enum {
                continue;
            }
            if !is_empty_value(current_values.get(fname)) {
                continue;
            }
            if matched_field_names.contains(fname.as_str()) {
                continue;
            }
            if let Some(inferred) = infer_offline_enum_for_field(spec, &collapsed) {
                fields.insert(fname.clone(), Value::String(inferred));
                sources.insert(fname.clone(), SmartFormFieldSource::Extracted);
            }
        }
    }

    SmartFormFillResult {
        fields,
        sources,
        estimation_notes: BTreeMap::new(),
        quick_adjustments: Vec::new(),
        diagnostics: Vec::new(),
        is_offline_fallback: true,
    }
}
