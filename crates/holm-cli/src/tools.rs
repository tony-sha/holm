use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use holm_agent_bridge::{
    auto_repair_candidate_ir, normalize_value, AppliedRepair, NormalizeContext,
};
use holm_html::{export_island_html, HtmlExportMode, HtmlExportOptions, HtmlLocale};
use holm_ir::{
    apply_patch_bundle, lower_a2ui_to_island_ir, lower_a2ui_to_panel_spec, A2uiIslandOptions,
    ArtifactCanvasItem, ArtifactCheckItem, CanonicalPanelSpec, HolmValue, IntervalTrackEntry,
    IslandIr, LogStreamStaticEntry, NodeGraphEdge, NodeGraphNode, PanelAction,
    PanelArtifactCanvasSpec, PanelChoiceCardOption, PanelChoiceCardsSpec, PanelCodeDiffSpec,
    PanelField, PanelFieldOption, PanelIntervalTrackSpec, PanelJsonTreeSpec, PanelLogStreamSpec,
    PanelNodeGraphSpec, PanelSection, PanelSectionItem, PatchBundle, PatchDiagnostic, PatchOp,
    ARTIFACT_CANVAS_MODES, ARTIFACT_CHECK_STATUSES, CANONICAL_PANEL_SCHEMA_VERSION,
    INTERVAL_TRACK_MODES, INTERVAL_TRACK_STATUSES, IR_VERSION_V1_2, NODE_GRAPH_DIRECTIONS,
    NODE_GRAPH_EDGE_STYLES, NODE_GRAPH_LAYOUTS, NODE_GRAPH_STATUSES,
};
use holm_runtime::quick_capture::{parse_quick_capture, validate_quick_capture_draft};
use holm_runtime::value::{
    coerce_and_validate_field, holm_to_storage_json, ir_entity_binding, json_to_holm,
};
use holm_runtime::{evaluate_queries, EvalClock};
use holm_storage::{
    HolmStorage, NewMcpPanelRequest, RecordFilter, StorageError, MAX_MCP_PANEL_PAYLOAD_BYTES,
    MCP_PANEL_QUEUE_FULL_PREFIX,
};
use holm_validator::{validate_candidate, DiagnosticError};
use serde_json::{json, Map, Value};

use crate::audit::{action_kind, record_audit, status, AuditEvent};
use crate::error::CliError;
use crate::mcp::{rpc_id_matches, StdinEvent, WaitContext};
use crate::permissions::{
    check_read_permission, check_shape_permission, check_write_permission, is_island_readable,
    lock_new_island_permissions, NEW_ISLAND_LOCK_NOTE,
};
use crate::redact::{redact_and_strip_row, MAX_INLINE_BYTES};

/// Default row limit for `query_records`.
pub const DEFAULT_QUERY_LIMIT: usize = 50;
/// Hard upper bound for `query_records` `limit`.
pub const MAX_QUERY_LIMIT: usize = 200;
/// Hard upper bound for `batch_add_records` per atomic transaction (Design v2 §3.1).
pub const MAX_BATCH_RECORDS: usize = 500;
/// Hard upper bound for `resources/read` MCP Apps HTML payload (1 MiB, Design v2.1 §3.4.1).
pub const MAX_MCP_RESOURCE_BYTES: usize = 1024 * 1024;
/// Hard upper bound for initial seed rows inserted by `render_a2ui_island(mode="create")`.
pub const MAX_A2UI_INITIAL_ROWS: usize = 100;
/// Default timeout in seconds for `request_human_decision`.
pub const DEFAULT_PANEL_TIMEOUT_SECS: u64 = 180;
/// Minimum clamped timeout in seconds for `request_human_decision`.
pub const MIN_PANEL_TIMEOUT_SECS: u64 = 5;
/// Maximum clamped timeout in seconds for `request_human_decision`.
pub const MAX_PANEL_TIMEOUT_SECS: u64 = 600;
/// Production read-only SQLite poll interval in milliseconds during `request_human_decision`.
pub const PANEL_POLL_INTERVAL_MS: u64 = 150;
/// Default client identifier when none is provided via CLI flag or MCP `initialize`.
pub const DEFAULT_CLIENT_NAME: &str = "holm-mcp";

/// Permission request fields ignored during `create_island` to block self-escalation (P0-4).
const IGNORED_PERMISSION_KEYS: &[&str] = &[
    "permissions",
    "can_read",
    "can_write_data",
    "can_shape_island",
    "write_data",
    "shape_island",
];

/// Runtime configuration controlling read/write, UI panel, shaping, audit, and privacy boundaries.
#[derive(Debug, Clone)]
pub struct ToolConfig {
    pub db_path: PathBuf,
    pub allow_ui: bool,
    pub allow_write: bool,
    pub allow_shape: bool,
    pub allow_archive_export: bool,
    pub audit_db: bool,
    pub emit_stderr_audit: bool,
    pub client_name: String,
}

impl ToolConfig {
    #[must_use]
    pub fn read_only(db_path: PathBuf) -> Self {
        Self {
            db_path,
            allow_ui: false,
            allow_write: false,
            allow_shape: false,
            allow_archive_export: false,
            audit_db: false,
            emit_stderr_audit: true,
            client_name: DEFAULT_CLIENT_NAME.to_string(),
        }
    }

    /// Returns `true` when bidirectional interactive native panels (`request_human_decision`) are enabled.
    #[must_use]
    pub fn allows_ui(&self) -> bool {
        self.allow_ui || self.allow_write || self.allow_shape
    }

    #[must_use]
    pub fn with_client_name(mut self, client_name: impl Into<String>) -> Self {
        let raw = client_name.into();
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            self.client_name = trimmed.to_string();
        }
        self
    }
}

/// Resolves the database path using Design v2 precedence:
/// 1. explicit `--db <path>`
/// 2. `HOLM_DB_PATH` environment variable
/// 3. platform default (`~/Library/Application Support/Holm/holm.sqlite` on macOS)
pub fn resolve_db_path(explicit: Option<&Path>) -> Result<PathBuf, CliError> {
    if let Some(path) = explicit {
        if path.as_os_str().is_empty() {
            return Err(CliError::invalid_params("--db path must not be empty"));
        }
        return Ok(path.to_path_buf());
    }
    if let Ok(env_path) = std::env::var("HOLM_DB_PATH") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    default_db_path()
}

/// Returns the default local Holm SQLite path without touching Keychain or creating files.
pub fn default_db_path() -> Result<PathBuf, CliError> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| CliError::invalid_params("HOME environment variable is not set"))?;

    #[cfg(target_os = "macos")]
    {
        Ok(home
            .join("Library")
            .join("Application Support")
            .join("Holm")
            .join("holm.sqlite"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let data_home = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local").join("share"));
        Ok(data_home.join("holm").join("holm.sqlite"))
    }
}

#[must_use]
pub fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn open_read_only_checked(db_path: &Path) -> Result<HolmStorage, CliError> {
    if !db_path.exists() {
        return Err(CliError::uninitialized_db(
            "Database file not found. Open Holm.app first to initialize the database, or pass --db <path>.",
        ));
    }
    HolmStorage::open_read_only(db_path).map_err(|err| {
        CliError::storage(format!("Failed to open database in read-only mode: {err}"))
    })
}

fn open_rw_checked(db_path: &Path) -> Result<HolmStorage, CliError> {
    ensure_initialized_db_for_write(db_path)?;
    HolmStorage::open(db_path)
        .map_err(|err| CliError::storage(format!("Failed to open database for writing: {err}")))
}

/// Guards against CLI `device_id` split-brain with `HolmApp` Keychain `device_id`:
/// refuses to write to a missing database or one lacking `sync_meta.local_device_id`.
pub fn ensure_initialized_db_for_write(db_path: &Path) -> Result<(), CliError> {
    if !db_path.exists() {
        return Err(CliError::uninitialized_db(
            "Database file does not exist. Open Holm.app first to initialize it before writing.",
        ));
    }
    let ro = HolmStorage::open_read_only(db_path).map_err(|err| {
        CliError::storage(format!("Failed to inspect database before write: {err}"))
    })?;
    match ro.get_sync_meta("local_device_id") {
        Ok(Some(device_id)) if !device_id.trim().is_empty() => Ok(()),
        Ok(_) => Err(CliError::uninitialized_db(
            "Database is missing sync_meta.local_device_id. Open Holm.app first to initialize it before writing.",
        )),
        Err(err) => {
            let msg = err.to_string().to_ascii_lowercase();
            if msg.contains("no such table") || msg.contains("no such column") {
                Err(CliError::uninitialized_db(
                    "Database schema is uninitialized (missing sync_meta.local_device_id). Open Holm.app first.",
                ))
            } else {
                Err(CliError::storage(format!(
                    "Failed to verify local_device_id: {err}"
                )))
            }
        }
    }
}

/// Helper to emit audit events concisely.
#[allow(clippy::too_many_arguments)]
fn log_audit(
    config: &ToolConfig,
    storage: Option<&HolmStorage>,
    tool_name: &str,
    island_id: Option<&str>,
    target_id: Option<&str>,
    kind: &str,
    before_rev_id: Option<&str>,
    after_rev_id: Option<&str>,
    st: &str,
    summary: &str,
    error_code: Option<&str>,
) {
    let event = AuditEvent {
        ts_ms: current_unix_ms(),
        client_name: &config.client_name,
        tool_name,
        island_id,
        target_id,
        action_kind: kind,
        before_rev_id,
        after_rev_id,
        status: st,
        summary,
        error_code,
    };
    record_audit(config, storage, &event);
}

fn storage_err_to_cli(err: StorageError) -> CliError {
    match err {
        StorageError::RecordNotFound {
            island_id,
            entity,
            record_id,
        } => CliError::not_found(
            "RECORD_NOT_FOUND",
            format!("Record '{record_id}' in entity '{entity}' of island '{island_id}' was not found or is already deleted"),
        ),
        StorageError::IslandNotFound(id) => {
            CliError::not_found("ISLAND_NOT_FOUND", format!("Island '{id}' was not found"))
        }
        StorageError::IslandAlreadyExists(id) => {
            CliError::new("ISLAND_ALREADY_EXISTS", format!("Island '{id}' already exists"))
        }
        StorageError::RevisionNotFound(id) => {
            CliError::not_found("REVISION_NOT_FOUND", format!("Revision '{id}' was not found"))
        }
        other => CliError::storage(other),
    }
}

// -----------------------------------------------------------------------------
// Tool 1: list_islands (read-only, hides can_read = 0 islands completely)
// -----------------------------------------------------------------------------

/// Implementation of `list_islands` (strictly read-only, zero records or `sync_meta`).
/// Islands with `can_read = 0` are completely omitted (name, description, and record count hidden).
pub fn tool_list_islands(config: &ToolConfig) -> Result<Value, CliError> {
    let storage = open_read_only_checked(&config.db_path)?;
    let rows = storage.list_islands().map_err(CliError::storage)?;
    let counts = storage
        .count_active_records_by_island()
        .map_err(CliError::storage)?;

    let mut islands = Vec::with_capacity(rows.len());
    for row in rows {
        if !is_island_readable(&storage, &row.island_id)? {
            continue;
        }
        let head = storage
            .get_head_revision(&row.island_id)
            .map_err(CliError::storage)?;
        let ir: IslandIr = serde_json::from_str(&head.ir_json).map_err(|err| {
            CliError::internal(format!(
                "Failed to parse head IR for island '{}': {err}",
                row.island_id
            ))
        })?;
        let record_count = counts.get(&row.island_id).copied().unwrap_or(0);
        islands.push(json!({
            "island_id": row.island_id,
            "name": row.name,
            "description": ir.meta.description,
            "schema_rev": head.schema_rev,
            "rev_id": head.rev_id,
            "record_count": record_count,
            "updated_at": row.updated_at,
        }));
    }

    log_audit(
        config,
        None,
        "list_islands",
        None,
        None,
        action_kind::READ,
        None,
        None,
        status::OK,
        &format!("listed {} readable islands", islands.len()),
        None,
    );

    Ok(pack_truncated_list("islands", islands, Map::new()))
}

// -----------------------------------------------------------------------------
// Tool 2: query_records (read-only, enforces can_read = 1, redacts secrets)
// -----------------------------------------------------------------------------

/// Arguments for `query_records`.
#[derive(Debug, Clone)]
pub struct QueryRecordsArgs {
    pub island_id: String,
    pub query_id: Option<String>,
    pub entity: Option<String>,
    pub limit: usize,
    pub offset: usize,
    pub filter_text: Option<String>,
}

impl QueryRecordsArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "query_records")?;
        reject_unknown_keys(
            obj,
            &[
                "island_id",
                "query_id",
                "entity",
                "limit",
                "offset",
                "filter_text",
            ],
        )?;

        let island_id = require_non_empty_string(obj, "island_id")?;
        let query_id = optional_non_empty_string(obj, "query_id")?;
        let entity = optional_non_empty_string(obj, "entity")?;
        if query_id.is_some() && entity.is_some() {
            return Err(CliError::invalid_params(
                "Specify either 'query_id' or 'entity', not both",
            ));
        }
        if query_id.is_none() && entity.is_none() {
            return Err(CliError::invalid_params(
                "Either 'query_id' or 'entity' is required",
            ));
        }

        let limit = match obj.get("limit") {
            None | Some(Value::Null) => DEFAULT_QUERY_LIMIT,
            Some(Value::Number(n)) => {
                let raw = n.as_u64().ok_or_else(|| {
                    CliError::invalid_params("'limit' must be a positive integer")
                })?;
                if raw == 0 {
                    return Err(CliError::invalid_params(
                        "'limit' must be between 1 and 200",
                    ));
                }
                usize::try_from(raw.min(MAX_QUERY_LIMIT as u64)).unwrap_or(MAX_QUERY_LIMIT)
            }
            Some(_) => {
                return Err(CliError::invalid_params("'limit' must be an integer"));
            }
        };

        let offset = match obj.get("offset") {
            None | Some(Value::Null) => 0,
            Some(Value::Number(n)) => {
                let raw = n.as_u64().ok_or_else(|| {
                    CliError::invalid_params("'offset' must be a non-negative integer")
                })?;
                usize::try_from(raw).unwrap_or(usize::MAX)
            }
            Some(_) => {
                return Err(CliError::invalid_params("'offset' must be an integer"));
            }
        };

        let filter_text = optional_non_empty_string(obj, "filter_text")?;

        Ok(Self {
            island_id,
            query_id,
            entity,
            limit,
            offset,
            filter_text,
        })
    }
}

/// Implementation of `query_records` (strictly read-only, strips internal sync metadata, redacts secrets).
pub fn tool_query_records(config: &ToolConfig, args: QueryRecordsArgs) -> Result<Value, CliError> {
    let storage = open_read_only_checked(&config.db_path)?;
    if let Err(err) = check_read_permission(&storage, &args.island_id) {
        log_audit(
            config,
            None,
            "query_records",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "read denied (can_read=0)",
            Some(err.code),
        );
        return Err(err);
    }

    if storage
        .get_island(&args.island_id)
        .map_err(CliError::storage)?
        .is_none()
    {
        return Err(CliError::not_found(
            "ISLAND_NOT_FOUND",
            format!("Island '{}' was not found", args.island_id),
        ));
    }

    let head = storage
        .get_head_revision(&args.island_id)
        .map_err(CliError::storage)?;
    let ir: IslandIr = serde_json::from_str(&head.ir_json).map_err(|err| {
        CliError::internal(format!(
            "Failed to parse head IR for island '{}': {err}",
            args.island_id
        ))
    })?;

    let (source_kind, source_name, raw_rows): (&str, String, Vec<Map<String, Value>>) =
        if let Some(ref query_id) = args.query_id {
            if !ir.queries.contains_key(query_id) {
                return Err(CliError::not_found(
                    "QUERY_NOT_FOUND",
                    format!(
                        "Query '{query_id}' does not exist in island '{}'",
                        args.island_id
                    ),
                ));
            }
            let clock = EvalClock::new(current_unix_ms(), 0);
            let evaluated = evaluate_queries(
                &ir,
                &storage,
                &args.island_id,
                &BTreeMap::new(),
                &BTreeMap::new(),
                clock,
            )
            .map_err(|err| CliError::internal(format!("Failed to evaluate query: {err}")))?;
            let mut rows = Vec::with_capacity(evaluated.rows(query_id).unwrap_or(&[]).len());
            for row_map in evaluated.rows(query_id).unwrap_or(&[]) {
                let mut out = Map::with_capacity(row_map.len());
                for (k, v) in row_map {
                    let json_val = holm_to_storage_json(v).map_err(|err| {
                        CliError::internal(format!("Failed to encode query value: {err}"))
                    })?;
                    out.insert(k.clone(), json_val);
                }
                rows.push(out);
            }
            ("query", query_id.clone(), rows)
        } else if let Some(ref entity) = args.entity {
            if !ir.schema.entities.contains_key(entity) {
                return Err(CliError::not_found(
                    "ENTITY_NOT_FOUND",
                    format!(
                        "Entity '{entity}' does not exist in island '{}'",
                        args.island_id
                    ),
                ));
            }
            let filter = RecordFilter {
                include_deleted: false,
                ..RecordFilter::default()
            };
            let records = storage
                .list_records(&args.island_id, entity, Some(&filter))
                .map_err(CliError::storage)?;
            let rows = records
                .into_iter()
                .map(|rec| {
                    let mut out = Map::with_capacity(rec.payload.len() + 3);
                    out.insert("_id".to_string(), Value::String(rec.record_id));
                    out.insert("_created_at".to_string(), json!(rec.created_at));
                    out.insert("_updated_at".to_string(), json!(rec.updated_at));
                    for (k, v) in rec.payload {
                        out.insert(k, v);
                    }
                    out
                })
                .collect();
            ("entity", entity.clone(), rows)
        } else {
            return Err(CliError::invalid_params(
                "Either 'query_id' or 'entity' is required",
            ));
        };

    let needle = args
        .filter_text
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut sanitized_rows: Vec<Value> = Vec::new();
    for row in raw_rows {
        let cleaned = redact_and_strip_row(row);
        if let Some(ref q) = needle {
            if !row_matches_filter(&cleaned, q) {
                continue;
            }
        }
        sanitized_rows.push(Value::Object(cleaned));
    }

    let total_matched = sanitized_rows.len();
    let page: Vec<Value> = sanitized_rows
        .into_iter()
        .skip(args.offset)
        .take(args.limit)
        .collect();

    log_audit(
        config,
        None,
        "query_records",
        Some(&args.island_id),
        None,
        action_kind::READ,
        None,
        None,
        status::OK,
        &format!(
            "queried {source_kind}={source_name} returned={}",
            page.len()
        ),
        None,
    );

    let mut meta = Map::new();
    meta.insert("island_id".to_string(), Value::String(args.island_id));
    meta.insert(
        "source_kind".to_string(),
        Value::String(source_kind.to_string()),
    );
    meta.insert("source".to_string(), Value::String(source_name));
    meta.insert("total_matched".to_string(), json!(total_matched));
    meta.insert("offset".to_string(), json!(args.offset));
    meta.insert("limit".to_string(), json!(args.limit));

    Ok(pack_truncated_list("rows", page, meta))
}

