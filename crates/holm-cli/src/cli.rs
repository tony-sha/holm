use std::io::{self, Write};
use std::path::PathBuf;

use serde_json::json;

use crate::demo::{run_demo, DemoArgs, DEFAULT_DEMO_TIMEOUT_SECS};
use crate::error::CliError;
use crate::mcp::run_mcp_stdio;
use crate::setup::{run_setup, SetupArgs};
use crate::tools::{
    resolve_db_path, tool_add_record, tool_export_html, tool_get_ir_guide, tool_list_islands,
    tool_query_records, AddRecordArgs, ExportHtmlArgs, QueryRecordsArgs, ToolConfig,
    DEFAULT_CLIENT_NAME,
};

#[derive(Debug, Clone)]
pub enum Command {
    Help,
    Version,
    ListIslands,
    QueryRecords(QueryRecordsArgs),
    AddRecord(AddRecordArgs),
    ExportHtml(ExportHtmlArgs),
    IrGuide,
    Demo(DemoArgs),
    Setup(SetupArgs),
    Mcp,
}

#[derive(Debug, Clone)]
pub struct ParsedCli {
    pub config: ToolConfig,
    pub command: Command,
}

const HELP_TEXT: &str = "\
holm - zero-network local CLI and stdio MCP server for Holm

USAGE:
  holm <COMMAND> [OPTIONS]

COMMANDS:
  list-islands (alias: islands)     List readable active islands (read-only metadata)
  query-records (alias: query)      Query active records or an IR query (read-only)
  add-record (alias: add)           Add a validated record (requires --allow-write)
  export-html                       Export single-file offline HTML (default: template)
  ir-guide                          Print concise Holm IR v1.2 schema & 44-primitive guide
  demo                              Send a zero-network sample decision panel (or --dry-run)
  setup claude-code                 Print or safely apply (--apply) Claude Code MCP config
  mcp                               Run stdio JSON-RPC 2.0 MCP server (default: read-only, 0 DB writes)

GLOBAL OPTIONS:
  --db <path>                       SQLite database path (env: HOLM_DB_PATH)
  --allow-ui                        Enable native interactive decision panels (request_human_decision)
  --allow-write                     Enable record write tools (requires per-island can_write_data=1)
  --allow-shape                     Enable create_island / patch_island / render_a2ui_island
  --allow-archive-export            Allow full_archive HTML export and ui:// resource real records
  --audit-db                        Explicitly persist read-only audit events to mcp_audit_log
  --client-name <name>              Optional audit client label (default: holm-mcp)
  -h, --help                        Show help
  -V, --version                     Show version

EXAMPLES:
  holm list-islands --db ~/path/to/holm.sqlite
  holm query-records --island-id caffeine_tracker --entity entry --limit 20
  holm add-record --allow-write --island-id caffeine_tracker --entity entry --fields '{\"drink\":\"Espresso\",\"mg\":80}'
  holm export-html --island-id caffeine_tracker --mode template --locale en --output-path ./out.html
  holm demo --dry-run
  holm setup claude-code --with-hook
  holm mcp --db ~/path/to/holm.sqlite
  holm mcp --db ~/path/to/holm.sqlite --allow-ui --allow-write --allow-shape
";

