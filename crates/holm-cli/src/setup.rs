//! Safe, read-only-by-default setup helper for `holm setup claude-code`.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::error::CliError;

pub const CLAUDE_MCP_ADD_CMD: &str = "claude mcp add holm -- npx -y holm-mcp";
pub const SKILLS_ADD_CMD: &str = "npx skills add tony-sha/holm";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupArgs {
    pub client: String,
    pub apply: bool,
    pub with_hook: bool,
    pub config_path: Option<PathBuf>,
}

/// Refuses forbidden dotfiles (`.npmrc` and any path containing a `.pi` component).
pub fn validate_setup_target_path(path: &Path) -> Result<(), CliError> {
    if path.as_os_str().is_empty() {
        return Err(CliError::invalid_params("--config-path must not be empty"));
    }
    if path.file_name() == Some(OsStr::new(".npmrc")) {
        return Err(CliError::permission_denied(
            "Refusing to modify .npmrc; choose ~/.claude.json or another MCP client config.",
        ));
    }
    for component in path.components() {
        if let Component::Normal(seg) = component {
            if seg == OsStr::new(".pi") {
                return Err(CliError::permission_denied(
                    "Refusing to modify paths inside .pi/.",
                ));
            }
        }
    }
    Ok(())
}

fn default_claude_config_path() -> Result<PathBuf, CliError> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| CliError::invalid_params("HOME environment variable is not set"))?;
    Ok(home.join(".claude.json"))
}

fn holm_server_entry() -> Value {
    json!({
        "command": "npx",
        "args": ["-y", "holm-mcp"]
    })
}

fn hook_snippet() -> Value {
    json!({
        "hooks": {
            "Notification": [
                {
                    "matcher": "",
                    "hooks": [
                        {
                            "type": "command",
                            "command": "holm demo --dry-run"
                        }
                    ]
                }
            ]
        }
    })
}

fn write_json_atomic(target: &Path, contents: &str) -> Result<(), CliError> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|err| {
        CliError::internal(format!(
            "Failed to create parent directory '{}': {err}",
            parent.display()
        ))
    })?;

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let file_name = target
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("config.json");
    let tmp_path = parent.join(format!(".{file_name}.holm-tmp-{pid}-{nonce}"));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(CliError::internal(format!(
            "Failed to write temporary config '{}': {err}",
            tmp_path.display()
        )));
    }

    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(CliError::internal(format!(
            "Failed to replace config '{}': {err}",
            target.display()
        )));
    }
    Ok(())
}

/// Runs `holm setup claude-code` (strictly read-only unless `--apply` is explicitly passed).
pub fn run_setup(args: &SetupArgs) -> Result<Value, CliError> {
    if args.client != "claude-code" {
        return Err(CliError::invalid_params(format!(
            "Unknown setup client '{}' (expected: claude-code)",
            args.client
        )));
    }

    let target = match args.config_path.as_deref() {
        Some(explicit) => explicit.to_path_buf(),
        None => default_claude_config_path()?,
    };
    validate_setup_target_path(&target)?;

    let entry = holm_server_entry();
    let mut output = Map::new();
    output.insert("client".to_string(), json!("claude-code"));
    output.insert("dry_run".to_string(), json!(!args.apply));
    output.insert("applied".to_string(), json!(false));
    output.insert("config_path".to_string(), json!(target.to_string_lossy()));
    output.insert(
        "commands".to_string(),
        json!([CLAUDE_MCP_ADD_CMD, SKILLS_ADD_CMD]),
    );
    output.insert("mcp_server_entry".to_string(), json!({ "holm": entry }));
    if args.with_hook {
        output.insert("hook_snippet".to_string(), hook_snippet());
    }

    if !args.apply {
        return Ok(Value::Object(output));
    }

    let mut root: Map<String, Value> = if target.exists() {
        let raw = fs::read_to_string(&target).map_err(|err| {
            CliError::internal(format!("Failed to read '{}': {err}", target.display()))
        })?;
        let parsed: Value = serde_json::from_str(&raw).map_err(|err| {
            CliError::invalid_params(format!(
                "Refusing to modify '{}': invalid JSON ({err})",
                target.display()
            ))
        })?;
        match parsed {
            Value::Object(map) => map,
            _ => {
                return Err(CliError::invalid_params(format!(
                    "Refusing to modify '{}': JSON root must be an object",
                    target.display()
                )));
            }
        }
    } else {
        Map::new()
    };

    let servers_val = root
        .entry("mcpServers".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(servers_obj) = servers_val.as_object_mut() else {
        return Err(CliError::invalid_params(format!(
            "Refusing to modify '{}': existing 'mcpServers' must be a JSON object",
            target.display()
        )));
    };
    servers_obj.insert("holm".to_string(), entry);

    let mut encoded =
        serde_json::to_string_pretty(&Value::Object(root)).map_err(CliError::internal)?;
    encoded.push('\n');
    write_json_atomic(&target, &encoded)?;

    output.insert("applied".to_string(), json!(true));
    Ok(Value::Object(output))
}