fn row_matches_filter(row: &Map<String, Value>, lower_needle: &str) -> bool {
    row.values().any(|val| match val {
        Value::String(s) => s.to_ascii_lowercase().contains(lower_needle),
        Value::Number(n) => n.to_string().contains(lower_needle),
        Value::Bool(b) => b.to_string().contains(lower_needle),
        _ => false,
    })
}

// -----------------------------------------------------------------------------
// Tool 3: export_html (read-only, enforces can_read = 1 & archive flag)
// -----------------------------------------------------------------------------

/// Arguments for `export_html`.
#[derive(Debug, Clone)]
pub struct ExportHtmlArgs {
    pub island_id: String,
    pub mode: HtmlExportMode,
    pub locale: HtmlLocale,
    pub output_path: Option<String>,
    pub now_ms: Option<i64>,
    pub tz_offset_secs: i32,
}

impl ExportHtmlArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "export_html")?;
        reject_unknown_keys(
            obj,
            &[
                "island_id",
                "mode",
                "locale",
                "output_path",
                "now_ms",
                "tz_offset_secs",
            ],
        )?;

        let island_id = require_non_empty_string(obj, "island_id")?;
        let mode = match optional_non_empty_string(obj, "mode")?.as_deref() {
            None | Some("template_synthetic") | Some("template") => {
                HtmlExportMode::TemplateSynthetic
            }
            Some("full_archive") => HtmlExportMode::FullArchive,
            Some(other) => {
                return Err(CliError::invalid_params(format!(
                    "Invalid export mode '{other}'; expected 'template_synthetic' (or 'template') or 'full_archive'"
                )));
            }
        };

        let locale = match optional_non_empty_string(obj, "locale")?.as_deref() {
            None | Some("zh-Hans") | Some("zh") => HtmlLocale::ZhHans,
            Some("en") => HtmlLocale::En,
            Some(other) => {
                return Err(CliError::invalid_params(format!(
                    "Invalid locale '{other}'; expected 'en' or 'zh-Hans'"
                )));
            }
        };

        let output_path = optional_non_empty_string(obj, "output_path")?;
        let now_ms = optional_i64(obj, "now_ms")?;
        let tz_offset_secs = match obj.get("tz_offset_secs") {
            None | Some(Value::Null) => 0,
            Some(Value::Number(n)) => {
                n.as_i64()
                    .and_then(|v| i32::try_from(v).ok())
                    .ok_or_else(|| {
                        CliError::invalid_params("'tz_offset_secs' must be a 32-bit integer")
                    })?
            }
            Some(_) => {
                return Err(CliError::invalid_params(
                    "'tz_offset_secs' must be an integer",
                ));
            }
        };

        Ok(Self {
            island_id,
            mode,
            locale,
            output_path,
            now_ms,
            tz_offset_secs,
        })
    }
}

/// Implementation of `export_html`: strictly read-only, enforces `can_read = 1`, defaults to
/// `TemplateSynthetic`, returns `PAYLOAD_TOO_LARGE` when inline HTML exceeds 256 KiB, and
/// enforces canonicalized no-symlink `.html` writes for `output_path`.
pub fn tool_export_html(config: &ToolConfig, args: ExportHtmlArgs) -> Result<Value, CliError> {
    if args.mode == HtmlExportMode::FullArchive && !config.allow_archive_export {
        let err = CliError::permission_denied(
            "full_archive export is disabled; restart with --allow-archive-export to export real records",
        );
        log_audit(
            config,
            None,
            "export_html",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "full_archive export denied",
            Some(err.code),
        );
        return Err(err);
    }

    let storage = open_read_only_checked(&config.db_path)?;
    if let Err(err) = check_read_permission(&storage, &args.island_id) {
        log_audit(
            config,
            None,
            "export_html",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "read denied (can_read=0)",
            Some(err.code),
        );
        return Err(err);
    }

    if storage
        .get_island(&args.island_id)
        .map_err(CliError::storage)?
        .is_none()
    {
        return Err(CliError::not_found(
            "ISLAND_NOT_FOUND",
            format!("Island '{}' was not found", args.island_id),
        ));
    }

    let options = HtmlExportOptions {
        mode: args.mode,
        locale: args.locale,
        now_ms: args.now_ms.unwrap_or_else(current_unix_ms),
        tz_offset_secs: args.tz_offset_secs,
    };

    let exported = export_island_html(&storage, &args.island_id, options)
        .map_err(|err| CliError::internal(format!("Failed to export HTML: {err}")))?;

    let mode_str = match exported.mode {
        HtmlExportMode::TemplateSynthetic => "template_synthetic",
        HtmlExportMode::FullArchive => "full_archive",
    };

    if let Some(ref raw_output_path) = args.output_path {
        let canonical_target = safe_write_html_file(raw_output_path, &exported.html_content)?;
        log_audit(
            config,
            None,
            "export_html",
            Some(&args.island_id),
            None,
            action_kind::READ,
            None,
            None,
            status::OK,
            &format!("exported mode={mode_str} bytes={}", exported.byte_len),
            None,
        );
        return Ok(json!({
            "island_id": args.island_id,
            "mode": mode_str,
            "locale": args.locale.bcp47(),
            "suggested_file_name": exported.suggested_file_name,
            "output_path": canonical_target.to_string_lossy(),
            "byte_len": exported.byte_len,
            "included_record_count": exported.included_record_count,
        }));
    }

    let byte_len = exported.html_content.len();
    if byte_len > MAX_INLINE_BYTES {
        return Err(CliError::payload_too_large(byte_len, MAX_INLINE_BYTES));
    }

    log_audit(
        config,
        None,
        "export_html",
        Some(&args.island_id),
        None,
        action_kind::READ,
        None,
        None,
        status::OK,
        &format!("exported inline mode={mode_str} bytes={byte_len}"),
        None,
    );

    Ok(json!({
        "island_id": args.island_id,
        "mode": mode_str,
        "locale": args.locale.bcp47(),
        "suggested_file_name": exported.suggested_file_name,
        "byte_len": exported.byte_len,
        "included_record_count": exported.included_record_count,
        "html_content": exported.html_content,
    }))
}

// -----------------------------------------------------------------------------
// Tool 4: add_record (requires --allow-write + can_write_data = 1)
// -----------------------------------------------------------------------------

/// Arguments for `add_record`.
#[derive(Debug, Clone)]
pub struct AddRecordArgs {
    pub island_id: String,
    pub entity: String,
    pub fields: Map<String, Value>,
    pub now_ms: Option<i64>,
}

impl AddRecordArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "add_record")?;
        reject_unknown_keys(obj, &["island_id", "entity", "fields", "now_ms"])?;

        let island_id = require_non_empty_string(obj, "island_id")?;
        let entity = require_non_empty_string(obj, "entity")?;
        let fields = match obj.get("fields") {
            Some(Value::Object(map)) => map.clone(),
            _ => {
                return Err(CliError::invalid_params(
                    "'fields' must be a JSON object mapping field names to values",
                ));
            }
        };
        let now_ms = optional_i64(obj, "now_ms")?;

        Ok(Self {
            island_id,
            entity,
            fields,
            now_ms,
        })
    }
}

/// Implementation of `add_record`: requires `--allow-write`, checks `local_device_id`,
/// checks `can_write_data = 1`, validates fields through `holm-runtime`, projects index slots
/// via `ir_entity_binding`, and atomically writes `records` + `oplog` + audit log.
pub fn tool_add_record(config: &ToolConfig, args: AddRecordArgs) -> Result<Value, CliError> {
    if !config.allow_write {
        let err = CliError::permission_denied(
            "add_record is disabled in read-only mode; restart with --allow-write to permit record creation",
        );
        log_audit(
            config,
            None,
            "add_record",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write disabled (--allow-write missing)",
            Some(err.code),
        );
        return Err(err);
    }

    let storage = open_rw_checked(&config.db_path)?;
    if let Err(err) = check_write_permission(config, &storage, &args.island_id) {
        log_audit(
            config,
            Some(&storage),
            "add_record",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write denied (can_write_data=0)",
            Some(err.code),
        );
        return Err(err);
    }

    let (head, ir) = load_island_head_ir(&storage, &args.island_id)?;
    let entity_spec = ir.schema.entities.get(&args.entity).ok_or_else(|| {
        CliError::not_found(
            "ENTITY_NOT_FOUND",
            format!(
                "Entity '{}' does not exist in island '{}'",
                args.entity, args.island_id
            ),
        )
    })?;

    let validated_payload = validate_full_record_payload(&args.entity, entity_spec, &args.fields)
        .map_err(|(_field, err)| {
        log_audit(
            config,
            Some(&storage),
            "add_record",
            Some(&args.island_id),
            None,
            action_kind::ERROR,
            None,
            None,
            status::ERROR,
            &format!("validation failed entity={}", args.entity),
            Some(err.code),
        );
        err
    })?;

    let binding = ir_entity_binding(&ir, &args.entity);
    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);
    let mut validated_payload = validated_payload;
    holm_runtime::fill_system_fields_json_for_insert(
        &storage,
        &args.island_id,
        &args.entity,
        entity_spec,
        &mut validated_payload,
        now_ms,
        &mut BTreeMap::new(),
    )
    .map_err(|err| CliError::validation_failed(err.to_string()))?;

    let stored = storage
        .insert_record(
            &args.island_id,
            &args.entity,
            head.schema_rev,
            validated_payload,
            &binding,
            now_ms,
        )
        .map_err(storage_err_to_cli)?;

    log_audit(
        config,
        Some(&storage),
        "add_record",
        Some(&args.island_id),
        Some(&stored.record_id),
        action_kind::WRITE_DATA,
        None,
        None,
        status::OK,
        &format!("added record entity={}", args.entity),
        None,
    );

    Ok(json!({
        "record_id": stored.record_id,
        "island_id": stored.island_id,
        "entity": stored.entity,
        "schema_rev": stored.schema_rev,
        "created_at": stored.created_at,
        "indexed_slots": {
            "text_1": stored.idx_text_1.is_some(),
            "num_1": stored.idx_num_1.is_some(),
            "ts_1": stored.idx_ts_1.is_some(),
        }
    }))
}

// -----------------------------------------------------------------------------
// Tool 5: get_ir_guide (no permission required, zero privacy static guide)
// -----------------------------------------------------------------------------

/// Returns a concise static Holm IR v1.2 specification guide (44 primitives, 12 themes, PatchOp, A2UI & MCP Apps).
pub fn tool_get_ir_guide() -> Value {
    json!({
        "ir_version": IR_VERSION_V1_2,
        "supported_ir_versions": ["0.5", "1.0", "1.1", "1.2"],
        "limits": {
            "max_batch_records": MAX_BATCH_RECORDS,
            "max_query_limit": MAX_QUERY_LIMIT,
            "max_inline_bytes": MAX_INLINE_BYTES,
            "max_mcp_resource_bytes": MAX_MCP_RESOURCE_BYTES,
            "max_a2ui_initial_rows": MAX_A2UI_INITIAL_ROWS,
        },
        "permission_model": {
            "default_new_island": {
                "can_read": true,
                "can_write_data": false,
                "can_shape_island": false
            },
            "note": "External MCP clients can never self-grant write or shape permissions; enable them in Holm Settings -> External Assistants."
        },
        "themes": [
            "native",
            "editorial_paper",
            "swiss_brutal",
            "cyber_telemetry",
            "bento_glass",
            "eink_mono",
            "washi_journal",
            "retro_arcade",
            "film_studio",
            "botanical_zen",
            "blueprint_arch",
            "warm_clay"
        ],
        "primitives_count": 44,
        "primitives": [
            "page", "section", "v_stack", "h_stack", "metric_grid", "metric_card",
            "chart", "list", "record_row", "empty_state", "text", "action_chips",
            "chip_item", "button", "icon_button", "search_bar", "progress_bar",
            "segmented_control", "form", "field_input",
            "heatmap_grid", "live_timer", "timeline", "cover_shelf", "kanban_board",
            "quadrant_board", "stamp_grid", "random_picker", "media_gallery",
            "image_pinboard", "filmstrip", "compare_slider", "tactile_dial",
            "layout_frame", "visual_plot", "pebble_jar", "living_scene", "creative_canvas",
            "code_diff", "log_stream", "json_tree",
            "artifact_canvas", "node_graph", "interval_track"
        ],
        "v120_command_primitives": {
            "artifact_canvas": "2D visual artifact verification canvas (single/compare/gallery) with outcome checks and click-to-pin spatial annotations",
            "node_graph": "Universal declarative node-edge topology (dag/state/layers, lr/tb) with deterministic Kahn layering and node selection/notes",
            "interval_track": "Hierarchical time/cost/swimlane interval track (waterfall/swimlane/gantt) with collapsible parents and span inspector"
        },
        "v120_panel_extensions": {
            "section_kinds": ["kv", "code_diff", "log_stream", "json_tree", "artifact_canvas", "node_graph", "interval_track", "choice_cards"],
            "response_envelope": "selections (Record<section_id, string[]>) and annotations ([{section_id, target_type: point|node|span|line|item, target_id, x?, y?, note}])"
        },
        "v110_dev_primitives": {
            "code_diff": "Syntax-highlighted unified/split code diff viewer with line numbers, +/- counts, and copy action",
            "log_stream": "Collapsible level-filterable developer log stream (DEBUG/INFO/WARN/ERROR/OK) with ::group:: folding",
            "json_tree": "Interactive searchable JSON tree inspector with configurable initial_expand_depth and copy path/value"
        },
        "v100_primitives": {
            "layout_frame": "BentoGrid / Tabs / Carousel / ViewLens multi-projection layout container",
            "visual_plot": "Grammar-of-graphics plot with bar/line/area/point/arc/lollipop/band marks, reference lines, and annotations",
            "pebble_jar": "Tactile jar visualization holding up to 60 record pebbles with shake and tap callbacks",
            "living_scene": "Data-bound live_vector or living_diorama scene driven by declarative rules",
            "creative_canvas": "Moodboard or native_sketch canvas bound to local attachments"
        },
        "v110_mcp_extensions": {
            "allow_ui_flag": "Pass --allow-ui (or --allow-write / --allow-shape) to enable request_human_decision native macOS panels",
            "request_human_decision": "Blocks until human approves/edits/cancels in Holm macOS floating panel; supports canonical schema or A2UI v0.8/v0.9/v1.0",
            "render_a2ui_island": "Lowers declarative A2UI JSON into Gate 1-4 validated Holm IR v1.0 (dry_run default; mode='create' requires --allow-shape)",
            "mcp_apps_resources": "Read-only ui://holm/islands/<island_id> HTML resources (text/html;profile=mcp-app, TemplateSynthetic by default, 1 MiB cap)"
        },
        "field_types": ["text", "number", "timestamp", "enum", "bool"],
        "index_slots": ["text_1", "num_1", "ts_1"],
        "patch_ops": [
            "ui.insert_node", "ui.update_node", "ui.move_node", "ui.replace_node", "ui.remove_node",
            "schema.add_entity", "schema.add_field", "schema.deprecate_field",
            "state.upsert", "state.remove",
            "query.upsert", "query.remove",
            "action.upsert", "action.remove",
            "meta.update"
        ],
        "patch_example": {
            "op": "ui.update_node",
            "view_id": "home",
            "node_id": "main_chart",
            "props_patch": { "chart_type": "pie" }
        },
        "theme_pack_schema": "holm.theme-pack/v1 (light + dark x 6 #RRGGBB colors, WCAG AA >= 4.5:1)"
    })
}

// -----------------------------------------------------------------------------
// Tool 6: get_island_spec (requires can_read = 1, zero records)
// -----------------------------------------------------------------------------

/// Arguments for `get_island_spec`.
#[derive(Debug, Clone)]
pub struct GetIslandSpecArgs {
    pub island_id: String,
}

impl GetIslandSpecArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "get_island_spec")?;
        reject_unknown_keys(obj, &["island_id"])?;
        Ok(Self {
            island_id: require_non_empty_string(obj, "island_id")?,
        })
    }
}