/// Parses CLI arguments deterministically without external argument-parser crates.
pub fn parse_args<I>(args: I) -> Result<ParsedCli, CliError>
where
    I: IntoIterator<Item = String>,
{
    let raw: Vec<String> = args.into_iter().collect();
    if raw.is_empty() {
        return Ok(ParsedCli {
            config: ToolConfig::read_only(PathBuf::new()),
            command: Command::Help,
        });
    }

    let mut db_arg: Option<PathBuf> = None;
    let mut allow_ui = false;
    let mut allow_write = false;
    let mut allow_shape = false;
    let mut allow_archive_export = false;
    let mut audit_db = false;
    let mut client_name: Option<String> = None;
    let mut subcommand: Option<String> = None;
    let mut subcommand_arg: Option<String> = None;

    let mut island_id: Option<String> = None;
    let mut query_id: Option<String> = None;
    let mut entity: Option<String> = None;
    let mut limit: Option<u64> = None;
    let mut offset: Option<u64> = None;
    let mut filter_text: Option<String> = None;
    let mut fields_json: Option<String> = None;
    let mut mode: Option<String> = None;
    let mut locale: Option<String> = None;
    let mut output_path: Option<String> = None;
    let mut now_ms: Option<i64> = None;
    let mut tz_offset_secs: Option<i32> = None;
    let mut timeout_sec: Option<u64> = None;
    let mut dry_run = false;
    let mut apply = false;
    let mut with_hook = false;
    let mut config_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < raw.len() {
        let token = &raw[i];
        match token.as_str() {
            "-h" | "--help" => {
                return Ok(ParsedCli {
                    config: ToolConfig::read_only(PathBuf::new()),
                    command: Command::Help,
                });
            }
            "-V" | "--version" => {
                return Ok(ParsedCli {
                    config: ToolConfig::read_only(PathBuf::new()),
                    command: Command::Version,
                });
            }
            "--allow-ui" => allow_ui = true,
            "--allow-write" => allow_write = true,
            "--allow-shape" => allow_shape = true,
            "--allow-archive-export" => allow_archive_export = true,
            "--audit-db" => audit_db = true,
            "--dry-run" => dry_run = true,
            "--apply" => apply = true,
            "--with-hook" => with_hook = true,
            "--timeout-sec" => {
                let v = next_value(&raw, &mut i, "--timeout-sec")?;
                timeout_sec = Some(v.parse::<u64>().map_err(|_| {
                    CliError::invalid_params("--timeout-sec must be a positive integer")
                })?);
            }
            "--config-path" => {
                config_path = Some(PathBuf::from(next_value(&raw, &mut i, "--config-path")?));
            }
            "--client-name" => {
                client_name = Some(next_value(&raw, &mut i, "--client-name")?);
            }
            "--db" => {
                db_arg = Some(PathBuf::from(next_value(&raw, &mut i, "--db")?));
            }
            "--island-id" | "--island" => {
                island_id = Some(next_value(&raw, &mut i, token)?);
            }
            "--query-id" | "--query" => {
                query_id = Some(next_value(&raw, &mut i, token)?);
            }
            "--entity" => {
                entity = Some(next_value(&raw, &mut i, "--entity")?);
            }
            "--limit" => {
                let v = next_value(&raw, &mut i, "--limit")?;
                limit =
                    Some(v.parse::<u64>().map_err(|_| {
                        CliError::invalid_params("--limit must be a positive integer")
                    })?);
            }
            "--offset" => {
                let v = next_value(&raw, &mut i, "--offset")?;
                offset = Some(v.parse::<u64>().map_err(|_| {
                    CliError::invalid_params("--offset must be a non-negative integer")
                })?);
            }
            "--filter-text" | "--filter" => {
                filter_text = Some(next_value(&raw, &mut i, token)?);
            }
            "--fields" => {
                fields_json = Some(next_value(&raw, &mut i, "--fields")?);
            }
            "--mode" => {
                mode = Some(next_value(&raw, &mut i, "--mode")?);
            }
            "--locale" => {
                locale = Some(next_value(&raw, &mut i, "--locale")?);
            }
            "--output-path" | "--output" | "-o" => {
                output_path = Some(next_value(&raw, &mut i, token)?);
            }
            "--now-ms" => {
                let v = next_value(&raw, &mut i, "--now-ms")?;
                now_ms = Some(
                    v.parse::<i64>()
                        .map_err(|_| CliError::invalid_params("--now-ms must be an integer"))?,
                );
            }
            "--tz-offset-secs" => {
                let v = next_value(&raw, &mut i, "--tz-offset-secs")?;
                tz_offset_secs = Some(v.parse::<i32>().map_err(|_| {
                    CliError::invalid_params("--tz-offset-secs must be an integer")
                })?);
            }
            other if other.starts_with("--db=") => {
                db_arg = Some(PathBuf::from(&other["--db=".len()..]));
            }
            other if other.starts_with("--client-name=") => {
                client_name = Some(other["--client-name=".len()..].to_string());
            }
            other if other.starts_with("--island-id=") => {
                island_id = Some(other["--island-id=".len()..].to_string());
            }
            other if other.starts_with("--query-id=") => {
                query_id = Some(other["--query-id=".len()..].to_string());
            }
            other if other.starts_with("--entity=") => {
                entity = Some(other["--entity=".len()..].to_string());
            }
            other if other.starts_with("--fields=") => {
                fields_json = Some(other["--fields=".len()..].to_string());
            }
            other if other.starts_with("--mode=") => {
                mode = Some(other["--mode=".len()..].to_string());
            }
            other if other.starts_with("--locale=") => {
                locale = Some(other["--locale=".len()..].to_string());
            }
            other if other.starts_with("--output-path=") => {
                output_path = Some(other["--output-path=".len()..].to_string());
            }
            other if other.starts_with("--filter-text=") => {
                filter_text = Some(other["--filter-text=".len()..].to_string());
            }
            other if other.starts_with("--limit=") => {
                let v = &other["--limit=".len()..];
                limit =
                    Some(v.parse::<u64>().map_err(|_| {
                        CliError::invalid_params("--limit must be a positive integer")
                    })?);
            }
            other if other.starts_with("--offset=") => {
                let v = &other["--offset=".len()..];
                offset = Some(v.parse::<u64>().map_err(|_| {
                    CliError::invalid_params("--offset must be a non-negative integer")
                })?);
            }
            other if other.starts_with("--now-ms=") => {
                let v = &other["--now-ms=".len()..];
                now_ms = Some(
                    v.parse::<i64>()
                        .map_err(|_| CliError::invalid_params("--now-ms must be an integer"))?,
                );
            }
            other if other.starts_with("--tz-offset-secs=") => {
                let v = &other["--tz-offset-secs=".len()..];
                tz_offset_secs = Some(v.parse::<i32>().map_err(|_| {
                    CliError::invalid_params("--tz-offset-secs must be an integer")
                })?);
            }
            other if other.starts_with("--timeout-sec=") => {
                let v = &other["--timeout-sec=".len()..];
                timeout_sec = Some(v.parse::<u64>().map_err(|_| {
                    CliError::invalid_params("--timeout-sec must be a positive integer")
                })?);
            }
            other if other.starts_with("--config-path=") => {
                config_path = Some(PathBuf::from(&other["--config-path=".len()..]));
            }
            other if other.starts_with('-') => {
                return Err(CliError::invalid_params(format!("Unknown flag '{other}'")));
            }
            pos => {
                if subcommand.is_none() {
                    subcommand = Some(pos.to_string());
                } else if subcommand.as_deref() == Some("setup") && subcommand_arg.is_none() {
                    subcommand_arg = Some(pos.to_string());
                } else {
                    return Err(CliError::invalid_params(format!(
                        "Unexpected positional argument '{pos}'"
                    )));
                }
            }
        }
        i += 1;
    }

    let Some(cmd_name) = subcommand else {
        return Err(CliError::invalid_params(
            "Missing command (expected: list-islands, query-records, add-record, export-html, ir-guide, demo, setup, mcp)",
        ));
    };

    let db_path =
        if (cmd_name == "ir-guide" || cmd_name == "setup" || (cmd_name == "demo" && dry_run))
            && db_arg.is_none()
        {
            PathBuf::new()
        } else {
            resolve_db_path(db_arg.as_deref())?
        };
    let config = ToolConfig {
        db_path,
        allow_ui,
        allow_write,
        allow_shape,
        allow_archive_export,
        audit_db,
        // Keep one-shot CLI stderr clean (single JSON error line); MCP mode emits JSON audit lines to stderr.
        emit_stderr_audit: cmd_name == "mcp",
        client_name: client_name.unwrap_or_else(|| DEFAULT_CLIENT_NAME.to_string()),
    };

    let command = match cmd_name.as_str() {
        "list-islands" | "islands" => Command::ListIslands,
        "query-records" | "query" => {
            let mut obj = serde_json::Map::new();
            if let Some(v) = island_id {
                obj.insert("island_id".to_string(), json!(v));
            }
            if let Some(v) = query_id {
                obj.insert("query_id".to_string(), json!(v));
            }
            if let Some(v) = entity {
                obj.insert("entity".to_string(), json!(v));
            }
            if let Some(v) = limit {
                obj.insert("limit".to_string(), json!(v));
            }
            if let Some(v) = offset {
                obj.insert("offset".to_string(), json!(v));
            }
            if let Some(v) = filter_text {
                obj.insert("filter_text".to_string(), json!(v));
            }
            Command::QueryRecords(QueryRecordsArgs::from_json(&serde_json::Value::Object(
                obj,
            ))?)
        }
        "add-record" | "add" => {
            let fields_str = fields_json.ok_or_else(|| {
                CliError::invalid_params("--fields '<json object>' is required for add-record")
            })?;
            let fields_val: serde_json::Value = serde_json::from_str(&fields_str)
                .map_err(|err| CliError::invalid_params(format!("Invalid --fields JSON: {err}")))?;
            let mut obj = serde_json::Map::new();
            if let Some(v) = island_id {
                obj.insert("island_id".to_string(), json!(v));
            }
            if let Some(v) = entity {
                obj.insert("entity".to_string(), json!(v));
            }
            obj.insert("fields".to_string(), fields_val);
            if let Some(v) = now_ms {
                obj.insert("now_ms".to_string(), json!(v));
            }
            Command::AddRecord(AddRecordArgs::from_json(&serde_json::Value::Object(obj))?)
        }
        "export-html" => {
            let mut obj = serde_json::Map::new();
            if let Some(v) = island_id {
                obj.insert("island_id".to_string(), json!(v));
            }
            if let Some(v) = mode {
                obj.insert("mode".to_string(), json!(v));
            }
            if let Some(v) = locale {
                obj.insert("locale".to_string(), json!(v));
            }
            if let Some(v) = output_path {
                obj.insert("output_path".to_string(), json!(v));
            }
            if let Some(v) = now_ms {
                obj.insert("now_ms".to_string(), json!(v));
            }
            if let Some(v) = tz_offset_secs {
                obj.insert("tz_offset_secs".to_string(), json!(v));
            }
            Command::ExportHtml(ExportHtmlArgs::from_json(&serde_json::Value::Object(obj))?)
        }
        "ir-guide" => Command::IrGuide,
        "demo" => Command::Demo(DemoArgs {
            timeout_sec: timeout_sec.unwrap_or(DEFAULT_DEMO_TIMEOUT_SECS),
            dry_run,
        }),
        "setup" => {
            let client = subcommand_arg.ok_or_else(|| {
                CliError::invalid_params("Missing setup target (expected: claude-code)")
            })?;
            Command::Setup(SetupArgs {
                client,
                apply,
                with_hook,
                config_path,
            })
        }
        "mcp" => Command::Mcp,
        other => {
            return Err(CliError::invalid_params(format!(
                "Unknown command '{other}' (expected: list-islands, query-records, add-record, export-html, ir-guide, demo, setup, mcp)"
            )));
        }
    };

    Ok(ParsedCli { config, command })
}

