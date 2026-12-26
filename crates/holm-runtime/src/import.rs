//! Deterministic batch record import parser (RFC 4180 CSV/TSV/JSON), column auto-mapping,
//! currency/thousand-separator cleaning, tolerant timestamp normalization, and row validation.
//!
//! Strictly zero network and zero `holm-agent-bridge` dependencies to prevent Cargo cycles.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, NaiveDateTime, TimeZone};
use holm_ir::{EntitySpec, FieldSpec, FieldType, HolmValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::error::RuntimeError;
use crate::value::{coerce_and_validate_field, holm_to_storage_json};

/// Maximum number of data rows accepted in a single batch import.
pub const MAX_IMPORT_RECORDS: usize = 500;

/// Maximum input payload size accepted for batch import (2 MiB).
pub const MAX_IMPORT_INPUT_BYTES: usize = 2 * 1024 * 1024;

/// Maximum number of sample rows included in a Channel 2A smart column-mapping request.
pub const MAX_SMART_MAPPING_SAMPLE_ROWS: usize = 3;

/// User-facing error returned when non-UTF-8 bytes (e.g. GBK/Shift-JIS Excel CSV) are supplied.
pub const NON_UTF8_ERROR_MESSAGE: &str =
    "检测到非 UTF-8 编码文件，请在表格软件中另存为 CSV UTF-8 后重试";

/// Input format selector for deterministic batch record parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchInputFormat {
    Auto,
    Csv,
    Tsv,
    JsonArray,
}

/// Errors produced by deterministic batch import parsing.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ImportError {
    #[error("{NON_UTF8_ERROR_MESSAGE}")]
    NonUtf8Input,

    #[error("导入内容超过大小上限（{actual} 字节 > {max} 字节）")]
    InputTooLarge { actual: usize, max: usize },

    #[error("导入行数超过上限（{actual} 行 > {max} 行），请分批导入")]
    TooManyRows { actual: usize, max: usize },

    #[error("未检测到可导入的数据行")]
    EmptyInput,

    #[error("分隔符文本格式错误（第 {line} 行）：{message}")]
    MalformedDelimited { line: usize, message: String },

    #[error("JSON 数组解析失败：{message}")]
    MalformedJson { message: String },

    #[error("无法解析为有效的日期时间（tz_offset_secs={tz_offset_secs}）")]
    InvalidTimezoneOffset { tz_offset_secs: i32 },

    #[error("记录序列化失败：{message}")]
    Serialization { message: String },
}

/// Validated preview row ready for user inspection, inline editing, or atomic batch insertion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportRowPreview {
    /// 1-based row number among imported data rows.
    pub row_index: u32,
    pub valid: bool,
    /// Flat string representation of normalized values (key = schema field name).
    pub fields: BTreeMap<String, String>,
    /// Strongly-typed values for lossless conversion to `holm-storage` payloads.
    pub typed_values: BTreeMap<String, HolmValue>,
    /// Per-field human-readable validation error messages (empty when `valid == true`).
    pub field_errors: BTreeMap<String, String>,
    /// Field names filled from schema default or current batch `now_ms`.
    pub defaulted_fields: Vec<String>,
}

/// Result of deterministic parsing and validation for a batch import input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchParseResult {
    pub detected_format: BatchInputFormat,
    pub entity: String,
    pub source_columns: Vec<String>,
    /// Mapping from `source_column -> target_entity_field` (omits unmapped/ignored columns).
    pub column_mappings: BTreeMap<String, String>,
    /// Source columns that could not be mapped to an active field in `EntitySpec`.
    pub unmapped_columns: Vec<String>,
    pub rows: Vec<ImportRowPreview>,
}

/// Minimal privacy-preserving sample payload sent for Channel 2A smart column mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnMappingSample {
    pub headers: Vec<String>,
    pub sample_rows: Vec<BTreeMap<String, String>>,
}

/// Validate byte length and decode UTF-8 input, returning a friendly Chinese error on GBK/Shift-JIS.
pub fn decode_utf8_input(bytes: &[u8]) -> Result<String, ImportError> {
    if bytes.len() > MAX_IMPORT_INPUT_BYTES {
        return Err(ImportError::InputTooLarge {
            actual: bytes.len(),
            max: MAX_IMPORT_INPUT_BYTES,
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::NonUtf8Input)?;
    Ok(strip_utf8_bom(text).to_string())
}

/// Strip a leading UTF-8 BOM (`\u{FEFF}`) if present.
#[must_use]
pub fn strip_utf8_bom(input: &str) -> &str {
    input.strip_prefix('\u{FEFF}').unwrap_or(input)
}

/// Auto-detect whether `input` is a JSON array, TSV, or CSV without splitting on newlines inside quotes.
#[must_use]
pub fn detect_format(input: &str) -> BatchInputFormat {
    let trimmed = strip_utf8_bom(input).trim_start();
    if trimmed.starts_with('[') {
        return BatchInputFormat::JsonArray;
    }

    let mut in_quotes = false;
    let mut tabs = 0usize;
    let mut commas = 0usize;
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    let _ = chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            '\t' if !in_quotes => tabs += 1,
            ',' if !in_quotes => commas += 1,
            '\n' | '\r' if !in_quotes => break,
            _ => {}
        }
    }

    if tabs > commas {
        BatchInputFormat::Tsv
    } else {
        BatchInputFormat::Csv
    }
}

