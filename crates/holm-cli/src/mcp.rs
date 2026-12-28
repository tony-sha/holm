use std::collections::VecDeque;
use std::io::{self, BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc;

use serde_json::{json, Value};

use crate::error::CliError;
use crate::redact::sanitize_error_message;
use crate::tools::{
    tool_add_record, tool_batch_add_records, tool_create_island, tool_delete_record,
    tool_export_html, tool_get_ir_guide, tool_get_island_spec, tool_list_islands,
    tool_list_resources, tool_patch_island, tool_query_records, tool_quick_capture,
    tool_read_resource, tool_render_a2ui_island, tool_request_human_decision_with_wait,
    tool_update_record, tool_validate_island, AddRecordArgs, BatchAddRecordsArgs, CreateIslandArgs,
    DeleteRecordArgs, ExportHtmlArgs, GetIslandSpecArgs, PanelWaitResult, PatchIslandArgs,
    QueryRecordsArgs, QuickCaptureArgs, RenderA2uiIslandArgs, RequestHumanDecisionArgs, ToolConfig,
    UpdateRecordArgs, ValidateIslandArgs, PANEL_POLL_INTERVAL_MS,
};

pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
pub const MCP_SERVER_NAME: &str = "holm-mcp";

/// Strict 15-tool whitelist exposed by `holm mcp` (v1.1.0).
pub const ALLOWED_TOOLS: &[&str] = &[
    // Existing read-only (6)
    "list_islands",
    "query_records",
    "export_html",
    "get_ir_guide",
    "get_island_spec",
    "validate_island",
    // Existing write (5)
    "add_record",
    "batch_add_records",
    "update_record",
    "delete_record",
    "quick_capture",
    // Existing & v1.1.0 shaping (3)
    "create_island",
    "patch_island",
    "render_a2ui_island",
    // v1.1.0 interactive native panel (1)
    "request_human_decision",
];

/// Event emitted by the pure-`std` stdin reader thread spawned inside [`run_mcp_stdio`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StdinEvent {
    Line(String),
    Eof,
    IoError(String),
}

/// Non-blocking stdin channel context passed exclusively into `request_human_decision`
/// so it can observe `notifications/cancelled` and stdin EOF without dropping queued requests.
pub struct WaitContext<'a> {
    pub rx: &'a mpsc::Receiver<StdinEvent>,
    pub pending_lines: &'a mut VecDeque<String>,
    pub active_request_id: &'a Value,
}

enum LineOutcome {
    None,
    Response(Value),
    Eof,
}

/// Matches a JSON-RPC `notifications/cancelled` `params.requestId` against the active request `id`.
///
/// Rejects `Null` on either side, matches exact strings or integers, and cross-matches decimal
/// string representations of integers (e.g. `42` vs `"42"`).
#[must_use]
pub fn rpc_id_matches(active: &Value, cancelled: &Value) -> bool {
    if active.is_null() || cancelled.is_null() {
        return false;
    }
    if active == cancelled {
        return true;
    }
    match (active, cancelled) {
        (Value::Number(a), Value::Number(b)) => {
            if let (Some(ai), Some(bi)) = (a.as_i64(), b.as_i64()) {
                return ai == bi;
            }
            if let (Some(au), Some(bu)) = (a.as_u64(), b.as_u64()) {
                return au == bu;
            }
            false
        }
        (Value::Number(num), Value::String(s)) | (Value::String(s), Value::Number(num)) => {
            let trimmed = s.trim();
            if let Some(i) = num.as_i64() {
                if let Ok(parsed) = trimmed.parse::<i64>() {
                    return i == parsed;
                }
            }
            if let Some(u) = num.as_u64() {
                if let Ok(parsed) = trimmed.parse::<u64>() {
                    return u == parsed;
                }
            }
            false
        }
        _ => false,
    }
}

/// Runs the line-delimited stdio JSON-RPC 2.0 MCP server loop.
/// Spawns a single pure-`std` stdin reader thread (zero `tokio`) feeding
/// [`run_mcp_loop_with_stdin_rx`] so blocking `request_human_decision` calls can observe
/// `notifications/cancelled` and stdin EOF cleanly.
pub fn run_mcp_stdio(config: &ToolConfig) -> io::Result<()> {
    let (tx, rx) = mpsc::channel::<StdinEvent>();
    let _reader_thread = std::thread::spawn(move || {
        let stdin = io::stdin();
        let mut locked = stdin.lock();
        let mut line = String::new();
        loop {
            line.clear();
            match locked.read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send(StdinEvent::Eof);
                    break;
                }
                Ok(_) => {
                    if tx.send(StdinEvent::Line(line.clone())).is_err() {
                        break;
                    }
                }
                Err(err) => {
                    let _ = tx.send(StdinEvent::IoError(err.to_string()));
                    break;
                }
            }
        }
    });

    let stdout = io::stdout();
    let mut writer = stdout.lock();
    run_mcp_loop_with_stdin_rx(&rx, &mut writer, config)
}

