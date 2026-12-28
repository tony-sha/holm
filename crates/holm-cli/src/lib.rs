//! Zero-network local CLI and stdio JSON-RPC 2.0 MCP server for Holm.

pub mod audit;
pub mod cli;
pub mod demo;
pub mod error;
pub mod mcp;
pub mod permissions;
pub mod redact;
pub mod setup;
pub mod tools;

pub use audit::{
    action_kind, emit_audit_stderr, record_audit, should_persist_audit, status, AuditEvent,
};
pub use cli::{execute_cli, parse_args, Command, ParsedCli};
pub use demo::{build_demo_panel_json, run_demo, DemoArgs, DEFAULT_DEMO_TIMEOUT_SECS};
pub use error::CliError;
pub use mcp::{
    handle_json_rpc_line, rpc_id_matches, run_mcp_loop, run_mcp_loop_with_stdin_rx, run_mcp_stdio,
    tool_definitions, StdinEvent, WaitContext, ALLOWED_TOOLS, MCP_PROTOCOL_VERSION,
    MCP_SERVER_NAME,
};
pub use permissions::{
    check_read_permission, check_shape_permission, check_write_permission, is_island_readable,
    lock_new_island_permissions, NEW_ISLAND_LOCK_NOTE,
};
pub use redact::{
    is_internal_sync_key, is_sensitive_key, looks_like_secret_value, redact_and_strip_row,
    sanitize_error_message, truncate_utf8_bytes, MAX_FIELD_BYTES, MAX_INLINE_BYTES,
    REDACTED_MARKER,
};
pub use setup::{
    run_setup, validate_setup_target_path, SetupArgs, CLAUDE_MCP_ADD_CMD, SKILLS_ADD_CMD,
};
pub use tools::{
    default_db_path, ensure_initialized_db_for_write, resolve_db_path, safe_write_html_file,
    tool_add_record, tool_batch_add_records, tool_create_island, tool_delete_record,
    tool_export_html, tool_get_ir_guide, tool_get_island_spec, tool_list_islands,
    tool_list_resources, tool_patch_island, tool_query_records, tool_quick_capture,
    tool_read_resource, tool_render_a2ui_island, tool_request_human_decision,
    tool_request_human_decision_with_wait, tool_update_record, tool_validate_island, AddRecordArgs,
    BatchAddRecordsArgs, CreateIslandArgs, DeleteRecordArgs, ExportHtmlArgs, GetIslandSpecArgs,
    PanelWaitResult, PatchIslandArgs, QueryRecordsArgs, QuickCaptureArgs, RenderA2uiIslandArgs,
    RequestHumanDecisionArgs, ToolConfig, UpdateRecordArgs, ValidateIslandArgs,
    DEFAULT_CLIENT_NAME, DEFAULT_PANEL_TIMEOUT_SECS, DEFAULT_QUERY_LIMIT, MAX_A2UI_INITIAL_ROWS,
    MAX_BATCH_RECORDS, MAX_MCP_RESOURCE_BYTES, MAX_PANEL_TIMEOUT_SECS, MAX_QUERY_LIMIT,
    MIN_PANEL_TIMEOUT_SECS, PANEL_POLL_INTERVAL_MS,
};