/// Returns HEAD `IslandIr` JSON, `schema_rev`, and `rev_id` with zero records and zero `sync_meta`.
pub fn tool_get_island_spec(
    config: &ToolConfig,
    args: GetIslandSpecArgs,
) -> Result<Value, CliError> {
    let storage = open_read_only_checked(&config.db_path)?;
    if let Err(err) = check_read_permission(&storage, &args.island_id) {
        log_audit(
            config,
            None,
            "get_island_spec",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "read denied (can_read=0)",
            Some(err.code),
        );
        return Err(err);
    }

    let (head, ir_value): (_, Value) = {
        let row = storage
            .get_island(&args.island_id)
            .map_err(CliError::storage)?
            .ok_or_else(|| {
                CliError::not_found(
                    "ISLAND_NOT_FOUND",
                    format!("Island '{}' was not found", args.island_id),
                )
            })?;
        let head = storage
            .get_head_revision(&row.island_id)
            .map_err(CliError::storage)?;
        let ir_value: Value = serde_json::from_str(&head.ir_json).map_err(|err| {
            CliError::internal(format!(
                "Failed to parse head IR for island '{}': {err}",
                args.island_id
            ))
        })?;
        (head, ir_value)
    };

    log_audit(
        config,
        None,
        "get_island_spec",
        Some(&args.island_id),
        None,
        action_kind::READ,
        None,
        Some(&head.rev_id),
        status::OK,
        "read island spec",
        None,
    );

    Ok(json!({
        "island_id": head.island_id,
        "rev_id": head.rev_id,
        "schema_rev": head.schema_rev,
        "summary": head.summary,
        "ir": ir_value,
    }))
}

// -----------------------------------------------------------------------------
// Tool 7: validate_island (shadow dry-run, 0 DB writes)
// -----------------------------------------------------------------------------

/// Arguments for `validate_island`.
#[derive(Debug, Clone)]
pub struct ValidateIslandArgs {
    pub ir: Option<Value>,
    pub island_id: Option<String>,
    pub ops: Option<Vec<Value>>,
    pub summary: String,
    pub now_ms: Option<i64>,
}

impl ValidateIslandArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "validate_island")?;
        reject_unknown_keys(obj, &["ir", "island_id", "ops", "summary", "now_ms"])?;

        let ir = match obj.get("ir") {
            None | Some(Value::Null) => None,
            Some(v @ Value::Object(_)) => Some(v.clone()),
            Some(_) => {
                return Err(CliError::invalid_params("'ir' must be a JSON object"));
            }
        };
        let island_id = optional_non_empty_string(obj, "island_id")?;
        let ops = match obj.get("ops") {
            None | Some(Value::Null) => None,
            Some(Value::Array(arr)) => Some(arr.clone()),
            Some(_) => {
                return Err(CliError::invalid_params(
                    "'ops' must be a JSON array of PatchOp objects",
                ));
            }
        };

        if ir.is_some() && ops.is_some() {
            return Err(CliError::invalid_params(
                "Specify either 'ir' or ('island_id' + 'ops'), not both",
            ));
        }
        if ir.is_none() && ops.is_none() {
            return Err(CliError::invalid_params(
                "Provide either 'ir' (full IslandIr) or 'island_id' + 'ops' (PatchOp[])",
            ));
        }
        if ops.is_some() && island_id.is_none() {
            return Err(CliError::invalid_params(
                "'island_id' is required when validating 'ops'",
            ));
        }

        let summary = optional_non_empty_string(obj, "summary")?
            .unwrap_or_else(|| "dry-run validation".to_string());
        let now_ms = optional_i64(obj, "now_ms")?;

        Ok(Self {
            ir,
            island_id,
            ops,
            summary,
            now_ms,
        })
    }
}

/// Shadow dry-run validation through `holm-agent-bridge` normalize + `holm-ir` patch + Gates 1–4.
/// Strictly zero writes to SQLite.
pub fn tool_validate_island(
    config: &ToolConfig,
    args: ValidateIslandArgs,
) -> Result<Value, CliError> {
    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);

    if let Some(raw_ir) = args.ir {
        let (mut ir, repairs) = normalize_and_parse_create_ir(raw_ir)?;
        let auto_repairs = auto_repair_candidate_ir(None, &mut ir);
        let all_repairs = format_repairs(&repairs, &auto_repairs);

        // Optional read-only storage handle for Gate 3 shadow backup dry-run when DB exists.
        let ro_storage = if config.db_path.exists() {
            HolmStorage::open_read_only(&config.db_path).ok()
        } else {
            None
        };
        let report = validate_candidate(None, &ir, ro_storage.as_ref(), now_ms, 0);
        let valid = report.is_valid();
        let errors = format_validation_errors(&report.errors);

        log_audit(
            config,
            None,
            "validate_island",
            Some(&ir.meta.island_id),
            None,
            action_kind::READ,
            None,
            None,
            if valid { status::OK } else { status::ERROR },
            &format!("dry_run create valid={valid} errors={}", errors.len()),
            if valid {
                None
            } else {
                Some("VALIDATION_FAILED")
            },
        );

        return Ok(json!({
            "valid": valid,
            "mode": "create",
            "island_id": ir.meta.island_id,
            "repairs": all_repairs,
            "errors": errors,
        }));
    }

    // Patch validation path
    let island_id = args
        .island_id
        .ok_or_else(|| CliError::invalid_params("'island_id' is required when validating 'ops'"))?;
    let raw_ops = args.ops.unwrap_or_default();
    let storage = open_read_only_checked(&config.db_path)?;
    if let Err(err) = check_read_permission(&storage, &island_id) {
        log_audit(
            config,
            None,
            "validate_island",
            Some(&island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "read denied (can_read=0)",
            Some(err.code),
        );
        return Err(err);
    }

    let (head, base_ir) = load_island_head_ir(&storage, &island_id)?;
    let (bundle, norm_repairs) = match normalize_and_parse_patch(&base_ir, &args.summary, raw_ops) {
        Ok(res) => res,
        Err(err) => {
            return Ok(json!({
                "valid": false,
                "mode": "patch",
                "island_id": island_id,
                "base_rev_id": head.rev_id,
                "repairs": [],
                "errors": [{
                    "gate": 1,
                    "code": err.code,
                    "path": "ops",
                    "hint": err.message,
                }],
            }));
        }
    };

    let mut candidate = match apply_patch_bundle(&base_ir, &bundle) {
        Ok(ir) => ir,
        Err(diags) => {
            let errors = format_patch_diagnostics(&diags);
            return Ok(json!({
                "valid": false,
                "mode": "patch",
                "island_id": island_id,
                "base_rev_id": head.rev_id,
                "repairs": format_repairs(&norm_repairs, &[]),
                "errors": errors,
            }));
        }
    };
    let auto_repairs = auto_repair_candidate_ir(Some(&base_ir), &mut candidate);
    let report = validate_candidate(Some(&base_ir), &candidate, Some(&storage), now_ms, 0);
    let valid = report.is_valid();
    let errors = format_validation_errors(&report.errors);

    log_audit(
        config,
        None,
        "validate_island",
        Some(&island_id),
        None,
        action_kind::READ,
        Some(&head.rev_id),
        None,
        if valid { status::OK } else { status::ERROR },
        &format!("dry_run patch valid={valid} errors={}", errors.len()),
        if valid {
            None
        } else {
            Some("VALIDATION_FAILED")
        },
    );

    Ok(json!({
        "valid": valid,
        "mode": "patch",
        "island_id": island_id,
        "base_rev_id": head.rev_id,
        "repairs": format_repairs(&norm_repairs, &auto_repairs),
        "errors": errors,
    }))
}

// -----------------------------------------------------------------------------
// Tool 8: create_island (requires --allow-shape, locks permissions to (1,0,0))
// -----------------------------------------------------------------------------

/// Arguments for `create_island`.
#[derive(Debug, Clone)]
pub struct CreateIslandArgs {
    pub ir: Value,
    pub summary: String,
    pub now_ms: Option<i64>,
    pub ignored_permission_requests: bool,
}

impl CreateIslandArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "create_island")?;
        let mut allowed = vec!["ir", "summary", "now_ms"];
        allowed.extend_from_slice(IGNORED_PERMISSION_KEYS);
        reject_unknown_keys(obj, &allowed)?;

        let ignored_permission_requests =
            IGNORED_PERMISSION_KEYS.iter().any(|k| obj.contains_key(*k));

        let ir = match obj.get("ir") {
            Some(v @ Value::Object(_)) => v.clone(),
            _ => {
                return Err(CliError::invalid_params(
                    "'ir' must be a JSON object representing an IslandIr",
                ));
            }
        };
        let summary = optional_non_empty_string(obj, "summary")?
            .unwrap_or_else(|| "创建小岛（外部助手）".to_string());
        let now_ms = optional_i64(obj, "now_ms")?;

        Ok(Self {
            ir,
            summary,
            now_ms,
            ignored_permission_requests,
        })
    }
}

/// Validates and creates a new island at rev 1, strictly locking MCP permissions to
/// `(can_read = true, can_write_data = false, can_shape_island = false)` (P0-4 anti-self-escalation).
pub fn tool_create_island(config: &ToolConfig, args: CreateIslandArgs) -> Result<Value, CliError> {
    if !config.allow_shape {
        let err = CliError::permission_denied(
            "create_island is disabled; restart holm mcp with --allow-shape",
        );
        log_audit(
            config,
            None,
            "create_island",
            None,
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "create_island denied (--allow-shape missing)",
            Some(err.code),
        );
        return Err(err);
    }

    let storage = open_rw_checked(&config.db_path)?;
    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);

    let (mut ir, norm_repairs) = match normalize_and_parse_create_ir(args.ir) {
        Ok(res) => res,
        Err(err) => {
            log_audit(
                config,
                Some(&storage),
                "create_island",
                None,
                None,
                action_kind::ERROR,
                None,
                None,
                status::ERROR,
                "create_island parse/normalize failed",
                Some(err.code),
            );
            return Err(err);
        }
    };
    let auto_repairs = auto_repair_candidate_ir(None, &mut ir);

    let report = validate_candidate(None, &ir, Some(&storage), now_ms, 0);
    if !report.is_valid() {
        let errors = format_validation_errors(&report.errors);
        let err = CliError::validation_failed_with_details(
            "Candidate island IR failed validation gates",
            json!({ "errors": errors }),
        );
        log_audit(
            config,
            Some(&storage),
            "create_island",
            Some(&ir.meta.island_id),
            None,
            action_kind::ERROR,
            None,
            None,
            status::ERROR,
            "create_island failed validation gates",
            Some(err.code),
        );
        return Err(err);
    }

    let ir_json = serde_json::to_string(&ir).map_err(CliError::internal)?;
    let rev = storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &ir_json,
            &args.summary,
            now_ms,
        )
        .map_err(|err| {
            let cli_err = storage_err_to_cli(err);
            log_audit(
                config,
                Some(&storage),
                "create_island",
                Some(&ir.meta.island_id),
                None,
                action_kind::ERROR,
                None,
                None,
                status::ERROR,
                "create_island storage failed",
                Some(cli_err.code),
            );
            cli_err
        })?;

    // P0-4 hard security invariant: unconditionally lock new island to (1, 0, 0).
    // Roll back the created island completely if persisting the permission lock fails.
    if let Err(err) = lock_new_island_permissions(&storage, &ir.meta.island_id, now_ms) {
        let _ = storage.delete_island_with_orphans(&ir.meta.island_id, now_ms);
        return Err(err);
    }

    log_audit(
        config,
        Some(&storage),
        "create_island",
        Some(&ir.meta.island_id),
        Some(&rev.rev_id),
        action_kind::CREATE_ISLAND,
        None,
        Some(&rev.rev_id),
        status::OK,
        &format!(
            "created island locked_perms=(1,0,0) ignored_escalation={}",
            args.ignored_permission_requests
        ),
        None,
    );

    Ok(json!({
        "island_id": rev.island_id,
        "name": ir.meta.name,
        "rev_id": rev.rev_id,
        "schema_rev": rev.schema_rev,
        "permissions": {
            "can_read": true,
            "can_write_data": false,
            "can_shape_island": false,
        },
        "ignored_permission_requests": args.ignored_permission_requests,
        "permission_policy": "New islands created via MCP are locked to (can_read=1, can_write_data=0, can_shape_island=0). Grant write/shape access in Holm Settings -> External Assistants.",
        "repairs": format_repairs(&norm_repairs, &auto_repairs),
    }))
}

// -----------------------------------------------------------------------------
// Tool 9: patch_island (requires --allow-shape + can_shape_island = 1)
// -----------------------------------------------------------------------------

/// Arguments for `patch_island`.
#[derive(Debug, Clone)]
pub struct PatchIslandArgs {
    pub island_id: String,
    pub ops: Vec<Value>,
    pub expected_rev_id: Option<String>,
    pub summary: String,
    pub bump_schema_rev: Option<bool>,
    pub now_ms: Option<i64>,
}

impl PatchIslandArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "patch_island")?;
        reject_unknown_keys(
            obj,
            &[
                "island_id",
                "ops",
                "expected_rev_id",
                "summary",
                "bump_schema_rev",
                "now_ms",
            ],
        )?;

        let island_id = require_non_empty_string(obj, "island_id")?;
        let ops = match obj.get("ops") {
            Some(Value::Array(arr)) if !arr.is_empty() => arr.clone(),
            _ => {
                return Err(CliError::invalid_params(
                    "'ops' must be a non-empty JSON array of PatchOp objects",
                ));
            }
        };
        let expected_rev_id = optional_non_empty_string(obj, "expected_rev_id")?;
        let summary = optional_non_empty_string(obj, "summary")?
            .unwrap_or_else(|| "调整小岛结构（外部助手）".to_string());
        let bump_schema_rev = match obj.get("bump_schema_rev") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(b)) => Some(*b),
            Some(_) => {
                return Err(CliError::invalid_params(
                    "'bump_schema_rev' must be a boolean",
                ));
            }
        };
        let now_ms = optional_i64(obj, "now_ms")?;

        Ok(Self {
            island_id,
            ops,
            expected_rev_id,
            summary,
            bump_schema_rev,
            now_ms,
        })
    }
}

/// Applies normalized `PatchOp[]` with optimistic locking (`expected_rev_id`), Gates 1–4 +
/// Shadow Dry-Run (including non-empty page guard), and commits a formal `RevisionRow`
/// supporting Time Machine rollback.
pub fn tool_patch_island(config: &ToolConfig, args: PatchIslandArgs) -> Result<Value, CliError> {
    if !config.allow_shape {
        let err = CliError::permission_denied(
            "patch_island is disabled; restart holm mcp with --allow-shape",
        );
        log_audit(
            config,
            None,
            "patch_island",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "patch_island denied (--allow-shape missing)",
            Some(err.code),
        );
        return Err(err);
    }

    let storage = open_rw_checked(&config.db_path)?;
    if let Err(err) = check_shape_permission(config, &storage, &args.island_id) {
        log_audit(
            config,
            Some(&storage),
            "patch_island",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "shape denied (can_shape_island=0)",
            Some(err.code),
        );
        return Err(err);
    }

    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);
    let (head, base_ir) = load_island_head_ir(&storage, &args.island_id)?;

    if let Some(ref expected) = args.expected_rev_id {
        if head.rev_id != *expected {
            let err = CliError::revision_conflict(expected, &head.rev_id);
            log_audit(
                config,
                Some(&storage),
                "patch_island",
                Some(&args.island_id),
                None,
                action_kind::ERROR,
                Some(&head.rev_id),
                None,
                status::ERROR,
                "optimistic lock conflict",
                Some(err.code),
            );
            return Err(err);
        }
    }

    let (bundle, norm_repairs) = match normalize_and_parse_patch(&base_ir, &args.summary, args.ops)
    {
        Ok(res) => res,
        Err(err) => {
            log_audit(
                config,
                Some(&storage),
                "patch_island",
                Some(&args.island_id),
                None,
                action_kind::ERROR,
                Some(&head.rev_id),
                None,
                status::ERROR,
                "patch parse/normalize failed",
                Some(err.code),
            );
            return Err(err);
        }
    };

    let mut candidate = match apply_patch_bundle(&base_ir, &bundle) {
        Ok(ir) => ir,
        Err(diags) => {
            let errors = format_patch_diagnostics(&diags);
            let err = CliError::validation_failed_with_details(
                "Patch operations failed to apply cleanly",
                json!({ "errors": errors }),
            );
            log_audit(
                config,
                Some(&storage),
                "patch_island",
                Some(&args.island_id),
                None,
                action_kind::ERROR,
                Some(&head.rev_id),
                None,
                status::ERROR,
                "patch apply failed",
                Some(err.code),
            );
            return Err(err);
        }
    };

    let auto_repairs = auto_repair_candidate_ir(Some(&base_ir), &mut candidate);
    let report = validate_candidate(Some(&base_ir), &candidate, Some(&storage), now_ms, 0);
    if !report.is_valid() {
        let errors = format_validation_errors(&report.errors);
        let err = CliError::validation_failed_with_details(
            "Patched island failed validation gates",
            json!({ "errors": errors }),
        );
        log_audit(
            config,
            Some(&storage),
            "patch_island",
            Some(&args.island_id),
            None,
            action_kind::ERROR,
            Some(&head.rev_id),
            None,
            status::ERROR,
            "patch failed validation gates",
            Some(err.code),
        );
        return Err(err);
    }

    let has_schema_op = bundle.ops.iter().any(|op| {
        matches!(
            op,
            PatchOp::SchemaAddEntity { .. }
                | PatchOp::SchemaAddField { .. }
                | PatchOp::SchemaDeprecateField { .. }
        )
    });
    let bump_schema_rev = args.bump_schema_rev.unwrap_or(has_schema_op);

    let ir_json = serde_json::to_string(&candidate).map_err(CliError::internal)?;
    let patch_json = serde_json::to_string(&bundle).map_err(CliError::internal)?;
    let name_opt = if candidate.meta.name != base_ir.meta.name {
        Some(candidate.meta.name.as_str())
    } else {
        None
    };

    let new_rev = storage
        .commit_revision(
            &args.island_id,
            name_opt,
            &ir_json,
            Some(&patch_json),
            &args.summary,
            bump_schema_rev,
            now_ms,
        )
        .map_err(storage_err_to_cli)?;

    log_audit(
        config,
        Some(&storage),
        "patch_island",
        Some(&args.island_id),
        Some(&new_rev.rev_id),
        action_kind::SHAPE_ISLAND,
        Some(&head.rev_id),
        Some(&new_rev.rev_id),
        status::OK,
        &format!("patched island ops={}", bundle.ops.len()),
        None,
    );

    Ok(json!({
        "island_id": new_rev.island_id,
        "before_rev_id": head.rev_id,
        "after_rev_id": new_rev.rev_id,
        "schema_rev": new_rev.schema_rev,
        "summary": new_rev.summary,
        "repairs": format_repairs(&norm_repairs, &auto_repairs),
    }))
}