/// Runs the MCP loop fed by an [`mpsc::Receiver<StdinEvent>`].
/// Drains buffered `pending_lines` (queued while a blocking tool waited) before blocking on `rx`.
pub fn run_mcp_loop_with_stdin_rx<W: Write>(
    rx: &mpsc::Receiver<StdinEvent>,
    writer: &mut W,
    config: &ToolConfig,
) -> io::Result<()> {
    let mut session_config = config.clone();
    let mut pending_lines: VecDeque<String> = VecDeque::new();

    loop {
        let raw_line = if let Some(buffered) = pending_lines.pop_front() {
            buffered
        } else {
            match rx.recv() {
                Ok(StdinEvent::Line(line)) => line,
                Ok(StdinEvent::Eof) | Err(_) => break,
                Ok(StdinEvent::IoError(err)) => {
                    return Err(io::Error::other(err));
                }
            }
        };

        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(client_name) = extract_initialize_client_name(trimmed) {
            session_config = session_config.with_client_name(client_name);
        }

        match handle_json_rpc_line_with_wait(
            trimmed,
            &session_config,
            Some((rx, &mut pending_lines)),
        ) {
            LineOutcome::None => {}
            LineOutcome::Eof => break,
            LineOutcome::Response(response) => {
                let encoded = serde_json::to_string(&response).unwrap_or_else(|_| {
                    r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"INTERNAL_ERROR"}}"#
                        .to_string()
                });
                writer.write_all(encoded.as_bytes())?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
        }
    }
    Ok(())
}

/// Runs the synchronous MCP server loop over arbitrary (including non-`Send`, non-`'static`)
/// `BufRead` / `Write` streams (preserved for deterministic borrowed-stream tests).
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

/// Handles a single JSON-RPC 2.0 line purely. Returns `None` for notifications (requests without `id`).
#[must_use]
pub fn handle_json_rpc_line(line: &str, config: &ToolConfig) -> Option<Value> {
    match handle_json_rpc_line_with_wait(line, config, None) {
        LineOutcome::Response(v) => Some(v),
        LineOutcome::None | LineOutcome::Eof => None,
    }
}

fn handle_json_rpc_line_with_wait(
    line: &str,
    config: &ToolConfig,
    wait_channels: Option<(&mpsc::Receiver<StdinEvent>, &mut VecDeque<String>)>,
) -> LineOutcome {
    let request: Value = match serde_json::from_str(line) {
        Ok(val) => val,
        Err(err) => {
            return LineOutcome::Response(json_rpc_error(
                Value::Null,
                -32700,
                &format!("Parse error: {}", sanitize_error_message(&err.to_string())),
            ));
        }
    };

    let Some(obj) = request.as_object() else {
        return LineOutcome::Response(json_rpc_error(Value::Null, -32600, "Invalid Request"));
    };

    let has_id = obj.contains_key("id");
    let id = obj.get("id").cloned().unwrap_or(Value::Null);

    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return if has_id {
            LineOutcome::Response(json_rpc_error(
                id,
                -32600,
                "Invalid Request: jsonrpc must be '2.0'",
            ))
        } else {
            LineOutcome::None
        };
    }

    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return if has_id {
            LineOutcome::Response(json_rpc_error(
                id,
                -32600,
                "Invalid Request: missing method",
            ))
        } else {
            LineOutcome::None
        };
    };

    // Notifications omit `id` and never produce a stdout frame.
    if !has_id {
        return LineOutcome::None;
    }

    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    let mut wait_ctx = wait_channels.map(|(rx, pending_lines)| WaitContext {
        rx,
        pending_lines,
        active_request_id: &id,
    });

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        dispatch_method(method, &params, config, wait_ctx.as_mut())
    }));
    match outcome {
        Ok(Ok(DispatchOutcome::Result(result))) => LineOutcome::Response(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        })),
        Ok(Ok(DispatchOutcome::Eof)) => LineOutcome::Eof,
        Ok(Err((code, message))) => LineOutcome::Response(json_rpc_error(id, code, &message)),
        Err(_) => {
            let _ = writeln!(
                io::stderr(),
                "[holm-mcp] panic intercepted in method '{method}'"
            );
            LineOutcome::Response(json_rpc_error(
                id,
                -32603,
                "INTERNAL_ERROR: unexpected failure while handling request",
            ))
        }
    }
}

enum DispatchOutcome {
    Result(Value),
    Eof,
}