/// Parse CSV or TSV text using a strict character-level RFC 4180 state machine.
///
/// Supports quoted fields with embedded delimiters and CRLF/LF newlines, escaped double quotes `""`,
/// UTF-8 BOM stripping, and blank-line skipping outside quotes.
pub fn parse_delimited_rfc4180(
    input: &str,
    delimiter: char,
) -> Result<Vec<Vec<String>>, ImportError> {
    if input.len() > MAX_IMPORT_INPUT_BYTES {
        return Err(ImportError::InputTooLarge {
            actual: input.len(),
            max: MAX_IMPORT_INPUT_BYTES,
        });
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        FieldStart,
        Unquoted,
        Quoted,
        AfterClosingQuote,
    }

    let text = strip_utf8_bom(input);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut current_field = String::new();
    let mut state = State::FieldStart;
    let mut line: usize = 1;
    let mut row_started = false;
    let mut chars = text.chars().peekable();

    let flush_row =
        |rows: &mut Vec<Vec<String>>, current_row: &mut Vec<String>, field: &mut String| {
            current_row.push(std::mem::take(field));
            let is_blank = current_row.iter().all(|c| c.is_empty());
            if !is_blank {
                rows.push(std::mem::take(current_row));
            } else {
                current_row.clear();
            }
        };

    while let Some(ch) = chars.next() {
        match state {
            State::FieldStart => {
                if ch == '"' {
                    state = State::Quoted;
                    row_started = true;
                } else if ch == delimiter {
                    current_row.push(String::new());
                    row_started = true;
                } else if ch == '\r' {
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                    if row_started {
                        flush_row(&mut rows, &mut current_row, &mut current_field);
                        row_started = false;
                    }
                    line += 1;
                } else if ch == '\n' {
                    if row_started {
                        flush_row(&mut rows, &mut current_row, &mut current_field);
                        row_started = false;
                    }
                    line += 1;
                } else {
                    current_field.push(ch);
                    state = State::Unquoted;
                    row_started = true;
                }
            }
            State::Unquoted => {
                if ch == delimiter {
                    current_row.push(std::mem::take(&mut current_field));
                    state = State::FieldStart;
                } else if ch == '\r' {
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                    flush_row(&mut rows, &mut current_row, &mut current_field);
                    state = State::FieldStart;
                    row_started = false;
                    line += 1;
                } else if ch == '\n' {
                    flush_row(&mut rows, &mut current_row, &mut current_field);
                    state = State::FieldStart;
                    row_started = false;
                    line += 1;
                } else if ch == '"' {
                    return Err(ImportError::MalformedDelimited {
                        line,
                        message: "未加引号的字段中出现非法双引号".to_string(),
                    });
                } else {
                    current_field.push(ch);
                }
            }
            State::Quoted => {
                if ch == '"' {
                    if chars.peek() == Some(&'"') {
                        let _ = chars.next();
                        current_field.push('"');
                    } else {
                        state = State::AfterClosingQuote;
                    }
                } else {
                    if ch == '\r' {
                        if chars.peek() == Some(&'\n') {
                            let _ = chars.next();
                        }
                        current_field.push('\n');
                        line += 1;
                    } else if ch == '\n' {
                        current_field.push('\n');
                        line += 1;
                    } else {
                        current_field.push(ch);
                    }
                }
            }
            State::AfterClosingQuote => {
                if ch == delimiter {
                    current_row.push(std::mem::take(&mut current_field));
                    state = State::FieldStart;
                } else if ch == '\r' {
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                    flush_row(&mut rows, &mut current_row, &mut current_field);
                    state = State::FieldStart;
                    row_started = false;
                    line += 1;
                } else if ch == '\n' {
                    flush_row(&mut rows, &mut current_row, &mut current_field);
                    state = State::FieldStart;
                    row_started = false;
                    line += 1;
                } else if ch == ' ' || ch == '\t' {
                    // Tolerate trailing horizontal whitespace after closing quote.
                } else {
                    return Err(ImportError::MalformedDelimited {
                        line,
                        message: format!("闭合引号后出现意外字符 `{ch}`"),
                    });
                }
            }
        }
    }

    match state {
        State::Quoted => {
            return Err(ImportError::MalformedDelimited {
                line,
                message: "存在未闭合的双引号字段".to_string(),
            });
        }
        State::Unquoted | State::AfterClosingQuote => {
            flush_row(&mut rows, &mut current_row, &mut current_field);
        }
        State::FieldStart => {
            if row_started {
                flush_row(&mut rows, &mut current_row, &mut current_field);
            }
        }
    }

    Ok(rows)
}

