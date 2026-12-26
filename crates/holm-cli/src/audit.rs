//! Read/write separated audit logging for `holm` CLI and `holm mcp` (Design v2 P0-1).
//!
//! - Default read-only mode (`!allow_ui && !allow_write && !allow_shape && !audit_db`): **strictly 0 SQLite writes**;
//!   emits single-line redacted JSON audit events exclusively to `stderr` (never `stdout`).
//! - Interactive UI / write / shape / explicit `--audit-db` modes: persists redacted events into `mcp_audit_log`
//!   (rolling retention `MAX_MCP_AUDIT_LOG_ROWS = 5_000` enforced in storage).

use std::io::{self, Write};

use holm_storage::{HolmStorage, NewMcpAuditLogEntry};
use serde_json::json;

use crate::redact::sanitize_error_message;
use crate::tools::{ensure_initialized_db_for_write, ToolConfig};

/// Action kinds persisted to `mcp_audit_log.action_kind` and stderr JSON.
pub mod action_kind {
    pub const READ: &str = "read";
    pub const WRITE_DATA: &str = "write_data";
    pub const SHAPE_ISLAND: &str = "shape_island";
    pub const CREATE_ISLAND: &str = "create_island";
    pub const INTERACT: &str = "interact";
    pub const DENIED: &str = "denied";
    pub const ERROR: &str = "error";
}

/// Audit status values persisted to `mcp_audit_log.status`.
pub mod status {
    pub const OK: &str = "ok";
    pub const DENIED: &str = "denied";
    pub const ERROR: &str = "error";
    pub const ROLLED_BACK: &str = "rolled_back";
}

/// Structured audit event payload (all text fields are sanitized before emission/storage).
#[derive(Debug, Clone)]
pub struct AuditEvent<'a> {
    pub ts_ms: i64,
    pub client_name: &'a str,
    pub tool_name: &'a str,
    pub island_id: Option<&'a str>,
    pub target_id: Option<&'a str>,
    pub action_kind: &'a str,
    pub before_rev_id: Option<&'a str>,
    pub after_rev_id: Option<&'a str>,
    pub status: &'a str,
    pub summary: &'a str,
    pub error_code: Option<&'a str>,
}

/// Returns `true` when audit events may be persisted to SQLite `mcp_audit_log`.
/// Strict read-only mode (`!allow_ui && !allow_write && !allow_shape && !audit_db`) always returns `false`.
#[must_use]
pub fn should_persist_audit(config: &ToolConfig) -> bool {
    config.allow_ui || config.allow_write || config.allow_shape || config.audit_db
}

/// Emits a single-line redacted JSON audit record to `stderr` (never pollutes `stdout`).
pub fn emit_audit_stderr(event: &AuditEvent<'_>) {
    let client_name = sanitize_error_message(event.client_name);
    let summary = sanitize_error_message(event.summary);
    let error_code = event.error_code.map(sanitize_error_message);
    let line = json!({
        "event": "holm_mcp_audit",
        "ts_ms": event.ts_ms,
        "client_name": client_name,
        "tool_name": event.tool_name,
        "island_id": event.island_id,
        "target_id": event.target_id,
        "action_kind": event.action_kind,
        "before_rev_id": event.before_rev_id,
        "after_rev_id": event.after_rev_id,
        "status": event.status,
        "summary": summary,
        "error_code": error_code,
    });
    if let Ok(encoded) = serde_json::to_string(&line) {
        let _ = writeln!(io::stderr(), "{encoded}");
    }
}

/// Records an audit event according to `config`:
/// - Read-only mode: `stderr` only, strictly 0 SQLite writes.
/// - RW / `--audit-db` mode: persists to `mcp_audit_log` via `storage` (if provided) or opens
///   an initialized RW handle after checking `local_device_id`; falls back to `stderr` on error.
pub fn record_audit(config: &ToolConfig, storage: Option<&HolmStorage>, event: &AuditEvent<'_>) {
    if !should_persist_audit(config) {
        if config.emit_stderr_audit {
            emit_audit_stderr(event);
        }
        return;
    }

    let client_name = sanitize_error_message(event.client_name);
    let summary = sanitize_error_message(event.summary);
    let error_code = event.error_code.map(sanitize_error_message);

    let entry = NewMcpAuditLogEntry {
        ts_ms: event.ts_ms,
        client_name: &client_name,
        tool_name: event.tool_name,
        island_id: event.island_id,
        target_id: event.target_id,
        action_kind: event.action_kind,
        before_rev_id: event.before_rev_id,
        after_rev_id: event.after_rev_id,
        status: event.status,
        summary: &summary,
        error_code: error_code.as_deref(),
    };

    if let Some(st) = storage {
        if st.append_mcp_audit_log(entry).is_ok() {
            return;
        }
        emit_audit_stderr(event);
        return;
    }

    if ensure_initialized_db_for_write(&config.db_path).is_ok() {
        if let Ok(rw) = HolmStorage::open(&config.db_path) {
            if rw.append_mcp_audit_log(entry).is_ok() {
                return;
            }
        }
    }
    emit_audit_stderr(event);
}
