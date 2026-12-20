use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Closed value type shared across `holm-ir`, `holm-expr`, `holm-storage`, `holm-runtime`, and `holm-ffi`.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum HolmValue {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    TimestampMs(i64),
}

impl HolmValue {
    /// Returns `true` if this value is [`HolmValue::Null`].
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// Returns the inner boolean if this value is [`HolmValue::Bool`].
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner integer if this value is [`HolmValue::Int`].
    #[must_use]
    pub const fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner float if this value is [`HolmValue::Float`].
    #[must_use]
    pub const fn as_float(&self) -> Option<f64> {
        match self {
            Self::Float(v) => Some(*v),
            _ => None,
        }
    }

    /// Converts either [`HolmValue::Int`] or [`HolmValue::Float`] into `f64`.
    #[must_use]
    pub const fn as_number_f64(&self) -> Option<f64> {
        match self {
            Self::Int(v) => Some(*v as f64),
            Self::Float(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner string slice if this value is [`HolmValue::Text`].
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Returns the inner epoch milliseconds if this value is [`HolmValue::TimestampMs`].
    #[must_use]
    pub const fn as_timestamp_ms(&self) -> Option<i64> {
        match self {
            Self::TimestampMs(ms) => Some(*ms),
            _ => None,
        }
    }

    /// Returns a human-readable type name for diagnostics.
    #[must_use]
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Text(_) => "text",
            Self::TimestampMs(_) => "timestamp_ms",
        }
    }

    /// Converts this value into a `serde_json::Value`.
    pub fn to_json_value(&self) -> Result<serde_json::Value, serde_json::Error> {
        serde_json::to_value(self)
    }

    /// Parses a `HolmValue` from a `serde_json::Value`.
    pub fn from_json_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        Self::deserialize(value)
    }
}

impl fmt::Display for HolmValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(v) => write!(f, "{v}"),
            Self::Int(v) => write!(f, "{v}"),
            Self::Float(v) => write!(f, "{v}"),
            Self::Text(s) => f.write_str(s),
            Self::TimestampMs(ms) => write!(f, "{ms}"),
        }
    }
}

impl From<bool> for HolmValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for HolmValue {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<i32> for HolmValue {
    fn from(value: i32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<f64> for HolmValue {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<String> for HolmValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for HolmValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl<T: Into<HolmValue>> From<Option<T>> for HolmValue {
    fn from(value: Option<T>) -> Self {
        match value {
            Some(v) => v.into(),
            None => Self::Null,
        }
    }
}

impl Serialize for HolmValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(v) => serializer.serialize_bool(*v),
            Self::Int(v) => serializer.serialize_i64(*v),
            Self::Float(v) => {
                if !v.is_finite() {
                    return Err(serde::ser::Error::custom(
                        "non-finite float cannot be serialized as HolmValue",
                    ));
                }
                serializer.serialize_f64(*v)
            }
            Self::Text(s) => serializer.serialize_str(s),
            Self::TimestampMs(ms) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("timestamp_ms", ms)?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for HolmValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct HolmValueVisitor;

        impl<'de> Visitor<'de> for HolmValueVisitor {
            type Value = HolmValue;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(
                    "null, bool, integer, finite float, string, or {\"timestamp_ms\": <i64>}",
                )
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(HolmValue::Null)
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(HolmValue::Null)
            }

            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(HolmValue::Bool(v))
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(HolmValue::Int(v))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                i64::try_from(v)
                    .map(HolmValue::Int)
                    .map_err(|_| E::custom(format!("integer {v} exceeds i64::MAX")))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                if !v.is_finite() {
                    return Err(E::custom("non-finite float is not supported in HolmValue"));
                }
                Ok(HolmValue::Float(v))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(HolmValue::Text(v.to_owned()))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(HolmValue::Text(v))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let Some(key) = map.next_key::<String>()? else {
                    return Err(de::Error::custom(
                        "expected {\"timestamp_ms\": <i64>}, got empty object",
                    ));
                };
                if key != "timestamp_ms" {
                    return Err(de::Error::unknown_field(&key, &["timestamp_ms"]));
                }
                let ms = map.next_value::<i64>()?;
                if let Some(extra) = map.next_key::<String>()? {
                    return Err(de::Error::custom(format!(
                        "unexpected extra field '{extra}' in TimestampMs object"
                    )));
                }
                Ok(HolmValue::TimestampMs(ms))
            }
        }

        deserializer.deserialize_any(HolmValueVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::HolmValue;

    #[test]
    fn roundtrip_all_variants() {
        let cases = [
            HolmValue::Null,
            HolmValue::Bool(true),
            HolmValue::Bool(false),
            HolmValue::Int(-42),
            HolmValue::Int(0),
            HolmValue::Float(3.5),
            HolmValue::Float(0.0),
            HolmValue::Text("咖啡因".to_owned()),
            HolmValue::TimestampMs(1_734_400_000_000),
        ];

        for original in cases {
            let json = serde_json::to_string(&original).expect("serialize");
            let parsed: HolmValue = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(parsed, original, "failed roundtrip for json={json}");
        }
    }

    #[test]
    fn rejects_arbitrary_object() {
        let err = serde_json::from_str::<HolmValue>(r#"{"foo": 1}"#).unwrap_err();
        assert!(err.to_string().contains("timestamp_ms"));
    }

    #[test]
    fn rejects_non_finite_float() {
        let err = HolmValue::Float(f64::NAN).to_json_value().unwrap_err();
        assert!(err.to_string().contains("non-finite"));
    }
}
