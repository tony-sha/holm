//! UniFFI bindings for deterministic CSV/TSV/JSON batch record import,
//! Channel 2A smart column mapping (headers + max 3 sample rows),
//! Channel 2B free-text extraction (schema only, zero real records),
//! Channel 2C invalid-row AI repair, and single-transaction atomic commit.

use std::collections::{BTreeMap, HashMap};

use holm_agent_bridge::strip_markdown_json_fence;
use holm_ir::{EntitySpec, IslandIr};
use holm_runtime::{
    build_column_mapping_sample, ir_entity_binding, parse_batch_bytes, parse_batch_input,
    parse_delimited_rfc4180, parse_json_rows, typed_row_to_storage_payload, validate_import_rows,
    BatchInputFormat, BatchParseResult, ImportRowPreview, MAX_SMART_MAPPING_SAMPLE_ROWS,
};
use serde_json::Value;

use crate::{HolmEngine, HolmFfiError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiBatchInputFormat {
    Auto,
    Csv,
    Tsv,
    JsonArray,
}

impl From<FfiBatchInputFormat> for BatchInputFormat {
    fn from(v: FfiBatchInputFormat) -> Self {
        match v {
            FfiBatchInputFormat::Auto => Self::Auto,
            FfiBatchInputFormat::Csv => Self::Csv,
            FfiBatchInputFormat::Tsv => Self::Tsv,
            FfiBatchInputFormat::JsonArray => Self::JsonArray,
        }
    }
}

impl From<BatchInputFormat> for FfiBatchInputFormat {
    fn from(v: BatchInputFormat) -> Self {
        match v {
            BatchInputFormat::Auto => Self::Auto,
            BatchInputFormat::Csv => Self::Csv,
            BatchInputFormat::Tsv => Self::Tsv,
            BatchInputFormat::JsonArray => Self::JsonArray,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiImportRowPreview {
    pub row_index: u32,
    pub valid: bool,
    pub fields: HashMap<String, String>,
    pub field_errors: HashMap<String, String>,
    pub defaulted_fields: Vec<String>,
}

impl From<ImportRowPreview> for FfiImportRowPreview {
    fn from(v: ImportRowPreview) -> Self {
        Self {
            row_index: v.row_index,
            valid: v.valid,
            fields: v.fields.into_iter().collect(),
            field_errors: v.field_errors.into_iter().collect(),
            defaulted_fields: v.defaulted_fields,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBatchParseResult {
    pub detected_format: FfiBatchInputFormat,
    pub entity: String,
    pub source_columns: Vec<String>,
    pub column_mappings: HashMap<String, String>,
    pub unmapped_columns: Vec<String>,
    pub rows: Vec<FfiImportRowPreview>,
}

impl From<BatchParseResult> for FfiBatchParseResult {
    fn from(v: BatchParseResult) -> Self {
        Self {
            detected_format: v.detected_format.into(),
            entity: v.entity,
            source_columns: v.source_columns,
            column_mappings: v.column_mappings.into_iter().collect(),
            unmapped_columns: v.unmapped_columns,
            rows: v.rows.into_iter().map(Into::into).collect(),
        }
    }
}

fn load_entity_spec(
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

fn entity_schema_summary_json(entity: &str, spec: &EntitySpec) -> String {
    let fields: Vec<Value> = spec
        .fields
        .iter()
        .map(|(name, fs)| {
            let mut obj = serde_json::Map::new();
            obj.insert("name".to_string(), Value::String(name.clone()));
            obj.insert(
                "type".to_string(),
                serde_json::to_value(fs.field_type).unwrap_or(Value::String("text".to_string())),
            );
            obj.insert("required".to_string(), Value::Bool(fs.required));
            if let Some(min) = fs.min {
                if let Some(n) = serde_json::Number::from_f64(min) {
                    obj.insert("min".to_string(), Value::Number(n));
                }
            }
            if let Some(max) = fs.max {
                if let Some(n) = serde_json::Number::from_f64(max) {
                    obj.insert("max".to_string(), Value::Number(n));
                }
            }
            if let Some(enum_values) = &fs.enum_values {
                if !enum_values.is_empty() {
                    obj.insert(
                        "enum_values".to_string(),
                        Value::Array(enum_values.iter().cloned().map(Value::String).collect()),
                    );
                }
            }
            Value::Object(obj)
        })
        .collect();
    serde_json::json!({
        "entity": entity,
        "label": spec.label,
        "fields": fields,
    })
    .to_string()
}

/// Unwraps either `{"rows": [...]}` or a bare `[...]` JSON array after stripping Markdown fences.
fn extract_rows_json_array(llm_raw_response: &str) -> Result<String, HolmFfiError> {
    let stripped = strip_markdown_json_fence(llm_raw_response);
    let cleaned = stripped.trim();
    let parsed: Value = serde_json::from_str(cleaned).map_err(|e| HolmFfiError::InvalidInput {
        message: format!("AI 返回内容不是合法 JSON：{e}"),
    })?;
    let rows_val = match parsed {
        Value::Array(arr) => Value::Array(arr),
        Value::Object(mut obj) => obj
            .remove("rows")
            .ok_or_else(|| HolmFfiError::InvalidInput {
                message: "AI 返回 JSON 缺少 \"rows\" 数组字段".to_string(),
            })?,
        _ => {
            return Err(HolmFfiError::InvalidInput {
                message: "AI 返回内容必须为 JSON 对象 {\"rows\": [...]} 或数组".to_string(),
            });
        }
    };
    if !rows_val.is_array() {
        return Err(HolmFfiError::InvalidInput {
            message: "\"rows\" 字段必须是数组".to_string(),
        });
    }
    serde_json::to_string(&rows_val).map_err(|e| HolmFfiError::InvalidInput {
        message: format!("rows JSON 序列化失败：{e}"),
    })
}

fn json_value_to_string_map(obj: &serde_json::Map<String, Value>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (k, v) in obj {
        let s = match v {
            Value::Null => String::new(),
            Value::String(st) => st.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            other => other.to_string(),
        };
        out.insert(k.clone(), s);
    }
    out
}

#[uniffi::export]
impl HolmEngine {
    /// Channel 1: deterministically parses CSV/TSV/JSON text (0 LLM calls).
    #[allow(clippy::too_many_arguments)]
    pub fn parse_batch_records(
        &self,
        island_id: String,
        entity: String,
        raw_input: String,
        format: FfiBatchInputFormat,
        column_overrides: HashMap<String, String>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiBatchParseResult, HolmFfiError> {
        let (_, _, spec) = load_entity_spec(self, &island_id, &entity)?;
        let overrides: BTreeMap<String, String> = column_overrides.into_iter().collect();
        let parsed = parse_batch_input(
            &entity,
            &spec,
            &raw_input,
            format.into(),
            &overrides,
            now_ms,
            tz_offset_secs,
        )?;
        Ok(parsed.into())
    }

    /// Channel 1 (bytes variant): validates UTF-8 and returns a friendly error for GBK/Shift-JIS.
    #[allow(clippy::too_many_arguments)]
    pub fn parse_batch_records_bytes(
        &self,
        island_id: String,
        entity: String,
        raw_bytes: Vec<u8>,
        format: FfiBatchInputFormat,
        column_overrides: HashMap<String, String>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiBatchParseResult, HolmFfiError> {
        let (_, _, spec) = load_entity_spec(self, &island_id, &entity)?;
        let overrides: BTreeMap<String, String> = column_overrides.into_iter().collect();
        let parsed = parse_batch_bytes(
            &entity,
            &spec,
            &raw_bytes,
            format.into(),
            &overrides,
            now_ms,
            tz_offset_secs,
        )?;
        Ok(parsed.into())
    }

    /// Channel 2B: builds a privacy-safe prompt containing ONLY `EntitySpec` + pasted text (0 real records).
    pub fn build_batch_extract_prompt(
        &self,
        island_id: String,
        entity: String,
        raw_text: String,
    ) -> Result<String, HolmFfiError> {
        let (_, _, spec) = load_entity_spec(self, &island_id, &entity)?;
        let schema_json = entity_schema_summary_json(&entity, &spec);
        Ok(format!(
            "Extract structured records from the user text strictly following this entity schema.\n\
             Return ONLY valid JSON of the form {{\"rows\": [{{...}}]}} with no markdown explanation.\n\
             Use ISO date \"YYYY-MM-DD\" or \"YYYY-MM-DD HH:mm\" for timestamp fields when a date appears.\n\
             Do NOT invent values for missing optional fields.\n\n\
             SCHEMA:\n{schema_json}\n\n\
             INPUT_TEXT:\n{raw_text}"
        ))
    }

    /// Channel 2B: strips Markdown fences, unwraps `{"rows": [...]}`, and validates every row via `holm-runtime::import`.
    pub fn parse_batch_extract_response(
        &self,
        island_id: String,
        entity: String,
        llm_raw_response: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiBatchParseResult, HolmFfiError> {
        let (_, _, spec) = load_entity_spec(self, &island_id, &entity)?;
        let rows_json = extract_rows_json_array(&llm_raw_response)?;
        let parsed = parse_json_rows(&entity, &spec, &rows_json, now_ms, tz_offset_secs)?;
        Ok(parsed.into())
    }

    /// Channel 2A: builds a smart column-mapping prompt containing ONLY headers + up to 3 sample rows + `EntitySpec`.
    pub fn build_smart_column_mapping_prompt(
        &self,
        island_id: String,
        entity: String,
        raw_input: String,
        format: FfiBatchInputFormat,
    ) -> Result<String, HolmFfiError> {
        let (_, _, spec) = load_entity_spec(self, &island_id, &entity)?;
        let delimiter = match format {
            FfiBatchInputFormat::Tsv => '\t',
            _ => ',',
        };
        let table = parse_delimited_rfc4180(&raw_input, delimiter)?;
        let (headers, data_rows) =
            table
                .split_first()
                .ok_or_else(|| HolmFfiError::InvalidInput {
                    message: "未检测到表头行".to_string(),
                })?;
        let sample = build_column_mapping_sample(headers, data_rows);
        let schema_json = entity_schema_summary_json(&entity, &spec);
        let sample_json = serde_json::to_string(&sample).map_err(|e| HolmFfiError::Runtime {
            message: format!("failed to serialize column sample: {e}"),
        })?;
        Ok(format!(
            "Map each source column header to the best matching target field name in SCHEMA (or \"\" to ignore).\n\
             Inspect ONLY the headers and at most {MAX_SMART_MAPPING_SAMPLE_ROWS} sample rows.\n\
             Return ONLY a valid JSON object: {{\"mappings\": {{\"source_col\": \"target_field_or_empty\"}}}}.\n\n\
             SCHEMA:\n{schema_json}\n\n\
             SAMPLE:\n{sample_json}"
        ))
    }

    /// Channel 2A: parses LLM column mapping JSON and filters out unknown target fields.
    pub fn parse_smart_column_mapping_response(
        &self,
        island_id: String,
        entity: String,
        llm_raw_response: String,
    ) -> Result<HashMap<String, String>, HolmFfiError> {
        let (_, _, spec) = load_entity_spec(self, &island_id, &entity)?;
        let stripped = strip_markdown_json_fence(&llm_raw_response);
        let cleaned = stripped.trim();
        let parsed: Value =
            serde_json::from_str(cleaned).map_err(|e| HolmFfiError::InvalidInput {
                message: format!("AI 列映射返回内容不是合法 JSON：{e}"),
            })?;
        let map_obj = match &parsed {
            Value::Object(obj) => obj
                .get("mappings")
                .and_then(Value::as_object)
                .unwrap_or(obj),
            _ => {
                return Err(HolmFfiError::InvalidInput {
                    message: "AI 列映射返回格式无效".to_string(),
                });
            }
        };
        let mut out = HashMap::new();
        for (src, dst) in map_obj {
            if let Some(target) = dst.as_str() {
                if target.is_empty() || spec.fields.contains_key(target) {
                    out.insert(src.clone(), target.to_string());
                }
            }
        }
        Ok(out)
    }

    /// Channel 2C: builds a repair prompt containing ONLY schema + invalid rows and their field errors.
    pub fn build_repair_rows_prompt(
        &self,
        island_id: String,
        entity: String,
        error_rows_json: String,
    ) -> Result<String, HolmFfiError> {
        let (_, _, spec) = load_entity_spec(self, &island_id, &entity)?;
        let schema_json = entity_schema_summary_json(&entity, &spec);
        Ok(format!(
            "Normalize and fix the invalid import rows below to match SCHEMA constraints.\n\
             Preserve row_index and do NOT drop or invent unrelated records.\n\
             Return ONLY valid JSON: {{\"rows\": [{{\"row_index\": 1, \"fields\": {{...}}}}]}}.\n\n\
             SCHEMA:\n{schema_json}\n\n\
             INVALID_ROWS:\n{error_rows_json}"
        ))
    }

    /// Channel 2C: parses LLM repair response and revalidates each repaired row deterministically.
    pub fn parse_repair_rows_response(
        &self,
        island_id: String,
        entity: String,
        llm_raw_response: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<Vec<FfiImportRowPreview>, HolmFfiError> {
        let (_, _, spec) = load_entity_spec(self, &island_id, &entity)?;
        let rows_json = extract_rows_json_array(&llm_raw_response)?;
        let arr: Vec<Value> =
            serde_json::from_str(&rows_json).map_err(|e| HolmFfiError::InvalidInput {
                message: format!("AI 修复结果解析失败：{e}"),
            })?;
        let mut results = Vec::with_capacity(arr.len());
        for (i, entry) in arr.into_iter().enumerate() {
            let obj = entry
                .as_object()
                .ok_or_else(|| HolmFfiError::InvalidInput {
                    message: format!("修复结果第 {} 项不是 JSON 对象", i + 1),
                })?;
            let row_index = obj
                .get("row_index")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or((i + 1) as u32);
            let fields_obj = obj.get("fields").and_then(Value::as_object).unwrap_or(obj);
            let raw_map = json_value_to_string_map(fields_obj);
            let mut validated = holm_runtime::revalidate_import_row(
                &entity,
                &spec,
                row_index,
                &raw_map,
                now_ms,
                tz_offset_secs,
            );
            validated.row_index = row_index;
            results.push(validated.into());
        }
        Ok(results)
    }

    /// Revalidates every approved row and commits them in one atomic SQLite transaction.
    /// Rolls back the entire batch if any row fails validation or storage insertion.
    pub fn commit_batch_records(
        &self,
        island_id: String,
        entity: String,
        approved_rows_json: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<u64, HolmFfiError> {
        let (schema_rev, ir, spec) = load_entity_spec(self, &island_id, &entity)?;
        let parsed: Vec<Value> =
            serde_json::from_str(&approved_rows_json).map_err(|e| HolmFfiError::InvalidInput {
                message: format!("待导入记录 JSON 解析失败：{e}"),
            })?;
        if parsed.is_empty() {
            return Err(HolmFfiError::InvalidInput {
                message: "至少需要选择 1 条有效记录".to_string(),
            });
        }
        let mut raw_rows = Vec::with_capacity(parsed.len());
        for (idx, item) in parsed.iter().enumerate() {
            let obj = item.as_object().ok_or_else(|| HolmFfiError::InvalidInput {
                message: format!("第 {} 行不是有效对象", idx + 1),
            })?;
            raw_rows.push(json_value_to_string_map(obj));
        }

        let validated = validate_import_rows(&entity, &spec, &raw_rows, now_ms, tz_offset_secs);
        let mut payloads = Vec::with_capacity(validated.len());
        for row in &validated {
            if !row.valid {
                let detail = row
                    .field_errors
                    .iter()
                    .map(|(k, v)| format!("{k}: {v}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                return Err(HolmFfiError::ValidationFailed {
                    message: format!("第 {} 行校验失败：{detail}", row.row_index),
                });
            }
            payloads.push(typed_row_to_storage_payload(row)?);
        }

        let binding = ir_entity_binding(&ir, &entity);
        let storage = self.lock_storage()?;
        let mut sys_counters = BTreeMap::new();
        for payload in &mut payloads {
            holm_runtime::fill_system_fields_json_for_insert(
                &storage,
                &island_id,
                &entity,
                &spec,
                payload,
                now_ms,
                &mut sys_counters,
            )?;
        }
        let inserted = storage
            .insert_records_batch(&island_id, &entity, schema_rev, payloads, &binding, now_ms)?;
        Ok(u64::try_from(inserted.len()).unwrap_or(u64::MAX))
    }
}
