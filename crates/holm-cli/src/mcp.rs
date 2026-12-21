use std::io::{self, BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{json, Value};

use crate::error::CliError;
use crate::redact::sanitize_error_message;
use crate::tools::{
    tool_add_record, tool_batch_add_records, tool_create_island, tool_delete_record,
    tool_export_html, tool_get_ir_guide, tool_get_island_spec, tool_list_islands,
    tool_patch_island, tool_query_records, tool_quick_capture, tool_update_record,
    tool_validate_island, AddRecordArgs, BatchAddRecordsArgs, CreateIslandArgs, DeleteRecordArgs,
    ExportHtmlArgs, GetIslandSpecArgs, PatchIslandArgs, QueryRecordsArgs, QuickCaptureArgs,
    ToolConfig, UpdateRecordArgs, ValidateIslandArgs,
};

pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
pub const MCP_SERVER_NAME: &str = "holm-mcp";

/// Strict 13-tool whitelist exposed by `holm mcp` (Design v2 §3.1).
pub const ALLOWED_TOOLS: &[&str] = &[
    // Existing read-only (3)
    "list_islands",
    "query_records",
    "export_html",
    // Existing write (1)
    "add_record",
    // New guide & shaping (5)
    "get_ir_guide",
    "get_island_spec",
    "validate_island",
    "create_island",
    "patch_island",
    // New CRUD & capture (4)
    "batch_add_records",
    "update_record",
    "delete_record",
    "quick_capture",
];

/// Runs the synchronous line-delimited stdio JSON-RPC 2.0 MCP server loop.
/// Guarantees that `writer` (`stdout`) receives only valid single-line JSON-RPC 2.0 frames.
pub fn run_mcp_stdio(config: &ToolConfig) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let reader = stdin.lock();
    let writer = stdout.lock();
    run_mcp_loop(reader, writer, config)
}

/// Runs the MCP server loop over arbitrary `BufRead` / `Write` streams (testable without spawning).
/// Captures `params.clientInfo.name` during `initialize` for redacted audit logging.
pub fn run_mcp_loop<R: BufRead, W: Write>(
    mut reader: R,
    mut writer: W,
    config: &ToolConfig,
) -> io::Result<()> {
    let mut session_config = config.clone();
    let mut line = String::new();
    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line)?;
        if bytes_read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(client_name) = extract_initialize_client_name(trimmed) {
            session_config = session_config.with_client_name(client_name);
        }
        if let Some(response) = handle_json_rpc_line(trimmed, &session_config) {
            let encoded = serde_json::to_string(&response).unwrap_or_else(|_| {
                r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"INTERNAL_ERROR"}}"#
                    .to_string()
            });
            writer.write_all(encoded.as_bytes())?;
            writer.write_all(b"\n")?;
            writer.flush()?;
        }
    }
    Ok(())
}

fn extract_initialize_client_name(line: &str) -> Option<String> {
    let req: Value = serde_json::from_str(line).ok()?;
    if req.get("method").and_then(Value::as_str) != Some("initialize") {
        return None;
    }
    req.get("params")
        .and_then(|p| p.get("clientInfo"))
        .and_then(|c| c.get("name"))
        .and_then(Value::as_str)
        .map(sanitize_error_message)
        .filter(|s| !s.trim().is_empty())
}

/// Handles a single JSON-RPC 2.0 line. Returns `None` for notifications (requests without `id`).
#[must_use]
pub fn handle_json_rpc_line(line: &str, config: &ToolConfig) -> Option<Value> {
    let request: Value = match serde_json::from_str(line) {
        Ok(val) => val,
        Err(err) => {
            return Some(json_rpc_error(
                Value::Null,
                -32700,
                &format!("Parse error: {}", sanitize_error_message(&err.to_string())),
            ));
        }
    };

    let Some(obj) = request.as_object() else {
        return Some(json_rpc_error(Value::Null, -32600, "Invalid Request"));
    };

    let has_id = obj.contains_key("id");
    let id = obj.get("id").cloned().unwrap_or(Value::Null);

    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return if has_id {
            Some(json_rpc_error(
                id,
                -32600,
                "Invalid Request: jsonrpc must be '2.0'",
            ))
        } else {
            None
        };
    }

    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return if has_id {
            Some(json_rpc_error(
                id,
                -32600,
                "Invalid Request: missing method",
            ))
        } else {
            None
        };
    };

    // Notifications omit `id` and never produce a stdout frame.
    if !has_id {
        return None;
    }

    let params = obj.get("params").cloned().unwrap_or(Value::Null);

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        dispatch_method(method, &params, config)
    }));
    match outcome {
        Ok(Ok(result)) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        })),
        Ok(Err((code, message))) => Some(json_rpc_error(id, code, &message)),
        Err(_) => {
            let _ = writeln!(
                io::stderr(),
                "[holm-mcp] panic intercepted in method '{method}'"
            );
            Some(json_rpc_error(
                id,
                -32603,
                "INTERNAL_ERROR: unexpected failure while handling request",
            ))
        }
    }
}