/// Convenience wrapper decoding UTF-8 bytes before invoking [`parse_batch_input`].
#[allow(clippy::too_many_arguments)]
pub fn parse_batch_bytes(
    entity_name: &str,
    entity_spec: &EntitySpec,
    bytes: &[u8],
    format: BatchInputFormat,
    column_overrides: &BTreeMap<String, String>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<BatchParseResult, ImportError> {
    let text = decode_utf8_input(bytes)?;
    parse_batch_input(
        entity_name,
        entity_spec,
        &text,
        format,
        column_overrides,
        now_ms,
        tz_offset_secs,
    )
}

/// Parse CSV, TSV, or JSON array input, apply deterministic column auto-mapping plus optional
/// user/AI `column_overrides`, normalize values, and validate every row against `entity_spec`.
#[allow(clippy::too_many_arguments)]
pub fn parse_batch_input(
    entity_name: &str,
    entity_spec: &EntitySpec,
    raw_input: &str,
    format: BatchInputFormat,
    column_overrides: &BTreeMap<String, String>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<BatchParseResult, ImportError> {
    if raw_input.len() > MAX_IMPORT_INPUT_BYTES {
        return Err(ImportError::InputTooLarge {
            actual: raw_input.len(),
            max: MAX_IMPORT_INPUT_BYTES,
        });
    }
    if FixedOffset::east_opt(tz_offset_secs).is_none() {
        return Err(ImportError::InvalidTimezoneOffset { tz_offset_secs });
    }

    let cleaned = strip_utf8_bom(raw_input);
    if cleaned.trim().is_empty() {
        return Err(ImportError::EmptyInput);
    }

    let detected_format = match format {
        BatchInputFormat::Auto => detect_format(cleaned),
        other => other,
    };

    match detected_format {
        BatchInputFormat::JsonArray => parse_json_rows_with_overrides(
            entity_name,
            entity_spec,
            cleaned,
            column_overrides,
            now_ms,
            tz_offset_secs,
        ),
        BatchInputFormat::Csv => parse_delimited_batch(
            entity_name,
            entity_spec,
            cleaned,
            ',',
            BatchInputFormat::Csv,
            column_overrides,
            now_ms,
            tz_offset_secs,
        ),
        BatchInputFormat::Tsv => parse_delimited_batch(
            entity_name,
            entity_spec,
            cleaned,
            '\t',
            BatchInputFormat::Tsv,
            column_overrides,
            now_ms,
            tz_offset_secs,
        ),
        BatchInputFormat::Auto => unreachable!(),
    }
}

/// Parse a JSON array string (`[{...}, {...}]`) into validated [`BatchParseResult`] rows.
///
/// Called directly by `holm-ffi::import` after stripping Markdown fences for Channel 2 extraction.
pub fn parse_json_rows(
    entity_name: &str,
    entity_spec: &EntitySpec,
    json_array_str: &str,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<BatchParseResult, ImportError> {
    parse_json_rows_with_overrides(
        entity_name,
        entity_spec,
        json_array_str,
        &BTreeMap::new(),
        now_ms,
        tz_offset_secs,
    )
}

fn parse_json_rows_with_overrides(
    entity_name: &str,
    entity_spec: &EntitySpec,
    json_array_str: &str,
    column_overrides: &BTreeMap<String, String>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<BatchParseResult, ImportError> {
    if json_array_str.len() > MAX_IMPORT_INPUT_BYTES {
        return Err(ImportError::InputTooLarge {
            actual: json_array_str.len(),
            max: MAX_IMPORT_INPUT_BYTES,
        });
    }
    if FixedOffset::east_opt(tz_offset_secs).is_none() {
        return Err(ImportError::InvalidTimezoneOffset { tz_offset_secs });
    }

    let parsed: Value =
        serde_json::from_str(strip_utf8_bom(json_array_str).trim()).map_err(|err| {
            ImportError::MalformedJson {
                message: err.to_string(),
            }
        })?;

    let array = parsed
        .as_array()
        .ok_or_else(|| ImportError::MalformedJson {
            message: "期望 JSON 对象数组 `[{...}, ...]`".to_string(),
        })?;

    if array.is_empty() {
        return Err(ImportError::EmptyInput);
    }
    if array.len() > MAX_IMPORT_RECORDS {
        return Err(ImportError::TooManyRows {
            actual: array.len(),
            max: MAX_IMPORT_RECORDS,
        });
    }

    let mut source_columns = Vec::new();
    let mut seen_cols = BTreeSet::new();
    let mut raw_objects = Vec::with_capacity(array.len());

    for (idx, item) in array.iter().enumerate() {
        let obj = item.as_object().ok_or_else(|| ImportError::MalformedJson {
            message: format!("第 {} 项不是 JSON 对象", idx + 1),
        })?;
        let mut row_map = BTreeMap::new();
        for (k, v) in obj {
            let col = k.trim().to_string();
            if !col.is_empty() && seen_cols.insert(col.clone()) {
                source_columns.push(col.clone());
            }
            row_map.insert(col, json_scalar_to_string(v));
        }
        raw_objects.push(row_map);
    }

    let (column_mappings, unmapped_columns) =
        resolve_column_mappings(&source_columns, entity_spec, column_overrides);

    let mapped_rows = raw_objects
        .iter()
        .map(|row| apply_mapping_to_row_map(row, &column_mappings))
        .collect::<Vec<_>>();

    let rows = validate_import_rows(
        entity_name,
        entity_spec,
        &mapped_rows,
        now_ms,
        tz_offset_secs,
    );

    Ok(BatchParseResult {
        detected_format: BatchInputFormat::JsonArray,
        entity: entity_name.to_string(),
        source_columns,
        column_mappings,
        unmapped_columns,
        rows,
    })
}

#[allow(clippy::too_many_arguments)]
fn parse_delimited_batch(
    entity_name: &str,
    entity_spec: &EntitySpec,
    text: &str,
    delimiter: char,
    detected_format: BatchInputFormat,
    column_overrides: &BTreeMap<String, String>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<BatchParseResult, ImportError> {
    let all_rows = parse_delimited_rfc4180(text, delimiter)?;
    if all_rows.is_empty() {
        return Err(ImportError::EmptyInput);
    }

    let header_row = &all_rows[0];
    let data_rows = &all_rows[1..];
    if data_rows.is_empty() {
        return Err(ImportError::EmptyInput);
    }
    if data_rows.len() > MAX_IMPORT_RECORDS {
        return Err(ImportError::TooManyRows {
            actual: data_rows.len(),
            max: MAX_IMPORT_RECORDS,
        });
    }

    let mut source_columns: Vec<String> = header_row
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let trimmed = h.trim();
            if trimmed.is_empty() {
                format!("column_{}", i + 1)
            } else {
                trimmed.to_string()
            }
        })
        .collect();

    // If any row contains non-empty extra cells beyond the header width, expose them cleanly.
    let max_width = data_rows
        .iter()
        .map(|row| {
            row.iter()
                .rposition(|cell| !cell.trim().is_empty())
                .map_or(0, |pos| pos + 1)
        })
        .max()
        .unwrap_or(0);
    while source_columns.len() < max_width {
        source_columns.push(format!("column_{}", source_columns.len() + 1));
    }

    let (column_mappings, unmapped_columns) =
        resolve_column_mappings(&source_columns, entity_spec, column_overrides);

    let mapped_rows: Vec<BTreeMap<String, String>> = data_rows
        .iter()
        .map(|cells| {
            let mut row = BTreeMap::new();
            for (col_idx, col_name) in source_columns.iter().enumerate() {
                if let Some(target_field) = column_mappings.get(col_name) {
                    let raw = cells.get(col_idx).map(String::as_str).unwrap_or("");
                    row.insert(target_field.clone(), raw.to_string());
                }
            }
            row
        })
        .collect();

    let rows = validate_import_rows(
        entity_name,
        entity_spec,
        &mapped_rows,
        now_ms,
        tz_offset_secs,
    );

    Ok(BatchParseResult {
        detected_format,
        entity: entity_name.to_string(),
        source_columns,
        column_mappings,
        unmapped_columns,
        rows,
    })
}

/// Build the privacy-preserving sample (headers + at most 3 rows) for Channel 2A smart column mapping.
#[must_use]
pub fn build_column_mapping_sample(
    source_columns: &[String],
    raw_rows: &[Vec<String>],
) -> ColumnMappingSample {
    let sample_rows = raw_rows
        .iter()
        .take(MAX_SMART_MAPPING_SAMPLE_ROWS)
        .map(|cells| {
            let mut map = BTreeMap::new();
            for (idx, col) in source_columns.iter().enumerate() {
                let value = cells.get(idx).cloned().unwrap_or_default();
                map.insert(col.clone(), value);
            }
            map
        })
        .collect();

    ColumnMappingSample {
        headers: source_columns.to_vec(),
        sample_rows,
    }
}

/// Filter only invalid rows for Channel 2C targeted AI repair.
#[must_use]
pub fn build_error_rows_subset(rows: &[ImportRowPreview]) -> Vec<&ImportRowPreview> {
    rows.iter().filter(|row| !row.valid).collect()
}

/// Deterministically map source column headers to active fields in `entity_spec`.
///
/// Precedence: exact match > case-insensitive/separator-normalized match > synonym table.
/// Never maps two source columns onto the same target field automatically.
#[must_use]
pub fn auto_map_columns(headers: &[String], entity_spec: &EntitySpec) -> BTreeMap<String, String> {
    let active_fields: Vec<(&String, &FieldSpec)> = entity_spec
        .fields
        .iter()
        .filter(|(_, spec)| spec.deprecated_at.is_none())
        .collect();

    let mut candidates: Vec<(u8, usize, String, String)> = Vec::new();
    for (col_idx, header) in headers.iter().enumerate() {
        let trimmed = header.trim();
        if trimmed.is_empty() {
            continue;
        }
        let norm_header = normalize_key(trimmed);

        for (field_name, field_spec) in &active_fields {
            let norm_field = normalize_key(field_name);
            let score = if trimmed == field_name.as_str() {
                Some(3)
            } else if norm_header == norm_field {
                Some(2)
            } else if synonym_matches(&norm_header, field_name, field_spec) {
                Some(1)
            } else {
                None
            };
            if let Some(rank) = score {
                candidates.push((rank, col_idx, header.clone(), (*field_name).clone()));
            }
        }
    }

    // Highest confidence first, then earliest column, then deterministic field order.
    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.3.cmp(&b.3))
    });

    let mut mappings = BTreeMap::new();
    let mut used_headers = BTreeSet::new();
    let mut used_targets = BTreeSet::new();

    for (_, _, header, target) in candidates {
        if used_headers.contains(&header) || used_targets.contains(&target) {
            continue;
        }
        used_headers.insert(header.clone());
        used_targets.insert(target.clone());
        mappings.insert(header, target);
    }

    mappings
}

/// Apply user/AI `column_overrides` on top of deterministic auto-mapping.
///
/// An override value of `""` explicitly ignores/unmaps that source column.
#[must_use]
pub fn resolve_column_mappings(
    source_columns: &[String],
    entity_spec: &EntitySpec,
    column_overrides: &BTreeMap<String, String>,
) -> (BTreeMap<String, String>, Vec<String>) {
    let mut mappings = auto_map_columns(source_columns, entity_spec);

    for (src, dst) in column_overrides {
        let src_trimmed = src.trim();
        let dst_trimmed = dst.trim();
        if !source_columns.iter().any(|c| c == src_trimmed) {
            continue;
        }
        if dst_trimmed.is_empty() {
            mappings.remove(src_trimmed);
            continue;
        }
        if entity_spec.fields.contains_key(dst_trimmed) {
            // Remove any prior column targeting the same field to keep 1:1 mapping clean.
            mappings.retain(|existing_src, existing_dst| {
                existing_src == src_trimmed || existing_dst != dst_trimmed
            });
            mappings.insert(src_trimmed.to_string(), dst_trimmed.to_string());
        }
    }

    let unmapped = source_columns
        .iter()
        .filter(|col| !mappings.contains_key(*col))
        .cloned()
        .collect();

    (mappings, unmapped)
}