fn next_value(raw: &[String], idx: &mut usize, flag: &str) -> Result<String, CliError> {
    *idx += 1;
    raw.get(*idx)
        .cloned()
        .ok_or_else(|| CliError::invalid_params(format!("Missing value for flag '{flag}'")))
}

/// Executes a parsed CLI command, writing JSON results to `stdout` (or running `mcp` stdio loop).
pub fn execute_cli(parsed: ParsedCli) -> Result<(), CliError> {
    let value = match parsed.command {
        Command::Help => {
            let mut out = io::stdout().lock();
            out.write_all(HELP_TEXT.as_bytes())
                .map_err(CliError::internal)?;
            return Ok(());
        }
        Command::Version => {
            let mut out = io::stdout().lock();
            let line = format!("holm {}\n", env!("CARGO_PKG_VERSION"));
            out.write_all(line.as_bytes()).map_err(CliError::internal)?;
            return Ok(());
        }
        Command::Mcp => {
            return run_mcp_stdio(&parsed.config).map_err(CliError::internal);
        }
        Command::ListIslands => tool_list_islands(&parsed.config)?,
        Command::QueryRecords(args) => tool_query_records(&parsed.config, args)?,
        Command::AddRecord(args) => tool_add_record(&parsed.config, args)?,
        Command::ExportHtml(args) => tool_export_html(&parsed.config, args)?,
        Command::IrGuide => tool_get_ir_guide(),
        Command::Demo(args) => run_demo(&parsed.config, &args)?,
        Command::Setup(args) => run_setup(&args)?,
    };

    let encoded = serde_json::to_string_pretty(&value).map_err(CliError::internal)?;
    let mut out = io::stdout().lock();
    out.write_all(encoded.as_bytes())
        .map_err(CliError::internal)?;
    out.write_all(b"\n").map_err(CliError::internal)?;
    out.flush().map_err(CliError::internal)?;
    Ok(())
}
