use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use holm_html::{export_island_html, HtmlExportMode, HtmlExportOptions, HtmlLocale};
use holm_ir::{HolmValue, IslandIr};
use holm_runtime::value::{
    coerce_and_validate_field, holm_to_storage_json, ir_entity_binding, json_to_holm,
};
use holm_runtime::{evaluate_queries, EvalClock};
use holm_storage::{HolmStorage, RecordFilter};
use serde_json::{json, Map, Value};

use crate::error::CliError;
use crate::redact::{redact_and_strip_row, MAX_INLINE_BYTES};

/// Default row limit for `query_records`.
pub const DEFAULT_QUERY_LIMIT: usize = 50;
/// Hard upper bound for `query_records` `limit`.
pub const MAX_QUERY_LIMIT: usize = 200;

/// Runtime configuration controlling read/write and privacy boundaries.
#[derive(Debug, Clone)]
pub struct ToolConfig {
    pub db_path: PathBuf,
    pub allow_write: bool,
    pub allow_archive_export: bool,
}

impl ToolConfig {
    #[must_use]
    pub fn read_only(db_path: PathBuf) -> Self {
        Self {
            db_path,
            allow_write: false,
            allow_archive_export: false,
        }
    }
}

/// Resolves the database path using Design v2 §6.1 precedence:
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

/// Implementation of `list_islands` (strictly read-only, zero records or `sync_meta`).
pub fn tool_list_islands(config: &ToolConfig) -> Result<Value, CliError> {
    let storage = open_read_only_checked(&config.db_path)?;
    let rows = storage.list_islands().map_err(CliError::storage)?;
    let counts = storage
        .count_active_records_by_island()
        .map_err(CliError::storage)?;

    let mut islands = Vec::with_capacity(rows.len());
    for row in rows {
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
            "record_count": record_count,
            "updated_at": row.updated_at,
        }));
    }

    Ok(pack_truncated_list("islands", islands, Map::new()))
}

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
/// validates fields through `holm-runtime`, projects index slots via `ir_entity_binding`,
/// and atomically writes `records` + `oplog`.
pub fn tool_add_record(config: &ToolConfig, args: AddRecordArgs) -> Result<Value, CliError> {
    if !config.allow_write {
        return Err(CliError::permission_denied(
            "add_record is disabled in read-only mode; restart with --allow-write to permit record creation",
        ));
    }

    ensure_initialized_db_for_write(&config.db_path)?;

    let storage = HolmStorage::open(&config.db_path)
        .map_err(|err| CliError::storage(format!("Failed to open database for writing: {err}")))?;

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

    let entity_spec = ir.schema.entities.get(&args.entity).ok_or_else(|| {
        CliError::not_found(
            "ENTITY_NOT_FOUND",
            format!(
                "Entity '{}' does not exist in island '{}'",
                args.entity, args.island_id
            ),
        )
    })?;

    // Reject unknown fields so callers cannot bypass schema validation.
    for key in args.fields.keys() {
        if !entity_spec.fields.contains_key(key) {
            let allowed: Vec<&str> = entity_spec.fields.keys().map(String::as_str).collect();
            return Err(CliError::validation_failed(format!(
                "Unknown field '{key}' for entity '{}'; allowed fields: {}",
                args.entity,
                allowed.join(", ")
            )));
        }
    }

    let mut validated_payload: BTreeMap<String, Value> = BTreeMap::new();
    for (field_name, field_spec) in &entity_spec.fields {
        let raw_opt = args.fields.get(field_name);
        if raw_opt.is_none() && field_spec.deprecated_at.is_some() {
            continue;
        }
        let holm_input = match raw_opt {
            Some(raw) => json_to_holm(raw, &args.entity, field_name, Some(field_spec.field_type))
                .map_err(|err| {
                CliError::validation_failed(format!(
                    "Field '{field_name}' failed type conversion: {}",
                    err_without_value(&err)
                ))
            })?,
            None => HolmValue::Null,
        };
        let validated = coerce_and_validate_field(&args.entity, field_name, field_spec, holm_input)
            .map_err(|err| {
                CliError::validation_failed(format!(
                    "Field '{field_name}' failed validation: {}",
                    err_without_value(&err)
                ))
            })?;
        if !validated.is_null() {
            let json_val = holm_to_storage_json(&validated).map_err(|err| {
                CliError::validation_failed(format!(
                    "Field '{field_name}' failed serialization: {}",
                    err_without_value(&err)
                ))
            })?;
            validated_payload.insert(field_name.clone(), json_val);
        }
    }

    // Explicitly project index slots via ir_entity_binding so pushdown queries never miss CLI records.
    let binding = ir_entity_binding(&ir, &args.entity);
    let now_ms = args.now_ms.unwrap_or_else(current_unix_ms);

    let stored = storage
        .insert_record(
            &args.island_id,
            &args.entity,
            head.schema_rev,
            validated_payload,
            &binding,
            now_ms,
        )
        .map_err(CliError::storage)?;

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

fn err_without_value(err: &holm_runtime::RuntimeError) -> String {
    // holm-runtime error Display strings describe entity/field/type/constraint without echoing raw values.
    err.to_string()
}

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

/// Implementation of `export_html`: strictly read-only, defaults to `TemplateSynthetic`,
/// returns `PAYLOAD_TOO_LARGE` when inline HTML exceeds 256 KiB, and enforces canonicalized
/// no-symlink `.html` writes for `output_path`.
pub fn tool_export_html(config: &ToolConfig, args: ExportHtmlArgs) -> Result<Value, CliError> {
    if args.mode == HtmlExportMode::FullArchive && !config.allow_archive_export {
        return Err(CliError::permission_denied(
            "full_archive export is disabled; restart with --allow-archive-export to export real records",
        ));
    }

    let storage = open_read_only_checked(&config.db_path)?;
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
