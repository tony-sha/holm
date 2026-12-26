use std::collections::BTreeMap;

use chrono::{FixedOffset, NaiveDate, NaiveDateTime, TimeZone};
use holm_expr::{EvalClock, ExprValue};
use holm_ir::{EntitySpec, FieldSpec, FieldType, HolmValue, IndexSlot, IslandIr, StateFieldSpec};
use holm_storage::{IndexSlotBinding, StoredRecord};
use serde_json::{Number, Value};

use crate::error::RuntimeError;

/// Converts a [`HolmValue`] into an [`ExprValue`], validating finite floats.
pub fn holm_to_expr(val: &HolmValue) -> Result<ExprValue, RuntimeError> {
    match val {
        HolmValue::Null => Ok(ExprValue::Null),
        HolmValue::Bool(b) => Ok(ExprValue::Bool(*b)),
        HolmValue::Int(i) => Ok(ExprValue::Int(*i)),
        HolmValue::Float(f) => ExprValue::float(*f).map_err(|e| RuntimeError::Expr {
            context: "value conversion".to_string(),
            source: e,
        }),
        HolmValue::Text(s) => Ok(ExprValue::Text(s.clone())),
        HolmValue::TimestampMs(ms) => Ok(ExprValue::TimestampMs(*ms)),
    }
}

/// Converts an [`ExprValue`] into a [`HolmValue`].
#[must_use]
pub fn expr_to_holm(val: &ExprValue) -> HolmValue {
    match val {
        ExprValue::Null => HolmValue::Null,
        ExprValue::Bool(b) => HolmValue::Bool(*b),
        ExprValue::Int(i) => HolmValue::Int(*i),
        ExprValue::Float(f) => HolmValue::Float(*f),
        ExprValue::Text(s) => HolmValue::Text(s.clone()),
        ExprValue::TimestampMs(ms) => HolmValue::TimestampMs(*ms),
    }
}

/// Converts a `BTreeMap<String, HolmValue>` into `BTreeMap<String, ExprValue>`.
pub fn holm_map_to_expr(
    map: &BTreeMap<String, HolmValue>,
) -> Result<BTreeMap<String, ExprValue>, RuntimeError> {
    let mut out = BTreeMap::new();
    for (k, v) in map {
        out.insert(k.clone(), holm_to_expr(v)?);
    }
    Ok(out)
}

/// Converts a `BTreeMap<String, ExprValue>` into `BTreeMap<String, HolmValue>`.
#[must_use]
pub fn expr_map_to_holm(map: &BTreeMap<String, ExprValue>) -> BTreeMap<String, HolmValue> {
    map.iter()
        .map(|(k, v)| (k.clone(), expr_to_holm(v)))
        .collect()
}