fn dispatch_method(
    method: &str,
    params: &Value,
    config: &ToolConfig,
    wait_ctx: Option<&mut WaitContext<'_>>,
) -> Result<DispatchOutcome, (i64, String)> {
    match method {
        "initialize" => Ok(DispatchOutcome::Result(json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {
                "tools": {},
                "resources": {}
            },
            "serverInfo": {
                "name": MCP_SERVER_NAME,
                "version": env!("CARGO_PKG_VERSION"),
            }
        }))),
        "ping" => Ok(DispatchOutcome::Result(json!({}))),
        "tools/list" => Ok(DispatchOutcome::Result(json!({
            "tools": tool_definitions(config)
        }))),
        "tools/call" => handle_tool_call(params, config, wait_ctx),
        "resources/list" => match tool_list_resources(config) {
            Ok(resources) => Ok(DispatchOutcome::Result(json!({ "resources": resources }))),
            Err(err) => Err((-32603, format!("{}: {}", err.code, err.message))),
        },
        "resources/read" => handle_resource_read(params, config).map(DispatchOutcome::Result),
        _ => Err((-32601, format!("Method not found: '{method}'"))),
    }
}

fn handle_resource_read(params: &Value, config: &ToolConfig) -> Result<Value, (i64, String)> {
    let Some(obj) = params.as_object() else {
        return Err((-32602, "params must be an object".to_string()));
    };
    let Some(uri) = obj.get("uri").and_then(Value::as_str) else {
        return Err((-32602, "params.uri must be a string".to_string()));
    };
    match tool_read_resource(config, uri) {
        Ok(val) => Ok(val),
        Err(err) => {
            let rpc_code = if err.code == "INVALID_PARAMS" {
                -32602
            } else {
                -32603
            };
            Err((rpc_code, format!("{}: {}", err.code, err.message)))
        }
    }
}

fn handle_tool_call(
    params: &Value,
    config: &ToolConfig,
    wait_ctx: Option<&mut WaitContext<'_>>,
) -> Result<DispatchOutcome, (i64, String)> {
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

    if name == "request_human_decision" {
        let res = RequestHumanDecisionArgs::from_json(&arguments).and_then(|args| {
            tool_request_human_decision_with_wait(
                config,
                args,
                wait_ctx,
                PANEL_POLL_INTERVAL_MS,
                None,
            )
        });
        return match res {
            Ok(PanelWaitResult::Response(payload)) => {
                let text = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
                Ok(DispatchOutcome::Result(json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                })))
            }
            Ok(PanelWaitResult::Eof) => Ok(DispatchOutcome::Eof),
            Err(err) => Ok(DispatchOutcome::Result(format_tool_error(name, &err))),
        };
    }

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
        "render_a2ui_island" => RenderA2uiIslandArgs::from_json(&arguments)
            .and_then(|args| tool_render_a2ui_island(config, args)),
        other => Err(CliError::unknown_tool(other)),
    };

    match tool_result {
        Ok(payload) => {
            let text = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
            Ok(DispatchOutcome::Result(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": false
            })))
        }
        Err(err) => Ok(DispatchOutcome::Result(format_tool_error(name, &err))),
    }
}

