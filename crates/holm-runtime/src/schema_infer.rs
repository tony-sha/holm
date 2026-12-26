//! Deterministic "drop real data -> 10s island" schema inference & IR generator for Holm v0.5.0.
//!
//! Strictly zero network, zero API key required, and zero `holm-validator` / `holm-agent-bridge`
//! dependencies. Reuses RFC 4180 CSV/TSV/JSON parsing from `crate::import` and safe Markdown
//! folder ingestion from `crate::markdown_interop`.
//!
//! Type inference runs in strict priority order at a `>= 85%` non-empty threshold:
//! `Bool -> Timestamp -> Number -> Enum(2..=12 unique, repeat >= 1.5x) -> Text`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use holm_ir::{
    ActionBinding, ActionDef, ActionStep, BucketFillSpec, ChartType, DesktopLayout, EntitySpec,
    FieldSpec, FieldType, FormMode, HolmValue, IndexSlot, IslandIr, IslandMeta, OrderSpec,
    PresentationMode, QuerySpec, SchemaSpec, SortDirection, ThemeBanner, ThemeDensity, ThemeSpec,
    ThemeStyle, ThemeSurface, ThemeTypography, Tone, ViewNode, ViewNodeKind, IR_VERSION_V0_5,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::import::{
    clean_number_str, decode_utf8_input, detect_format, parse_delimited_rfc4180,
    parse_timestamp_to_ms, strip_utf8_bom, BatchInputFormat, MAX_IMPORT_INPUT_BYTES,
    MAX_IMPORT_RECORDS, NON_UTF8_ERROR_MESSAGE,
};
use crate::markdown_interop::{read_markdown_folder, MarkdownError};

/// Confidence threshold required to classify a column as Bool / Timestamp / Number.
pub const TYPE_INFER_THRESHOLD: f64 = 0.85;

/// Minimum repetition ratio (`non_empty_count / unique_count`) for Enum detection.
pub const ENUM_MIN_REPEAT_RATIO: f64 = 1.5;

/// Maximum number of preview rows returned to the live preview UI.
pub const MAX_PREVIEW_ROWS: usize = 20;

/// Supported input source kinds for "drop data -> 10s island".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DropDataFormat {
    Auto,
    Csv,
    Tsv,
    JsonArray,
    MarkdownFolder,
}

/// Errors returned by deterministic schema inference and island generation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SchemaInferError {
    #[error("{NON_UTF8_ERROR_MESSAGE}")]
    NonUtf8Input,

    #[error("输入内容超过大小上限（{actual} 字节 > {max} 字节）")]
    InputTooLarge { actual: usize, max: usize },

    #[error("数据行数超过上限（{actual} 行 > {max} 行），请精简或分批导入")]
    TooManyRows { actual: usize, max: usize },

    #[error("未检测到可用于生成小岛的数据行")]
    EmptyData,

    #[error("数据格式解析失败：{message}")]
    ParseFailed { message: String },

    #[error("Markdown 文件夹读取失败：{0}")]
    Markdown(#[from] MarkdownError),
}

/// One inferred field preserving its exact original human-readable column header.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InferredField {
    /// Legal ASCII `snake_case` identifier (`^[a-z][a-z0-9_]{1,47}$`).
    pub field_name: String,
    /// Exact original header (e.g. `"交易金额"`, `"状态"`) shown in UI (zero bare `snake_case`).
    pub display_label: String,
    pub field_type: FieldType,
    pub required: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub enum_values: Option<Vec<String>>,
    pub index_slot: Option<IndexSlot>,
    pub sample_values: Vec<String>,
    pub confidence: f64,
}

/// Preview row returned to Apple/Android live preview tables (keyed by human-readable `display_label`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewTableRow {
    pub row_index: u32,
    pub display_cells: BTreeMap<String, String>,
    pub field_cells: BTreeMap<String, String>,
}

/// Full deterministic result of inferring a schema and building a draft `IslandIr`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataToIslandPlan {
    pub detected_format: DropDataFormat,
    pub island_id: String,
    pub entity_id: String,
    pub suggested_name: String,
    pub suggested_icon: String,
    pub suggested_accent: String,
    pub suggested_theme: ThemeStyle,
    /// Canonical primitive identifier: `kanban_board`, `timeline`, `heatmap_grid`, `cover_shelf`,
    /// `quadrant_board`, `media_gallery`, `chart`, `metric_grid`, or `list`.
    pub suggested_primitive: String,
    pub row_count: u32,
    pub fields: Vec<InferredField>,
    pub preview_rows: Vec<PreviewTableRow>,
    /// Typed JSON payloads ready for atomic `insert_records_batch` (max 500 rows).
    pub storage_payloads: Vec<BTreeMap<String, Value>>,
    pub draft_ir: IslandIr,
    pub warnings: Vec<String>,
}

/// Options allowing the user to customize the live preview without re-parsing raw data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InferOptions {
    pub title_hint: Option<String>,
    pub theme_override: Option<String>,
    pub primitive_override: Option<String>,
    pub island_name_override: Option<String>,
}