/// Converts a `serde_json::Value` from `holm-storage` into a [`HolmValue`], checking optional [`FieldType`].
pub fn json_to_holm(
    val: &Value,
    entity: &str,
    field: &str,
    field_hint: Option<FieldType>,
) -> Result<HolmValue, RuntimeError> {
    if val.is_null() {
        return Ok(HolmValue::Null);
    }

    match field_hint {
        Some(FieldType::Timestamp) => match val {
            Value::Number(n) => {
                if let Some(ms) = n.as_i64() {
                    Ok(HolmValue::TimestampMs(ms))
                } else if let Some(f) = n.as_f64() {
                    if f.is_finite()
                        && f.fract() == 0.0
                        && f >= i64::MIN as f64
                        && f <= i64::MAX as f64
                    {
                        Ok(HolmValue::TimestampMs(f as i64))
                    } else {
                        Err(RuntimeError::FieldTypeMismatch {
                            entity: entity.to_string(),
                            field: field.to_string(),
                            expected: "timestamp",
                            actual_type: "float",
                        })
                    }
                } else {
                    Err(RuntimeError::FieldTypeMismatch {
                        entity: entity.to_string(),
                        field: field.to_string(),
                        expected: "timestamp",
                        actual_type: "number",
                    })
                }
            }
            Value::Object(map) => {
                if map.len() == 1 {
                    if let Some(Value::Number(n)) = map.get("timestamp_ms") {
                        if let Some(ms) = n.as_i64() {
                            return Ok(HolmValue::TimestampMs(ms));
                        }
                    }
                }
                Err(RuntimeError::FieldTypeMismatch {
                    entity: entity.to_string(),
                    field: field.to_string(),
                    expected: "timestamp",
                    actual_type: "object",
                })
            }
            other => Err(RuntimeError::FieldTypeMismatch {
                entity: entity.to_string(),
                field: field.to_string(),
                expected: "timestamp",
                actual_type: json_type_name(other),
            }),
        },
        Some(FieldType::Number) => match val {
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(HolmValue::Int(i))
                } else if let Some(f) = n.as_f64().filter(|f| f.is_finite()) {
                    Ok(HolmValue::Float(f))
                } else {
                    Err(RuntimeError::FieldTypeMismatch {
                        entity: entity.to_string(),
                        field: field.to_string(),
                        expected: "number",
                        actual_type: "non_finite",
                    })
                }
            }
            other => Err(RuntimeError::FieldTypeMismatch {
                entity: entity.to_string(),
                field: field.to_string(),
                expected: "number",
                actual_type: json_type_name(other),
            }),
        },
        Some(FieldType::Text) | Some(FieldType::Enum) => match val {
            Value::String(s) => Ok(HolmValue::Text(s.clone())),
            other => Err(RuntimeError::FieldTypeMismatch {
                entity: entity.to_string(),
                field: field.to_string(),
                expected: if field_hint == Some(FieldType::Enum) {
                    "enum"
                } else {
                    "text"
                },
                actual_type: json_type_name(other),
            }),
        },
        Some(FieldType::Bool) => match val {
            Value::Bool(b) => Ok(HolmValue::Bool(*b)),
            other => Err(RuntimeError::FieldTypeMismatch {
                entity: entity.to_string(),
                field: field.to_string(),
                expected: "bool",
                actual_type: json_type_name(other),
            }),
        },
        None => HolmValue::from_json_value(val).map_err(|_| RuntimeError::FieldTypeMismatch {
            entity: entity.to_string(),
            field: field.to_string(),
            expected: "holm_value",
            actual_type: json_type_name(val),
        }),
    }
}

/// Converts a [`HolmValue`] into a `serde_json::Value` suitable for `holm-storage`.
///
/// Timestamps are stored as plain integer milliseconds so `IndexSlotBinding::extract` can project `idx_ts_1`.
pub fn holm_to_storage_json(val: &HolmValue) -> Result<Value, RuntimeError> {
    match val {
        HolmValue::Null => Ok(Value::Null),
        HolmValue::Bool(b) => Ok(Value::Bool(*b)),
        HolmValue::Int(i) => Ok(Value::Number(Number::from(*i))),
        HolmValue::Float(f) => {
            Number::from_f64(*f)
                .map(Value::Number)
                .ok_or(RuntimeError::ConstraintViolation {
                    entity: String::new(),
                    field: String::new(),
                    code: "non_finite_float",
                    message: "non-finite float cannot be stored".to_string(),
                })
        }
        HolmValue::Text(s) => Ok(Value::String(s.clone())),
        HolmValue::TimestampMs(ms) => Ok(Value::Number(Number::from(*ms))),
    }
}

