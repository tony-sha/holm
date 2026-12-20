use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::ExprError;

/// Core dynamically-typed scalar value used across `holm-expr`, designed to map 1:1 with `holm_ir::HolmValue`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ExprValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    TimestampMs(i64),
}

/// Validates that a floating-point number is finite and normalizes `-0.0` to `0.0`.
pub(crate) fn normalize_float(v: f64) -> Result<f64, ExprError> {
    if !v.is_finite() {
        return Err(ExprError::MathDomain {
            message: "non-finite floating point value (NaN or Inf)".to_string(),
        });
    }
    if v == 0.0 {
        Ok(0.0)
    } else {
        Ok(v)
    }
}

impl ExprValue {
    /// Constructs a finite `ExprValue::Float`, normalizing `-0.0` to `0.0`.
    pub fn float(v: f64) -> Result<Self, ExprError> {
        Ok(Self::Float(normalize_float(v)?))
    }

    /// Returns the static type label of this value for diagnostics.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Text(_) => "text",
            Self::TimestampMs(_) => "timestamp_ms",
        }
    }

    /// Returns `true` if the value is `ExprValue::Null`.
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// Extracts numeric value as `f64` for `Int` and `Float`.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(n) => Some(*n as f64),
            Self::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// Extracts an exact `i64` if this value is `ExprValue::Int`.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// Extracts a `bool` if this value is `ExprValue::Bool`.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Extracts a string slice if this value is `ExprValue::Text`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Extracts epoch milliseconds if this value is `TimestampMs` or `Int`.
    pub fn as_timestamp_ms(&self) -> Option<i64> {
        match self {
            Self::TimestampMs(ms) | Self::Int(ms) => Some(*ms),
            _ => None,
        }
    }

    /// Formats the value for template interpolation and `concat(...)`.
    pub fn to_display_string(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(b) => {
                if *b {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            Self::Int(n) => n.to_string(),
            Self::Float(f) => format_float(*f),
            Self::Text(s) => s.clone(),
            Self::TimestampMs(ms) => ms.to_string(),
        }
    }
}

fn format_float(f: f64) -> String {
    if !f.is_finite() {
        return String::new();
    }
    let f = if f == 0.0 { 0.0 } else { f };
    if f.fract() == 0.0 && f.abs() < 1e15 {
        format!("{:.0}", f)
    } else {
        f.to_string()
    }
}

impl fmt::Display for ExprValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_display_string())
    }
}

impl From<bool> for ExprValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for ExprValue {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<i32> for ExprValue {
    fn from(value: i32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<String> for ExprValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for ExprValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_string())
    }
}

impl TryFrom<f64> for ExprValue {
    type Error = ExprError;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        Self::float(value)
    }
}