/// Validate a batch of mapped string rows against `entity_spec`.
#[must_use]
pub fn validate_import_rows(
    entity_name: &str,
    entity_spec: &EntitySpec,
    raw_rows: &[BTreeMap<String, String>],
    now_ms: i64,
    tz_offset_secs: i32,
) -> Vec<ImportRowPreview> {
    raw_rows
        .iter()
        .enumerate()
        .map(|(idx, row)| {
            revalidate_import_row(
                entity_name,
                entity_spec,
                (idx + 1) as u32,
                row,
                now_ms,
                tz_offset_secs,
            )
        })
        .collect()
}

/// Re-validate a single row (e.g. after double-click inline editing or Channel 2C AI repair).
#[must_use]
pub fn revalidate_import_row(
    entity_name: &str,
    entity_spec: &EntitySpec,
    row_index: u32,
    raw_fields: &BTreeMap<String, String>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> ImportRowPreview {
    let mut fields = BTreeMap::new();
    let mut typed_values = BTreeMap::new();
    let mut field_errors = BTreeMap::new();
    let mut defaulted_fields = Vec::new();

    for (field_name, field_spec) in &entity_spec.fields {
        if field_spec.deprecated_at.is_some() && !raw_fields.contains_key(field_name) {
            continue;
        }

        let raw = raw_fields
            .get(field_name)
            .map(String::as_str)
            .unwrap_or("")
            .trim();

        if raw.is_empty() {
            if field_spec.system {
                fields.insert(field_name.clone(), String::new());
            } else if let Some(default_val) = &field_spec.default {
                fields.insert(field_name.clone(), format_holm_value(default_val));
                typed_values.insert(field_name.clone(), default_val.clone());
                defaulted_fields.push(field_name.clone());
            } else if field_spec.field_type == FieldType::Timestamp && field_spec.required {
                let default_ts = HolmValue::TimestampMs(now_ms);
                fields.insert(field_name.clone(), now_ms.to_string());
                typed_values.insert(field_name.clone(), default_ts);
                defaulted_fields.push(field_name.clone());
            } else if field_spec.required {
                fields.insert(field_name.clone(), String::new());
                field_errors.insert(field_name.clone(), "必填字段不能为空".to_string());
            } else {
                fields.insert(field_name.clone(), String::new());
            }
            continue;
        }

        let candidate = match normalize_raw_field(raw, field_spec, now_ms, tz_offset_secs) {
            Ok(val) => val,
            Err(err_msg) => {
                fields.insert(field_name.clone(), raw.to_string());
                field_errors.insert(field_name.clone(), err_msg);
                continue;
            }
        };

        match coerce_and_validate_field(entity_name, field_name, field_spec, candidate) {
            Ok(validated) => {
                fields.insert(field_name.clone(), format_holm_value(&validated));
                typed_values.insert(field_name.clone(), validated);
            }
            Err(err) => {
                fields.insert(field_name.clone(), raw.to_string());
                field_errors.insert(field_name.clone(), friendly_runtime_error(&err, field_spec));
            }
        }
    }

    ImportRowPreview {
        row_index,
        valid: field_errors.is_empty(),
        fields,
        typed_values,
        field_errors,
        defaulted_fields,
    }
}

/// Convert a validated [`ImportRowPreview`] into a `holm-storage` JSON payload map.
pub fn typed_row_to_storage_payload(
    row: &ImportRowPreview,
) -> Result<BTreeMap<String, Value>, ImportError> {
    let mut payload = BTreeMap::new();
    for (k, v) in &row.typed_values {
        if v.is_null() {
            continue;
        }
        let json_val = holm_to_storage_json(v).map_err(|err| ImportError::Serialization {
            message: err.to_string(),
        })?;
        payload.insert(k.clone(), json_val);
    }
    Ok(payload)
}

/// Strip common currency symbols (`¥`, `￥`, `$`, `€`, `£`, `₩`, `NT$`, `HK$`, `US$`,
/// `CNY`, `RMB`, `USD`, `EUR`, `GBP`, `JPY`, `HKD`, `TWD`, `SGD`, `CAD`, `AUD`, `KRW`, `CHF`),
/// accounting parentheses `(123.45)`, full-width whitespace, and thousand-separator commas.
#[must_use]
pub fn clean_number_str(raw: &str) -> String {
    let mut s = raw
        .trim()
        .replace(['\u{3000}', ' '], "")
        .replace([',', '，'], "")
        .replace('．', ".");

    let mut is_negative = false;
    // Accounting negative notation: "(123.45)" or "（123.45）".
    if (s.starts_with('(') && s.ends_with(')')) || (s.starts_with('（') && s.ends_with('）')) {
        let inner = s
            .strip_prefix('(')
            .and_then(|v| v.strip_suffix(')'))
            .or_else(|| s.strip_prefix('（').and_then(|v| v.strip_suffix('）')));
        if let Some(inner_str) = inner {
            if !inner_str.is_empty() && inner_str.chars().any(|c| c.is_ascii_digit()) {
                is_negative = true;
                s = inner_str.to_string();
            }
        }
    }

    loop {
        if let Some(rest) = s.strip_prefix('-').or_else(|| s.strip_prefix('−')) {
            is_negative = !is_negative;
            s = rest.to_string();
        } else if let Some(rest) = s.strip_prefix('+') {
            s = rest.to_string();
        } else if let Some(rest) = strip_currency_prefix(&s) {
            s = rest.to_string();
        } else {
            break;
        }
    }

    while let Some(rest) = strip_currency_suffix(&s) {
        s = rest.to_string();
    }

    if is_negative && !s.is_empty() {
        format!("-{s}")
    } else {
        s
    }
}

/// Parse Unix ms/s, RFC 3339, or common `YYYY-MM-DD[ HH:mm[:ss]]` / `YYYY/MM/DD` strings to Unix ms.
#[must_use]
pub fn parse_timestamp_to_ms(raw: &str, tz_offset_secs: i32) -> Option<i64> {
    parse_timestamp_to_ms_with_ref(raw, None, tz_offset_secs)
}

/// Parse timestamps with an optional reference `now_ms` to support short dates (`MM-DD`, `M月D日`)
/// and relative keywords (`今天`, `昨天`, `前天`, `today`, `yesterday`) during offline batch import.
#[must_use]
pub fn parse_timestamp_to_ms_with_ref(
    raw: &str,
    ref_now_ms: Option<i64>,
    tz_offset_secs: i32,
) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Recognize compact 8-digit calendar dates (YYYYMMDD) before falling back to Unix seconds.
    if trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(nd) = NaiveDate::parse_from_str(trimmed, "%Y%m%d") {
            if (1900..=2100).contains(&nd.year()) {
                let ndt = nd.and_hms_opt(0, 0, 0)?;
                if let Some(offset) = FixedOffset::east_opt(tz_offset_secs) {
                    if let Some(dt) = offset.from_local_datetime(&ndt).earliest() {
                        return Some(dt.timestamp_millis());
                    }
                }
            }
        }
    }

    // Pure integer Unix timestamp (seconds or milliseconds).
    if let Ok(num) = trimmed.parse::<i64>() {
        let digits = trimmed.trim_start_matches(['-', '+']).len();
        return if digits >= 12 {
            Some(num)
        } else {
            num.checked_mul(1000)
        };
    }

    // RFC 3339 with explicit offset.
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp_millis());
    }

    let offset = FixedOffset::east_opt(tz_offset_secs)?;

    // Relative keywords anchored to ref_now_ms when provided.
    if let Some(now_ms) = ref_now_ms {
        if let Some(now_dt) = offset.timestamp_millis_opt(now_ms).single() {
            let today = now_dt.date_naive();
            let lower = trimmed.to_lowercase();
            let rel_days = match lower.as_str() {
                "今天" | "今日" | "today" | "刚刚" | "now" => Some(0i64),
                "昨天" | "昨日" | "yesterday" => Some(-1i64),
                "前天" | "day before yesterday" => Some(-2i64),
                _ => None,
            };
            if let Some(delta) = rel_days {
                let d = today + chrono::Duration::days(delta);
                let ndt = d.and_hms_opt(0, 0, 0)?;
                return offset
                    .from_local_datetime(&ndt)
                    .earliest()
                    .map(|dt| dt.timestamp_millis());
            }
        }
    }

    const DATETIME_FORMATS: &[&str] = &[
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
        "%Y.%m.%d %H:%M:%S",
        "%Y.%m.%d %H:%M",
        "%Y年%m月%d日 %H:%M:%S",
        "%Y年%m月%d日 %H:%M",
        "%Y年%m月%d日%H时%M分",
    ];
    for fmt in DATETIME_FORMATS {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            if let Some(dt) = offset.from_local_datetime(&ndt).earliest() {
                return Some(dt.timestamp_millis());
            }
        }
    }

    const DATE_FORMATS: &[&str] = &["%Y-%m-%d", "%Y/%m/%d", "%Y.%m.%d", "%Y年%m月%d日", "%Y%m%d"];
    for fmt in DATE_FORMATS {
        // Avoid interpreting random short integers as YYYYMMDD unless exact 8 digits.
        if *fmt == "%Y%m%d" && (trimmed.len() != 8 || !trimmed.bytes().all(|b| b.is_ascii_digit()))
        {
            continue;
        }
        if let Ok(nd) = NaiveDate::parse_from_str(trimmed, fmt) {
            let ndt = nd.and_hms_opt(0, 0, 0)?;
            if let Some(dt) = offset.from_local_datetime(&ndt).earliest() {
                return Some(dt.timestamp_millis());
            }
        }
    }

    // Short yearless dates (MM-DD, MM/DD, M.D, M月D日) anchored to reference year.
    if let Some(now_ms) = ref_now_ms {
        if let Some(now_dt) = offset.timestamp_millis_opt(now_ms).single() {
            let year = now_dt.year();
            if let Some(nd) = parse_short_month_day(trimmed, year) {
                let ndt = nd.and_hms_opt(0, 0, 0)?;
                if let Some(dt) = offset.from_local_datetime(&ndt).earliest() {
                    return Some(dt.timestamp_millis());
                }
            }
        }
    }

    None
}