/// Coerces and validates a [`HolmValue`] against a [`FieldSpec`] before storage writes.
pub fn coerce_and_validate_field(
    entity: &str,
    field: &str,
    spec: &FieldSpec,
    val: HolmValue,
) -> Result<HolmValue, RuntimeError> {
    if val.is_null() {
        if let Some(default) = &spec.default {
            return Ok(default.clone());
        }
        if spec.required {
            return Err(RuntimeError::MissingRequiredField {
                entity: entity.to_string(),
                field: field.to_string(),
            });
        }
        return Ok(HolmValue::Null);
    }

    let coerced = match spec.field_type {
        FieldType::Text => match val {
            HolmValue::Text(s) => HolmValue::Text(s),
            other => {
                return Err(RuntimeError::FieldTypeMismatch {
                    entity: entity.to_string(),
                    field: field.to_string(),
                    expected: "text",
                    actual_type: other.type_name(),
                });
            }
        },
        FieldType::Enum => match val {
            HolmValue::Text(s) => {
                if let Some(allowed) = &spec.enum_values {
                    if !allowed.iter().any(|item| item == &s) {
                        return Err(RuntimeError::ConstraintViolation {
                            entity: entity.to_string(),
                            field: field.to_string(),
                            code: "enum_mismatch",
                            message: "value is not in allowed enum_values".to_string(),
                        });
                    }
                }
                HolmValue::Text(s)
            }
            other => {
                return Err(RuntimeError::FieldTypeMismatch {
                    entity: entity.to_string(),
                    field: field.to_string(),
                    expected: "enum",
                    actual_type: other.type_name(),
                });
            }
        },
        FieldType::Number => {
            let coerced_num = match val {
                HolmValue::Int(i) => HolmValue::Int(i),
                HolmValue::Float(f) => {
                    if !f.is_finite() {
                        return Err(RuntimeError::ConstraintViolation {
                            entity: entity.to_string(),
                            field: field.to_string(),
                            code: "non_finite_float",
                            message: "number must be finite".to_string(),
                        });
                    }
                    HolmValue::Float(f)
                }
                HolmValue::Text(ref s) => {
                    let trimmed = s.trim();
                    if let Ok(i) = trimmed.parse::<i64>() {
                        HolmValue::Int(i)
                    } else if let Some(f) = trimmed.parse::<f64>().ok().filter(|f| f.is_finite()) {
                        HolmValue::Float(f)
                    } else {
                        return Err(RuntimeError::FieldTypeMismatch {
                            entity: entity.to_string(),
                            field: field.to_string(),
                            expected: "number",
                            actual_type: "text",
                        });
                    }
                }
                other => {
                    return Err(RuntimeError::FieldTypeMismatch {
                        entity: entity.to_string(),
                        field: field.to_string(),
                        expected: "number",
                        actual_type: other.type_name(),
                    });
                }
            };
            let num = coerced_num.as_number_f64().unwrap_or(0.0);
            if let Some(min) = spec.min {
                if num < min {
                    return Err(RuntimeError::ConstraintViolation {
                        entity: entity.to_string(),
                        field: field.to_string(),
                        code: "below_min",
                        message: format!("number must be >= {min}"),
                    });
                }
            }
            if let Some(max) = spec.max {
                if num > max {
                    return Err(RuntimeError::ConstraintViolation {
                        entity: entity.to_string(),
                        field: field.to_string(),
                        code: "above_max",
                        message: format!("number must be <= {max}"),
                    });
                }
            }
            coerced_num
        }
        FieldType::Timestamp => match val {
            HolmValue::TimestampMs(ms) | HolmValue::Int(ms) => HolmValue::TimestampMs(ms),
            HolmValue::Text(ref s) => {
                if let Ok(ms) = s.trim().parse::<i64>() {
                    HolmValue::TimestampMs(ms)
                } else {
                    return Err(RuntimeError::FieldTypeMismatch {
                        entity: entity.to_string(),
                        field: field.to_string(),
                        expected: "timestamp",
                        actual_type: "text",
                    });
                }
            }
            other => {
                return Err(RuntimeError::FieldTypeMismatch {
                    entity: entity.to_string(),
                    field: field.to_string(),
                    expected: "timestamp",
                    actual_type: other.type_name(),
                });
            }
        },
        FieldType::Bool => match val {
            HolmValue::Bool(b) => HolmValue::Bool(b),
            HolmValue::Text(ref s) => match s.trim() {
                "true" => HolmValue::Bool(true),
                "false" => HolmValue::Bool(false),
                _ => {
                    return Err(RuntimeError::FieldTypeMismatch {
                        entity: entity.to_string(),
                        field: field.to_string(),
                        expected: "bool",
                        actual_type: "text",
                    });
                }
            },
            other => {
                return Err(RuntimeError::FieldTypeMismatch {
                    entity: entity.to_string(),
                    field: field.to_string(),
                    expected: "bool",
                    actual_type: other.type_name(),
                });
            }
        },
    };

    Ok(coerced)
}