fn format_tool_error(name: &str, err: &CliError) -> Value {
    let _ = writeln!(
        io::stderr(),
        "[holm-mcp] tool '{name}' failed: {}",
        err.code
    );
    let text = serde_json::to_string(&err.to_json())
        .unwrap_or_else(|_| format!(r#"{{"code":"{}","message":"{}"}}"#, err.code, err.code));
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": true
    })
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

/// Returns MCP tool definitions honoring the strict 15-tool whitelist (v1.1.0):
/// - Read-only + dry-run tools (6) are always registered.
/// - Write tools (5) are registered ONLY when `config.allow_write` is `true`.
/// - Shape/create tools (3, incl. `render_a2ui_island`) are registered ONLY when `config.allow_shape` is `true`.
/// - Native interactive panel tool (1, `request_human_decision`) is registered ONLY when `config.allows_ui()` is `true`.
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
            "description": "Return concise Holm IR v1.1 specification guide (41 primitives, 12 themes, PatchOp examples, limits, A2UI & MCP Apps guidance).",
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
            },
            "_meta": {
                "ui": {
                    "resourceUriTemplate": "ui://holm/islands/{island_id}"
                }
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
            },
            "_meta": {
                "ui": {
                    "resourceUriTemplate": "ui://holm/islands/{island_id}"
                }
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
            },
            "_meta": {
                "ui": {
                    "resourceUriTemplate": "ui://holm/islands/{island_id}"
                }
            }
        }));
        tools.push(json!({
            "name": "render_a2ui_island",
            "description": "Deterministically lower an A2UI (v0.8/v0.9/v1.0) declarative surface into a Gate 1-4 validated Holm IR v1.0 island. Defaults to read-only dry_run; mode='create' requires --allow-shape and locks new island to (1,0,0).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "a2ui": { "description": "A2UI v0.8/v0.9/v1.0 surface JSON object or message array" },
                    "mode": { "type": "string", "enum": ["dry_run", "create"], "default": "dry_run" },
                    "island_id": { "type": "string", "minLength": 1 },
                    "title": { "type": "string", "minLength": 1 },
                    "description": { "type": "string" },
                    "icon": { "type": "string" },
                    "accent": { "type": "string" },
                    "now_ms": { "type": "integer" }
                },
                "required": ["a2ui"],
                "additionalProperties": false
            },
            "_meta": {
                "ui": {
                    "resourceUriTemplate": "ui://holm/islands/{island_id}"
                }
            }
        }));
    }

    if config.allows_ui() {
        let choice_cards_schema = json!({
            "type": "object",
            "properties": {
                "selection_mode": { "type": "string", "enum": ["single", "multi"], "default": "single" },
                "allow_custom": { "type": "boolean", "default": true, "description": "Shows an inline Other / My own idea card emitting __custom__ in selections and a target_type=item annotation." },
                "custom_label": { "type": "string", "maxLength": 80 },
                "custom_placeholder": { "type": "string", "maxLength": 160 },
                "options": {
                    "type": "array",
                    "minItems": 2,
                    "maxItems": 6,
                    "description": "Option cards (supports id, title, badge, recommended, risk, reversible, summary, pros, cons, metrics, default_selected, and swatches: up to 6 #RGB/#RRGGBB hex strings).",
                    "items": {
                        "type": "object",
                        "properties": {
                            "swatches": {
                                "type": "array",
                                "maxItems": 6,
                                "items": { "type": "string" },
                                "description": "Up to 6 #RGB or #RRGGBB hex color strings rendered as a native palette strip."
                            }
                        }
                    }
                }
            }
        });
        tools.push(json!({
            "name": "request_human_decision",
            "description": "Open a native Holm macOS floating decision/parameter panel and wait for the human to approve, edit fields, or cancel. Prefer setting a preset (compare_options | visual_qa | blast_radius_gate | architecture_brief) for tailored action buttons and badge, and compose rich visual sections instead of walls of text: choice_cards (options with swatches hex palette strips, metrics, pros/cons, and built-in custom idea card), artifact_canvas (image QA with spatial pins), node_graph (DAG/state topology), interval_track (waterfall/gantt spans), or code_diff/log_stream/json_tree. Also accepts an A2UI surface.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["approval", "decision", "form", "a2ui_panel"], "default": "approval" },
                    "preset": { "type": "string", "enum": ["compare_options", "visual_qa", "blast_radius_gate", "architecture_brief"], "description": "Optional domain preset that applies an eyebrow badge and tailored default action buttons when actions is omitted (compare_options: confirm/revise, visual_qa: approve/request_changes, blast_radius_gate: approve/abort, architecture_brief: sign_off/revise). Do not add a redundant Cancel button because the panel footer always provides Cancel (Esc)." },
                    "title": { "type": "string", "minLength": 1, "maxLength": 120 },
                    "summary": { "type": "string", "maxLength": 2000 },
                    "island_id": { "type": "string", "minLength": 1 },
                    "sections": {
                        "type": "array",
                        "maxItems": 8,
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string", "minLength": 1, "maxLength": 48 },
                                "title": { "type": "string", "minLength": 1, "maxLength": 80 },
                                "kind": { "type": "string", "enum": ["kv", "code_diff", "log_stream", "json_tree", "artifact_canvas", "node_graph", "interval_track", "choice_cards"] },
                                "items": { "type": "array", "maxItems": 20, "items": { "type": "object" } },
                                "code_diff": { "type": "object" },
                                "log_stream": { "type": "object" },
                                "json_tree": { "type": "object" },
                                "artifact_canvas": { "type": "object" },
                                "node_graph": { "type": "object" },
                                "interval_track": { "type": "object" },
                                "choice_cards": choice_cards_schema
                            },
                            "required": ["title"]
                        }
                    },
                    "fields": { "type": "array", "maxItems": 16, "items": { "type": "object" } },
                    "actions": { "type": "array", "minItems": 1, "maxItems": 5, "items": { "type": "object" } },
                    "allow_comment": { "type": "boolean", "default": true },
                    "timeout_sec": { "type": "integer", "minimum": 5, "maximum": 600, "default": 180 },
                    "a2ui": { "description": "Optional A2UI v0.8/v0.9/v1.0 surface lowered into the canonical native panel" }
                },
                "additionalProperties": false
            },
            "_meta": {
                "ui": {
                    "nativeShell": "holm-macos"
                }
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
