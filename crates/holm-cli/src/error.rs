use serde_json::{json, Value};

use crate::redact::sanitize_error_message;

/// Structured, redacted error returned by CLI commands and MCP tools.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("[{code}] {message}")]
pub struct CliError {
    pub code: &'static str,
    pub message: String,
    pub details: Option<Value>,
}

impl CliError {
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: sanitize_error_message(&message.into()),
            details: None,
        }
    }

    #[must_use]
    pub fn with_details(code: &'static str, message: impl Into<String>, details: Value) -> Self {
        Self {
            code,
            message: sanitize_error_message(&message.into()),
            details: Some(details),
        }
    }

    #[must_use]
    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self::new("PERMISSION_DENIED", message)
    }

    #[must_use]
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new("INVALID_PARAMS", message)
    }

    #[must_use]
    pub fn unknown_tool(tool_name: &str) -> Self {
        Self::new(
            "UNKNOWN_TOOL",
            format!("Tool '{tool_name}' is not in the allowed whitelist"),
        )
    }

    #[must_use]
    pub fn uninitialized_db(message: impl Into<String>) -> Self {
        Self::new("UNINITIALIZED_DATABASE", message)
    }

    #[must_use]
    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(code, message)
    }

    #[must_use]
    pub fn validation_failed(message: impl Into<String>) -> Self {
        Self::new("VALIDATION_FAILED", message)
    }

    #[must_use]
    pub fn validation_failed_with_details(message: impl Into<String>, details: Value) -> Self {
        Self::with_details("VALIDATION_FAILED", message, details)
    }

    #[must_use]
    pub fn revision_conflict(expected: &str, actual: &str) -> Self {
        Self::with_details(
            "REVISION_CONFLICT",
            format!(
                "Optimistic lock conflict: expected rev_id '{expected}', actual head is '{actual}'"
            ),
            json!({
                "expected_rev_id": expected,
                "actual_rev_id": actual,
            }),
        )
    }

    #[must_use]
    pub fn batch_limit_exceeded(count: usize, max: usize) -> Self {
        Self::with_details(
            "BATCH_LIMIT_EXCEEDED",
            format!("batch_add_records received {count} records, exceeding hard limit of {max}"),
            json!({
                "received": count,
                "max_batch_records": max,
            }),
        )
    }

    #[must_use]
    pub fn payload_too_large(byte_len: usize, limit_bytes: usize) -> Self {
        Self::with_details(
            "PAYLOAD_TOO_LARGE",
            format!(
                "Exported HTML is {byte_len} bytes, exceeding inline limit of {limit_bytes} bytes; pass output_path (.html) to write it to disk"
            ),
            json!({
                "byte_len": byte_len,
                "max_inline_bytes": limit_bytes,
                "hint": "Pass output_path ending with .html to save the file locally without truncation"
            }),
        )
    }

    #[must_use]
    pub fn invalid_output_path(message: impl Into<String>) -> Self {
        Self::new("INVALID_OUTPUT_PATH", message)
    }

    #[must_use]
    pub fn storage(err: impl std::fmt::Display) -> Self {
        Self::new("STORAGE_ERROR", err.to_string())
    }

    #[must_use]
    pub fn internal(err: impl std::fmt::Display) -> Self {
        Self::new("INTERNAL_ERROR", err.to_string())
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("error".to_string(), Value::String(self.code.to_string()));
        obj.insert("code".to_string(), Value::String(self.code.to_string()));
        obj.insert("message".to_string(), Value::String(self.message.clone()));
        if let Some(ref details) = self.details {
            obj.insert("details".to_string(), details.clone());
        }
        Value::Object(obj)
    }
}