fn parse_short_month_day(raw: &str, year: i32) -> Option<NaiveDate> {
    let normalized = raw.trim().replace(['号', '日'], "");
    if let Some((m_str, d_str)) = normalized.split_once('月') {
        let m: u32 = m_str.trim().parse().ok()?;
        let d: u32 = d_str.trim().parse().ok()?;
        return NaiveDate::from_ymd_opt(year, m, d);
    }
    for sep in ['-', '/', '.'] {
        if let Some((m_str, d_str)) = raw.split_once(sep) {
            if d_str.contains(sep) {
                continue;
            }
            if m_str.len() <= 2 && d_str.len() <= 2 {
                let m: u32 = m_str.trim().parse().ok()?;
                let d: u32 = d_str.trim().parse().ok()?;
                if let Some(nd) = NaiveDate::from_ymd_opt(year, m, d) {
                    return Some(nd);
                }
            }
        }
    }
    None
}

fn normalize_raw_field(
    raw: &str,
    spec: &FieldSpec,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<HolmValue, String> {
    match spec.field_type {
        FieldType::Text => Ok(HolmValue::Text(raw.to_string())),
        FieldType::Enum => Ok(HolmValue::Text(raw.trim().to_string())),
        FieldType::Number => {
            let cleaned = clean_number_str(raw);
            if cleaned.is_empty() {
                return Err("数值格式无效".to_string());
            }
            if let Ok(i) = cleaned.parse::<i64>() {
                Ok(HolmValue::Int(i))
            } else if let Some(f) = cleaned.parse::<f64>().ok().filter(|f| f.is_finite()) {
                Ok(HolmValue::Float(f))
            } else {
                Err(format!("无法解析为数字：`{raw}`"))
            }
        }
        FieldType::Timestamp => parse_timestamp_to_ms_with_ref(raw, Some(now_ms), tz_offset_secs)
            .map(HolmValue::TimestampMs)
            .ok_or_else(|| format!("无法解析日期时间：`{raw}`")),
        FieldType::Bool => match raw.trim().to_lowercase().as_str() {
            "true" | "t" | "yes" | "y" | "1" | "on" | "ok" | "done" | "是" | "对" | "已"
            | "已完成" | "完成" | "✓" | "✔" | "☑" | "enabled" => {
                Ok(HolmValue::Bool(true))
            }
            "false" | "f" | "no" | "n" | "0" | "off" | "否" | "错" | "未" | "未完成" | "×"
            | "✗" | "☐" | "disabled" => Ok(HolmValue::Bool(false)),
            _ => Err(format!("无法解析布尔值：`{raw}`（支持 true/false/是/否）")),
        },
    }
}

fn friendly_runtime_error(err: &RuntimeError, spec: &FieldSpec) -> String {
    match err {
        RuntimeError::ConstraintViolation { code, message, .. } => match *code {
            "enum_mismatch" => {
                if let Some(allowed) = &spec.enum_values {
                    let preview = if allowed.len() > 6 {
                        format!("{} 等 {} 项", allowed[..6].join("、"), allowed.len())
                    } else {
                        allowed.join("、")
                    };
                    format!("不在允许枚举内（可选：{preview}）")
                } else {
                    "枚举值不合法".to_string()
                }
            }
            "below_min" => format!("数值低于下限（{message}）"),
            "above_max" => format!("数值超过上限（{message}）"),
            _ => message.clone(),
        },
        RuntimeError::MissingRequiredField { .. } => "必填字段不能为空".to_string(),
        RuntimeError::FieldTypeMismatch { expected, .. } => {
            format!("类型不匹配，期望 {expected}")
        }
        other => other.to_string(),
    }
}

fn apply_mapping_to_row_map(
    row: &BTreeMap<String, String>,
    mappings: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut mapped = BTreeMap::new();
    for (src, dst) in mappings {
        if let Some(val) = row.get(src) {
            mapped.insert(dst.clone(), val.clone());
        }
    }
    mapped
}

fn json_scalar_to_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Object(map) if map.len() == 1 => {
            if let Some(Value::Number(n)) = map.get("timestamp_ms") {
                n.to_string()
            } else {
                serde_json::to_string(value).unwrap_or_default()
            }
        }
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn format_holm_value(val: &HolmValue) -> String {
    match val {
        HolmValue::Null => String::new(),
        HolmValue::Bool(b) => b.to_string(),
        HolmValue::Int(i) => i.to_string(),
        HolmValue::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{f:.0}")
            } else {
                format!("{f}")
            }
        }
        HolmValue::Text(s) => s.clone(),
        HolmValue::TimestampMs(ms) => ms.to_string(),
    }
}