// -----------------------------------------------------------------------------
// Tool 10: batch_add_records (max 500 atomic tx, requires --allow-write + can_write_data=1)
// -----------------------------------------------------------------------------

/// Arguments for `batch_add_records`.
#[derive(Debug, Clone)]
pub struct BatchAddRecordsArgs {
    pub island_id: String,
    pub entity: String,
    pub records: Vec<Map<String, Value>>,
    pub now_ms: Option<i64>,
}

impl BatchAddRecordsArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "batch_add_records")?;
        reject_unknown_keys(obj, &["island_id", "entity", "records", "now_ms"])?;

        let island_id = require_non_empty_string(obj, "island_id")?;
        let entity = require_non_empty_string(obj, "entity")?;
        let raw_records = match obj.get("records") {
            Some(Value::Array(arr)) => arr,
            _ => {
                return Err(CliError::invalid_params(
                    "'records' must be a JSON array of field objects",
                ));
            }
        };
        if raw_records.is_empty() {
            return Err(CliError::invalid_params(
                "'records' must contain at least 1 record",
            ));
        }

        let mut records = Vec::with_capacity(raw_records.len());
        for (idx, item) in raw_records.iter().enumerate() {
            match item {
                Value::Object(map) => records.push(map.clone()),
                _ => {
                    return Err(CliError::validation_failed_with_details(
                        format!("Row {idx} must be a JSON object"),
                        json!({ "row_index": idx }),
                    ));
                }
            }
        }
        let now_ms = optional_i64(obj, "now_ms")?;

        Ok(Self {
            island_id,
            entity,
            records,
            now_ms,
        })
    }
}

/// Atomically validates and inserts up to 500 records. If any single row fails validation,
/// zero rows are written and the failing `row_index` is returned.
pub fn tool_batch_add_records(
    config: &ToolConfig,
    args: BatchAddRecordsArgs,
) -> Result<Value, CliError> {
    if !config.allow_write {
        let err = CliError::permission_denied(
            "batch_add_records is disabled in read-only mode; restart with --allow-write",
        );
        log_audit(
            config,
            None,
            "batch_add_records",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write disabled (--allow-write missing)",
            Some(err.code),
        );
        return Err(err);
    }

    let storage = open_rw_checked(&config.db_path)?;
    if let Err(err) = check_write_permission(config, &storage, &args.island_id) {
        log_audit(
            config,
            Some(&storage),
            "batch_add_records",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write denied (can_write_data=0)",
            Some(err.code),
        );
        return Err(err);
    }

    if args.records.len() > MAX_BATCH_RECORDS {
        let err = CliError::batch_limit_exceeded(args.records.len(), MAX_BATCH_RECORDS);
        log_audit(
            config,
            Some(&storage),
            "batch_add_records",
            Some(&args.island_id),
            None,
            action_kind::ERROR,
            None,
            None,
            status::ERROR,
            &format!("batch limit exceeded count={}", args.records.len()),
            Some(err.code),
        );
        return Err(err);
    }

    let (head, ir) = load_island_head_ir(&storage, &args.island_id)?;
    let entity_spec = ir.schema.entities.get(&args.entity).ok_or_else(|| {
        CliError::not_found(
            "ENTITY_NOT_FOUND",
            format!(
                "Entity '{}' does not exist in island '{}'",
                args.entity, args.island_id
            ),
        )
    })?;

    // Validate ALL rows before writing any row (strict all-or-nothing atomicity).
    let mut validated_batch = Vec::with_capacity(args.records.len());
    for (row_index, row_fields) in args.records.iter().enumerate() {
        match validate_full_record_payload(&args.entity, entity_spec, row_fields) {
            Ok(payload) => validated_batch.push(payload),
            Err((field, base_err)) => {
                let err = CliError::validation_failed_with_details(
                    format!(
                        "Batch aborted at row_index={row_index}: {}",
                        base_err.message
                    ),
                    json!({
                        "row_index": row_index,
                        "field": field,
                        "reason": base_err.message,
                    }),
                );
                log_audit(
                    config,
                    Some(&storage),
                    "batch_add_records",
                    Some(&args.island_id),
                    None,
                    action_kind::ERROR,
                    None,
                    None,
                    status::ERROR,
                    &format!(
                        "batch rolled back entity={} row_index={row_index}",
                        args.entity
                    ),
                    Some(err.code),
                );
                return Err(err);
            }
        }
    }

    let binding = ir_entity_binding(&ir, &args.entity);
    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);
    let mut sys_counters = BTreeMap::new();
    for row_payload in &mut validated_batch {
        holm_runtime::fill_system_fields_json_for_insert(
            &storage,
            &args.island_id,
            &args.entity,
            entity_spec,
            row_payload,
            now_ms,
            &mut sys_counters,
        )
        .map_err(|err| CliError::validation_failed(err.to_string()))?;
    }
    let stored = storage
        .insert_records_batch(
            &args.island_id,
            &args.entity,
            head.schema_rev,
            validated_batch,
            &binding,
            now_ms,
        )
        .map_err(storage_err_to_cli)?;

    let count = stored.len();
    let sample_ids: Vec<String> = stored
        .iter()
        .take(20)
        .map(|r| r.record_id.clone())
        .collect();

    log_audit(
        config,
        Some(&storage),
        "batch_add_records",
        Some(&args.island_id),
        None,
        action_kind::WRITE_DATA,
        None,
        None,
        status::OK,
        &format!("batch inserted entity={} count={count}", args.entity),
        None,
    );

    Ok(json!({
        "island_id": args.island_id,
        "entity": args.entity,
        "schema_rev": head.schema_rev,
        "inserted_count": count,
        "sample_record_ids": sample_ids,
    }))
}

// -----------------------------------------------------------------------------
// Tool 11: update_record (partial update, requires --allow-write + can_write_data=1)
// -----------------------------------------------------------------------------

/// Arguments for `update_record`.
#[derive(Debug, Clone)]
pub struct UpdateRecordArgs {
    pub island_id: String,
    pub entity: String,
    pub record_id: String,
    pub fields: Map<String, Value>,
    pub now_ms: Option<i64>,
}

impl UpdateRecordArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "update_record")?;
        reject_unknown_keys(
            obj,
            &["island_id", "entity", "record_id", "fields", "now_ms"],
        )?;

        let island_id = require_non_empty_string(obj, "island_id")?;
        let entity = require_non_empty_string(obj, "entity")?;
        let record_id = require_non_empty_string(obj, "record_id")?;
        let fields = match obj.get("fields") {
            Some(Value::Object(map)) if !map.is_empty() => map.clone(),
            _ => {
                return Err(CliError::invalid_params(
                    "'fields' must be a non-empty JSON object of fields to update",
                ));
            }
        };
        let now_ms = optional_i64(obj, "now_ms")?;

        Ok(Self {
            island_id,
            entity,
            record_id,
            fields,
            now_ms,
        })
    }
}

/// Partially updates an existing active record, recomputing index slots and changed field HLCs.
pub fn tool_update_record(config: &ToolConfig, args: UpdateRecordArgs) -> Result<Value, CliError> {
    if !config.allow_write {
        let err = CliError::permission_denied(
            "update_record is disabled in read-only mode; restart with --allow-write",
        );
        log_audit(
            config,
            None,
            "update_record",
            Some(&args.island_id),
            Some(&args.record_id),
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write disabled (--allow-write missing)",
            Some(err.code),
        );
        return Err(err);
    }

    let storage = open_rw_checked(&config.db_path)?;
    if let Err(err) = check_write_permission(config, &storage, &args.island_id) {
        log_audit(
            config,
            Some(&storage),
            "update_record",
            Some(&args.island_id),
            Some(&args.record_id),
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write denied (can_write_data=0)",
            Some(err.code),
        );
        return Err(err);
    }

    let (head, ir) = load_island_head_ir(&storage, &args.island_id)?;
    let entity_spec = ir.schema.entities.get(&args.entity).ok_or_else(|| {
        CliError::not_found(
            "ENTITY_NOT_FOUND",
            format!(
                "Entity '{}' does not exist in island '{}'",
                args.entity, args.island_id
            ),
        )
    })?;

    let mut partial_payload: BTreeMap<String, Value> = BTreeMap::new();
    let mut updated_fields: Vec<String> = Vec::with_capacity(args.fields.len());
    for (field_name, raw_val) in &args.fields {
        let Some(field_spec) = entity_spec.fields.get(field_name) else {
            let allowed: Vec<&str> = entity_spec.fields.keys().map(String::as_str).collect();
            return Err(CliError::validation_failed(format!(
                "Unknown field '{field_name}' for entity '{}'; allowed fields: {}",
                args.entity,
                allowed.join(", ")
            )));
        };
        let holm_input = json_to_holm(
            raw_val,
            &args.entity,
            field_name,
            Some(field_spec.field_type),
        )
        .map_err(|err| {
            CliError::validation_failed(format!(
                "Field '{field_name}' failed type conversion: {}",
                err_without_value(&err)
            ))
        })?;
        let validated = coerce_and_validate_field(&args.entity, field_name, field_spec, holm_input)
            .map_err(|err| {
                CliError::validation_failed(format!(
                    "Field '{field_name}' failed validation: {}",
                    err_without_value(&err)
                ))
            })?;
        let json_val = holm_to_storage_json(&validated).map_err(|err| {
            CliError::validation_failed(format!(
                "Field '{field_name}' failed serialization: {}",
                err_without_value(&err)
            ))
        })?;
        partial_payload.insert(field_name.clone(), json_val);
        updated_fields.push(field_name.clone());
    }

    let binding = ir_entity_binding(&ir, &args.entity);
    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);

    let updated = storage
        .update_record(
            &args.island_id,
            &args.entity,
            &args.record_id,
            head.schema_rev,
            partial_payload,
            &binding,
            now_ms,
        )
        .map_err(storage_err_to_cli)?;

    log_audit(
        config,
        Some(&storage),
        "update_record",
        Some(&args.island_id),
        Some(&updated.record_id),
        action_kind::WRITE_DATA,
        None,
        None,
        status::OK,
        &format!(
            "updated entity={} fields={}",
            args.entity,
            updated_fields.join(",")
        ),
        None,
    );

    Ok(json!({
        "record_id": updated.record_id,
        "island_id": updated.island_id,
        "entity": updated.entity,
        "schema_rev": updated.schema_rev,
        "updated_at": updated.updated_at,
        "updated_fields": updated_fields,
    }))
}

// -----------------------------------------------------------------------------
// Tool 12: delete_record (soft delete, requires --allow-write + can_write_data=1)
// -----------------------------------------------------------------------------

/// Arguments for `delete_record`.
#[derive(Debug, Clone)]
pub struct DeleteRecordArgs {
    pub island_id: String,
    pub entity: String,
    pub record_id: String,
    pub now_ms: Option<i64>,
}

impl DeleteRecordArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "delete_record")?;
        reject_unknown_keys(obj, &["island_id", "entity", "record_id", "now_ms"])?;

        Ok(Self {
            island_id: require_non_empty_string(obj, "island_id")?,
            entity: require_non_empty_string(obj, "entity")?,
            record_id: require_non_empty_string(obj, "record_id")?,
            now_ms: optional_i64(obj, "now_ms")?,
        })
    }
}

/// Soft-deletes a record (`deleted_at`/`deleted_hlc` tombstone), preserving attachments for restore.
pub fn tool_delete_record(config: &ToolConfig, args: DeleteRecordArgs) -> Result<Value, CliError> {
    if !config.allow_write {
        let err = CliError::permission_denied(
            "delete_record is disabled in read-only mode; restart with --allow-write",
        );
        log_audit(
            config,
            None,
            "delete_record",
            Some(&args.island_id),
            Some(&args.record_id),
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write disabled (--allow-write missing)",
            Some(err.code),
        );
        return Err(err);
    }

    let storage = open_rw_checked(&config.db_path)?;
    if let Err(err) = check_write_permission(config, &storage, &args.island_id) {
        log_audit(
            config,
            Some(&storage),
            "delete_record",
            Some(&args.island_id),
            Some(&args.record_id),
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write denied (can_write_data=0)",
            Some(err.code),
        );
        return Err(err);
    }

    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);
    storage
        .soft_delete_record(&args.island_id, &args.entity, &args.record_id, now_ms)
        .map_err(storage_err_to_cli)?;

    // Encode `entity=<entity>` in summary so Settings UI one-click restore resolves entity deterministically.
    log_audit(
        config,
        Some(&storage),
        "delete_record",
        Some(&args.island_id),
        Some(&args.record_id),
        action_kind::WRITE_DATA,
        None,
        None,
        status::OK,
        &format!("soft_delete entity={}", args.entity),
        None,
    );

    Ok(json!({
        "record_id": args.record_id,
        "island_id": args.island_id,
        "entity": args.entity,
        "deleted_at": now_ms,
        "soft_deleted": true,
    }))
}

// -----------------------------------------------------------------------------
// Tool 13: quick_capture (deterministic offline parser + validation)
// -----------------------------------------------------------------------------

/// Arguments for `quick_capture`.
#[derive(Debug, Clone)]
pub struct QuickCaptureArgs {
    pub island_id: String,
    pub entity: String,
    pub text: String,
    pub dry_run: bool,
    pub now_ms: Option<i64>,
    pub tz_offset_secs: i32,
}

impl QuickCaptureArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "quick_capture")?;
        reject_unknown_keys(
            obj,
            &[
                "island_id",
                "entity",
                "text",
                "dry_run",
                "now_ms",
                "tz_offset_secs",
            ],
        )?;

        let dry_run = match obj.get("dry_run") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                return Err(CliError::invalid_params("'dry_run' must be a boolean"));
            }
        };
        let tz_offset_secs = match obj.get("tz_offset_secs") {
            None | Some(Value::Null) => 0,
            Some(Value::Number(n)) => {
                n.as_i64()
                    .and_then(|v| i32::try_from(v).ok())
                    .ok_or_else(|| {
                        CliError::invalid_params("'tz_offset_secs' must be a 32-bit integer")
                    })?
            }
            Some(_) => {
                return Err(CliError::invalid_params(
                    "'tz_offset_secs' must be an integer",
                ));
            }
        };

        Ok(Self {
            island_id: require_non_empty_string(obj, "island_id")?,
            entity: require_non_empty_string(obj, "entity")?,
            text: require_non_empty_string(obj, "text")?,
            dry_run,
            now_ms: optional_i64(obj, "now_ms")?,
            tz_offset_secs,
        })
    }
}

