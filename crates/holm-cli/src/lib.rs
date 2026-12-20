//! Zero-network local CLI and stdio JSON-RPC 2.0 MCP server for Holm.

pub mod cli;
pub mod error;
pub mod mcp;
pub mod redact;
pub mod tools;

pub use cli::{execute_cli, parse_args, Command, ParsedCli};
pub use error::CliError;
pub use mcp::{
    handle_json_rpc_line, run_mcp_loop, run_mcp_stdio, tool_definitions, ALLOWED_TOOLS,
    MCP_PROTOCOL_VERSION, MCP_SERVER_NAME,
};
pub use redact::{
    is_internal_sync_key, is_sensitive_key, looks_like_secret_value, redact_and_strip_row,
    sanitize_error_message, truncate_utf8_bytes, MAX_FIELD_BYTES, MAX_INLINE_BYTES,
    REDACTED_MARKER,
};
pub use tools::{
    default_db_path, ensure_initialized_db_for_write, resolve_db_path, safe_write_html_file,
    tool_add_record, tool_export_html, tool_list_islands, tool_query_records, AddRecordArgs,
    ExportHtmlArgs, QueryRecordsArgs, ToolConfig, DEFAULT_QUERY_LIMIT, MAX_QUERY_LIMIT,
};