fn strip_currency_prefix(s: &str) -> Option<&str> {
    const SYMBOLS: &[&str] = &["¥", "￥", "$", "＄", "€", "£", "₩", "₫"];
    for sym in SYMBOLS {
        if let Some(rest) = s.strip_prefix(sym) {
            return Some(rest);
        }
    }
    const ASCII_PREFIXES: &[&str] = &[
        "hk$", "us$", "nt$", "sg$", "ca$", "au$", "cny", "rmb", "usd", "eur", "gbp", "jpy", "hkd",
        "twd", "sgd", "cad", "aud", "krw", "chf",
    ];
    let lower = s.to_lowercase();
    for prefix in ASCII_PREFIXES {
        if lower.starts_with(prefix) && s.is_char_boundary(prefix.len()) {
            return Some(&s[prefix.len()..]);
        }
    }
    None
}

fn strip_currency_suffix(s: &str) -> Option<&str> {
    const SYMBOLS: &[&str] = &[
        "¥",
        "￥",
        "$",
        "＄",
        "€",
        "£",
        "₩",
        "人民币",
        "块钱",
        "美元",
        "港币",
        "欧元",
        "英镑",
        "日元",
        "新台币",
        "元",
        "块",
    ];
    for sym in SYMBOLS {
        if let Some(rest) = s.strip_suffix(sym) {
            return Some(rest);
        }
    }
    const ASCII_SUFFIXES: &[&str] = &[
        "cny", "rmb", "usd", "eur", "gbp", "jpy", "hkd", "twd", "sgd", "cad", "aud", "krw", "chf",
    ];
    let lower = s.to_lowercase();
    for suffix in ASCII_SUFFIXES {
        if lower.ends_with(suffix) && s.is_char_boundary(s.len() - suffix.len()) {
            return Some(&s[..s.len() - suffix.len()]);
        }
    }
    None
}

fn normalize_key(input: &str) -> String {
    input
        .trim()
        .to_lowercase()
        .chars()
        .filter(|ch| {
            !matches!(
                ch,
                ' ' | '\t' | '\u{3000}' | '_' | '-' | '(' | ')' | '（' | '）'
            )
        })
        .collect()
}

fn synonym_matches(norm_header: &str, field_name: &str, field_spec: &FieldSpec) -> bool {
    let norm_field = normalize_key(field_name);
    for (group_targets, aliases) in SYNONYM_GROUPS {
        let target_matches = group_targets.iter().any(|t| {
            norm_field == *t || (t == &"__ts__" && field_spec.field_type == FieldType::Timestamp)
        });
        if target_matches && aliases.contains(&norm_header) {
            return true;
        }
    }
    false
}