/// Parses natural-language text via Holm's offline deterministic quick-capture engine, validates
/// the resulting draft, and optionally commits it (unless `dry_run: true`).
pub fn tool_quick_capture(config: &ToolConfig, args: QuickCaptureArgs) -> Result<Value, CliError> {
    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);

    if args.dry_run {
        let storage = open_read_only_checked(&config.db_path)?;
        if let Err(err) = check_read_permission(&storage, &args.island_id) {
            log_audit(
                config,
                None,
                "quick_capture",
                Some(&args.island_id),
                None,
                action_kind::DENIED,
                None,
                None,
                status::DENIED,
                "dry_run read denied (can_read=0)",
                Some(err.code),
            );
            return Err(err);
        }
        let (_head, ir) = load_island_head_ir(&storage, &args.island_id)?;
        let entity_spec = ir.schema.entities.get(&args.entity).ok_or_else(|| {
            CliError::not_found(
                "ENTITY_NOT_FOUND",
                format!(
                    "Entity '{}' does not exist in island '{}'",
                    args.entity, args.island_id
                ),
            )
        })?;
        let draft = parse_quick_capture(
            &args.entity,
            entity_spec,
            &args.text,
            now_ms,
            args.tz_offset_secs,
        );
        let validation = validate_quick_capture_draft(
            &args.entity,
            entity_spec,
            &draft.fields,
            now_ms,
            args.tz_offset_secs,
        );
        let preview_fields = holm_map_to_json_map(&validation.sanitized_fields)?;
        let cleaned = redact_and_strip_row(preview_fields);

        log_audit(
            config,
            None,
            "quick_capture",
            Some(&args.island_id),
            None,
            action_kind::READ,
            None,
            None,
            status::OK,
            &format!(
                "quick_capture dry_run entity={} valid={}",
                args.entity, validation.valid
            ),
            None,
        );

        return Ok(json!({
            "dry_run": true,
            "island_id": args.island_id,
            "entity": args.entity,
            "valid": validation.valid,
            "confidence": draft.confidence,
            "fields": cleaned,
            "missing_required": validation.missing_required,
            "field_errors": validation.field_errors,
            "warnings": draft.warnings,
        }));
    }

    if !config.allow_write {
        let err = CliError::permission_denied(
            "quick_capture write is disabled in read-only mode; pass dry_run=true or restart with --allow-write",
        );
        log_audit(
            config,
            None,
            "quick_capture",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write disabled (--allow-write missing)",
            Some(err.code),
        );
        return Err(err);
    }

    let storage = open_rw_checked(&config.db_path)?;
    if let Err(err) = check_write_permission(config, &storage, &args.island_id) {
        log_audit(
            config,
            Some(&storage),
            "quick_capture",
            Some(&args.island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "write denied (can_write_data=0)",
            Some(err.code),
        );
        return Err(err);
    }

    let (head, ir) = load_island_head_ir(&storage, &args.island_id)?;
    let entity_spec = ir.schema.entities.get(&args.entity).ok_or_else(|| {
        CliError::not_found(
            "ENTITY_NOT_FOUND",
            format!(
                "Entity '{}' does not exist in island '{}'",
                args.entity, args.island_id
            ),
        )
    })?;

    let draft = parse_quick_capture(
        &args.entity,
        entity_spec,
        &args.text,
        now_ms,
        args.tz_offset_secs,
    );
    let validation = validate_quick_capture_draft(
        &args.entity,
        entity_spec,
        &draft.fields,
        now_ms,
        args.tz_offset_secs,
    );
    if !validation.valid {
        let err = CliError::validation_failed_with_details(
            "Quick capture draft failed validation",
            json!({
                "missing_required": validation.missing_required,
                "field_errors": validation.field_errors,
                "warnings": draft.warnings,
            }),
        );
        log_audit(
            config,
            Some(&storage),
            "quick_capture",
            Some(&args.island_id),
            None,
            action_kind::ERROR,
            None,
            None,
            status::ERROR,
            &format!("quick_capture validation failed entity={}", args.entity),
            Some(err.code),
        );
        return Err(err);
    }

    let mut payload = BTreeMap::new();
    for (k, v) in &validation.sanitized_fields {
        if !v.is_null() {
            let jv = holm_to_storage_json(v).map_err(|err| {
                CliError::validation_failed(format!(
                    "Field '{k}' failed serialization: {}",
                    err_without_value(&err)
                ))
            })?;
            payload.insert(k.clone(), jv);
        }
    }

    let binding = ir_entity_binding(&ir, &args.entity);
    holm_runtime::fill_system_fields_json_for_insert(
        &storage,
        &args.island_id,
        &args.entity,
        entity_spec,
        &mut payload,
        now_ms,
        &mut BTreeMap::new(),
    )
    .map_err(|err| CliError::validation_failed(err.to_string()))?;
    let stored = storage
        .insert_record(
            &args.island_id,
            &args.entity,
            head.schema_rev,
            payload,
            &binding,
            now_ms,
        )
        .map_err(storage_err_to_cli)?;

    log_audit(
        config,
        Some(&storage),
        "quick_capture",
        Some(&args.island_id),
        Some(&stored.record_id),
        action_kind::WRITE_DATA,
        None,
        None,
        status::OK,
        &format!("quick_capture inserted entity={}", args.entity),
        None,
    );

    Ok(json!({
        "dry_run": false,
        "record_id": stored.record_id,
        "island_id": stored.island_id,
        "entity": stored.entity,
        "schema_rev": stored.schema_rev,
        "confidence": draft.confidence,
        "created_at": stored.created_at,
        "warnings": draft.warnings,
    }))
}

// -----------------------------------------------------------------------------
// Shared internal helpers
// -----------------------------------------------------------------------------

fn load_island_head_ir(
    storage: &HolmStorage,
    island_id: &str,
) -> Result<(holm_storage::RevisionRow, IslandIr), CliError> {
    if storage
        .get_island(island_id)
        .map_err(CliError::storage)?
        .is_none()
    {
        return Err(CliError::not_found(
            "ISLAND_NOT_FOUND",
            format!("Island '{island_id}' was not found"),
        ));
    }
    let head = storage
        .get_head_revision(island_id)
        .map_err(CliError::storage)?;
    let ir: IslandIr = serde_json::from_str(&head.ir_json).map_err(|err| {
        CliError::internal(format!(
            "Failed to parse head IR for island '{island_id}': {err}"
        ))
    })?;
    Ok((head, ir))
}

fn validate_full_record_payload(
    entity: &str,
    entity_spec: &holm_ir::EntitySpec,
    fields: &Map<String, Value>,
) -> Result<BTreeMap<String, Value>, (String, CliError)> {
    // Reject unknown fields so callers cannot bypass schema validation.
    for key in fields.keys() {
        if !entity_spec.fields.contains_key(key) {
            let allowed: Vec<&str> = entity_spec.fields.keys().map(String::as_str).collect();
            return Err((
                key.clone(),
                CliError::validation_failed(format!(
                    "Unknown field '{key}' for entity '{entity}'; allowed fields: {}",
                    allowed.join(", ")
                )),
            ));
        }
    }

    let mut validated_payload: BTreeMap<String, Value> = BTreeMap::new();
    for (field_name, field_spec) in &entity_spec.fields {
        let raw_opt = fields.get(field_name);
        if raw_opt.is_none() && (field_spec.deprecated_at.is_some() || field_spec.system) {
            continue;
        }
        if raw_opt.is_some_and(Value::is_null) && field_spec.system {
            continue;
        }
        let holm_input = match raw_opt {
            Some(raw) => json_to_holm(raw, entity, field_name, Some(field_spec.field_type))
                .map_err(|err| {
                    (
                        field_name.clone(),
                        CliError::validation_failed(format!(
                            "Field '{field_name}' failed type conversion: {}",
                            err_without_value(&err)
                        )),
                    )
                })?,
            None => HolmValue::Null,
        };
        let validated = coerce_and_validate_field(entity, field_name, field_spec, holm_input)
            .map_err(|err| {
                (
                    field_name.clone(),
                    CliError::validation_failed(format!(
                        "Field '{field_name}' failed validation: {}",
                        err_without_value(&err)
                    )),
                )
            })?;
        if !validated.is_null() {
            let json_val = holm_to_storage_json(&validated).map_err(|err| {
                (
                    field_name.clone(),
                    CliError::validation_failed(format!(
                        "Field '{field_name}' failed serialization: {}",
                        err_without_value(&err)
                    )),
                )
            })?;
            validated_payload.insert(field_name.clone(), json_val);
        }
    }
    Ok(validated_payload)
}

fn normalize_and_parse_create_ir(
    raw_ir: Value,
) -> Result<(IslandIr, Vec<AppliedRepair>), CliError> {
    let wrapped = json!({
        "kind": "create_island",
        "ir": raw_ir,
    });
    let normalized = normalize_value(wrapped, &NormalizeContext::new(None));
    let ir_val = normalized
        .value
        .get("ir")
        .cloned()
        .unwrap_or(normalized.value);
    let ir: IslandIr = serde_json::from_value(ir_val).map_err(|err| {
        CliError::validation_failed(format!("Failed to parse IslandIr JSON: {err}"))
    })?;
    Ok((ir, normalized.repairs))
}

fn normalize_and_parse_patch(
    base_ir: &IslandIr,
    summary: &str,
    raw_ops: Vec<Value>,
) -> Result<(PatchBundle, Vec<AppliedRepair>), CliError> {
    let wrapped = json!({
        "kind": "patch",
        "summary": summary,
        "ops": raw_ops,
    });
    let normalized = normalize_value(wrapped, &NormalizeContext::new(Some(base_ir)));
    let ops_val =
        normalized.value.get("ops").cloned().ok_or_else(|| {
            CliError::validation_failed("Normalized patch is missing 'ops' array")
        })?;
    let ops: Vec<PatchOp> = serde_json::from_value(ops_val).map_err(|err| {
        CliError::validation_failed(format!("Failed to parse PatchOp array: {err}"))
    })?;
    let norm_summary = normalized
        .value
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or(summary)
        .to_string();
    Ok((
        PatchBundle {
            summary: norm_summary,
            ops,
        },
        normalized.repairs,
    ))
}

fn format_repairs(a: &[AppliedRepair], b: &[AppliedRepair]) -> Vec<Value> {
    a.iter()
        .chain(b.iter())
        .map(|r| {
            json!({
                "code": r.code,
                "path": r.path,
                "from_kind": r.from_kind,
                "to_kind": r.to_kind,
            })
        })
        .collect()
}

fn format_validation_errors(errors: &[DiagnosticError]) -> Vec<Value> {
    errors
        .iter()
        .map(|d| {
            json!({
                "gate": d.gate,
                "code": d.code,
                "path": d.path,
                "expected": d.expected,
                "actual": d.actual,
                "hint": d.hint,
            })
        })
        .collect()
}

fn format_patch_diagnostics(diags: &[PatchDiagnostic]) -> Vec<Value> {
    diags
        .iter()
        .map(|d| {
            json!({
                "gate": 1,
                "op_index": d.op_index,
                "code": format!("{:?}", d.code),
                "path": d.path,
                "hint": d.message,
            })
        })
        .collect()
}

fn holm_map_to_json_map(map: &BTreeMap<String, HolmValue>) -> Result<Map<String, Value>, CliError> {
    let mut out = Map::with_capacity(map.len());
    for (k, v) in map {
        if !v.is_null() {
            let jv = holm_to_storage_json(v).map_err(|err| {
                CliError::internal(format!(
                    "Failed to encode field '{k}': {}",
                    err_without_value(&err)
                ))
            })?;
            out.insert(k.clone(), jv);
        }
    }
    Ok(out)
}

fn err_without_value(err: &holm_runtime::RuntimeError) -> String {
    // holm-runtime error Display strings describe entity/field/type/constraint without echoing raw values.
    err.to_string()
}

/// Validates `raw_path` and writes HTML content safely:
/// - rejects empty paths, null bytes, and `..` traversal components;
/// - requires `.html` extension (case-insensitive);
/// - checks parent directory with `symlink_metadata` (rejecting symlinked parent dirs) and `canonicalize()`;
/// - rejects symlink targets, directories, or non-`.html` existing files;
/// - writes with `O_NOFOLLOW` on Unix to prevent TOCTOU symlink following.
pub fn safe_write_html_file(raw_path: &str, html_content: &str) -> Result<PathBuf, CliError> {
    if raw_path.trim().is_empty() || raw_path.contains('\0') {
        return Err(CliError::invalid_output_path(
            "output_path must be a non-empty path without null bytes",
        ));
    }
    let path = Path::new(raw_path);

    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(CliError::invalid_output_path(
            "output_path must not contain parent-directory ('..') traversal",
        ));
    }

    let file_name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
        CliError::invalid_output_path("output_path must end with a .html file name")
    })?;

    let is_html = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html"));
    if !is_html {
        return Err(CliError::invalid_output_path(
            "output_path must have a '.html' extension",
        ));
    }

    let raw_parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };

    let parent_meta = fs::symlink_metadata(raw_parent).map_err(|err| {
        CliError::invalid_output_path(format!(
            "Parent directory does not exist or is inaccessible: {err}"
        ))
    })?;
    if parent_meta.file_type().is_symlink() {
        return Err(CliError::invalid_output_path(
            "output_path parent directory must not be a symlink",
        ));
    }
    if !parent_meta.file_type().is_dir() {
        return Err(CliError::invalid_output_path(
            "output_path parent must be a directory",
        ));
    }

    let canonical_parent = raw_parent.canonicalize().map_err(|err| {
        CliError::invalid_output_path(format!("Failed to canonicalize parent directory: {err}"))
    })?;
    let target = canonical_parent.join(file_name);

    // Inspect target if it already exists without following symlinks.
    match fs::symlink_metadata(&target) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(CliError::invalid_output_path(
                    "Refusing to overwrite symlink at output_path",
                ));
            }
            if !meta.file_type().is_file() {
                return Err(CliError::invalid_output_path(
                    "Refusing to overwrite non-regular file at output_path",
                ));
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(CliError::invalid_output_path(format!(
                "Failed to inspect output_path: {err}"
            )));
        }
    }

    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
        const O_NOFOLLOW: i32 = 0x0100;
        #[cfg(target_os = "linux")]
        const O_NOFOLLOW: i32 = 0x20000;
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "freebsd",
            target_os = "linux"
        )))]
        const O_NOFOLLOW: i32 = 0;
        if O_NOFOLLOW != 0 {
            opts.custom_flags(O_NOFOLLOW);
        }
    }

    let mut file = opts.open(&target).map_err(|err| {
        CliError::invalid_output_path(format!("Failed to open output_path for writing: {err}"))
    })?;
    file.write_all(html_content.as_bytes()).map_err(|err| {
        CliError::invalid_output_path(format!("Failed to write HTML output: {err}"))
    })?;
    file.flush().map_err(|err| {
        CliError::invalid_output_path(format!("Failed to flush HTML output: {err}"))
    })?;

    Ok(target)
}

fn pack_truncated_list(
    list_key: &str,
    mut items: Vec<Value>,
    mut meta: Map<String, Value>,
) -> Value {
    let mut truncated = false;
    loop {
        meta.insert("truncated".to_string(), Value::Bool(truncated));
        meta.insert(list_key.to_string(), Value::Array(items.clone()));
        let candidate = Value::Object(meta.clone());
        let len = serde_json::to_vec(&candidate).map(|b| b.len()).unwrap_or(0);
        if len <= MAX_INLINE_BYTES || items.is_empty() {
            return candidate;
        }
        items.pop();
        truncated = true;
    }
}

fn expect_object<'a>(val: &'a Value, tool: &str) -> Result<&'a Map<String, Value>, CliError> {
    val.as_object().ok_or_else(|| {
        CliError::invalid_params(format!("Arguments for '{tool}' must be a JSON object"))
    })
}

fn reject_unknown_keys(obj: &Map<String, Value>, allowed: &[&str]) -> Result<(), CliError> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(CliError::invalid_params(format!(
                "Unknown parameter '{key}'; allowed parameters: {}",
                allowed.join(", ")
            )));
        }
    }
    Ok(())
}

fn require_non_empty_string(obj: &Map<String, Value>, key: &str) -> Result<String, CliError> {
    match obj.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.clone()),
        _ => Err(CliError::invalid_params(format!(
            "'{key}' must be a non-empty string"
        ))),
    }
}

fn optional_non_empty_string(
    obj: &Map<String, Value>,
    key: &str,
) -> Result<Option<String>, CliError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(s.clone()))
            }
        }
        Some(_) => Err(CliError::invalid_params(format!(
            "'{key}' must be a string"
        ))),
    }
}

fn optional_i64(obj: &Map<String, Value>, key: &str) -> Result<Option<i64>, CliError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| CliError::invalid_params(format!("'{key}' must be a 64-bit integer"))),
        Some(_) => Err(CliError::invalid_params(format!(
            "'{key}' must be an integer"
        ))),
    }
}

// -----------------------------------------------------------------------------
// Tool 14: request_human_decision (requires --allow-ui / --allow-write / --allow-shape)
// -----------------------------------------------------------------------------

/// Outcome of waiting for a native panel decision.
#[derive(Debug, Clone)]
pub enum PanelWaitResult {
    /// Structured MCP tool payload JSON (always `isError: false` for submitted/cancelled/timed_out).
    Response(Value),
    /// Stdin reached EOF mid-wait; caller should exit the stdio loop without writing to stdout.
    Eof,
}

/// Validated arguments for `request_human_decision`.
#[derive(Debug, Clone)]
pub struct RequestHumanDecisionArgs {
    pub spec: CanonicalPanelSpec,
    pub timeout_sec: u64,
}