/// Item118 N1: structured, field-path-addressable normalization error for record writes.
///
/// Messages are bounded and user-facing: they name the entity/field and the
/// stable constraint code, never the raw Rust `Debug` representation of a schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordFieldError {
    pub entity: String,
    pub field_path: String,
    pub code: &'static str,
    pub message: String,
}

impl RecordFieldError {
    #[must_use]
    pub fn new(
        entity: impl Into<String>,
        field_path: impl Into<String>,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            entity: entity.into(),
            field_path: field_path.into(),
            code,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn to_json_value(&self) -> Value {
        serde_json::json!({
            "entity": self.entity,
            "field_path": self.field_path,
            "code": self.code,
            "message": self.message,
        })
    }
}

/// Item118 N1: fallback offset for legacy offset-less timestamp text read from
/// storage. The QA R3-94 defect seed uses `+08:00` wall time; offset-less dates
/// are interpreted as China Standard Time day boundaries.
pub const LEGACY_TIMESTAMP_FALLBACK_OFFSET_SECS: i32 = 8 * 3600;

/// Parses agent/model-supplied timestamp text into epoch milliseconds.
///
/// Accepted forms:
/// - pure integer text: existing convention, treated as epoch milliseconds;
/// - RFC3339 / ISO-8601 with explicit offset (`2026-12-24T08:43:00+08:00`,
///   trailing `Z`): exact instant;
/// - offset-less date/datetime (`2026-12-24`, `2026-12-24 08:43:00`):
///   interpreted in `fallback_offset_secs` (the write path passes the agent
///   clock offset; the read path passes [`LEGACY_TIMESTAMP_FALLBACK_OFFSET_SECS`]).
///
/// Returns `None` for empty/unparseable text so callers can degrade instead of
/// failing a whole record or island.
#[must_use]
pub fn parse_timestamp_text_ms(text: &str, fallback_offset_secs: i32) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Numeric text keeps the historical i64-millis convention.
    if let Ok(ms) = trimmed.parse::<i64>() {
        return Some(ms);
    }
    // Explicit-offset RFC3339 (handles `T` and `Z`).
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp_millis());
    }
    // Some models emit a space instead of `T` while keeping an explicit offset.
    if let Some((date_part, time_part)) = trimmed.split_once(' ') {
        let replaced = format!("{date_part}T{time_part}");
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&replaced) {
            return Some(dt.timestamp_millis());
        }
    }

    let offset = FixedOffset::east_opt(fallback_offset_secs)
        .or_else(|| FixedOffset::east_opt(LEGACY_TIMESTAMP_FALLBACK_OFFSET_SECS))?;

    let naive = if let Ok(nd) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S%.f") {
        Some(nd)
    } else if let Ok(nd) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S%.f") {
        Some(nd)
    } else if let Ok(nd) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S") {
        Some(nd)
    } else if let Ok(nd) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        Some(nd)
    } else if let Ok(nd) = NaiveDateTime::parse_from_str(trimmed, "%Y/%m/%d %H:%M:%S") {
        Some(nd)
    } else if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(trimmed, "%Y/%m/%d"))
    {
        d.and_hms_opt(0, 0, 0)
    } else {
        None
    }?;

    offset
        .from_local_datetime(&naive)
        .single()
        .map(|dt| dt.timestamp_millis())
}