/// Deterministic synonym groups (all keys normalized via [`normalize_key`]).
const SYNONYM_GROUPS: &[(&[&str], &[&str])] = &[
    (
        &["amount", "price", "cost", "fee", "value"],
        &[
            "amount",
            "cost",
            "price",
            "money",
            "total",
            "fee",
            "金额",
            "价格",
            "费用",
            "实付",
            "实付元",
            "金额元",
            "消费",
            "支出",
            "收入",
            "数额",
            "花费",
            "单价",
        ],
    ),
    (
        &["title", "name", "item", "label", "merchant"],
        &[
            "title", "name", "item", "subject", "merchant", "drink", "product", "book", "名称",
            "标题", "项目", "商户", "商家", "商品", "饮品", "事项", "主题", "书名", "书籍", "作品",
        ],
    ),
    (
        &["note", "memo", "comment", "remark", "description"],
        &[
            "note",
            "notes",
            "memo",
            "comment",
            "comments",
            "remark",
            "remarks",
            "desc",
            "description",
            "备注",
            "说明",
            "描述",
            "附注",
        ],
    ),
    (
        &["category", "type", "kind", "tag"],
        &[
            "category", "cat", "type", "kind", "group", "tag", "分类", "类别", "类型", "分组",
            "标签",
        ],
    ),
    (
        &["mg", "caffeine", "dose"],
        &[
            "mg",
            "caffeine",
            "caffeinemg",
            "dose",
            "咖啡因",
            "咖啡因mg",
            "剂量",
            "毫克",
        ],
    ),
    (
        &["habit", "activity", "routine"],
        &["habit", "activity", "routine", "习惯", "运动", "打卡项"],
    ),
    (
        &["duration", "minutes", "mins", "durationmin"],
        &[
            "duration",
            "minutes",
            "mins",
            "durationmin",
            "时长",
            "分钟",
            "耗时",
            "用时",
            "运动时长",
        ],
    ),
    (
        &["distance", "km", "distancekm", "mileage"],
        &[
            "distance",
            "distancekm",
            "km",
            "mileage",
            "dist",
            "距离",
            "公里",
            "公里数",
            "里程",
            "千米",
        ],
    ),
    (
        &["pages", "page", "progress"],
        &[
            "pages",
            "page",
            "pagecount",
            "progress",
            "页数",
            "页",
            "已读页数",
            "进度",
            "读完页数",
        ],
    ),
    (
        &["rating", "score", "stars", "grade"],
        &[
            "rating", "score", "star", "stars", "grade", "rate", "评分", "打分", "星级", "分数",
            "得分",
        ],
    ),
    (
        &["sizeml", "ml", "volume", "water"],
        &[
            "sizeml",
            "ml",
            "volume",
            "vol",
            "water",
            "capacity",
            "容量",
            "毫升",
            "体积",
            "杯量",
            "饮水量",
        ],
    ),
    (
        &["weight", "kg", "mass"],
        &["weight", "weightkg", "kg", "mass", "体重", "重量", "公斤"],
    ),
    (
        &["status", "state"],
        &["status", "state", "阶段", "状态", "阅读状态", "完成状态"],
    ),
    (
        &["completed", "done", "checked", "reimbursable"],
        &[
            "completed",
            "done",
            "finished",
            "checked",
            "isdone",
            "已完成",
            "是否完成",
            "完成状态",
            "完成",
            "可报销",
            "报销",
        ],
    ),
    (
        &["count", "qty", "quantity", "times"],
        &[
            "count", "qty", "quantity", "times", "num", "数量", "次数", "件数", "份数",
        ],
    ),
    (
        &["book", "author", "album", "movie"],
        &[
            "book",
            "booktitle",
            "书名",
            "书籍",
            "作品",
            "作者",
            "电影",
            "专辑",
        ],
    ),
    (
        &[
            "__ts__",
            "date",
            "time",
            "timestamp",
            "occurredat",
            "createdat",
            "loggedat",
        ],
        &[
            "date",
            "time",
            "datetime",
            "timestamp",
            "ts",
            "at",
            "when",
            "occurredat",
            "createdat",
            "loggedat",
            "recordedat",
            "日期",
            "时间",
            "发生时间",
            "记录时间",
            "交易时间",
            "消费时间",
            "打卡时间",
            "账单日期",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn ledger_entity() -> EntitySpec {
        let mut fields = BTreeMap::new();
        fields.insert(
            "title".to_string(),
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
            "amount".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: true,
                default: None,
                min: Some(0.0),
                max: Some(1_000_000.0),
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "category".to_string(),
            FieldSpec {
                field_type: FieldType::Enum,
                required: false,
                default: Some(HolmValue::Text("其他".to_string())),
                min: None,
                max: None,
                enum_values: Some(vec![
                    "餐饮".to_string(),
                    "交通".to_string(),
                    "居住".to_string(),
                    "娱乐".to_string(),
                    "其他".to_string(),
                ]),
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "occurred_at".to_string(),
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
            "reimbursable".to_string(),
            FieldSpec {
                field_type: FieldType::Bool,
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
        EntitySpec {
            label: Some("账目".to_string()),
            fields,
        }
    }

    const NOW_MS: i64 = 1_766_200_000_000;
    const TZ_UTC8: i32 = 8 * 3600;

    #[test]
    fn rfc4180_handles_bom_quoted_newlines_escaped_quotes_and_crlf() {
        let csv = "\u{FEFF}名称,金额,分类,日期,备注,reimbursable\r\n\
\"星巴克\n(静安寺)\",\"¥1,234.50\",餐饮,2026-12-20 09:30,\"\"\"拿铁\"\" 加浓\",是\r\n\
地铁,￥6.00,交通,2026/12/20,\"早高峰, 刷卡\",false\r\n";

        let res = parse_batch_input(
            "expense",
            &ledger_entity(),
            csv,
            BatchInputFormat::Auto,
            &BTreeMap::new(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();

        assert_eq!(res.detected_format, BatchInputFormat::Csv);
        assert!(res.unmapped_columns.is_empty());
        assert_eq!(res.rows.len(), 2);

        let r1 = &res.rows[0];
        assert!(r1.valid, "unexpected errors: {:?}", r1.field_errors);
        assert_eq!(r1.fields["title"], "星巴克\n(静安寺)");
        assert_eq!(r1.fields["amount"], "1234.5");
        assert_eq!(r1.typed_values["amount"], HolmValue::Float(1234.5));
        assert_eq!(r1.fields["category"], "餐饮");
        assert_eq!(r1.fields["note"], "\"拿铁\" 加浓");
        assert_eq!(r1.typed_values["reimbursable"], HolmValue::Bool(true));

        let r2 = &res.rows[1];
        assert!(r2.valid, "unexpected errors: {:?}", r2.field_errors);
        assert_eq!(r2.fields["amount"], "6");
        assert_eq!(r2.fields["note"], "早高峰, 刷卡");
        assert_eq!(r2.typed_values["reimbursable"], HolmValue::Bool(false));
    }

    #[test]
    fn non_utf8_bytes_return_friendly_chinese_error() {
        // Invalid UTF-8 bytes resembling GBK Chinese CSV header.
        let gbk_like = b"\xc3\xfb\xb3\xc6,\xbd\xf0\xb6\xee\n\xb2\xe2\xca\xd4,10\n";
        let err = parse_batch_bytes(
            "expense",
            &ledger_entity(),
            gbk_like,
            BatchInputFormat::Auto,
            &BTreeMap::new(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap_err();
        assert_eq!(err, ImportError::NonUtf8Input);
        assert_eq!(err.to_string(), NON_UTF8_ERROR_MESSAGE);
    }

    #[test]
    fn unclosed_quote_returns_malformed_delimited_error() {
        let csv = "title,amount,occurred_at\n\"unclosed,10,2026-12-20\n";
        let err = parse_delimited_rfc4180(csv, ',').unwrap_err();
        assert!(matches!(err, ImportError::MalformedDelimited { .. }));
    }

    #[test]
    fn tsv_and_json_array_parsing_work() {
        let tsv = "title\tamount\tcategory\toccurred_at\nCoffee\t$18.5\t餐饮\t2026-12-20\n";
        let tsv_res = parse_batch_input(
            "expense",
            &ledger_entity(),
            tsv,
            BatchInputFormat::Auto,
            &BTreeMap::new(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(tsv_res.detected_format, BatchInputFormat::Tsv);
        assert_eq!(tsv_res.rows.len(), 1);
        assert!(tsv_res.rows[0].valid);
        assert_eq!(tsv_res.rows[0].fields["amount"], "18.5");

        let json_arr = r#"[
            {"title": "Netflix", "amount": "¥68", "category": "娱乐"},
            {"title": "BadRow", "amount": "免费?", "category": "星巴克"}
        ]"#;
        let json_res =
            parse_json_rows("expense", &ledger_entity(), json_arr, NOW_MS, TZ_UTC8).unwrap();
        assert_eq!(json_res.detected_format, BatchInputFormat::JsonArray);
        assert_eq!(json_res.rows.len(), 2);

        // Missing required timestamp gets defaulted to NOW_MS and flagged.
        assert!(json_res.rows[0].valid);
        assert!(json_res.rows[0]
            .defaulted_fields
            .contains(&"occurred_at".to_string()));
        assert_eq!(
            json_res.rows[0].typed_values["occurred_at"],
            HolmValue::TimestampMs(NOW_MS)
        );

        // Invalid row retains exact field errors for Channel 2C repair.
        assert!(!json_res.rows[1].valid);
        assert!(json_res.rows[1].field_errors.contains_key("amount"));
        assert!(json_res.rows[1].field_errors.contains_key("category"));
        assert_eq!(build_error_rows_subset(&json_res.rows).len(), 1);
    }

    #[test]
    fn column_overrides_and_sample_builder_apply_deterministically() {
        let csv = "交易流水号,账单方,花销,渠道\nTX01,咖啡店,¥32.00,餐饮\nTX02,公交,¥2.00,交通\nTX03,午餐,¥45.00,餐饮\nTX04,晚餐,¥60.00,餐饮\n";
        let initial = parse_batch_input(
            "expense",
            &ledger_entity(),
            csv,
            BatchInputFormat::Csv,
            &BTreeMap::new(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert!(initial.unmapped_columns.contains(&"账单方".to_string()));
        assert!(initial.unmapped_columns.contains(&"花销".to_string()));
        assert!(initial.unmapped_columns.contains(&"渠道".to_string()));

        // Smart mapping sample sends ONLY headers + at most 3 rows.
        let parsed_raw = parse_delimited_rfc4180(csv, ',').unwrap();
        let sample = build_column_mapping_sample(&parsed_raw[0], &parsed_raw[1..]);
        assert_eq!(sample.headers.len(), 4);
        assert_eq!(sample.sample_rows.len(), MAX_SMART_MAPPING_SAMPLE_ROWS);

        let mut overrides = BTreeMap::new();
        overrides.insert("账单方".to_string(), "title".to_string());
        overrides.insert("花销".to_string(), "amount".to_string());
        overrides.insert("渠道".to_string(), "category".to_string());
        overrides.insert("交易流水号".to_string(), String::new());

        let remapped = parse_batch_input(
            "expense",
            &ledger_entity(),
            csv,
            BatchInputFormat::Csv,
            &overrides,
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(remapped.rows.len(), 4);
        assert!(remapped.rows.iter().all(|r| r.valid));
        assert_eq!(remapped.rows[0].fields["title"], "咖啡店");
        assert_eq!(remapped.rows[0].fields["amount"], "32");
        assert_eq!(remapped.rows[3].fields["title"], "晚餐");
    }

    #[test]
    fn revalidate_row_after_inline_edit_clears_error() {
        let mut raw = BTreeMap::new();
        raw.insert("title".to_string(), "Netflix".to_string());
        raw.insert("amount".to_string(), "每季度120".to_string());
        raw.insert("category".to_string(), "订阅".to_string());

        let bad = revalidate_import_row("expense", &ledger_entity(), 2, &raw, NOW_MS, TZ_UTC8);
        assert!(!bad.valid);
        assert_eq!(bad.row_index, 2);
        assert!(bad.field_errors.contains_key("amount"));
        assert!(bad.field_errors.contains_key("category"));

        raw.insert("amount".to_string(), "¥40".to_string());
        raw.insert("category".to_string(), "娱乐".to_string());
        let fixed = revalidate_import_row("expense", &ledger_entity(), 2, &raw, NOW_MS, TZ_UTC8);
        assert!(fixed.valid);
        assert!(fixed.field_errors.is_empty());

        let storage_payload = typed_row_to_storage_payload(&fixed).unwrap();
        assert_eq!(storage_payload["amount"], serde_json::json!(40));
        assert_eq!(storage_payload["category"], serde_json::json!("娱乐"));
        assert_eq!(storage_payload["occurred_at"], serde_json::json!(NOW_MS));
    }

    #[test]
    fn currency_and_timestamp_cleaning_edge_cases() {
        assert_eq!(clean_number_str(" ¥1,234.50 "), "1234.50");
        assert_eq!(clean_number_str("-￥2,000"), "-2000");
        assert_eq!(clean_number_str("¥-2,000"), "-2000");
        assert_eq!(clean_number_str("USD 99.9"), "99.9");
        assert_eq!(clean_number_str("1,000元"), "1000");
        assert_eq!(clean_number_str("免费?"), "免费?");

        // 2026-12-20 00:00:00 +08:00 == 2026-12-19 16:00:00 UTC.
        let expected_utc_ms = 1_797_696_000_000i64;
        assert_eq!(
            parse_timestamp_to_ms("2026-12-20", TZ_UTC8),
            Some(expected_utc_ms)
        );
        assert_eq!(
            parse_timestamp_to_ms("2026/12/20 00:00", TZ_UTC8),
            Some(expected_utc_ms)
        );
        assert_eq!(
            parse_timestamp_to_ms("1797696000", TZ_UTC8),
            Some(expected_utc_ms)
        );
        assert_eq!(
            parse_timestamp_to_ms("1797696000000", TZ_UTC8),
            Some(expected_utc_ms)
        );
        assert_eq!(parse_timestamp_to_ms("not-a-date", TZ_UTC8), None);
    }

    #[test]
    fn v040_offline_heuristics_handle_accounting_currency_short_dates_bools_and_synonyms() {
        assert_eq!(clean_number_str("(1,234.50)"), "-1234.50");
        assert_eq!(clean_number_str("（¥98.00）"), "-98.00");
        assert_eq!(clean_number_str("NT$320"), "320");
        assert_eq!(clean_number_str("JPY 1,500"), "1500");
        assert_eq!(clean_number_str("99.5美元"), "99.5");
        assert_eq!(clean_number_str("42块钱"), "42");
        assert_eq!(clean_number_str("−12.5"), "-12.5");

        // Short yearless dates anchored to 2026-12-20 (+08:00).
        let ref_ms = 1_797_696_000_000i64; // 2026-12-20 00:00:00 +08:00
        let expected_dec18 = 1_797_523_200_000i64; // 2026-12-18 00:00:00 +08:00
        assert_eq!(
            parse_timestamp_to_ms_with_ref("12-18", Some(ref_ms), TZ_UTC8),
            Some(expected_dec18)
        );
        assert_eq!(
            parse_timestamp_to_ms_with_ref("12/18", Some(ref_ms), TZ_UTC8),
            Some(expected_dec18)
        );
        assert_eq!(
            parse_timestamp_to_ms_with_ref("12月18日", Some(ref_ms), TZ_UTC8),
            Some(expected_dec18)
        );
        assert_eq!(
            parse_timestamp_to_ms_with_ref("前天", Some(ref_ms), TZ_UTC8),
            Some(expected_dec18)
        );
        assert_eq!(
            parse_timestamp_to_ms_with_ref("20261218", Some(ref_ms), TZ_UTC8),
            Some(expected_dec18)
        );

        let csv = "书名,已读页数,评分,完成状态,账单日期\n\
小王子,96,5,已完成,12月18日\n\
海边的卡夫卡,120,4,未完成,昨天\n";
        let mut fields = BTreeMap::new();
        fields.insert(
            "title".to_string(),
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
            "pages".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: true,
                default: None,
                min: Some(1.0),
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "rating".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: false,
                default: None,
                min: Some(1.0),
                max: Some(5.0),
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "completed".to_string(),
            FieldSpec {
                field_type: FieldType::Bool,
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
            "logged_at".to_string(),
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
        let book_entity = EntitySpec {
            label: Some("阅读".to_string()),
            fields,
        };
        let parsed = parse_batch_input(
            "book",
            &book_entity,
            csv,
            BatchInputFormat::Auto,
            &BTreeMap::new(),
            ref_ms,
            TZ_UTC8,
        )
        .unwrap();
        assert!(
            parsed.unmapped_columns.is_empty(),
            "unmapped: {:?}",
            parsed.unmapped_columns
        );
        assert!(
            parsed.rows[0].valid,
            "row0 errors: {:?}",
            parsed.rows[0].field_errors
        );
        assert!(
            parsed.rows[1].valid,
            "row1 errors: {:?}",
            parsed.rows[1].field_errors
        );
        assert_eq!(
            parsed.rows[0].typed_values["completed"],
            HolmValue::Bool(true)
        );
        assert_eq!(
            parsed.rows[1].typed_values["completed"],
            HolmValue::Bool(false)
        );
    }

    #[test]
    fn five_hundred_rows_parse_and_validate_under_100ms() {
        let mut csv = String::from("title,amount,category,occurred_at,note\n");
        for i in 0..MAX_IMPORT_RECORDS {
            csv.push_str(&format!(
                "商户-{i},\"¥{}.50\",餐饮,2026-12-20 12:00,\"备注 {i}\"\n",
                1000 + i
            ));
        }

        let start = Instant::now();
        let res = parse_batch_input(
            "expense",
            &ledger_entity(),
            &csv,
            BatchInputFormat::Auto,
            &BTreeMap::new(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        let elapsed = start.elapsed();

        assert_eq!(res.rows.len(), MAX_IMPORT_RECORDS);
        assert!(res.rows.iter().all(|r| r.valid));
        assert!(
            elapsed.as_millis() < 100,
            "expected 500-row parse+validate < 100ms, got {elapsed:?}"
        );
    }
}