fn is_valid_panel_field_id(id: &str) -> bool {
    let len = id.len();
    (1..=48).contains(&len) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl RequestHumanDecisionArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "request_human_decision")?;
        reject_unknown_keys(
            obj,
            &[
                "kind",
                "preset",
                "title",
                "summary",
                "island_id",
                "sections",
                "fields",
                "actions",
                "allow_comment",
                "timeout_sec",
                "a2ui",
            ],
        )?;

        let preset = parse_panel_preset(obj.get("preset"))?;

        let timeout_sec = match obj.get("timeout_sec") {
            None | Some(Value::Null) => DEFAULT_PANEL_TIMEOUT_SECS,
            Some(Value::Number(n)) => {
                let raw = n.as_u64().ok_or_else(|| {
                    CliError::invalid_params("'timeout_sec' must be a positive integer")
                })?;
                raw.clamp(MIN_PANEL_TIMEOUT_SECS, MAX_PANEL_TIMEOUT_SECS)
            }
            Some(_) => {
                return Err(CliError::invalid_params("'timeout_sec' must be an integer"));
            }
        };

        let island_id = optional_non_empty_string(obj, "island_id")?;

        let spec = if let Some(a2ui_val) = obj.get("a2ui").filter(|v| !v.is_null()) {
            let fallback_title = optional_non_empty_string(obj, "title")?;
            let mut lowered =
                lower_a2ui_to_panel_spec(a2ui_val, fallback_title.as_deref(), island_id)
                    .map_err(|err| CliError::new(err.code(), err.to_string()))?;
            if let Some(allow_comment) = obj.get("allow_comment").and_then(Value::as_bool) {
                lowered.allow_comment = allow_comment;
            }
            if preset.is_some() {
                lowered.preset = preset.clone();
            }
            lowered
        } else {
            let kind =
                optional_non_empty_string(obj, "kind")?.unwrap_or_else(|| "approval".to_string());
            if !matches!(
                kind.as_str(),
                "approval" | "decision" | "form" | "a2ui_panel"
            ) {
                return Err(CliError::invalid_params(format!(
                    "Invalid 'kind' '{kind}'; expected one of approval, decision, form, a2ui_panel"
                )));
            }

            let title = require_non_empty_string(obj, "title")?;
            let title_trimmed = title.trim().to_string();
            let title_len = title_trimmed.chars().count();
            if !(1..=120).contains(&title_len) {
                return Err(CliError::invalid_params(
                    "'title' must be between 1 and 120 characters",
                ));
            }

            let summary = match obj.get("summary") {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(s)) => {
                    if s.chars().count() > 2000 {
                        return Err(CliError::invalid_params(
                            "'summary' must be at most 2000 characters",
                        ));
                    }
                    s.clone()
                }
                Some(_) => {
                    return Err(CliError::invalid_params("'summary' must be a string"));
                }
            };

            let sections = parse_panel_sections(obj.get("sections"))?;
            let fields = parse_panel_fields(obj.get("fields"))?;
            let actions = parse_panel_actions(obj.get("actions"), preset.as_deref())?;
            let allow_comment = match obj.get("allow_comment") {
                None | Some(Value::Null) => true,
                Some(Value::Bool(b)) => *b,
                Some(_) => {
                    return Err(CliError::invalid_params(
                        "'allow_comment' must be a boolean",
                    ));
                }
            };

            CanonicalPanelSpec {
                schema_version: CANONICAL_PANEL_SCHEMA_VERSION,
                kind,
                title: title_trimmed,
                summary,
                island_id,
                sections,
                fields,
                actions,
                allow_comment,
                degraded_components: Vec::new(),
                preset,
            }
        };

        let encoded_len = serde_json::to_vec(&spec)
            .map(|b| b.len())
            .map_err(CliError::internal)?;
        if encoded_len > MAX_MCP_PANEL_PAYLOAD_BYTES {
            return Err(CliError::payload_too_large(
                encoded_len,
                MAX_MCP_PANEL_PAYLOAD_BYTES,
            ));
        }

        Ok(Self { spec, timeout_sec })
    }
}

fn parse_panel_sections(val: Option<&Value>) -> Result<Vec<PanelSection>, CliError> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let arr = v
        .as_array()
        .ok_or_else(|| CliError::invalid_params("'sections' must be an array"))?;
    if arr.len() > 8 {
        return Err(CliError::invalid_params(
            "'sections' must contain at most 8 items",
        ));
    }
    let mut out = Vec::with_capacity(arr.len());
    for (idx, sec) in arr.iter().enumerate() {
        let sec_obj = sec.as_object().ok_or_else(|| {
            CliError::invalid_params(format!("sections[{idx}] must be an object"))
        })?;
        let sec_id = optional_non_empty_string(sec_obj, "id")?;
        if let Some(ref sid) = sec_id {
            if !holm_validator::primitives_dev::is_valid_command_slug(sid) {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].id '{sid}' must match ^[a-zA-Z0-9_-]{{1,48}}$"
                )));
            }
        }
        let title = require_non_empty_string(sec_obj, "title")?;
        let kind = optional_non_empty_string(sec_obj, "kind")?;
        if let Some(ref k) = kind {
            if !matches!(
                k.as_str(),
                "kv" | "code_diff"
                    | "log_stream"
                    | "json_tree"
                    | "artifact_canvas"
                    | "node_graph"
                    | "interval_track"
                    | "choice_cards"
            ) {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].kind '{k}' must be kv|code_diff|log_stream|json_tree|artifact_canvas|node_graph|interval_track|choice_cards"
                )));
            }
        }
        let is_rich_kind = matches!(
            kind.as_deref(),
            Some(
                "code_diff"
                    | "log_stream"
                    | "json_tree"
                    | "artifact_canvas"
                    | "node_graph"
                    | "interval_track"
                    | "choice_cards"
            )
        );
        let items = match sec_obj.get("items") {
            None | Some(Value::Null) if is_rich_kind => Vec::new(),
            Some(Value::Array(items_arr)) => {
                if items_arr.len() > 20 {
                    return Err(CliError::invalid_params(format!(
                        "sections[{idx}].items must contain at most 20 items"
                    )));
                }
                let mut parsed_items = Vec::with_capacity(items_arr.len());
                for (j, item) in items_arr.iter().enumerate() {
                    let item_obj = item.as_object().ok_or_else(|| {
                        CliError::invalid_params(format!(
                            "sections[{idx}].items[{j}] must be an object"
                        ))
                    })?;
                    let label = require_non_empty_string(item_obj, "label")?;
                    let value = match item_obj.get("value") {
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Number(n)) => n.to_string(),
                        Some(Value::Bool(b)) => b.to_string(),
                        _ => {
                            return Err(CliError::invalid_params(format!(
                                "sections[{idx}].items[{j}].value must be a scalar"
                            )));
                        }
                    };
                    let tone = optional_non_empty_string(item_obj, "tone")?
                        .unwrap_or_else(|| "neutral".to_string());
                    if !matches!(
                        tone.as_str(),
                        "neutral" | "positive" | "warning" | "destructive"
                    ) {
                        return Err(CliError::invalid_params(format!(
                            "sections[{idx}].items[{j}].tone '{tone}' must be neutral|positive|warning|destructive"
                        )));
                    }
                    parsed_items.push(PanelSectionItem { label, value, tone });
                }
                parsed_items
            }
            _ => {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].items must be an array"
                )));
            }
        };

        const MAX_PANEL_SECTION_TEXT_BYTES: usize = 24_576;
        let check_sec_text = |field_label: &str,
                              opt: Option<String>|
         -> Result<Option<String>, CliError> {
            if let Some(ref s) = opt {
                if s.len() > MAX_PANEL_SECTION_TEXT_BYTES {
                    return Err(CliError::invalid_params(format!(
                            "sections[{idx}].{field_label} exceeds {MAX_PANEL_SECTION_TEXT_BYTES} bytes"
                        )));
                }
            }
            Ok(opt)
        };

        let code_diff = match sec_obj.get("code_diff").filter(|v| !v.is_null()) {
            Some(val) => {
                let d_obj = val.as_object().ok_or_else(|| {
                    CliError::invalid_params(format!("sections[{idx}].code_diff must be an object"))
                })?;
                Some(PanelCodeDiffSpec {
                    file_path: optional_non_empty_string(d_obj, "file_path")?,
                    language: optional_non_empty_string(d_obj, "language")?,
                    diff_text: check_sec_text(
                        "code_diff.diff_text",
                        optional_non_empty_string(d_obj, "diff_text")?,
                    )?,
                    before_text: check_sec_text(
                        "code_diff.before_text",
                        optional_non_empty_string(d_obj, "before_text")?,
                    )?,
                    after_text: check_sec_text(
                        "code_diff.after_text",
                        optional_non_empty_string(d_obj, "after_text")?,
                    )?,
                })
            }
            None => None,
        };

        let log_stream = match sec_obj.get("log_stream").filter(|v| !v.is_null()) {
            Some(val) => {
                let l_obj = val.as_object().ok_or_else(|| {
                    CliError::invalid_params(format!(
                        "sections[{idx}].log_stream must be an object"
                    ))
                })?;
                let mut entries = Vec::new();
                if let Some(arr) = l_obj.get("entries").and_then(Value::as_array) {
                    if arr.len() > 200 {
                        return Err(CliError::invalid_params(format!(
                            "sections[{idx}].log_stream.entries must contain at most 200 items"
                        )));
                    }
                    for item in arr {
                        if let Some(e_obj) = item.as_object() {
                            if let Some(msg) = optional_non_empty_string(e_obj, "message")? {
                                entries.push(LogStreamStaticEntry {
                                    timestamp: optional_non_empty_string(e_obj, "timestamp")?,
                                    level: optional_non_empty_string(e_obj, "level")?,
                                    group: optional_non_empty_string(e_obj, "group")?,
                                    message: msg,
                                    detail: optional_non_empty_string(e_obj, "detail")?,
                                });
                            }
                        }
                    }
                }
                let raw_log = check_sec_text(
                    "log_stream.raw_log",
                    optional_non_empty_string(l_obj, "raw_log")?,
                )?;
                let default_collapsed = l_obj.get("default_collapsed").and_then(Value::as_bool);
                Some(PanelLogStreamSpec {
                    entries,
                    raw_log,
                    default_collapsed,
                })
            }
            None => None,
        };

        let json_tree = match sec_obj.get("json_tree").filter(|v| !v.is_null()) {
            Some(val) => {
                let j_obj = val.as_object().ok_or_else(|| {
                    CliError::invalid_params(format!("sections[{idx}].json_tree must be an object"))
                })?;
                let json_text = match j_obj.get("json_text") {
                    Some(Value::String(s)) if !s.trim().is_empty() => {
                        if s.len() > MAX_PANEL_SECTION_TEXT_BYTES {
                            return Err(CliError::invalid_params(format!(
                                "sections[{idx}].json_tree.json_text exceeds {MAX_PANEL_SECTION_TEXT_BYTES} bytes"
                            )));
                        }
                        s.clone()
                    }
                    Some(v) if v.is_object() || v.is_array() => {
                        let s = serde_json::to_string_pretty(v).map_err(CliError::internal)?;
                        if s.len() > MAX_PANEL_SECTION_TEXT_BYTES {
                            return Err(CliError::invalid_params(format!(
                                "sections[{idx}].json_tree.json_text exceeds {MAX_PANEL_SECTION_TEXT_BYTES} bytes"
                            )));
                        }
                        s
                    }
                    _ => {
                        return Err(CliError::invalid_params(format!(
                            "sections[{idx}].json_tree.json_text must be a non-empty string or JSON object/array"
                        )));
                    }
                };
                let initial_expand_depth = j_obj
                    .get("initial_expand_depth")
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v.min(6)).ok());
                Some(PanelJsonTreeSpec {
                    json_text,
                    initial_expand_depth,
                })
            }
            None => None,
        };

        let artifact_canvas = match sec_obj.get("artifact_canvas").filter(|v| !v.is_null()) {
            Some(val) => {
                let spec: PanelArtifactCanvasSpec =
                    serde_json::from_value(val.clone()).map_err(|e| {
                        CliError::invalid_params(format!(
                            "sections[{idx}].artifact_canvas invalid: {e}"
                        ))
                    })?;
                validate_panel_artifact_canvas(idx, &spec)?;
                Some(spec)
            }
            None => None,
        };

        let node_graph = match sec_obj.get("node_graph").filter(|v| !v.is_null()) {
            Some(val) => {
                let spec: PanelNodeGraphSpec =
                    serde_json::from_value(val.clone()).map_err(|e| {
                        CliError::invalid_params(format!("sections[{idx}].node_graph invalid: {e}"))
                    })?;
                validate_panel_node_graph(idx, &spec)?;
                Some(spec)
            }
            None => None,
        };

        let interval_track = match sec_obj.get("interval_track").filter(|v| !v.is_null()) {
            Some(val) => {
                let spec: PanelIntervalTrackSpec =
                    serde_json::from_value(val.clone()).map_err(|e| {
                        CliError::invalid_params(format!(
                            "sections[{idx}].interval_track invalid: {e}"
                        ))
                    })?;
                validate_panel_interval_track(idx, &spec)?;
                Some(spec)
            }
            None => None,
        };

        let choice_cards = match sec_obj.get("choice_cards").filter(|v| !v.is_null()) {
            Some(val) => {
                let spec: PanelChoiceCardsSpec =
                    serde_json::from_value(val.clone()).map_err(|e| {
                        CliError::invalid_params(format!(
                            "sections[{idx}].choice_cards invalid: {e}"
                        ))
                    })?;
                validate_panel_choice_cards(idx, &spec)?;
                Some(spec)
            }
            None => None,
        };

        out.push(PanelSection {
            id: sec_id,
            title,
            items,
            kind,
            code_diff,
            log_stream,
            json_tree,
            artifact_canvas,
            node_graph,
            interval_track,
            choice_cards,
        });
    }
    Ok(out)
}

fn validate_panel_artifact_canvas(
    idx: usize,
    spec: &PanelArtifactCanvasSpec,
) -> Result<(), CliError> {
    if let Some(ref m) = spec.mode {
        let norm = m.trim().to_ascii_lowercase();
        if !ARTIFACT_CANVAS_MODES.contains(&norm.as_str()) {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].artifact_canvas.mode '{m}' must be single|compare|gallery"
            )));
        }
    }
    if spec.items.is_empty() || spec.items.len() > 8 {
        return Err(CliError::invalid_params(format!(
            "sections[{idx}].artifact_canvas.items must contain 1..=8 items"
        )));
    }
    let mut seen_ids = BTreeSet::new();
    for (j, item) in spec.items.iter().enumerate() {
        let _: &ArtifactCanvasItem = item;
        if !holm_validator::primitives_dev::is_valid_command_slug(&item.id)
            || !seen_ids.insert(item.id.as_str())
        {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].artifact_canvas.items[{j}].id must be a unique slug"
            )));
        }
        if item.label.trim().is_empty() {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].artifact_canvas.items[{j}].label must be non-empty"
            )));
        }
        if item.attachment_id.is_none() && item.local_image_path.is_none() {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].artifact_canvas.items[{j}] requires attachment_id or local_image_path"
            )));
        }
        for aid in [
            item.attachment_id.as_deref(),
            item.before_attachment_id.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !holm_validator::primitives_dev::is_valid_hex_64(aid) {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].artifact_canvas.items[{j}] has invalid attachment_id"
                )));
            }
        }
        for lp in [
            item.local_image_path.as_deref(),
            item.before_local_image_path.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !holm_validator::primitives_dev::is_valid_local_image_path(lp) {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].artifact_canvas.items[{j}] local_image_path rejected by security rules"
                )));
            }
        }
    }
    if spec.checks.len() > 12 {
        return Err(CliError::invalid_params(format!(
            "sections[{idx}].artifact_canvas.checks must contain at most 12 items"
        )));
    }
    for (j, chk) in spec.checks.iter().enumerate() {
        let _: &ArtifactCheckItem = chk;
        let st = chk.status.trim().to_ascii_lowercase();
        if !ARTIFACT_CHECK_STATUSES.contains(&st.as_str()) {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].artifact_canvas.checks[{j}].status must be pass|fail|warn|pending"
            )));
        }
    }
    Ok(())
}

fn validate_panel_node_graph(idx: usize, spec: &PanelNodeGraphSpec) -> Result<(), CliError> {
    if let Some(ref l) = spec.layout {
        let norm = l.trim().to_ascii_lowercase();
        if !NODE_GRAPH_LAYOUTS.contains(&norm.as_str()) {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].node_graph.layout '{l}' must be dag|state|layers"
            )));
        }
    }
    if let Some(ref d) = spec.direction {
        let norm = d.trim().to_ascii_lowercase();
        if !NODE_GRAPH_DIRECTIONS.contains(&norm.as_str()) {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].node_graph.direction '{d}' must be lr|tb"
            )));
        }
    }
    if spec.nodes.is_empty() || spec.nodes.len() > 24 {
        return Err(CliError::invalid_params(format!(
            "sections[{idx}].node_graph.nodes must contain 1..=24 nodes"
        )));
    }
    let mut node_ids = BTreeSet::new();
    for (j, n) in spec.nodes.iter().enumerate() {
        let _: &NodeGraphNode = n;
        if !holm_validator::primitives_dev::is_valid_command_slug(&n.id)
            || !node_ids.insert(n.id.as_str())
        {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].node_graph.nodes[{j}].id must be a unique slug"
            )));
        }
        if let Some(ref st) = n.status {
            let norm = st.trim().to_ascii_lowercase();
            if !NODE_GRAPH_STATUSES.contains(&norm.as_str()) {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].node_graph.nodes[{j}].status must be healthy|active|warn|error|idle"
                )));
            }
        }
        if n.badges.len() > 4 {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].node_graph.nodes[{j}].badges must contain at most 4 items"
            )));
        }
    }
    if spec.edges.len() > 48 {
        return Err(CliError::invalid_params(format!(
            "sections[{idx}].node_graph.edges must contain at most 48 edges"
        )));
    }
    for (j, e) in spec.edges.iter().enumerate() {
        let _: &NodeGraphEdge = e;
        if !node_ids.contains(e.from.as_str()) || !node_ids.contains(e.to.as_str()) {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].node_graph.edges[{j}] references unknown node id"
            )));
        }
        if let Some(ref st) = e.style {
            let norm = st.trim().to_ascii_lowercase();
            if !NODE_GRAPH_EDGE_STYLES.contains(&norm.as_str()) {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].node_graph.edges[{j}].style must be solid|dashed"
                )));
            }
        }
    }
    Ok(())
}