/// Raw tabular representation normalized across CSV, TSV, JSON array, and Markdown folders.
struct RawTable {
    detected_format: DropDataFormat,
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Infer schema & build a draft island plan from raw UTF-8/non-UTF-8 CSV, TSV, or JSON bytes.
pub fn infer_island_from_bytes(
    raw_bytes: &[u8],
    format: DropDataFormat,
    options: &InferOptions,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<DataToIslandPlan, SchemaInferError> {
    if raw_bytes.len() > MAX_IMPORT_INPUT_BYTES {
        return Err(SchemaInferError::InputTooLarge {
            actual: raw_bytes.len(),
            max: MAX_IMPORT_INPUT_BYTES,
        });
    }
    let text = decode_utf8_input(raw_bytes).map_err(|err| match err {
        crate::import::ImportError::NonUtf8Input => SchemaInferError::NonUtf8Input,
        crate::import::ImportError::InputTooLarge { actual, max } => {
            SchemaInferError::InputTooLarge { actual, max }
        }
        other => SchemaInferError::ParseFailed {
            message: other.to_string(),
        },
    })?;
    infer_island_from_text(&text, format, options, now_ms, tz_offset_secs)
}

/// Infer schema & build a draft island plan from CSV, TSV, or JSON text.
pub fn infer_island_from_text(
    raw_text: &str,
    format: DropDataFormat,
    options: &InferOptions,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<DataToIslandPlan, SchemaInferError> {
    let clean = strip_utf8_bom(raw_text);
    if clean.trim().is_empty() {
        return Err(SchemaInferError::EmptyData);
    }
    let resolved_format = match format {
        DropDataFormat::Auto => match detect_format(clean) {
            BatchInputFormat::Tsv => DropDataFormat::Tsv,
            BatchInputFormat::JsonArray => DropDataFormat::JsonArray,
            _ => DropDataFormat::Csv,
        },
        other => other,
    };

    let table = match resolved_format {
        DropDataFormat::Csv => parse_delimited_table(clean, ',', DropDataFormat::Csv)?,
        DropDataFormat::Tsv => parse_delimited_table(clean, '\t', DropDataFormat::Tsv)?,
        DropDataFormat::JsonArray => parse_json_table(clean)?,
        DropDataFormat::MarkdownFolder => {
            return Err(SchemaInferError::ParseFailed {
                message: "Markdown 文件夹请传入目录路径".to_string(),
            });
        }
        DropDataFormat::Auto => unreachable!(),
    };

    build_plan_from_table(table, options, now_ms, tz_offset_secs)
}

/// Infer schema & build a draft island plan from a local Markdown / Obsidian folder.
pub fn infer_island_from_markdown_folder(
    folder_path: &Path,
    options: &InferOptions,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<DataToIslandPlan, SchemaInferError> {
    let folder = read_markdown_folder(folder_path)?;
    if folder.notes.is_empty() {
        return Err(SchemaInferError::EmptyData);
    }
    let mut warnings = folder.warnings;
    let total_notes = folder.notes.len();
    let notes = if total_notes > MAX_IMPORT_RECORDS {
        warnings.push(format!(
            "检测到 {total_notes} 篇笔记，预览与建岛将截取前 {MAX_IMPORT_RECORDS} 篇"
        ));
        &folder.notes[..MAX_IMPORT_RECORDS]
    } else {
        &folder.notes[..]
    };

    // Collect union of all frontmatter keys in deterministic order.
    let mut key_order: Vec<String> = vec!["标题".to_string()];
    let mut seen_keys: BTreeSet<String> = BTreeSet::from(["标题".to_string()]);
    let mut has_tags = false;
    let mut has_body = false;

    for note in notes {
        if !note.tags.is_empty() {
            has_tags = true;
        }
        if !note.body.trim().is_empty() {
            has_body = true;
        }
        for key in note.frontmatter.keys() {
            if matches!(
                key.as_str(),
                "holm_island_id" | "holm_entity" | "holm_record_id" | "title" | "标题" | "tags"
            ) {
                continue;
            }
            if seen_keys.insert(key.clone()) {
                key_order.push(key.clone());
            }
        }
    }
    if has_tags && seen_keys.insert("标签".to_string()) {
        key_order.push("标签".to_string());
    }
    if has_body && seen_keys.insert("正文".to_string()) {
        key_order.push("正文".to_string());
    }

    let mut rows = Vec::with_capacity(notes.len());
    for note in notes {
        let mut row = Vec::with_capacity(key_order.len());
        for col in &key_order {
            let val = match col.as_str() {
                "标题" => note.inferred_title(),
                "标签" => note.tags.join(", "),
                "正文" => note.body.trim().to_string(),
                other => note
                    .frontmatter
                    .get(other)
                    .map(|v| v.to_display_string())
                    .unwrap_or_default(),
            };
            row.push(val);
        }
        rows.push(row);
    }

    let mut opts = options.clone();
    if opts.title_hint.is_none() {
        opts.title_hint = folder_path
            .file_name()
            .and_then(|s| s.to_str())
            .map(ToString::to_string);
    }

    let table = RawTable {
        detected_format: DropDataFormat::MarkdownFolder,
        headers: key_order,
        rows,
        warnings,
    };
    build_plan_from_table(table, &opts, now_ms, tz_offset_secs)
}

// ---------------------------------------------------------------------------
// Table parsing helpers
// ---------------------------------------------------------------------------

fn parse_delimited_table(
    text: &str,
    delimiter: char,
    fmt: DropDataFormat,
) -> Result<RawTable, SchemaInferError> {
    let all_rows =
        parse_delimited_rfc4180(text, delimiter).map_err(|e| SchemaInferError::ParseFailed {
            message: e.to_string(),
        })?;
    if all_rows.is_empty() {
        return Err(SchemaInferError::EmptyData);
    }
    let header_row = &all_rows[0];
    let data_rows = &all_rows[1..];
    if data_rows.is_empty() {
        return Err(SchemaInferError::EmptyData);
    }
    if data_rows.len() > MAX_IMPORT_RECORDS {
        return Err(SchemaInferError::TooManyRows {
            actual: data_rows.len(),
            max: MAX_IMPORT_RECORDS,
        });
    }

    let mut headers: Vec<String> = header_row
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let trimmed = h.trim();
            if trimmed.is_empty() {
                format!("第 {} 列", i + 1)
            } else {
                trimmed.to_string()
            }
        })
        .collect();

    let max_width = data_rows
        .iter()
        .map(|r| r.len())
        .max()
        .unwrap_or(headers.len());
    while headers.len() < max_width {
        headers.push(format!("第 {} 列", headers.len() + 1));
    }

    let rows = data_rows
        .iter()
        .map(|r| {
            let mut normalized = r.clone();
            normalized.resize(headers.len(), String::new());
            normalized
        })
        .collect();

    Ok(RawTable {
        detected_format: fmt,
        headers,
        rows,
        warnings: Vec::new(),
    })
}

fn parse_json_table(text: &str) -> Result<RawTable, SchemaInferError> {
    let val: Value =
        serde_json::from_str(text.trim()).map_err(|e| SchemaInferError::ParseFailed {
            message: format!("JSON 解析失败：{e}"),
        })?;
    let arr = match val {
        Value::Array(items) => items,
        Value::Object(mut obj) => match obj.remove("rows").or_else(|| obj.remove("data")) {
            Some(Value::Array(items)) => items,
            _ => {
                return Err(SchemaInferError::ParseFailed {
                    message: "JSON 顶层需要是对象数组 `[...]`".to_string(),
                });
            }
        },
        _ => {
            return Err(SchemaInferError::ParseFailed {
                message: "JSON 顶层需要是对象数组 `[...]`".to_string(),
            });
        }
    };
    if arr.is_empty() {
        return Err(SchemaInferError::EmptyData);
    }
    if arr.len() > MAX_IMPORT_RECORDS {
        return Err(SchemaInferError::TooManyRows {
            actual: arr.len(),
            max: MAX_IMPORT_RECORDS,
        });
    }

    let mut headers = Vec::new();
    let mut seen = BTreeSet::new();
    let mut objects = Vec::with_capacity(arr.len());
    for (idx, item) in arr.into_iter().enumerate() {
        let Value::Object(map) = item else {
            return Err(SchemaInferError::ParseFailed {
                message: format!("JSON 第 {} 项不是对象", idx + 1),
            });
        };
        for k in map.keys() {
            if seen.insert(k.clone()) {
                headers.push(k.clone());
            }
        }
        objects.push(map);
    }
    if headers.is_empty() {
        return Err(SchemaInferError::EmptyData);
    }

    let rows = objects
        .into_iter()
        .map(|map| {
            headers
                .iter()
                .map(|h| match map.get(h) {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Bool(b)) => b.to_string(),
                    Some(Value::Number(n)) => n.to_string(),
                    Some(Value::Array(a)) => a
                        .iter()
                        .map(|v| match v {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                    Some(other) => other.to_string(),
                })
                .collect()
        })
        .collect();

    Ok(RawTable {
        detected_format: DropDataFormat::JsonArray,
        headers,
        rows,
        warnings: Vec::new(),
    })
}

// ---------------------------------------------------------------------------
// Deterministic column naming & >= 85% type inference
// ---------------------------------------------------------------------------

fn generate_field_name(header: &str, col_idx: usize, used: &mut BTreeSet<String>) -> String {
    let trimmed = header.trim();
    let lower = trimmed.to_ascii_lowercase();

    // Known Chinese/English semantic mappings produce clean IR field names.
    let semantic = match lower.as_str() {
        "标题" | "名称" | "项目" | "事项" | "主题" | "商品" | "商户" | "书名" | "片名"
        | "title" | "name" | "subject" | "item" => Some("title"),
        "金额" | "价格" | "费用" | "支出" | "收入" | "消费" | "花费" | "实付" | "单价"
        | "amount" | "price" | "cost" | "fee" => Some("amount"),
        "收支" | "收支类型" | "资金流向" | "flow" => Some("flow_type"),
        "分类" | "类别" | "类型" | "分组" | "category" | "type" | "kind" => {
            Some("category")
        }
        "状态" | "阶段" | "进度" | "status" | "state" | "stage" => Some("status"),
        "日期" | "时间" | "发生时间" | "记录时间" | "交易时间" | "创建日期" | "date" | "time"
        | "timestamp" | "created_at" | "occurred_at" => Some("occurred_at"),
        "备注" | "说明" | "描述" | "正文" | "内容" | "附注" | "note" | "notes" | "memo"
        | "body" | "content" | "description" => Some("note"),
        "标签" | "tag" | "tags" => Some("tags"),
        "评分" | "星级" | "打分" | "分数" | "rating" | "score" => Some("rating"),
        "优先级" | "priority" => Some("priority"),
        "重要性" | "重要度" | "importance" => Some("importance"),
        "紧急性" | "紧急度" | "urgency" => Some("urgency"),
        "数量" | "次数" | "count" | "qty" | "quantity" => Some("count"),
        "时长" | "分钟" | "duration" | "minutes" => Some("duration"),
        "完成" | "已完成" | "是否完成" | "done" | "completed" => Some("completed"),
        "作者" | "author" => Some("author"),
        "封面" | "图片" | "照片" | "cover" | "image" | "photo" | "media" => Some("media"),
        "账户" | "支付方式" | "account" => Some("account"),
        "习惯" | "打卡" | "habit" => Some("habit"),
        _ => None,
    };

    let base = if let Some(s) = semantic {
        s.to_string()
    } else {
        let mut slug = String::new();
        let mut prev_us = false;
        for ch in lower.chars() {
            if ch.is_ascii_alphanumeric() {
                slug.push(ch);
                prev_us = false;
            } else if !slug.is_empty() && !prev_us {
                slug.push('_');
                prev_us = true;
            }
        }
        let slug = slug.trim_matches('_').to_string();
        if slug.len() >= 2 && slug.bytes().next().is_some_and(|b| b.is_ascii_lowercase()) {
            slug.chars().take(40).collect()
        } else {
            format!("col_{}", col_idx + 1)
        }
    };

    if used.insert(base.clone()) {
        return base;
    }
    for n in 2..=999 {
        let candidate = format!("{}_{}", &base[..base.len().min(38)], n);
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    let fallback = format!("col_{}", col_idx + 1);
    used.insert(fallback.clone());
    fallback
}

fn parse_bool_strict(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "y" | "t" | "on" | "是" | "对" | "已完成" | "完成" | "✓" | "✔" | "☑" => {
            Some(true)
        }
        "false" | "no" | "n" | "f" | "off" | "否" | "错" | "未完成" | "×" | "✗" | "☐" => {
            Some(false)
        }
        _ => None,
    }
}

fn parse_timestamp_strict(raw: &str, tz_offset_secs: i32) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Reject bare small numbers like "38" or "2026" that are numbers, not dates.
    let has_date_sep = trimmed.contains('-')
        || trimmed.contains('/')
        || trimmed.contains('.')
        || trimmed.contains('年')
        || trimmed.contains('T');
    let is_8_digit_date = trimmed.len() == 8
        && trimmed.bytes().all(|b| b.is_ascii_digit())
        && (trimmed.starts_with("19") || trimmed.starts_with("20") || trimmed.starts_with("21"));
    let is_13_digit_epoch = trimmed.len() == 13 && trimmed.bytes().all(|b| b.is_ascii_digit());
    if !has_date_sep && !is_8_digit_date && !is_13_digit_epoch {
        return None;
    }
    // Reject decimals like "12.50" that look like currency/float rather than YYYY.MM.DD.
    if trimmed.contains('.') && trimmed.matches('.').count() < 2 {
        return None;
    }
    parse_timestamp_to_ms(trimmed, tz_offset_secs)
}

fn parse_number_strict(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Avoid classifying ISO dates like "2026-12-20" as numbers.
    if trimmed.matches('-').count() >= 2 || trimmed.contains('/') {
        return None;
    }
    let cleaned = clean_number_str(trimmed);
    if cleaned.is_empty() {
        return None;
    }
    cleaned.parse::<f64>().ok().filter(|f| f.is_finite())
}

fn infer_column_type(
    display_label: &str,
    field_name: &str,
    values: &[&str],
    col_idx: usize,
    total_rows: usize,
    tz_offset_secs: i32,
) -> InferredField {
    let non_empty: Vec<&str> = values
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let sample_values: Vec<String> = non_empty
        .iter()
        .take(3)
        .map(|s| s.chars().take(40).collect())
        .collect();

    if non_empty.is_empty() {
        return InferredField {
            field_name: field_name.to_string(),
            display_label: display_label.to_string(),
            field_type: FieldType::Text,
            required: false,
            min: None,
            max: None,
            enum_values: None,
            index_slot: None,
            sample_values,
            confidence: 0.0,
        };
    }

    let denom = non_empty.len() as f64;
    let bool_hits = non_empty
        .iter()
        .filter(|v| parse_bool_strict(v).is_some())
        .count();
    let bool_ratio = bool_hits as f64 / denom;

    let ts_hits = non_empty
        .iter()
        .filter(|v| parse_timestamp_strict(v, tz_offset_secs).is_some())
        .count();
    let ts_ratio = ts_hits as f64 / denom;

    let num_values: Vec<f64> = non_empty
        .iter()
        .filter_map(|v| parse_number_strict(v))
        .collect();
    let num_ratio = num_values.len() as f64 / denom;

    // Distinct non-empty values for Enum check (order preserved).
    let mut unique_order = Vec::new();
    let mut unique_set = BTreeSet::new();
    for v in &non_empty {
        if unique_set.insert(*v) {
            unique_order.push((*v).to_string());
        }
    }
    let unique_count = unique_order.len();
    let repeat_ratio = denom / (unique_count.max(1) as f64);
    let all_short_labels = unique_order.iter().all(|s| s.chars().count() <= 32);

    // Priority: Bool -> Timestamp -> Number -> Enum(2..=12, repeat >= 1.5x) -> Text
    let (field_type, min, max, enum_values, confidence) = if bool_ratio >= TYPE_INFER_THRESHOLD {
        (FieldType::Bool, None, None, None, bool_ratio)
    } else if ts_ratio >= TYPE_INFER_THRESHOLD {
        (FieldType::Timestamp, None, None, None, ts_ratio)
    } else if num_ratio >= TYPE_INFER_THRESHOLD {
        let min_v = num_values.iter().copied().reduce(f64::min);
        let max_v = num_values.iter().copied().reduce(f64::max);
        (FieldType::Number, min_v, max_v, None, num_ratio)
    } else if (2..=12).contains(&unique_count)
        && repeat_ratio >= ENUM_MIN_REPEAT_RATIO
        && all_short_labels
    {
        (
            FieldType::Enum,
            None,
            None,
            Some(unique_order),
            (repeat_ratio / 3.0).clamp(0.6, 0.99),
        )
    } else {
        (FieldType::Text, None, None, None, 1.0)
    };

    let required = col_idx == 0 && non_empty.len() * 10 >= total_rows * 9;

    InferredField {
        field_name: field_name.to_string(),
        display_label: display_label.to_string(),
        field_type,
        required,
        min,
        max,
        enum_values,
        index_slot: None,
        sample_values,
        confidence,
    }
}

fn assign_index_slots(fields: &mut [InferredField]) {
    let mut ts_assigned = false;
    let mut num_assigned = false;
    let mut text_assigned = false;

    for f in fields.iter_mut() {
        if f.field_type == FieldType::Timestamp && !ts_assigned {
            f.index_slot = Some(IndexSlot::Ts1);
            ts_assigned = true;
        } else if f.field_type == FieldType::Number && !num_assigned {
            f.index_slot = Some(IndexSlot::Num1);
            num_assigned = true;
        }
    }
    // Prefer Enum over plain Text for `text_1` grouping index slot.
    for f in fields.iter_mut() {
        if f.field_type == FieldType::Enum && !text_assigned {
            f.index_slot = Some(IndexSlot::Text1);
            text_assigned = true;
        }
    }
    if !text_assigned {
        for f in fields.iter_mut() {
            if f.field_type == FieldType::Text && !text_assigned {
                f.index_slot = Some(IndexSlot::Text1);
                text_assigned = true;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 12-theme matching & best creative primitive selection
// ---------------------------------------------------------------------------

fn infer_theme_and_identity(
    headers: &[String],
    format: DropDataFormat,
    title_hint: Option<&str>,
    fields: &[InferredField],
) -> (ThemeStyle, &'static str, &'static str, String) {
    let joined = format!("{} {}", title_hint.unwrap_or(""), headers.join(" ")).to_ascii_lowercase();

    let has_any = |kws: &[&str]| kws.iter().any(|k| joined.contains(k));

    if has_any(&[
        "收支", "预算", "账单", "消费", "支出", "收入", "金额", "财务", "记账", "报销", "expense",
        "budget", "ledger", "invoice", "bill", "finance", "salary", "price",
    ]) {
        return (
            ThemeStyle::SwissBrutal,
            "yensign.circle.fill",
            "orange",
            "收支账本".to_string(),
        );
    }
    if has_any(&[
        "书名",
        "书籍",
        "读书",
        "阅读",
        "作者",
        "豆瓣",
        "book",
        "reading",
        "author",
        "isbn",
        "essay",
        "literature",
    ]) {
        return (
            ThemeStyle::EditorialPaper,
            "book.fill",
            "brown",
            "阅读书单".to_string(),
        );
    }
    if has_any(&[
        "健身",
        "训练",
        "心率",
        "配速",
        "里程",
        "卡路里",
        "跑步",
        "运动",
        "pr",
        "workout",
        "fitness",
        "gym",
        "metric",
        "telemetry",
        "kcal",
    ]) {
        return (
            ThemeStyle::CyberTelemetry,
            "figure.run",
            "cyan",
            "训练记录".to_string(),
        );
    }
    if has_any(&[
        "咖啡", "饮品", "情绪", "心情", "饮水", "caffeine", "coffee", "drink", "mood", "water",
    ]) {
        return (
            ThemeStyle::BentoGlass,
            "cup.and.saucer.fill",
            "indigo",
            "饮品与情绪".to_string(),
        );
    }
    if has_any(&[
        "习惯", "打卡", "专注", "番茄", "habit", "streak", "focus", "checkin", "routine",
    ]) {
        return (
            ThemeStyle::EinkMono,
            "checkmark.circle.fill",
            "gray",
            "习惯打卡".to_string(),
        );
    }
    if has_any(&["手账", "日记", "随笔", "journal", "diary", "daily", "techo"]) {
        return (
            ThemeStyle::WashiJournal,
            "note.text",
            "amber",
            "手账日记".to_string(),
        );
    }
    if has_any(&[
        "游戏", "通关", "关卡", "像素", "成就", "game", "steam", "quest", "arcade", "level",
    ]) {
        return (
            ThemeStyle::RetroArcade,
            "star.fill",
            "purple",
            "游戏收藏".to_string(),
        );
    }
    if has_any(&[
        "胶片", "摄影", "电影", "暗房", "快门", "光圈", "film", "movie", "cinema", "photo",
        "camera", "lens",
    ]) {
        return (
            ThemeStyle::FilmStudio,
            "sparkles",
            "neutral",
            "影像胶片".to_string(),
        );
    }
    if has_any(&[
        "茶",
        "植物",
        "冥想",
        "香薰",
        "养护",
        "tea",
        "plant",
        "garden",
        "meditation",
        "zen",
        "matcha",
    ]) {
        return (
            ThemeStyle::BotanicalZen,
            "leaf.fill",
            "green",
            "植物茶室".to_string(),
        );
    }
    if has_any(&[
        "任务", "看板", "需求", "工程", "建筑", "迭代", "sprint", "kanban", "task", "issue",
        "project", "arch", "plan",
    ]) {
        return (
            ThemeStyle::BlueprintArch,
            "slider.horizontal.3",
            "blue",
            "项目看板".to_string(),
        );
    }
    if has_any(&[
        "居家",
        "器物",
        "收纳",
        "清单",
        "家电",
        "家具",
        "home",
        "inventory",
        "ceramic",
        "clay",
    ]) {
        return (
            ThemeStyle::WarmClay,
            "house.fill",
            "amber",
            "居家清单".to_string(),
        );
    }
    if format == DropDataFormat::MarkdownFolder {
        return (
            ThemeStyle::EditorialPaper,
            "doc.text",
            "indigo",
            "笔记知识库".to_string(),
        );
    }
    // Fallback based on field composition.
    let has_num = fields.iter().any(|f| f.field_type == FieldType::Number);
    let has_enum = fields.iter().any(|f| f.field_type == FieldType::Enum);
    if has_num {
        (
            ThemeStyle::Native,
            "chart.bar.fill",
            "blue",
            "数据小岛".to_string(),
        )
    } else if has_enum {
        (
            ThemeStyle::BlueprintArch,
            "list.bullet",
            "indigo",
            "分类清单".to_string(),
        )
    } else {
        (
            ThemeStyle::Native,
            "tray.fill",
            "teal",
            "我的数据岛".to_string(),
        )
    }
}

fn parse_theme_style_override(raw: &str) -> Option<ThemeStyle> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "native" => Some(ThemeStyle::Native),
        "editorial_paper" => Some(ThemeStyle::EditorialPaper),
        "swiss_brutal" => Some(ThemeStyle::SwissBrutal),
        "cyber_telemetry" => Some(ThemeStyle::CyberTelemetry),
        "bento_glass" => Some(ThemeStyle::BentoGlass),
        "eink_mono" => Some(ThemeStyle::EinkMono),
        "washi_journal" => Some(ThemeStyle::WashiJournal),
        "retro_arcade" => Some(ThemeStyle::RetroArcade),
        "film_studio" => Some(ThemeStyle::FilmStudio),
        "botanical_zen" => Some(ThemeStyle::BotanicalZen),
        "blueprint_arch" => Some(ThemeStyle::BlueprintArch),
        "warm_clay" => Some(ThemeStyle::WarmClay),
        _ => None,
    }
}

fn find_status_enum_field(fields: &[InferredField]) -> Option<&InferredField> {
    let status_kws = [
        "状态",
        "阶段",
        "进度",
        "status",
        "state",
        "stage",
        "todo",
        "doing",
        "done",
        "待办",
        "进行中",
        "已完成",
    ];
    fields.iter().find(|f| {
        if f.field_type != FieldType::Enum {
            return false;
        }
        let label_l = f.display_label.to_ascii_lowercase();
        let name_l = f.field_name.to_ascii_lowercase();
        if status_kws
            .iter()
            .any(|k| label_l.contains(k) || name_l.contains(k))
        {
            return true;
        }
        if let Some(vals) = &f.enum_values {
            return vals.iter().any(|v| {
                let vl = v.to_ascii_lowercase();
                status_kws.iter().any(|k| vl.contains(k))
            });
        }
        false
    })
}

fn infer_best_primitive(
    fields: &[InferredField],
    format: DropDataFormat,
    headers: &[String],
) -> String {
    let joined = headers.join(" ").to_ascii_lowercase();
    if find_status_enum_field(fields).is_some() {
        return "kanban_board".to_string();
    }
    if format == DropDataFormat::MarkdownFolder {
        return "timeline".to_string();
    }
    let has_ts = fields.iter().any(|f| f.field_type == FieldType::Timestamp);
    let has_bool = fields.iter().any(|f| f.field_type == FieldType::Bool);
    let num_count = fields
        .iter()
        .filter(|f| f.field_type == FieldType::Number)
        .count();

    if has_ts
        && (joined.contains("打卡")
            || joined.contains("习惯")
            || joined.contains("habit")
            || (has_bool && num_count == 0))
    {
        return "heatmap_grid".to_string();
    }
    if joined.contains("封面")
        || joined.contains("书名")
        || joined.contains("cover")
        || joined.contains("book")
    {
        return "cover_shelf".to_string();
    }
    if joined.contains("照片")
        || joined.contains("图片")
        || joined.contains("photo")
        || joined.contains("image")
    {
        return "media_gallery".to_string();
    }
    if has_ts && num_count >= 1 {
        return "chart".to_string();
    }
    if num_count >= 2
        && (joined.contains("重要")
            || joined.contains("紧急")
            || joined.contains("评分")
            || joined.contains("effort")
            || joined.contains("impact"))
    {
        return "quadrant_board".to_string();
    }
    if has_ts {
        return "timeline".to_string();
    }
    if num_count >= 1 {
        return "metric_grid".to_string();
    }
    "list".to_string()
}

// ---------------------------------------------------------------------------
// Valid IslandIr (v0.5) builder passing Gate 1–4
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn build_draft_ir(
    island_id: &str,
    entity_id: &str,
    island_name: &str,
    icon: &str,
    accent: &str,
    theme_style: ThemeStyle,
    primitive: &str,
    fields: &[InferredField],
) -> IslandIr {
    let mut entity_fields = BTreeMap::new();
    for f in fields {
        let field_spec = FieldSpec {
            field_type: f.field_type,
            required: f.required,
            default: if f.field_type == FieldType::Enum {
                f.enum_values
                    .as_ref()
                    .and_then(|v| v.first())
                    .map(|first| HolmValue::Text(first.clone()))
            } else {
                None
            },
            min: None,
            max: None,
            enum_values: f.enum_values.clone(),
            enum_labels: None,
            index_slot: f.index_slot,
            deprecated_at: None,
            system: false,
        };
        entity_fields.insert(f.field_name.clone(), field_spec);
    }

    let title_field = fields
        .iter()
        .find(|f| f.field_name == "title")
        .or_else(|| fields.iter().find(|f| f.field_type == FieldType::Text))
        .unwrap_or(&fields[0]);
    let num_field = fields.iter().find(|f| f.field_type == FieldType::Number);
    let ts_field = fields.iter().find(|f| f.field_type == FieldType::Timestamp);
    let cat_field = fields
        .iter()
        .find(|f| f.field_type == FieldType::Enum && f.field_name != "status")
        .or_else(|| fields.iter().find(|f| f.field_type == FieldType::Enum));
    let status_field = find_status_enum_field(fields).or(cat_field);

    let mut queries = BTreeMap::new();
    let order_expr = ts_field
        .map(|f| f.field_name.clone())
        .unwrap_or_else(|| "_created_at".to_string());
    queries.insert(
        "all_records".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: entity_id.to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::new(),
            compute: BTreeMap::new(),
            order_by: Some(OrderSpec {
                expr: order_expr,
                direction: SortDirection::Desc,
            }),
            limit: Some(200),
        },
    );

    let mut summary_agg = BTreeMap::from([("total_count".to_string(), "count()".to_string())]);
    if let Some(nf) = num_field {
        summary_agg.insert("metric_sum".to_string(), format!("sum({})", nf.field_name));
        summary_agg.insert("metric_avg".to_string(), format!("avg({})", nf.field_name));
    }
    queries.insert(
        "summary_stats".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: entity_id.to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: summary_agg,
            compute: BTreeMap::new(),
            order_by: None,
            limit: None,
        },
    );

    let chart_query_id = if let (Some(nf), Some(cf)) = (num_field, cat_field) {
        queries.insert(
            "by_group".to_string(),
            QuerySpec {
                source_island_id: None,
                fallback_empty_label: Some("未分类".to_string()),
                entity: entity_id.to_string(),
                filter: None,
                group_by: Some(cf.field_name.clone()),
                group_alias: Some("group_label".to_string()),
                fill_empty_buckets: None,
                aggregate: BTreeMap::from([(
                    "total".to_string(),
                    format!("sum({})", nf.field_name),
                )]),
                compute: BTreeMap::new(),
                order_by: Some(OrderSpec {
                    expr: "total".to_string(),
                    direction: SortDirection::Desc,
                }),
                limit: Some(12),
            },
        );
        Some(("by_group", "group_label", "total"))
    } else if let (Some(nf), Some(tf)) = (num_field, ts_field) {
        queries.insert(
            "by_day".to_string(),
            QuerySpec {
                source_island_id: None,
                fallback_empty_label: None,
                entity: entity_id.to_string(),
                filter: None,
                group_by: Some(format!("day({})", tf.field_name)),
                group_alias: Some("day_label".to_string()),
                fill_empty_buckets: Some(BucketFillSpec::LastNDays {
                    days: 14,
                    field: Some(tf.field_name.clone()),
                }),
                aggregate: BTreeMap::from([(
                    "total".to_string(),
                    format!("sum({})", nf.field_name),
                )]),
                compute: BTreeMap::new(),
                order_by: Some(OrderSpec {
                    expr: "day_label".to_string(),
                    direction: SortDirection::Asc,
                }),
                limit: Some(30),
            },
        );
        Some(("by_day", "day_label", "total"))
    } else {
        None
    };

    // Actions (all valid against Gate 2).
    let mut actions = BTreeMap::new();
    let mut insert_data = BTreeMap::new();
    for f in fields {
        insert_data.insert(f.field_name.clone(), format!("form.{}", f.field_name));
    }
    actions.insert(
        "open_create".to_string(),
        ActionDef {
            confirm: None,
            steps: vec![ActionStep::Navigate {
                view_id: "create_sheet".to_string(),
                presentation: PresentationMode::Sheet,
                params: BTreeMap::new(),
            }],
        },
    );
    actions.insert(
        "create_record".to_string(),
        ActionDef {
            confirm: None,
            steps: vec![
                ActionStep::InsertRecord {
                    entity: entity_id.to_string(),
                    data: insert_data,
                },
                ActionStep::Dismiss,
                ActionStep::Toast {
                    message: "已保存".to_string(),
                    tone: Some(Tone::Positive),
                },
            ],
        },
    );
    actions.insert(
        "delete_record".to_string(),
        ActionDef {
            confirm: None,
            steps: vec![
                ActionStep::DeleteRecord {
                    entity: entity_id.to_string(),
                    record_id: "args.record_id".to_string(),
                },
                ActionStep::Toast {
                    message: "已删除".to_string(),
                    tone: Some(Tone::Neutral),
                },
            ],
        },
    );

    // Metric cards (human-readable labels only, zero raw snake_case).
    let mut metric_cards = vec![ViewNode {
        id: "metric_count".to_string(),
        column: None,
        kind: ViewNodeKind::MetricCard {
            label: "总条数".to_string(),
            value: "{{queries.summary_stats.total_count}}".to_string(),
            subtitle: None,
            tone: Some(Tone::Accent),
            spark_data: None,
            target: None,
            variant: None,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    }];
    if let Some(nf) = num_field {
        metric_cards.push(ViewNode {
            id: "metric_sum".to_string(),
            column: None,
            kind: ViewNodeKind::MetricCard {
                label: format!("{}合计", nf.display_label),
                value: "{{queries.summary_stats.metric_sum}}".to_string(),
                subtitle: None,
                tone: Some(Tone::Positive),
                spark_data: None,
                target: None,
                variant: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
        metric_cards.push(ViewNode {
            id: "metric_avg".to_string(),
            column: None,
            kind: ViewNodeKind::MetricCard {
                label: format!("{}均值", nf.display_label),
                value: "{{queries.summary_stats.metric_avg}}".to_string(),
                subtitle: None,
                tone: Some(Tone::Neutral),
                spark_data: None,
                target: None,
                variant: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
    }

    let mut home_children = vec![ViewNode {
        id: "metrics_grid".to_string(),
        column: None,
        kind: ViewNodeKind::MetricGrid {
            columns: Some(if metric_cards.len() >= 3 { 3 } else { 2 }),
            children: metric_cards,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    }];

    // Primary creative primitive section.
    match primitive {
        "kanban_board" => {
            if let Some(sf) = status_field {
                actions.insert(
                    "move_status".to_string(),
                    ActionDef {
                        confirm: None,
                        steps: vec![ActionStep::UpdateRecord {
                            entity: entity_id.to_string(),
                            record_id: "args.record_id".to_string(),
                            data: BTreeMap::from([(
                                sf.field_name.clone(),
                                "args.target_group".to_string(),
                            )]),
                        }],
                    },
                );
                home_children.push(ViewNode {
                    id: "primary_kanban".to_string(),
                    column: None,
                    kind: ViewNodeKind::KanbanBoard {
                        data: "queries.all_records".to_string(),
                        group_field: sf.field_name.clone(),
                        title: format!("{{{{item.{}}}}}", title_field.field_name),
                        subtitle: ts_field.map(|t| format!("{{{{item.{}}}}}", t.field_name)),
                        trailing: num_field.map(|n| format!("{{{{item.{}}}}}", n.field_name)),
                        tone: Some(Tone::Accent),
                        on_move: ActionBinding {
                            action: "move_status".to_string(),
                            params: BTreeMap::from([
                                ("record_id".to_string(), "{{item._id}}".to_string()),
                                (
                                    "target_group".to_string(),
                                    format!("{{{{item.{}}}}}", sf.field_name),
                                ),
                            ]),
                        },
                        on_tap: None,
                        card_layout: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                });
            }
        }
        "timeline" => {
            if let Some(tf) = ts_field {
                home_children.push(ViewNode {
                    id: "primary_timeline".to_string(),
                    column: None,
                    kind: ViewNodeKind::Timeline {
                        data: "queries.all_records".to_string(),
                        date_field: tf.field_name.clone(),
                        title: format!("{{{{item.{}}}}}", title_field.field_name),
                        subtitle: cat_field.map(|c| format!("{{{{item.{}}}}}", c.field_name)),
                        badge: num_field.map(|n| format!("{{{{item.{}}}}}", n.field_name)),
                        media_field: None,
                        tone: Some(Tone::Accent),
                        on_tap: None,
                        empty_state: Some(Box::new(ViewNode {
                            id: "timeline_empty".to_string(),
                            column: None,
                            kind: ViewNodeKind::EmptyState {
                                icon: Some("clock".to_string()),
                                title: "暂无时间线记录".to_string(),
                                subtitle: Some("点击右上角新增第一条数据".to_string()),
                                action: None,
                                action_label: None,
                                starter_prompts: None,
                            },
                            cross_filter: None,
                            node_style: None,
                            tone_expr: None,
                        })),
                        card_layout: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                });
            }
        }
        "heatmap_grid" => {
            if let Some(tf) = ts_field {
                home_children.push(ViewNode {
                    id: "primary_heatmap".to_string(),
                    column: None,
                    kind: ViewNodeKind::HeatmapGrid {
                        data: "queries.all_records".to_string(),
                        date_field: tf.field_name.clone(),
                        value_field: num_field.map(|n| n.field_name.clone()),
                        scale_max: None,
                        days: Some(90),
                        title: Some("活跃热力图".to_string()),
                        tone: Some(Tone::Positive),
                        on_day_tap: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                });
            }
        }
        "cover_shelf" => {
            home_children.push(ViewNode {
                id: "primary_shelf".to_string(),
                column: None,
                kind: ViewNodeKind::CoverShelf {
                    data: "queries.all_records".to_string(),
                    title: format!("{{{{item.{}}}}}", title_field.field_name),
                    subtitle: cat_field.map(|c| format!("{{{{item.{}}}}}", c.field_name)),
                    cover_field: None,
                    badge: num_field.map(|n| format!("{{{{item.{}}}}}", n.field_name)),
                    progress: None,
                    columns: Some(3),
                    tone: Some(Tone::Accent),
                    on_tap: None,
                    empty_state: None,
                    card_layout: None,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            });
        }
        _ => {}
    }

    // Add chart when numeric + group/date exists.
    if let Some((qid, x_col, y_col)) = chart_query_id {
        let chart_title = if let Some(nf) = num_field {
            format!("{}分布", nf.display_label)
        } else {
            "趋势分布".to_string()
        };
        home_children.push(ViewNode {
            id: "primary_chart".to_string(),
            column: None,
            kind: ViewNodeKind::Chart {
                chart_type: if qid == "by_day" {
                    ChartType::Line
                } else {
                    ChartType::Bar
                },
                data: format!("queries.{qid}"),
                x: x_col.to_string(),
                y: y_col.to_string(),
                title: Some(chart_title),
                y_label: num_field.map(|n| n.display_label.clone()),
                threshold_line: None,
                tone: Some(Tone::Accent),
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
    }

    // Always include a clean record list so every imported row is visible and deletable.
    let list_subtitle = fields
        .iter()
        .find(|f| f.field_name != title_field.field_name && f.field_type != FieldType::Number)
        .map(|f| format!("{{{{item.{}}}}}", f.field_name));
    let list_trailing = num_field
        .filter(|n| n.field_name != title_field.field_name)
        .map(|n| format!("{{{{item.{}}}}}", n.field_name));
    home_children.push(ViewNode {
        id: "records_list".to_string(),
        column: None,
        kind: ViewNodeKind::List {
            data: "queries.all_records".to_string(),
            item_template: Box::new(ViewNode {
                id: "record_row".to_string(),
                column: None,
                kind: ViewNodeKind::RecordRow {
                    title: format!("{{{{item.{}}}}}", title_field.field_name),
                    subtitle: list_subtitle,
                    trailing: list_trailing,
                    badge: cat_field
                        .filter(|c| c.field_name != title_field.field_name)
                        .map(|c| format!("{{{{item.{}}}}}", c.field_name)),
                    tone: None,
                    progress: None,
                    on_tap: None,
                    card_layout: None,
                    variant: None,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            }),
            empty_state: Box::new(ViewNode {
                id: "list_empty".to_string(),
                column: None,
                kind: ViewNodeKind::EmptyState {
                    icon: Some("tray".to_string()),
                    title: "暂无记录".to_string(),
                    subtitle: Some("点击右上角新增记录".to_string()),
                    action: None,
                    action_label: None,
                    starter_prompts: None,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            }),
            on_delete: Some(ActionBinding {
                action: "delete_record".to_string(),
                params: BTreeMap::from([("record_id".to_string(), "{{item._id}}".to_string())]),
            }),
            card_layout: None,
            sortable: false,
            sort_field: None,
            sortable_filter_state_key: None,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    });

    let home_view = ViewNode {
        id: "home_page".to_string(),
        column: None,
        kind: ViewNodeKind::Page {
            title: island_name.to_string(),
            subtitle: None,
            desktop_layout: Some(DesktopLayout::SingleColumn),
            toolbar: vec![ViewNode {
                id: "add_btn".to_string(),
                column: None,
                kind: ViewNodeKind::IconButton {
                    icon: "plus".to_string(),
                    label: "新增".to_string(),
                    shortcut: Some("cmd+n".to_string()),
                    disabled: None,
                    action: ActionBinding {
                        action: "open_create".to_string(),
                        params: BTreeMap::new(),
                    },
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            }],
            children: home_children,
            archetype: None,
            layout_explicit: false,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    };

    // Create sheet form covering every inferred field using human-readable labels.
    let form_children: Vec<ViewNode> = fields
        .iter()
        .map(|f| ViewNode {
            id: format!("input_{}", f.field_name),
            column: None,
            kind: ViewNodeKind::FieldInput {
                field: f.field_name.clone(),
                label: f.display_label.clone(),
                placeholder: Some(format!("请输入{}", f.display_label)),
                input_style: holm_ir::FieldInputStyle::Auto,
                role: holm_ir::FieldInputRole::Default,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        })
        .collect();
    let create_view = ViewNode {
        id: "create_page".to_string(),
        column: None,
        kind: ViewNodeKind::Page {
            title: "新增记录".to_string(),
            subtitle: None,
            desktop_layout: Some(DesktopLayout::SingleColumn),
            toolbar: Vec::new(),
            children: vec![ViewNode {
                id: "create_form".to_string(),
                column: None,
                kind: ViewNodeKind::Form {
                    entity: entity_id.to_string(),
                    mode: FormMode::Create,
                    record_id: None,
                    submit_action: "create_record".to_string(),
                    submit_label: Some("保存".to_string()),
                    children: form_children,
                    presentation: holm_ir::FormPresentation::Compact,
                    collapsible: false,
                    trigger_label: None,
                    ai_assist_label: None,
                    sample_prompts: None,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            }],
            archetype: None,
            layout_explicit: false,
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    };

    IslandIr {
        ir_version: IR_VERSION_V0_5.to_string(),
        meta: IslandMeta {
            island_id: island_id.to_string(),
            name: island_name.to_string(),
            description: Some(format!(
                "从真实数据自动生成的小岛（{} 个字段）",
                fields.len()
            )),
            icon: icon.to_string(),
            accent: accent.to_string(),
            capabilities: Vec::new(),
            cover_attachment_id: None,
        },
        schema: SchemaSpec {
            entities: BTreeMap::from([(
                entity_id.to_string(),
                EntitySpec {
                    label: Some(island_name.to_string()),
                    fields: entity_fields,
                },
            )]),
        },
        state: BTreeMap::new(),
        queries,
        views: BTreeMap::from([
            ("home".to_string(), home_view),
            ("create_sheet".to_string(), create_view),
        ]),
        actions,
        integrations: None,
        theme: Some(ThemeSpec {
            style: theme_style,
            accent: Some(accent.to_string()),
            surface: ThemeSurface::Auto,
            typography: ThemeTypography::Auto,
            density: ThemeDensity::Comfortable,
            banner: ThemeBanner::None,
            pack_palette: None,
            chart_geometry: Default::default(),
            divider_style: Default::default(),
            elevation_model: Default::default(),
            progress_style: Default::default(),
            custom_design: None,
        }),
        reminders: Vec::new(),
    }
}

fn coerce_cell_to_json(raw: &str, field: &InferredField, tz_offset_secs: i32) -> Option<Value> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match field.field_type {
        FieldType::Text => Some(Value::String(trimmed.to_string())),
        FieldType::Enum => Some(Value::String(trimmed.to_string())),
        FieldType::Bool => parse_bool_strict(trimmed).map(Value::Bool),
        FieldType::Number => parse_number_strict(trimmed).and_then(|n| {
            if n.fract() == 0.0 && n.abs() < (i64::MAX as f64) {
                Some(Value::Number((n as i64).into()))
            } else {
                serde_json::Number::from_f64(n).map(Value::Number)
            }
        }),
        FieldType::Timestamp => parse_timestamp_strict(trimmed, tz_offset_secs)
            .map(|ms| serde_json::json!({ "timestamp_ms": ms })),
    }
}

fn build_plan_from_table(
    table: RawTable,
    options: &InferOptions,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<DataToIslandPlan, SchemaInferError> {
    if table.headers.is_empty() || table.rows.is_empty() {
        return Err(SchemaInferError::EmptyData);
    }

    let mut used_names = BTreeSet::new();
    let mut fields = Vec::with_capacity(table.headers.len());
    for (idx, header) in table.headers.iter().enumerate() {
        let field_name = generate_field_name(header, idx, &mut used_names);
        let col_vals: Vec<&str> = table
            .rows
            .iter()
            .map(|r| r.get(idx).map(String::as_str).unwrap_or(""))
            .collect();
        fields.push(infer_column_type(
            header,
            &field_name,
            &col_vals,
            idx,
            table.rows.len(),
            tz_offset_secs,
        ));
    }
    assign_index_slots(&mut fields);

    let (auto_theme, icon, accent, auto_name) = infer_theme_and_identity(
        &table.headers,
        table.detected_format,
        options.title_hint.as_deref(),
        &fields,
    );
    let suggested_theme = options
        .theme_override
        .as_deref()
        .and_then(parse_theme_style_override)
        .unwrap_or(auto_theme);
    let auto_primitive = infer_best_primitive(&fields, table.detected_format, &table.headers);
    let suggested_primitive = options
        .primitive_override
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or(auto_primitive);

    let suggested_name = options
        .island_name_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            options
                .title_hint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(24).collect())
        })
        .unwrap_or(auto_name);

    // Build deterministic Gate-1-compliant island_id (`^[a-z][a-z0-9_]{1,47}$`).
    let suffix = (now_ms.unsigned_abs() % 1_000_000) as u32;
    let island_id = format!("data_island_{suffix}");
    let entity_id = "record".to_string();

    let draft_ir = build_draft_ir(
        &island_id,
        &entity_id,
        &suggested_name,
        icon,
        accent,
        suggested_theme,
        &suggested_primitive,
        &fields,
    );

    let mut preview_rows = Vec::with_capacity(table.rows.len().min(MAX_PREVIEW_ROWS));
    let mut storage_payloads = Vec::with_capacity(table.rows.len());
    let mut warnings = table.warnings;

    for (row_idx, row) in table.rows.iter().enumerate() {
        let mut display_cells = BTreeMap::new();
        let mut field_cells = BTreeMap::new();
        let mut payload = BTreeMap::new();
        for (col_idx, field) in fields.iter().enumerate() {
            let raw = row.get(col_idx).map(String::as_str).unwrap_or("").trim();
            display_cells.insert(field.display_label.clone(), raw.to_string());
            field_cells.insert(field.field_name.clone(), raw.to_string());
            if let Some(json_val) = coerce_cell_to_json(raw, field, tz_offset_secs) {
                payload.insert(field.field_name.clone(), json_val);
            }
        }
        if row_idx < MAX_PREVIEW_ROWS {
            preview_rows.push(PreviewTableRow {
                row_index: (row_idx + 1) as u32,
                display_cells,
                field_cells,
            });
        }
        storage_payloads.push(payload);
    }

    if table.rows.len() > MAX_PREVIEW_ROWS {
        warnings.push(format!(
            "预览仅展示前 {MAX_PREVIEW_ROWS} 行，创建小岛时将完整写入全部 {} 条数据",
            table.rows.len()
        ));
    }

    Ok(DataToIslandPlan {
        detected_format: table.detected_format,
        island_id,
        entity_id,
        suggested_name,
        suggested_icon: icon.to_string(),
        suggested_accent: accent.to_string(),
        suggested_theme,
        suggested_primitive,
        row_count: table.rows.len() as u32,
        fields,
        preview_rows,
        storage_payloads,
        draft_ir,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    const NOW_MS: i64 = 1_766_200_000_000;
    const TZ_UTC8: i32 = 8 * 3600;

    #[test]
    fn tc_v050_13_chinese_expense_csv_infers_swiss_brutal_and_types() {
        let mut csv = String::from("\u{FEFF}日期,商户,分类,金额,可报销\n");
        for i in 0..50 {
            let cat = match i % 4 {
                0 => "餐饮",
                1 => "交通",
                2 => "居住",
                _ => "娱乐",
            };
            let reimb = if i % 2 == 0 { "是" } else { "否" };
            csv.push_str(&format!(
                "2026-12-{:02},商户{i},{cat},¥{:.2},{reimb}\n",
                (i % 28) + 1,
                20.0 + i as f64 * 1.5
            ));
        }

        let plan = infer_island_from_text(
            &csv,
            DropDataFormat::Auto,
            &InferOptions::default(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();

        assert_eq!(plan.detected_format, DropDataFormat::Csv);
        assert_eq!(plan.row_count, 50);
        assert_eq!(plan.preview_rows.len(), MAX_PREVIEW_ROWS);
        assert_eq!(plan.storage_payloads.len(), 50);
        assert_eq!(plan.suggested_theme, ThemeStyle::SwissBrutal);

        let by_label = |lbl: &str| plan.fields.iter().find(|f| f.display_label == lbl).unwrap();
        assert_eq!(by_label("日期").field_type, FieldType::Timestamp);
        assert_eq!(by_label("日期").index_slot, Some(IndexSlot::Ts1));
        assert_eq!(by_label("金额").field_type, FieldType::Number);
        assert_eq!(by_label("金额").index_slot, Some(IndexSlot::Num1));
        assert_eq!(by_label("分类").field_type, FieldType::Enum);
        assert_eq!(by_label("分类").index_slot, Some(IndexSlot::Text1));
        assert_eq!(by_label("可报销").field_type, FieldType::Bool);
        assert_eq!(by_label("商户").field_type, FieldType::Text);
        assert_eq!(plan.draft_ir.ir_version, IR_VERSION_V0_5);
    }

    #[test]
    fn tc_v050_15_status_enum_tsv_json_and_markdown_folder() {
        // TSV with status enum -> KanbanBoard
        let tsv = "标题\t状态\t优先级\n需求A\t待办\t高\n需求B\t进行中\t中\n需求C\t已完成\t高\n需求D\t待办\t低\n需求E\t进行中\t中\n需求F\t已完成\t高\n";
        let tsv_plan = infer_island_from_text(
            tsv,
            DropDataFormat::Auto,
            &InferOptions::default(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(tsv_plan.detected_format, DropDataFormat::Tsv);
        assert_eq!(tsv_plan.suggested_primitive, "kanban_board");
        assert!(tsv_plan.fields.iter().any(|f| f.display_label == "状态"));

        // JSON array with status enum (6 rows / 3 unique = 2.0x >= 1.5x) -> KanbanBoard
        let json = r#"[
            {"标题":"任务1","状态":"待办","日期":"2026-12-01"},
            {"标题":"任务2","状态":"进行中","日期":"2026-12-02"},
            {"标题":"任务3","状态":"已完成","日期":"2026-12-03"},
            {"标题":"任务4","状态":"待办","日期":"2026-12-04"},
            {"标题":"任务5","状态":"进行中","日期":"2026-12-05"},
            {"标题":"任务6","状态":"已完成","日期":"2026-12-06"}
        ]"#;
        let json_plan = infer_island_from_text(
            json,
            DropDataFormat::Auto,
            &InferOptions::default(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(json_plan.detected_format, DropDataFormat::JsonArray);
        assert_eq!(json_plan.suggested_primitive, "kanban_board");

        // Markdown folder -> Timeline
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("holm_infer_md_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("note1.md"),
            "---\ntitle: 第一篇日记\ndate: 2026-12-01\ntags: [日常]\n---\n今天喝了拿铁。\n",
        )
        .unwrap();
        fs::write(
            dir.join("note2.md"),
            "---\ntitle: 第二篇日记\ndate: 2026-12-02\ntags: [旅行]\n---\n去海边散步。\n",
        )
        .unwrap();

        let md_plan =
            infer_island_from_markdown_folder(&dir, &InferOptions::default(), NOW_MS, TZ_UTC8)
                .unwrap();
        assert_eq!(md_plan.detected_format, DropDataFormat::MarkdownFolder);
        assert_eq!(md_plan.suggested_primitive, "timeline");
        assert_eq!(md_plan.row_count, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tc_v050_16_non_utf8_gbk_returns_friendly_error() {
        let gbk_bytes = b"\xc3\xfb\xb3\xc6,\xbd\xf0\xb6\xee\n\xb2\xe2\xca\xd4,10\n";
        let err = infer_island_from_bytes(
            gbk_bytes,
            DropDataFormat::Auto,
            &InferOptions::default(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap_err();
        assert_eq!(err, SchemaInferError::NonUtf8Input);
        assert_eq!(err.to_string(), NON_UTF8_ERROR_MESSAGE);
    }

    #[test]
    fn theme_and_primitive_overrides_work_cleanly() {
        let csv = "名称,金额,日期\n午饭,35,2026-12-10\n晚饭,58,2026-12-11\n";
        let plan = infer_island_from_text(
            csv,
            DropDataFormat::Csv,
            &InferOptions {
                theme_override: Some("retro_arcade".to_string()),
                primitive_override: Some("timeline".to_string()),
                island_name_override: Some("三餐账单".to_string()),
                title_hint: None,
            },
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(plan.suggested_theme, ThemeStyle::RetroArcade);
        assert_eq!(plan.suggested_primitive, "timeline");
        assert_eq!(plan.suggested_name, "三餐账单");
        assert_eq!(plan.draft_ir.meta.name, "三餐账单");
    }
}