fn record_error_from_runtime(entity: &str, field: &str, err: RuntimeError) -> RecordFieldError {
    match err {
        RuntimeError::MissingRequiredField { .. } => RecordFieldError::new(
            entity,
            field,
            "required_field_missing",
            format!("必填字段 `{field}` 缺失或为 null"),
        ),
        RuntimeError::FieldTypeMismatch {
            expected,
            actual_type,
            ..
        } => RecordFieldError::new(
            entity,
            field,
            "field_type_mismatch",
            format!("字段 `{field}` 需要 {expected} 类型，收到 {actual_type}"),
        ),
        RuntimeError::ConstraintViolation { code, message, .. } => RecordFieldError::new(
            entity,
            field,
            code,
            format!("字段 `{field}` 未通过约束校验（{code}）：{message}"),
        ),
        _ => RecordFieldError::new(
            entity,
            field,
            "invalid_field_value",
            format!("字段 `{field}` 未通过 schema 校验"),
        ),
    }
}

/// Item118 N1: uniform schema-on-write normalization for agent record writes.
///
/// - Rejects every unknown key (callers may still surface the two-choice
///   `SCHEMA_CHOICE_REQUIRED` UX before calling this helper).
/// - For `create`: absent fields receive schema defaults; required fields must be
///   present and non-null.
/// - For `update`: only explicit keys are emitted; setting a required field to
///   null is rejected.
/// - Timestamp text (RFC3339/ISO/date) is converted to integer milliseconds
///   using `tz_offset_secs` for offset-less values; numbers/bools converge with
///   the same semantics as [`coerce_and_validate_field`]; enum/min/max guards
///   stay enforced.
///
/// Returns canonical storage JSON (`timestamp` as integer ms, bool as bool).
/// On any field error the whole call fails with every collected field error so
/// callers can reject the entire record/batch before persisting.
pub fn normalize_record_payload(
    entity: &str,
    entity_spec: &EntitySpec,
    raw: &BTreeMap<String, Value>,
    create: bool,
    tz_offset_secs: i32,
) -> Result<BTreeMap<String, Value>, Vec<RecordFieldError>> {
    let mut errors: Vec<RecordFieldError> = Vec::new();
    let mut out: BTreeMap<String, Value> = BTreeMap::new();

    for key in raw.keys() {
        if !entity_spec.fields.contains_key(key) {
            errors.push(RecordFieldError::new(
                entity,
                key.clone(),
                "unknown_field",
                format!("字段 `{key}` 未在实体 `{entity}` 的 schema 中定义"),
            ));
        }
    }

    for (name, spec) in &entity_spec.fields {
        let Some(raw_val) = raw.get(name) else {
            if create {
                if spec.system {
                    // System fields are auto-filled by `fill_system_fields_*` at insert time.
                    continue;
                }
                if let Some(default) = &spec.default {
                    match holm_to_storage_json(default) {
                        Ok(stored) => {
                            out.insert(name.clone(), stored);
                        }
                        Err(err) => errors.push(record_error_from_runtime(entity, name, err)),
                    }
                } else if spec.required {
                    errors.push(RecordFieldError::new(
                        entity,
                        name,
                        "required_field_missing",
                        format!("必填字段 `{name}` 缺失"),
                    ));
                }
            }
            continue;
        };

        if raw_val.is_null() {
            if spec.system {
                // Ignore null writes on system fields so inserts auto-fill and updates never clobber.
                continue;
            }
            if spec.required {
                errors.push(RecordFieldError::new(
                    entity,
                    name,
                    "required_field_null",
                    format!("必填字段 `{name}` 不能设置为 null"),
                ));
            } else {
                out.insert(name.clone(), Value::Null);
            }
            continue;
        }

        let candidate = if spec.field_type == FieldType::Timestamp {
            match raw_val {
                Value::String(text) => match parse_timestamp_text_ms(text, tz_offset_secs) {
                    Some(ms) => HolmValue::TimestampMs(ms),
                    None => {
                        errors.push(RecordFieldError::new(
                            entity,
                            name,
                            "invalid_timestamp",
                            format!(
                                "字段 `{name}` 的时间文本无法解析，需要 RFC3339/ISO 日期时间或毫秒整数"
                            ),
                        ));
                        continue;
                    }
                },
                other => match HolmValue::from_json_value(other) {
                    Ok(value) => value,
                    Err(_) => {
                        errors.push(RecordFieldError::new(
                            entity,
                            name,
                            "field_type_mismatch",
                            format!("字段 `{name}` 的时间值类型无效"),
                        ));
                        continue;
                    }
                },
            }
        } else {
            match HolmValue::from_json_value(raw_val) {
                Ok(value) => value,
                Err(_) => {
                    errors.push(RecordFieldError::new(
                        entity,
                        name,
                        "field_type_mismatch",
                        format!("字段 `{name}` 的值无法转换为 schema 类型"),
                    ));
                    continue;
                }
            }
        };

        match coerce_and_validate_field(entity, name, spec, candidate) {
            Ok(coerced) => match holm_to_storage_json(&coerced) {
                Ok(stored) => {
                    out.insert(name.clone(), stored);
                }
                Err(err) => errors.push(record_error_from_runtime(entity, name, err)),
            },
            Err(err) => errors.push(record_error_from_runtime(entity, name, err)),
        }
    }

    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

/// Read-side tolerant timestamp conversion for [`hydrate_record`].
///
/// Numeric/object timestamp encodings keep using the strict typed converter;
/// legacy text is parsed with the fixed +08:00 fallback. Returns `None` when the
/// value cannot be interpreted so the caller can degrade to default/Null.
fn hydrate_timestamp_holm(val: &Value) -> Option<HolmValue> {
    match val {
        Value::String(text) => parse_timestamp_text_ms(text, LEGACY_TIMESTAMP_FALLBACK_OFFSET_SECS)
            .map(HolmValue::TimestampMs),
        other => json_to_holm(
            other,
            "legacy_record",
            "timestamp",
            Some(FieldType::Timestamp),
        )
        .ok(),
    }
}

/// Hydrates a [`StoredRecord`] into a typed row map, applying schema `default` backfill for missing fields.
pub fn hydrate_record(
    record: &StoredRecord,
    entity_name: &str,
    entity_spec: &EntitySpec,
) -> Result<BTreeMap<String, HolmValue>, RuntimeError> {
    let mut row = BTreeMap::new();
    row.insert("_id".to_string(), HolmValue::Text(record.record_id.clone()));
    row.insert(
        "_created_at".to_string(),
        HolmValue::TimestampMs(record.created_at),
    );
    row.insert(
        "_updated_at".to_string(),
        HolmValue::TimestampMs(record.updated_at),
    );

    for (field_name, field_spec) in &entity_spec.fields {
        match record.payload.get(field_name) {
            Some(val) if !val.is_null() => {
                // Item118 N1: one malformed legacy timestamp must not fail the
                // whole-island query/startup. Timestamps degrade to default/Null;
                // other field types retain strict propagation.
                let parsed = if field_spec.field_type == FieldType::Timestamp {
                    match hydrate_timestamp_holm(val) {
                        Some(parsed) => parsed,
                        None => field_spec.default.clone().unwrap_or(HolmValue::Null),
                    }
                } else {
                    json_to_holm(val, entity_name, field_name, Some(field_spec.field_type))?
                };
                row.insert(field_name.clone(), parsed);
            }
            _ => {
                let backfilled = field_spec.default.clone().unwrap_or(HolmValue::Null);
                row.insert(field_name.clone(), backfilled);
            }
        }
    }

    // Preserve unknown/future fields from payload (e.g. after lossless Time Machine rollback).
    for (key, val) in &record.payload {
        if !row.contains_key(key) {
            if let Ok(parsed) = json_to_holm(val, entity_name, key, None) {
                row.insert(key.clone(), parsed);
            }
        }
    }

    Ok(row)
}

/// Builds an [`IndexSlotBinding`] from an [`EntitySpec`].
#[must_use]
pub fn entity_index_binding(entity_spec: &EntitySpec) -> IndexSlotBinding {
    let mut binding = IndexSlotBinding::empty();
    for (field_name, field_spec) in &entity_spec.fields {
        match field_spec.index_slot {
            Some(IndexSlot::Ts1) if binding.ts_1.is_none() => {
                binding.ts_1 = Some(field_name.clone());
            }
            Some(IndexSlot::Num1) if binding.num_1.is_none() => {
                binding.num_1 = Some(field_name.clone());
            }
            Some(IndexSlot::Text1) if binding.text_1.is_none() => {
                binding.text_1 = Some(field_name.clone());
            }
            _ => {}
        }
    }
    binding
}

/// Resolves effective view state by overlaying caller `view_state` onto IR `state` defaults.
#[must_use]
pub fn resolve_view_state(
    state_spec: &BTreeMap<String, StateFieldSpec>,
    overrides: &BTreeMap<String, HolmValue>,
) -> BTreeMap<String, HolmValue> {
    let mut resolved = BTreeMap::new();
    for (k, spec) in state_spec {
        resolved.insert(k.clone(), spec.default.clone());
    }
    for (k, v) in overrides {
        resolved.insert(k.clone(), v.clone());
    }
    resolved
}

/// Extracts `field_defaults` from an [`EntitySpec`] for `FlatNodeKind::Form`.
#[must_use]
pub fn entity_field_defaults(entity_spec: &EntitySpec) -> BTreeMap<String, HolmValue> {
    let mut defaults = BTreeMap::new();
    for (field_name, field_spec) in &entity_spec.fields {
        if let Some(default) = &field_spec.default {
            defaults.insert(field_name.clone(), default.clone());
        }
    }
    defaults
}

/// Validates an [`EvalClock`] by checking its timezone offset and timestamp bounds.
pub fn validate_clock(clock: EvalClock) -> Result<(), RuntimeError> {
    if chrono::FixedOffset::east_opt(clock.tz_offset_secs).is_none() {
        return Err(RuntimeError::InvalidClock {
            message: format!("tz_offset_secs {} is out of range", clock.tz_offset_secs),
        });
    }
    if chrono::DateTime::from_timestamp_millis(clock.now_ms).is_none() {
        return Err(RuntimeError::InvalidClock {
            message: format!("now_ms {} is out of range", clock.now_ms),
        });
    }
    Ok(())
}

/// Helper to check whether a [`HolmValue`] is compatible with an [`IslandIr`] state field type.
#[must_use]
pub fn value_matches_field_type(val: &HolmValue, field_type: FieldType) -> bool {
    matches!(
        (field_type, val),
        (FieldType::Text | FieldType::Enum, HolmValue::Text(_))
            | (FieldType::Number, HolmValue::Int(_) | HolmValue::Float(_))
            | (FieldType::Bool, HolmValue::Bool(_))
            | (
                FieldType::Timestamp,
                HolmValue::TimestampMs(_) | HolmValue::Int(_)
            )
    )
}

/// Computes `IslandIr`'s static entity `IndexSlotBinding` if present.
#[must_use]
pub fn ir_entity_binding(ir: &IslandIr, entity: &str) -> IndexSlotBinding {
    ir.schema
        .entities
        .get(entity)
        .map(entity_index_binding)
        .unwrap_or_else(IndexSlotBinding::empty)
}

const fn json_type_name(val: &Value) -> &'static str {
    match val {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "text",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
