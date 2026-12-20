use std::io::{self, BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{json, Value};

use crate::error::CliError;
use crate::redact::sanitize_error_message;
use crate::tools::{
    tool_add_record, tool_export_html, tool_list_islands, tool_query_records, AddRecordArgs,
    ExportHtmlArgs, QueryRecordsArgs, ToolConfig,
};

pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
pub const MCP_SERVER_NAME: &str = "holm-mcp";

/// Strict 4-tool whitelist exposed by `holm mcp`.
pub const ALLOWED_TOOLS: &[&str] = &["list_islands", "query_records", "export_html", "add_record"];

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
pub fn run_mcp_loop<R: BufRead, W: Write>(
    mut reader: R,
    mut writer: W,
    config: &ToolConfig,
) -> io::Result<()> {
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
        if let Some(response) = handle_json_rpc_line(trimmed, config) {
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
            if let Some(arg_obj) = arguments.as_object() {
                if !arg_obj.is_empty() {
                    Err(CliError::invalid_params(
                        "list_islands accepts no parameters",
                    ))
                } else {
                    tool_list_islands(config)
                }
            } else if arguments.is_null() {
                tool_list_islands(config)
            } else {
                Err(CliError::invalid_params(
                    "list_islands arguments must be an object",
                ))
            }
        }
        "query_records" => QueryRecordsArgs::from_json(&arguments)
            .and_then(|args| tool_query_records(config, args)),
        "export_html" => {
            ExportHtmlArgs::from_json(&arguments).and_then(|args| tool_export_html(config, args))
        }
        "add_record" => {
            if !config.allow_write {
                Err(CliError::permission_denied(
                    "add_record is disabled in read-only mode; restart holm mcp with --allow-write",
                ))
            } else {
                AddRecordArgs::from_json(&arguments).and_then(|args| tool_add_record(config, args))
            }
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

/// Returns MCP tool definitions honoring the strict 4-tool whitelist.
/// `add_record` is registered ONLY when `config.allow_write` is `true`.
#[must_use]
pub fn tool_definitions(config: &ToolConfig) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "list_islands",
            "description": "List active Holm islands (read-only metadata only; excludes records and sync_meta).",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        }),
        json!({
            "name": "query_records",
            "description": "Query active records or a declared IR query for an island (read-only, max 200 rows, sync metadata stripped and secrets redacted).",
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
            "description": "Export a single-file offline HTML page for an island. Defaults to template_synthetic (0 real records). Inline output is capped at 256 KiB; pass output_path (.html) for larger files.",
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
    ];

    if config.allow_write {
        tools.push(json!({
            "name": "add_record",
            "description": "Validate and insert a new record into an initialized Holm database (requires --allow-write and existing sync_meta.local_device_id).",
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