fn dispatch_method(
    method: &str,
    params: &Value,
    config: &ToolConfig,
) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {
                "tools": {}
            },
            "serverInfo": {
                "name": MCP_SERVER_NAME,
                "version": env!("CARGO_PKG_VERSION"),
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({
            "tools": tool_definitions(config)
        })),
        "tools/call" => handle_tool_call(params, config),
        _ => Err((-32601, format!("Method not found: '{method}'"))),
    }
}

fn handle_tool_call(params: &Value, config: &ToolConfig) -> Result<Value, (i64, String)> {
    let Some(obj) = params.as_object() else {
        return Err((-32602, "params must be an object".to_string()));
    };
    let Some(name) = obj.get("name").and_then(Value::as_str) else {
        return Err((-32602, "params.name must be a string".to_string()));
    };
    let arguments = obj
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));

    let tool_result = match name {
        "list_islands" => {
            ensure_no_args(&arguments, "list_islands").and_then(|_| tool_list_islands(config))
        }
        "query_records" => QueryRecordsArgs::from_json(&arguments)
            .and_then(|args| tool_query_records(config, args)),
        "export_html" => {
            ExportHtmlArgs::from_json(&arguments).and_then(|args| tool_export_html(config, args))
        }
        "get_ir_guide" => ensure_no_args(&arguments, "get_ir_guide").map(|_| tool_get_ir_guide()),
        "get_island_spec" => GetIslandSpecArgs::from_json(&arguments)
            .and_then(|args| tool_get_island_spec(config, args)),
        "validate_island" => ValidateIslandArgs::from_json(&arguments)
            .and_then(|args| tool_validate_island(config, args)),
        "add_record" => {
            AddRecordArgs::from_json(&arguments).and_then(|args| tool_add_record(config, args))
        }
        "batch_add_records" => BatchAddRecordsArgs::from_json(&arguments)
            .and_then(|args| tool_batch_add_records(config, args)),
        "update_record" => UpdateRecordArgs::from_json(&arguments)
            .and_then(|args| tool_update_record(config, args)),
        "delete_record" => DeleteRecordArgs::from_json(&arguments)
            .and_then(|args| tool_delete_record(config, args)),
        "quick_capture" => QuickCaptureArgs::from_json(&arguments)
            .and_then(|args| tool_quick_capture(config, args)),
        "create_island" => CreateIslandArgs::from_json(&arguments)
            .and_then(|args| tool_create_island(config, args)),
        "patch_island" => {
            PatchIslandArgs::from_json(&arguments).and_then(|args| tool_patch_island(config, args))
        }
        other => Err(CliError::unknown_tool(other)),
    };

    match tool_result {
        Ok(payload) => {
            let text = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": false
            }))
        }
        Err(err) => {
            let _ = writeln!(
                io::stderr(),
                "[holm-mcp] tool '{name}' failed: {}",
                err.code
            );
            let text = serde_json::to_string(&err.to_json()).unwrap_or_else(|_| {
                format!(r#"{{"code":"{}","message":"{}"}}"#, err.code, err.code)
            });
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": true
            }))
        }
    }
}

fn ensure_no_args(arguments: &Value, tool: &str) -> Result<(), CliError> {
    if let Some(arg_obj) = arguments.as_object() {
        if arg_obj.is_empty() {
            Ok(())
        } else {
            Err(CliError::invalid_params(format!(
                "{tool} accepts no parameters"
            )))
        }
    } else if arguments.is_null() {
        Ok(())
    } else {
        Err(CliError::invalid_params(format!(
            "{tool} arguments must be an object"
        )))
    }
}