fn validate_panel_interval_track(
    idx: usize,
    spec: &PanelIntervalTrackSpec,
) -> Result<(), CliError> {
    if let Some(ref m) = spec.mode {
        let norm = m.trim().to_ascii_lowercase();
        if !INTERVAL_TRACK_MODES.contains(&norm.as_str()) {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].interval_track.mode '{m}' must be waterfall|swimlane|gantt"
            )));
        }
    }
    if spec.intervals.is_empty() || spec.intervals.len() > 60 {
        return Err(CliError::invalid_params(format!(
            "sections[{idx}].interval_track.intervals must contain 1..=60 entries"
        )));
    }
    let mut ids = BTreeSet::new();
    for (j, item) in spec.intervals.iter().enumerate() {
        let _: &IntervalTrackEntry = item;
        if !holm_validator::primitives_dev::is_valid_command_slug(&item.id)
            || !ids.insert(item.id.as_str())
        {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].interval_track.intervals[{j}].id must be a unique slug"
            )));
        }
        if let Some(ref st) = item.status {
            let norm = st.trim().to_ascii_lowercase();
            if !INTERVAL_TRACK_STATUSES.contains(&norm.as_str()) {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].interval_track.intervals[{j}].status must be ok|warn|error|running"
                )));
            }
        }
    }
    for (j, item) in spec.intervals.iter().enumerate() {
        if let Some(ref pid) = item.parent_id {
            if pid == &item.id || !ids.contains(pid.as_str()) {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].interval_track.intervals[{j}].parent_id invalid"
                )));
            }
        }
    }
    Ok(())
}

fn validate_panel_choice_cards(idx: usize, spec: &PanelChoiceCardsSpec) -> Result<(), CliError> {
    if let Some(ref m) = spec.selection_mode {
        let norm = m.trim().to_ascii_lowercase();
        if norm != "single" && norm != "multi" {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].choice_cards.selection_mode '{m}' must be single|multi"
            )));
        }
    }
    if spec.options.len() < 2 || spec.options.len() > 6 {
        return Err(CliError::invalid_params(format!(
            "sections[{idx}].choice_cards.options must contain 2..=6 options"
        )));
    }
    let mut ids = BTreeSet::new();
    for (j, opt) in spec.options.iter().enumerate() {
        let _: &PanelChoiceCardOption = opt;
        if !holm_validator::primitives_dev::is_valid_command_slug(&opt.id)
            || !ids.insert(opt.id.as_str())
        {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].choice_cards.options[{j}].id must be a unique slug"
            )));
        }
        if opt.title.trim().is_empty() {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].choice_cards.options[{j}].title must be non-empty"
            )));
        }
        if opt.pros.len() > 5 || opt.cons.len() > 5 || opt.metrics.len() > 6 {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].choice_cards.options[{j}] exceeds pros(5)/cons(5)/metrics(6) cap"
            )));
        }
        if opt.swatches.len() > 6 {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].choice_cards.options[{j}].swatches must contain at most 6 hex colors"
            )));
        }
        for (k, raw_swatch) in opt.swatches.iter().enumerate() {
            if !is_valid_hex_swatch(raw_swatch) {
                return Err(CliError::invalid_params(format!(
                    "sections[{idx}].choice_cards.options[{j}].swatches[{k}] '{raw_swatch}' must match #RGB or #RRGGBB"
                )));
            }
        }
    }
    if let Some(ref lbl) = spec.custom_label {
        if lbl.chars().count() > 80 {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].choice_cards.custom_label exceeds 80 chars"
            )));
        }
    }
    if let Some(ref ph) = spec.custom_placeholder {
        if ph.chars().count() > 160 {
            return Err(CliError::invalid_params(format!(
                "sections[{idx}].choice_cards.custom_placeholder exceeds 160 chars"
            )));
        }
    }
    Ok(())
}

fn parse_panel_fields(val: Option<&Value>) -> Result<Vec<PanelField>, CliError> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let arr = v
        .as_array()
        .ok_or_else(|| CliError::invalid_params("'fields' must be an array"))?;
    if arr.len() > 16 {
        return Err(CliError::invalid_params(
            "'fields' must contain at most 16 items",
        ));
    }
    let mut seen_ids = BTreeSet::new();
    let mut out = Vec::with_capacity(arr.len());
    for (idx, field) in arr.iter().enumerate() {
        let obj = field
            .as_object()
            .ok_or_else(|| CliError::invalid_params(format!("fields[{idx}] must be an object")))?;
        let id = require_non_empty_string(obj, "id")?;
        if !is_valid_panel_field_id(&id) {
            return Err(CliError::invalid_params(format!(
                "fields[{idx}].id '{id}' must match ^[a-zA-Z0-9_]{{1,48}}$"
            )));
        }
        if !seen_ids.insert(id.clone()) {
            return Err(CliError::invalid_params(format!(
                "Duplicate field id '{id}'"
            )));
        }
        let label = require_non_empty_string(obj, "label")?;
        let field_type = require_non_empty_string(obj, "field_type")?;
        if !matches!(
            field_type.as_str(),
            "text" | "multiline" | "number" | "bool" | "enum"
        ) {
            return Err(CliError::invalid_params(format!(
                "fields[{idx}].field_type '{field_type}' must be text|multiline|number|bool|enum"
            )));
        }
        let required = obj
            .get("required")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let default_value = obj.get("default_value").filter(|v| !v.is_null()).cloned();
        let placeholder = optional_non_empty_string(obj, "placeholder")?;
        let min = obj.get("min").and_then(Value::as_f64);
        let max = obj.get("max").and_then(Value::as_f64);
        if let (Some(lo), Some(hi)) = (min, max) {
            if lo > hi {
                return Err(CliError::invalid_params(format!(
                    "fields[{idx}] min ({lo}) must be <= max ({hi})"
                )));
            }
        }
        let mut options = Vec::new();
        if let Some(opts_arr) = obj.get("options").and_then(Value::as_array) {
            if opts_arr.len() > 20 {
                return Err(CliError::invalid_params(format!(
                    "fields[{idx}].options must contain at most 20 items"
                )));
            }
            for (j, opt) in opts_arr.iter().enumerate() {
                match opt {
                    Value::String(s) if !s.trim().is_empty() => options.push(PanelFieldOption {
                        value: s.clone(),
                        label: s.clone(),
                    }),
                    Value::Object(o) => {
                        let v_str = require_non_empty_string(o, "value")?;
                        let l_str =
                            optional_non_empty_string(o, "label")?.unwrap_or_else(|| v_str.clone());
                        options.push(PanelFieldOption {
                            value: v_str,
                            label: l_str,
                        });
                    }
                    _ => {
                        return Err(CliError::invalid_params(format!(
                            "fields[{idx}].options[{j}] must be a non-empty string or {{value, label}}"
                        )));
                    }
                }
            }
        }
        if field_type == "enum" && options.is_empty() {
            return Err(CliError::invalid_params(format!(
                "fields[{idx}] of type 'enum' requires 1..=20 options"
            )));
        }
        out.push(PanelField {
            id,
            label,
            field_type,
            required,
            default_value,
            placeholder,
            options,
            min,
            max,
        });
    }
    Ok(out)
}

fn is_valid_hex_swatch(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some(hex) = trimmed.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 3 || hex.len() == 6) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_panel_preset(val: Option<&Value>) -> Result<Option<String>, CliError> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let raw = v
        .as_str()
        .ok_or_else(|| CliError::invalid_params("'preset' must be a string"))?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    match trimmed {
        "compare_options" | "visual_qa" | "blast_radius_gate" | "architecture_brief" => {
            Ok(Some(trimmed.to_string()))
        }
        other => Err(CliError::invalid_params(format!(
            "Invalid 'preset' '{other}'; expected one of compare_options, visual_qa, blast_radius_gate, architecture_brief"
        ))),
    }
}

fn default_actions_for_preset(preset: Option<&str>) -> Vec<PanelAction> {
    match preset {
        Some("compare_options") => vec![
            PanelAction {
                id: "confirm".to_string(),
                label: "Confirm Selection".to_string(),
                style: "primary".to_string(),
            },
            PanelAction {
                id: "revise".to_string(),
                label: "Revise Options".to_string(),
                style: "secondary".to_string(),
            },
        ],
        Some("visual_qa") => vec![
            PanelAction {
                id: "approve".to_string(),
                label: "Approve Visuals".to_string(),
                style: "primary".to_string(),
            },
            PanelAction {
                id: "request_changes".to_string(),
                label: "Request Changes".to_string(),
                style: "destructive".to_string(),
            },
        ],
        Some("blast_radius_gate") => vec![
            PanelAction {
                id: "approve".to_string(),
                label: "Approve Action".to_string(),
                style: "destructive".to_string(),
            },
            PanelAction {
                id: "abort".to_string(),
                label: "Abort".to_string(),
                style: "secondary".to_string(),
            },
        ],
        Some("architecture_brief") => vec![
            PanelAction {
                id: "sign_off".to_string(),
                label: "Sign Off".to_string(),
                style: "primary".to_string(),
            },
            PanelAction {
                id: "revise".to_string(),
                label: "Revise Plan".to_string(),
                style: "secondary".to_string(),
            },
        ],
        _ => vec![
            PanelAction {
                id: "approve".to_string(),
                label: "Approve".to_string(),
                style: "primary".to_string(),
            },
            PanelAction {
                id: "reject".to_string(),
                label: "Reject".to_string(),
                style: "destructive".to_string(),
            },
        ],
    }
}

fn parse_panel_actions(
    val: Option<&Value>,
    preset: Option<&str>,
) -> Result<Vec<PanelAction>, CliError> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(default_actions_for_preset(preset));
    };
    let arr = v
        .as_array()
        .ok_or_else(|| CliError::invalid_params("'actions' must be an array"))?;
    if arr.is_empty() && preset.is_some() {
        return Ok(default_actions_for_preset(preset));
    }
    if arr.is_empty() || arr.len() > 5 {
        return Err(CliError::invalid_params(
            "'actions' must contain 1..=5 items",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(arr.len());
    for (idx, act) in arr.iter().enumerate() {
        let obj = act
            .as_object()
            .ok_or_else(|| CliError::invalid_params(format!("actions[{idx}] must be an object")))?;
        let id = require_non_empty_string(obj, "id")?;
        if !seen.insert(id.clone()) {
            return Err(CliError::invalid_params(format!(
                "Duplicate action id '{id}'"
            )));
        }
        let label = require_non_empty_string(obj, "label")?;
        let style =
            optional_non_empty_string(obj, "style")?.unwrap_or_else(|| "secondary".to_string());
        if !matches!(style.as_str(), "primary" | "secondary" | "destructive") {
            return Err(CliError::invalid_params(format!(
                "actions[{idx}].style '{style}' must be primary|secondary|destructive"
            )));
        }
        out.push(PanelAction { id, label, style });
    }
    Ok(out)
}

fn is_matching_cancel_notification(line: &str, active_request_id: &Value) -> bool {
    let Ok(val) = serde_json::from_str::<Value>(line.trim()) else {
        return false;
    };
    let Some(obj) = val.as_object() else {
        return false;
    };
    if obj.contains_key("id") {
        return false;
    }
    if obj.get("method").and_then(Value::as_str) != Some("notifications/cancelled") {
        return false;
    }
    let Some(cancelled_id) = obj.get("params").and_then(|p| p.get("requestId")) else {
        return false;
    };
    rpc_id_matches(active_request_id, cancelled_id)
}

fn build_resolved_panel_payload(
    row: &holm_storage::McpPanelRequestRow,
    spec: &CanonicalPanelSpec,
    elapsed_ms: u64,
) -> Value {
    let parsed_resp: Value = row
        .response_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_else(|| json!({}));

    match row.status.as_str() {
        "submitted" => {
            let action_id = parsed_resp.get("action_id").cloned().unwrap_or(Value::Null);
            let action_label = parsed_resp
                .get("action_label")
                .cloned()
                .or_else(|| {
                    action_id.as_str().and_then(|aid| {
                        spec.actions
                            .iter()
                            .find(|a| a.id == aid)
                            .map(|a| Value::String(a.label.clone()))
                    })
                })
                .unwrap_or(Value::Null);
            let values = parsed_resp
                .get("values")
                .filter(|v| v.is_object())
                .cloned()
                .unwrap_or_else(|| json!({}));
            let comment = parsed_resp
                .get("comment")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let selections = sanitize_response_selections(parsed_resp.get("selections"));
            let annotations = sanitize_response_annotations(parsed_resp.get("annotations"));
            json!({
                "ok": true,
                "request_id": row.request_id,
                "status": "submitted",
                "action_id": action_id,
                "action_label": action_label,
                "values": values,
                "comment": comment,
                "selections": selections,
                "annotations": annotations,
                "resolved_at_ms": row.resolved_at_ms.unwrap_or_else(current_unix_ms),
                "elapsed_ms": elapsed_ms,
                "degraded_components": spec.degraded_components,
            })
        }
        "cancelled" => {
            let reason = parsed_resp
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("user_cancelled");
            json!({
                "ok": false,
                "request_id": row.request_id,
                "status": "cancelled",
                "action_id": Value::Null,
                "values": {},
                "comment": "",
                "selections": {},
                "annotations": [],
                "reason": reason,
                "elapsed_ms": elapsed_ms,
            })
        }
        _ => json!({
            "ok": false,
            "request_id": row.request_id,
            "status": "timed_out",
            "action_id": Value::Null,
            "values": {},
            "comment": "",
            "selections": {},
            "annotations": [],
            "hint": "Ensure Holm is running on macOS to respond to interactive panels.",
            "elapsed_ms": elapsed_ms,
        }),
    }
}

fn sanitize_response_selections(val: Option<&Value>) -> Value {
    const MAX_SELECTION_SECTIONS: usize = 16;
    const MAX_SELECTION_IDS_PER_SECTION: usize = 32;
    const MAX_KEY_CHARS: usize = 64;

    let Some(obj) = val.and_then(Value::as_object) else {
        return json!({});
    };
    let mut out = Map::new();
    for (k, v) in obj.iter().take(MAX_SELECTION_SECTIONS) {
        if k.is_empty() || k.chars().count() > MAX_KEY_CHARS {
            continue;
        }
        if let Some(arr) = v.as_array() {
            let ids: Vec<Value> = arr
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty() && s.chars().count() <= MAX_KEY_CHARS)
                .take(MAX_SELECTION_IDS_PER_SECTION)
                .map(|s| Value::String(s.to_string()))
                .collect();
            out.insert(k.clone(), Value::Array(ids));
        }
    }
    Value::Object(out)
}

fn sanitize_response_annotations(val: Option<&Value>) -> Value {
    const MAX_ID_CHARS: usize = 64;

    let Some(arr) = val.and_then(Value::as_array) else {
        return json!([]);
    };
    let mut out = Vec::new();
    for item in arr.iter().take(30) {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(section_id) = obj.get("section_id").and_then(Value::as_str) else {
            continue;
        };
        if section_id.is_empty() || section_id.chars().count() > MAX_ID_CHARS {
            continue;
        }
        let Some(target_type) = obj.get("target_type").and_then(Value::as_str) else {
            continue;
        };
        if !matches!(target_type, "point" | "node" | "span" | "line" | "item") {
            continue;
        }
        let Some(target_id) = obj.get("target_id").and_then(Value::as_str) else {
            continue;
        };
        if target_id.is_empty() || target_id.chars().count() > MAX_ID_CHARS {
            continue;
        }
        let note_raw = obj.get("note").and_then(Value::as_str).unwrap_or("");
        let note: String = note_raw.chars().take(300).collect();
        let mut entry = Map::new();
        entry.insert(
            "section_id".to_string(),
            Value::String(section_id.to_string()),
        );
        entry.insert(
            "target_type".to_string(),
            Value::String(target_type.to_string()),
        );
        entry.insert(
            "target_id".to_string(),
            Value::String(target_id.to_string()),
        );
        if target_type == "point" {
            if let Some(x) = obj.get("x").and_then(Value::as_f64) {
                if x.is_finite() {
                    entry.insert("x".to_string(), json!(x.clamp(0.0, 1.0)));
                }
            }
            if let Some(y) = obj.get("y").and_then(Value::as_f64) {
                if y.is_finite() {
                    entry.insert("y".to_string(), json!(y.clamp(0.0, 1.0)));
                }
            }
        }
        entry.insert("note".to_string(), Value::String(note));
        out.push(Value::Object(entry));
    }
    Value::Array(out)
}

/// Executes `request_human_decision` without a live stdin wait context (direct CLI/test call).
pub fn tool_request_human_decision(
    config: &ToolConfig,
    args: RequestHumanDecisionArgs,
) -> Result<Value, CliError> {
    match tool_request_human_decision_with_wait(config, args, None, PANEL_POLL_INTERVAL_MS, None)? {
        PanelWaitResult::Response(v) => Ok(v),
        PanelWaitResult::Eof => Err(CliError::internal("Unexpected stdin EOF")),
    }
}

/// Executes `request_human_decision` with optional pure-`std` stdin [`WaitContext`],
/// short-lived read-only poll handles, and race-safe atomic terminal transitions.
pub fn tool_request_human_decision_with_wait(
    config: &ToolConfig,
    args: RequestHumanDecisionArgs,
    mut wait_ctx: Option<&mut WaitContext<'_>>,
    poll_interval_ms: u64,
    timeout_override_ms: Option<u64>,
) -> Result<PanelWaitResult, CliError> {
    if !config.allows_ui() {
        let err = CliError::permission_denied(
            "Pass --allow-ui (or --allow-write / --allow-shape) to enable native interactive panels.",
        );
        log_audit(
            config,
            None,
            "request_human_decision",
            args.spec.island_id.as_deref(),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "interactive panel denied (--allow-ui missing)",
            Some(err.code),
        );
        return Err(err);
    }

    let payload_json = serde_json::to_string(&args.spec).map_err(CliError::internal)?;
    let started_at = Instant::now();
    let created_at_ms = current_unix_ms();
    let timeout_ms = timeout_override_ms
        .unwrap_or_else(|| args.timeout_sec.saturating_mul(1_000))
        .max(10);
    let expires_at_ms = created_at_ms.saturating_add(i64::try_from(timeout_ms).unwrap_or(i64::MAX));

    // Phase 1: Insert pending request in BEGIN IMMEDIATE and drop RW handle immediately.
    let inserted = {
        let rw = open_rw_checked(&config.db_path)?;
        rw.insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: None,
            client_name: &config.client_name,
            panel_kind: &args.spec.kind,
            title: &args.spec.title,
            summary: &args.spec.summary,
            island_id: args.spec.island_id.as_deref(),
            payload_json: &payload_json,
            created_at_ms,
            expires_at_ms,
        })
        .map_err(|err| {
            let msg = err.to_string();
            if msg.contains(MCP_PANEL_QUEUE_FULL_PREFIX) {
                CliError::batch_limit_exceeded(16, 16)
            } else {
                CliError::storage(err)
            }
        })?
    };
    let request_id = inserted.request_id.clone();

    // Phase 2: Short-lived read-only poll loop (never holds RW handle or transaction open).
    let poll_step = Duration::from_millis(poll_interval_ms.clamp(5, 1_000));
    let timeout_dur = Duration::from_millis(timeout_ms);
    let mut client_cancelled = false;
    let mut eof_received = false;

    loop {
        if let Some(ctx) = wait_ctx.as_deref_mut() {
            while let Ok(evt) = ctx.rx.try_recv() {
                match evt {
                    StdinEvent::Line(line) => {
                        if is_matching_cancel_notification(&line, ctx.active_request_id) {
                            client_cancelled = true;
                            break;
                        }
                        if !line.trim().is_empty() {
                            ctx.pending_lines.push_back(line);
                        }
                    }
                    StdinEvent::Eof | StdinEvent::IoError(_) => {
                        eof_received = true;
                        break;
                    }
                }
            }
        }
        if client_cancelled || eof_received {
            break;
        }

        // Fresh short-lived RO handle per poll tick, dropped immediately.
        let polled = {
            let ro = open_read_only_checked(&config.db_path)?;
            ro.get_mcp_panel_request(&request_id)
                .map_err(CliError::storage)?
        };
        if let Some(row) = polled {
            if row.status != "pending" {
                let elapsed_ms =
                    u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
                let summary = format!("{}: {} -> {}", args.spec.kind, args.spec.title, row.status);
                log_audit(
                    config,
                    None,
                    "request_human_decision",
                    args.spec.island_id.as_deref(),
                    Some(&request_id),
                    action_kind::INTERACT,
                    None,
                    None,
                    status::OK,
                    &summary,
                    None,
                );
                return Ok(PanelWaitResult::Response(build_resolved_panel_payload(
                    &row, &args.spec, elapsed_ms,
                )));
            }
        }

        let elapsed = started_at.elapsed();
        if elapsed >= timeout_dur {
            break;
        }
        let remaining = timeout_dur.saturating_sub(elapsed);
        std::thread::sleep(poll_step.min(remaining));
    }

    // Phase 3: Atomic terminal transition (client_cancelled / eof / timed_out) with race-safe re-read.
    let (target_status, term_json) = if eof_received {
        ("cancelled", json!({ "reason": "eof" }).to_string())
    } else if client_cancelled {
        (
            "cancelled",
            json!({ "reason": "client_cancelled" }).to_string(),
        )
    } else {
        ("timed_out", json!({ "reason": "timed_out" }).to_string())
    };
    let now_ms = current_unix_ms();
    let elapsed_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);

    let final_row = {
        let rw = open_rw_checked(&config.db_path)?;
        let won = rw
            .resolve_mcp_panel_request(&request_id, target_status, Some(&term_json), now_ms)
            .map_err(CliError::storage)?;
        let row = if won {
            holm_storage::McpPanelRequestRow {
                status: target_status.to_string(),
                response_json: Some(term_json),
                resolved_at_ms: Some(now_ms),
                ..inserted
            }
        } else {
            // Race-safe re-read: Holm.app resolved the row milliseconds earlier.
            rw.get_mcp_panel_request(&request_id)
                .map_err(CliError::storage)?
                .unwrap_or(holm_storage::McpPanelRequestRow {
                    status: target_status.to_string(),
                    response_json: Some(term_json),
                    resolved_at_ms: Some(now_ms),
                    ..inserted
                })
        };

        let summary = format!("{}: {} -> {}", args.spec.kind, args.spec.title, row.status);
        log_audit(
            config,
            Some(&rw),
            "request_human_decision",
            args.spec.island_id.as_deref(),
            Some(&request_id),
            action_kind::INTERACT,
            None,
            None,
            status::OK,
            &summary,
            None,
        );
        row
    };

    if eof_received {
        return Ok(PanelWaitResult::Eof);
    }

    Ok(PanelWaitResult::Response(build_resolved_panel_payload(
        &final_row, &args.spec, elapsed_ms,
    )))
}