/// Returns MCP tool definitions honoring the strict 13-tool whitelist.
/// - Read-only + dry-run tools (6) are always registered.
/// - Write tools (5) are registered ONLY when `config.allow_write` is `true`.
/// - Shape/create tools (2) are registered ONLY when `config.allow_shape` is `true`.
#[must_use]
pub fn tool_definitions(config: &ToolConfig) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "list_islands",
            "description": "List readable active Holm islands (read-only metadata; islands with can_read=0 are hidden).",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        }),
        json!({
            "name": "query_records",
            "description": "Query active records or a declared IR query for a readable island (max 200 rows, sync metadata stripped and secrets redacted).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "island_id": { "type": "string", "minLength": 1 },
                    "query_id": { "type": "string", "minLength": 1 },
                    "entity": { "type": "string", "minLength": 1 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 50 },
                    "offset": { "type": "integer", "minimum": 0, "default": 0 },
                    "filter_text": { "type": "string" }
                },
                "required": ["island_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "export_html",
            "description": "Export a single-file offline HTML page for a readable island. Defaults to template_synthetic (0 real records). Inline output is capped at 256 KiB.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "island_id": { "type": "string", "minLength": 1 },
                    "mode": {
                        "type": "string",
                        "enum": ["template_synthetic", "template", "full_archive"],
                        "default": "template_synthetic"
                    },
                    "locale": {
                        "type": "string",
                        "enum": ["en", "zh-Hans"],
                        "default": "zh-Hans"
                    },
                    "output_path": { "type": "string", "minLength": 1 },
                    "now_ms": { "type": "integer" },
                    "tz_offset_secs": { "type": "integer", "default": 0 }
                },
                "required": ["island_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "get_ir_guide",
            "description": "Return concise Holm IR v0.5 specification guide (33 primitives, 12 themes, PatchOp examples, limits).",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        }),
        json!({
            "name": "get_island_spec",
            "description": "Return the HEAD IslandIr JSON, schema_rev, and rev_id for a readable island (zero records).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "island_id": { "type": "string", "minLength": 1 }
                },
                "required": ["island_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "validate_island",
            "description": "Shadow dry-run validator (Rust normalize + Gate 1-4) for a full IslandIr or PatchOp[]. Zero writes to SQLite.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ir": { "type": "object" },
                    "island_id": { "type": "string", "minLength": 1 },
                    "ops": { "type": "array", "items": { "type": "object" } },
                    "summary": { "type": "string" },
                    "now_ms": { "type": "integer" }
                },
                "additionalProperties": false
            }
        }),
    ];

    if config.allow_write {
        tools.push(json!({
            "name": "add_record",
            "description": "Validate and insert a new record into an authorized island (requires --allow-write and can_write_data=1).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "island_id": { "type": "string", "minLength": 1 },
                    "entity": { "type": "string", "minLength": 1 },
                    "fields": { "type": "object" },
                    "now_ms": { "type": "integer" }
                },
                "required": ["island_id", "entity", "fields"],
                "additionalProperties": false
            }
        }));
        tools.push(json!({
            "name": "batch_add_records",
            "description": "Atomically validate and insert up to 500 records (all-or-nothing; reports failing row_index on error).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "island_id": { "type": "string", "minLength": 1 },
                    "entity": { "type": "string", "minLength": 1 },
                    "records": { "type": "array", "minItems": 1, "maxItems": 500, "items": { "type": "object" } },
                    "now_ms": { "type": "integer" }
                },
                "required": ["island_id", "entity", "records"],
                "additionalProperties": false
            }
        }));
        tools.push(json!({
            "name": "update_record",
            "description": "Partially update active fields on a record, updating index slots and field-level HLCs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "island_id": { "type": "string", "minLength": 1 },
                    "entity": { "type": "string", "minLength": 1 },
                    "record_id": { "type": "string", "minLength": 1 },
                    "fields": { "type": "object" },
                    "now_ms": { "type": "integer" }
                },
                "required": ["island_id", "entity", "record_id", "fields"],
                "additionalProperties": false
            }
        }));
        tools.push(json!({
            "name": "delete_record",
            "description": "Soft-delete a record (sets deleted_at tombstone; preserves attachments for one-click restore).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "island_id": { "type": "string", "minLength": 1 },
                    "entity": { "type": "string", "minLength": 1 },
                    "record_id": { "type": "string", "minLength": 1 },
                    "now_ms": { "type": "integer" }
                },
                "required": ["island_id", "entity", "record_id"],
                "additionalProperties": false
            }
        }));
        tools.push(json!({
            "name": "quick_capture",
            "description": "Parse and validate natural-language text via Holm's offline quick-capture engine; supports dry_run preview.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "island_id": { "type": "string", "minLength": 1 },
                    "entity": { "type": "string", "minLength": 1 },
                    "text": { "type": "string", "minLength": 1 },
                    "dry_run": { "type": "boolean", "default": false },
                    "now_ms": { "type": "integer" },
                    "tz_offset_secs": { "type": "integer", "default": 0 }
                },
                "required": ["island_id", "entity", "text"],
                "additionalProperties": false
            }
        }));
    }

    if config.allow_shape {
        tools.push(json!({
            "name": "create_island",
            "description": "Validate and create a new island (rev 1). Strictly locked to (can_read=1, can_write_data=0, can_shape_island=0); self-escalation is blocked.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ir": { "type": "object" },
                    "summary": { "type": "string" },
                    "now_ms": { "type": "integer" }
                },
                "required": ["ir"],
                "additionalProperties": false
            }
        }));
        tools.push(json!({
            "name": "patch_island",
            "description": "Apply PatchOp[] through Rust normalize + Gate 1-4 with optional expected_rev_id optimistic lock, writing a formal Revision for Time Machine rollback.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "island_id": { "type": "string", "minLength": 1 },
                    "ops": { "type": "array", "minItems": 1, "items": { "type": "object" } },
                    "expected_rev_id": { "type": "string" },
                    "summary": { "type": "string" },
                    "bump_schema_rev": { "type": "boolean" },
                    "now_ms": { "type": "integer" }
                },
                "required": ["island_id", "ops"],
                "additionalProperties": false
            }
        }));
    }

    tools
}

fn json_rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": sanitize_error_message(message),
        }
    })
}