// -----------------------------------------------------------------------------
// Tool 15: render_a2ui_island (dry_run read-only default; create requires --allow-shape)
// -----------------------------------------------------------------------------

/// Validated arguments for `render_a2ui_island`.
#[derive(Debug, Clone)]
pub struct RenderA2uiIslandArgs {
    pub a2ui: Value,
    pub create_mode: bool,
    pub options: A2uiIslandOptions,
    pub now_ms: Option<i64>,
}

impl RenderA2uiIslandArgs {
    pub fn from_json(args: &Value) -> Result<Self, CliError> {
        let obj = expect_object(args, "render_a2ui_island")?;
        reject_unknown_keys(
            obj,
            &[
                "a2ui",
                "mode",
                "island_id",
                "title",
                "description",
                "icon",
                "accent",
                "now_ms",
            ],
        )?;
        let a2ui = obj
            .get("a2ui")
            .filter(|v| !v.is_null())
            .cloned()
            .ok_or_else(|| CliError::invalid_params("'a2ui' is required"))?;
        let create_mode = match optional_non_empty_string(obj, "mode")?.as_deref() {
            None | Some("dry_run") => false,
            Some("create") => true,
            Some(other) => {
                return Err(CliError::invalid_params(format!(
                    "Invalid 'mode' '{other}'; expected 'dry_run' or 'create'"
                )));
            }
        };
        let options = A2uiIslandOptions {
            island_id: optional_non_empty_string(obj, "island_id")?,
            title: optional_non_empty_string(obj, "title")?,
            description: optional_non_empty_string(obj, "description")?,
            icon: optional_non_empty_string(obj, "icon")?,
            accent: optional_non_empty_string(obj, "accent")?,
        };
        let now_ms = optional_i64(obj, "now_ms")?;
        Ok(Self {
            a2ui,
            create_mode,
            options,
            now_ms,
        })
    }
}

/// Deterministically lowers an A2UI surface to Holm IR v1.0, validates through Gates 1–4,
/// and optionally creates the island (`--allow-shape`) with validated initial rows and a `(1,0,0)` lock.
pub fn tool_render_a2ui_island(
    config: &ToolConfig,
    args: RenderA2uiIslandArgs,
) -> Result<Value, CliError> {
    if args.create_mode && !config.allow_shape {
        let err = CliError::permission_denied(
            "render_a2ui_island(mode='create') is disabled; restart holm mcp with --allow-shape",
        );
        log_audit(
            config,
            None,
            "render_a2ui_island",
            args.options.island_id.as_deref(),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "render_a2ui_island create denied (--allow-shape missing)",
            Some(err.code),
        );
        return Err(err);
    }

    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);
    let lowered = lower_a2ui_to_island_ir(&args.a2ui, &args.options)
        .map_err(|err| CliError::new(err.code(), err.to_string()))?;

    if lowered.initial_rows.len() > MAX_A2UI_INITIAL_ROWS {
        return Err(CliError::batch_limit_exceeded(
            lowered.initial_rows.len(),
            MAX_A2UI_INITIAL_ROWS,
        ));
    }

    let mut ir = lowered.ir;
    let _auto_repairs = auto_repair_candidate_ir(None, &mut ir);

    if !args.create_mode {
        let ro_storage = if config.db_path.exists() {
            HolmStorage::open_read_only(&config.db_path).ok()
        } else {
            None
        };
        let report = validate_candidate(None, &ir, ro_storage.as_ref(), now_ms, 0);
        let valid = report.is_valid();
        let errors = format_validation_errors(&report.errors);
        let ir_val = serde_json::to_value(&ir).map_err(CliError::internal)?;

        log_audit(
            config,
            None,
            "render_a2ui_island",
            Some(&ir.meta.island_id),
            None,
            action_kind::READ,
            None,
            None,
            if valid { status::OK } else { status::ERROR },
            &format!("dry_run a2ui valid={valid} errors={}", errors.len()),
            if valid {
                None
            } else {
                Some("VALIDATION_FAILED")
            },
        );

        return Ok(json!({
            "ok": valid,
            "mode": "dry_run",
            "island_id": ir.meta.island_id,
            "ir": ir_val,
            "validation_report": {
                "valid": valid,
                "errors": errors,
            },
            "degraded_components": lowered.degraded_components,
            "initial_rows_preview_count": lowered.initial_rows.len(),
        }));
    }

    // Create mode: enforce initialized DB, Gate 1-4 validation, pre-validate initial rows,
    // persist island + rows atomically, and unconditionally lock permissions to (1,0,0).
    let storage = open_rw_checked(&config.db_path)?;
    let report = validate_candidate(None, &ir, Some(&storage), now_ms, 0);
    if !report.is_valid() {
        let errors = format_validation_errors(&report.errors);
        let err = CliError::validation_failed_with_details(
            "Lowered A2UI island IR failed validation gates",
            json!({ "errors": errors }),
        );
        log_audit(
            config,
            Some(&storage),
            "render_a2ui_island",
            Some(&ir.meta.island_id),
            None,
            action_kind::ERROR,
            None,
            None,
            status::ERROR,
            "a2ui island validation failed",
            Some(err.code),
        );
        return Err(err);
    }

    // Pre-validate every initial seed row before creating the island (atomic all-or-nothing).
    let mut validated_rows: Vec<BTreeMap<String, Value>> = Vec::new();
    let seed_entity_and_binding = if let Some(ref entity_name) = lowered.list_entity {
        if !lowered.initial_rows.is_empty() {
            let entity_spec = ir.schema.entities.get(entity_name).ok_or_else(|| {
                CliError::internal(format!(
                    "Synthesized list entity '{entity_name}' missing from IR schema"
                ))
            })?;
            let binding = ir_entity_binding(&ir, entity_name);
            let mut counters = BTreeMap::new();
            for (row_idx, raw_row) in lowered.initial_rows.iter().enumerate() {
                let row_map: Map<String, Value> = raw_row
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                let mut payload = validate_full_record_payload(entity_name, entity_spec, &row_map)
                    .map_err(|(field, inner_err)| {
                        CliError::validation_failed_with_details(
                            format!(
                                "Initial A2UI row {row_idx} failed validation on field '{field}'"
                            ),
                            json!({
                                "row_index": row_idx,
                                "field": field,
                                "reason": inner_err.message,
                            }),
                        )
                    })?;
                holm_runtime::fill_system_fields_json_for_insert(
                    &storage,
                    &ir.meta.island_id,
                    entity_name,
                    entity_spec,
                    &mut payload,
                    now_ms.saturating_add(i64::try_from(row_idx).unwrap_or(0)),
                    &mut counters,
                )
                .map_err(|err| CliError::validation_failed(err.to_string()))?;
                validated_rows.push(payload);
            }
            Some((entity_name.clone(), binding))
        } else {
            None
        }
    } else {
        None
    };

    let ir_json = serde_json::to_string(&ir).map_err(CliError::internal)?;
    let rev = storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &ir_json,
            "created via render_a2ui_island",
            now_ms,
        )
        .map_err(storage_err_to_cli)?;

    let mut inserted_rows_count: usize = 0;
    if let Some((entity_name, binding)) = seed_entity_and_binding {
        for (idx, payload) in validated_rows.into_iter().enumerate() {
            if let Err(err) = storage.insert_record(
                &ir.meta.island_id,
                &entity_name,
                rev.schema_rev,
                payload,
                &binding,
                now_ms.saturating_add(i64::try_from(idx + 1).unwrap_or(1)),
            ) {
                let _ = storage.delete_island(&ir.meta.island_id, now_ms + 1);
                return Err(storage_err_to_cli(err));
            }
            inserted_rows_count += 1;
        }
    }

    lock_new_island_permissions(&storage, &ir.meta.island_id, now_ms)?;

    log_audit(
        config,
        Some(&storage),
        "render_a2ui_island",
        Some(&ir.meta.island_id),
        Some(&rev.rev_id),
        action_kind::CREATE_ISLAND,
        None,
        Some(&rev.rev_id),
        status::OK,
        &format!(
            "created a2ui island rev={} rows={inserted_rows_count}",
            rev.schema_rev
        ),
        None,
    );

    Ok(json!({
        "ok": true,
        "mode": "create",
        "island_id": ir.meta.island_id,
        "rev_id": rev.rev_id,
        "schema_rev": rev.schema_rev,
        "inserted_rows_count": inserted_rows_count,
        "degraded_components": lowered.degraded_components,
        "permissions_note": NEW_ISLAND_LOCK_NOTE,
    }))
}

// -----------------------------------------------------------------------------
// MCP Apps (`io.modelcontextprotocol/ui`) Resources: ui://holm/islands/<id>
// -----------------------------------------------------------------------------

const MCP_APP_MIME_TYPE: &str = "text/html;profile=mcp-app";
const MCP_ISLAND_URI_PREFIX: &str = "ui://holm/islands/";

/// Lists all readable islands (`can_read = 1`) as MCP Apps `ui://holm/islands/<id>` resources.
pub fn tool_list_resources(config: &ToolConfig) -> Result<Vec<Value>, CliError> {
    let storage = open_read_only_checked(&config.db_path)?;
    let rows = storage.list_islands().map_err(CliError::storage)?;
    let mut resources = Vec::with_capacity(rows.len());

    for row in rows {
        if !is_island_readable(&storage, &row.island_id)? {
            continue;
        }
        let description = storage
            .get_head_revision(&row.island_id)
            .ok()
            .and_then(|head| serde_json::from_str::<IslandIr>(&head.ir_json).ok())
            .and_then(|ir| ir.meta.description)
            .unwrap_or_default();
        resources.push(json!({
            "uri": format!("{MCP_ISLAND_URI_PREFIX}{}", row.island_id),
            "name": row.name,
            "description": description,
            "mimeType": MCP_APP_MIME_TYPE,
        }));
    }

    log_audit(
        config,
        None,
        "resources/list",
        None,
        None,
        action_kind::READ,
        None,
        None,
        status::OK,
        &format!("listed {} ui resources", resources.len()),
        None,
    );

    Ok(resources)
}

/// Reads a single `ui://holm/islands/<island_id>` offline HTML resource.
/// Privacy fail-closed: uses `HtmlExportMode::TemplateSynthetic` (0 real records) unless
/// `--allow-archive-export` is set. Hard cap: `MAX_MCP_RESOURCE_BYTES` (1 MiB).
pub fn tool_read_resource(config: &ToolConfig, uri: &str) -> Result<Value, CliError> {
    let Some(island_id) = uri.strip_prefix(MCP_ISLAND_URI_PREFIX) else {
        return Err(CliError::invalid_params(format!(
            "Unsupported resource URI '{uri}'; expected 'ui://holm/islands/<island_id>'"
        )));
    };
    if island_id.is_empty()
        || island_id.contains('/')
        || island_id.contains("..")
        || island_id.contains('?')
    {
        return Err(CliError::invalid_params(format!(
            "Invalid island_id in resource URI '{uri}'"
        )));
    }

    let storage = open_read_only_checked(&config.db_path)?;
    if let Err(err) = check_read_permission(&storage, island_id) {
        log_audit(
            config,
            None,
            "resources/read",
            Some(island_id),
            None,
            action_kind::DENIED,
            None,
            None,
            status::DENIED,
            "resource read denied (can_read=0)",
            Some(err.code),
        );
        return Err(err);
    }

    if storage
        .get_island(island_id)
        .map_err(CliError::storage)?
        .is_none()
    {
        return Err(CliError::not_found(
            "ISLAND_NOT_FOUND",
            format!("Island '{island_id}' was not found"),
        ));
    }

    let mode = if config.allow_archive_export {
        HtmlExportMode::FullArchive
    } else {
        HtmlExportMode::TemplateSynthetic
    };
    let options = HtmlExportOptions {
        mode,
        locale: HtmlLocale::En,
        now_ms: current_unix_ms(),
        tz_offset_secs: 0,
    };
    let exported = export_island_html(&storage, island_id, options)
        .map_err(|err| CliError::internal(format!("Failed to render MCP HTML resource: {err}")))?;

    let byte_len = exported.html_content.len();
    if byte_len > MAX_MCP_RESOURCE_BYTES {
        return Err(CliError::new(
            "PAYLOAD_TOO_LARGE",
            format!(
                "Resource ui://holm/islands/{island_id} HTML ({byte_len} bytes) exceeds 1 MiB MCP resource limit; use export_html with output_path instead."
            ),
        ));
    }

    log_audit(
        config,
        None,
        "resources/read",
        Some(island_id),
        None,
        action_kind::READ,
        None,
        None,
        status::OK,
        &format!(
            "read ui resource mode={} bytes={byte_len}",
            if config.allow_archive_export {
                "full_archive"
            } else {
                "template_synthetic"
            }
        ),
        None,
    );

    Ok(json!({
        "contents": [
            {
                "uri": uri,
                "mimeType": MCP_APP_MIME_TYPE,
                "text": exported.html_content,
            }
        ]
    }))
}
