use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use holm_cli::{
    sanitize_error_message, tool_add_record, tool_export_html, tool_list_islands,
    tool_query_records, AddRecordArgs, ExportHtmlArgs, QueryRecordsArgs, ToolConfig, ALLOWED_TOOLS,
    MAX_FIELD_BYTES, MAX_INLINE_BYTES, MCP_PROTOCOL_VERSION, REDACTED_MARKER,
};
use holm_ir::IslandIr;
use holm_runtime::value::ir_entity_binding;
use holm_storage::{op_kind, HolmStorage, RecordFilter};
use serde_json::{json, Value};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("holm-cli-test-{label}-{pid}-{seq}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn load_caffeine_seed_json() -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let seed_path = manifest_dir
        .join("..")
        .join("..")
        .join("seeds")
        .join("caffeine_tracker.json");
    fs::read_to_string(&seed_path).expect("read caffeine_tracker.json seed")
}

fn create_seeded_db(dir: &Path) -> PathBuf {
    let db_path = dir.join("holm.sqlite");
    let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_test_01")).expect("open db");
    let seed_json = load_caffeine_seed_json();
    let ir: IslandIr = serde_json::from_str(&seed_json).expect("parse seed IR");
    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &seed_json,
            "seed",
            1_766_200_000_000,
        )
        .expect("create island");
    db_path
}

fn create_custom_ir_db(dir: &Path, ir_value: Value) -> (PathBuf, IslandIr) {
    let db_path = dir.join("custom.sqlite");
    let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_custom_01")).expect("open db");
    let ir_json = serde_json::to_string(&ir_value).expect("serialize IR");
    let ir: IslandIr = serde_json::from_str(&ir_json).expect("parse custom IR");
    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &ir_json,
            "init",
            1_766_200_000_000,
        )
        .expect("create island");
    (db_path, ir)
}

fn sensitive_island_ir() -> Value {
    json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "vault_notes",
            "name": "Vault Notes",
            "description": "Test island for redaction and slot projection",
            "icon": "lock",
            "accent": "indigo",
            "capabilities": []
        },
        "schema": {
            "entities": {
                "note": {
                    "label": "Note",
                    "fields": {
                        "title": { "field_type": "text", "required": true, "index_slot": "text_1" },
                        "score": { "field_type": "number", "required": true, "min": 0, "max": 100, "index_slot": "num_1" },
                        "logged_at": { "field_type": "timestamp", "required": true, "index_slot": "ts_1" },
                        "kind": { "field_type": "enum", "required": false, "enum_values": ["work", "personal"], "default": "work" },
                        "api_token": { "field_type": "text", "required": false },
                        "body": { "field_type": "text", "required": false }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "recent_notes": {
                "entity": "note",
                "order_by": { "expr": "logged_at", "direction": "desc" },
                "limit": 200
            }
        },
        "views": {
            "home": {
                "id": "home",
                "type": "page",
                "title": "Vault Notes",
                "children": [
                    {
                        "id": "notes_list",
                        "type": "list",
                        "data": "queries.recent_notes",
                        "item_template": {
                            "id": "note_row",
                            "type": "record_row",
                            "title": "{{item.title}}",
                            "subtitle": "{{item.body}}"
                        },
                        "empty_state": {
                            "id": "notes_empty",
                            "type": "empty_state",
                            "title": "No notes yet"
                        }
                    }
                ]
            }
        },
        "actions": {}
    })
}

#[test]
fn read_only_list_and_query_redact_and_strip_metadata() {
    let dir = TempDir::new("redact");
    let (db_path, ir) = create_custom_ir_db(dir.path(), sensitive_island_ir());

    let storage = HolmStorage::open(&db_path).expect("open db");
    let binding = ir_entity_binding(&ir, "note");
    let long_body = "x".repeat(MAX_FIELD_BYTES + 600);
    let mut payload = BTreeMap::new();
    payload.insert("title".to_string(), json!("Alpha SecretCheck"));
    payload.insert("score".to_string(), json!(42));
    payload.insert("logged_at".to_string(), json!(1_766_200_100_000_i64));
    payload.insert("api_token".to_string(), json!("super_secret_token_value"));
    payload.insert("body".to_string(), json!(long_body));
    storage
        .insert_record(
            "vault_notes",
            "note",
            1,
            payload,
            &binding,
            1_766_200_100_000,
        )
        .expect("insert record 1");

    let mut payload2 = BTreeMap::new();
    payload2.insert("title".to_string(), json!("Beta"));
    payload2.insert("score".to_string(), json!(99));
    payload2.insert("logged_at".to_string(), json!(1_766_200_200_000_i64));
    payload2.insert("body".to_string(), json!("sk-live-abcdef1234567890"));
    storage
        .insert_record(
            "vault_notes",
            "note",
            1,
            payload2,
            &binding,
            1_766_200_200_000,
        )
        .expect("insert record 2");

    let ro_config = ToolConfig::read_only(db_path.clone());

    let islands = tool_list_islands(&ro_config).expect("list islands");
    assert_eq!(islands["truncated"], false);
    let list = islands["islands"].as_array().expect("islands array");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["island_id"], "vault_notes");
    assert_eq!(list[0]["record_count"], 2);
    assert!(list[0].get("records").is_none());
    assert!(list[0].get("sync_meta").is_none());

    // Query by entity
    let queried = tool_query_records(
        &ro_config,
        QueryRecordsArgs::from_json(&json!({
            "island_id": "vault_notes",
            "entity": "note",
            "limit": 50
        }))
        .expect("args"),
    )
    .expect("query entity");
    assert_eq!(queried["total_matched"], 2);
    let rows = queried["rows"].as_array().expect("rows");
    for row in rows {
        assert!(row.get("field_hlcs_json").is_none());
        assert!(row.get("hlc_ts").is_none());
        assert!(row.get("device_id").is_none());
    }
    let alpha = rows
        .iter()
        .find(|r| r["title"] == "Alpha SecretCheck")
        .expect("alpha row");
    assert_eq!(alpha["api_token"], REDACTED_MARKER);
    let truncated_body = alpha["body"].as_str().expect("body string");
    assert!(truncated_body.ends_with("…[truncated]"));
    assert!(truncated_body.len() < MAX_FIELD_BYTES + 64);

    let beta = rows
        .iter()
        .find(|r| r["title"] == "Beta")
        .expect("beta row");
    assert_eq!(beta["body"], REDACTED_MARKER);

    // Query by query_id with filter_text
    let by_query = tool_query_records(
        &ro_config,
        QueryRecordsArgs::from_json(&json!({
            "island_id": "vault_notes",
            "query_id": "recent_notes",
            "filter_text": "alpha"
        }))
        .expect("args"),
    )
    .expect("query by id");
    assert_eq!(by_query["source_kind"], "query");
    assert_eq!(by_query["total_matched"], 1);
    assert_eq!(by_query["rows"][0]["api_token"], REDACTED_MARKER);
}

#[test]
fn add_record_enforces_allow_write_local_device_id_validation_and_index_slots() {
    let dir = TempDir::new("add-record");
    let (db_path, _ir) = create_custom_ir_db(dir.path(), sensitive_island_ir());

    // 1. Default read-only refuses add_record
    let ro_config = ToolConfig::read_only(db_path.clone());
    let err = tool_add_record(
        &ro_config,
        AddRecordArgs::from_json(&json!({
            "island_id": "vault_notes",
            "entity": "note",
            "fields": { "title": "blocked", "score": 10, "logged_at": 1_766_200_300_000_i64 }
        }))
        .expect("args"),
    )
    .expect_err("must reject write without --allow-write");
    assert_eq!(err.code, "PERMISSION_DENIED");

    // 2. Missing DB refused
    let missing_cfg = ToolConfig {
        db_path: dir.path().join("does-not-exist.sqlite"),
        allow_ui: false,
        allow_write: true,
        allow_shape: false,
        allow_archive_export: false,
        audit_db: false,
        emit_stderr_audit: true,
        client_name: "test".to_string(),
    };
    let err = tool_add_record(
        &missing_cfg,
        AddRecordArgs::from_json(&json!({
            "island_id": "vault_notes",
            "entity": "note",
            "fields": { "title": "x", "score": 10, "logged_at": 1_766_200_300_000_i64 }
        }))
        .expect("args"),
    )
    .expect_err("must reject missing DB");
    assert_eq!(err.code, "UNINITIALIZED_DATABASE");

    // 3. Empty/uninitialized SQLite DB without local_device_id refused
    let empty_db = dir.path().join("empty.sqlite");
    {
        let conn = rusqlite::Connection::open(&empty_db).expect("create empty sqlite");
        conn.execute_batch("CREATE TABLE sync_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);")
            .expect("create empty sync_meta");
    }
    let empty_cfg = ToolConfig {
        db_path: empty_db,
        allow_ui: false,
        allow_write: true,
        allow_shape: false,
        allow_archive_export: false,
        audit_db: false,
        emit_stderr_audit: true,
        client_name: "test".to_string(),
    };
    let err = tool_add_record(
        &empty_cfg,
        AddRecordArgs::from_json(&json!({
            "island_id": "vault_notes",
            "entity": "note",
            "fields": { "title": "x", "score": 10, "logged_at": 1_766_200_300_000_i64 }
        }))
        .expect("args"),
    )
    .expect_err("must reject DB missing local_device_id");
    assert_eq!(err.code, "UNINITIALIZED_DATABASE");

    // 4. Completely blank SQLite DB without sync_meta table refused
    let blank_db = dir.path().join("blank.sqlite");
    {
        let conn = rusqlite::Connection::open(&blank_db).expect("create blank sqlite");
        conn.execute_batch("CREATE TABLE foo (id INTEGER);")
            .expect("create dummy table");
    }
    let blank_cfg = ToolConfig {
        db_path: blank_db,
        allow_ui: false,
        allow_write: true,
        allow_shape: false,
        allow_archive_export: false,
        audit_db: false,
        emit_stderr_audit: true,
        client_name: "test".to_string(),
    };
    let err = tool_add_record(
        &blank_cfg,
        AddRecordArgs::from_json(&json!({
            "island_id": "vault_notes",
            "entity": "note",
            "fields": { "title": "x", "score": 10, "logged_at": 1_766_200_300_000_i64 }
        }))
        .expect("args"),
    )
    .expect_err("must reject blank DB");
    assert_eq!(err.code, "UNINITIALIZED_DATABASE");

    // Grant per-island write permission for valid write tests (P0-4 least-privilege default is 0).
    {
        let st = HolmStorage::open(&db_path).expect("open to grant write");
        st.set_mcp_island_permission("vault_notes", true, true, false, 1_766_200_000_000, None)
            .expect("grant write");
    }

    // 5. Validation failures never echo sensitive field values
    let rw_config = ToolConfig {
        db_path: db_path.clone(),
        allow_ui: false,
        allow_write: true,
        allow_shape: false,
        allow_archive_export: false,
        audit_db: false,
        emit_stderr_audit: true,
        client_name: "test".to_string(),
    };
    let err = tool_add_record(
        &rw_config,
        AddRecordArgs::from_json(&json!({
            "island_id": "vault_notes",
            "entity": "note",
            "fields": {
                "title": "Valid",
                "score": 999,
                "logged_at": 1_766_200_300_000_i64,
                "api_token": "sk-do-not-leak-99999"
            }
        }))
        .expect("args"),
    )
    .expect_err("score above max must fail");
    assert_eq!(err.code, "VALIDATION_FAILED");
    assert!(!err.message.contains("sk-do-not-leak-99999"));

    let err = tool_add_record(
        &rw_config,
        AddRecordArgs::from_json(&json!({
            "island_id": "vault_notes",
            "entity": "note",
            "fields": {
                "title": "Valid",
                "score": 50,
                "logged_at": 1_766_200_300_000_i64,
                "kind": "invalid_enum"
            }
        }))
        .expect("args"),
    )
    .expect_err("bad enum must fail");
    assert_eq!(err.code, "VALIDATION_FAILED");
    assert!(!err.message.contains("invalid_enum"));

    // 6. Valid write populates index slots via ir_entity_binding and records sync oplog
    let added = tool_add_record(
        &rw_config,
        AddRecordArgs::from_json(&json!({
            "island_id": "vault_notes",
            "entity": "note",
            "fields": {
                "title": "Indexed Entry",
                "score": 77,
                "logged_at": 1_766_200_500_000_i64
            },
            "now_ms": 1_766_200_500_000_i64
        }))
        .expect("args"),
    )
    .expect("valid add_record");
    assert_eq!(added["indexed_slots"]["text_1"], true);
    assert_eq!(added["indexed_slots"]["num_1"], true);
    assert_eq!(added["indexed_slots"]["ts_1"], true);

    let storage = HolmStorage::open_read_only(&db_path).expect("ro open");
    let filter = RecordFilter {
        text_1_eq: Some("Indexed Entry".to_string()),
        num_1_min: Some(70.0),
        ts_1_min: Some(1_766_200_400_000_i64),
        ..RecordFilter::default()
    };
    let found = storage
        .list_records("vault_notes", "note", Some(&filter))
        .expect("pushdown query");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].idx_text_1.as_deref(), Some("Indexed Entry"));
    assert_eq!(found[0].idx_num_1, Some(77.0));
    assert_eq!(found[0].idx_ts_1, Some(1_766_200_500_000_i64));
    assert_eq!(found[0].payload.get("kind"), Some(&json!("work")));

    let oplog = storage.list_oplog("vault_notes", true).expect("list oplog");
    assert!(oplog.iter().any(|op| op.op_kind == op_kind::RECORD_UPSERT));
}

#[test]
fn concurrent_wal_writes_and_reads_never_hit_sqlite_busy() {
    let dir = TempDir::new("wal-concurrent");
    let (db_path, ir) = create_custom_ir_db(dir.path(), sensitive_island_ir());
    {
        let st = HolmStorage::open(&db_path).expect("open to grant write");
        st.set_mcp_island_permission("vault_notes", true, true, false, 1_766_200_000_000, None)
            .expect("grant write");
    }

    let writer_db = db_path.clone();
    let binding = ir_entity_binding(&ir, "note");
    let app_writer = thread::spawn(move || {
        let storage = HolmStorage::open(&writer_db).expect("app open");
        for i in 0..15_i64 {
            let mut payload = BTreeMap::new();
            payload.insert("title".to_string(), json!(format!("app-{i}")));
            payload.insert("score".to_string(), json!(i));
            payload.insert("logged_at".to_string(), json!(1_766_201_000_000_i64 + i));
            storage
                .insert_record(
                    "vault_notes",
                    "note",
                    1,
                    payload,
                    &binding,
                    1_766_201_000_000 + i,
                )
                .expect("app insert must succeed without SQLITE_BUSY");
        }
    });

    let cli_db = db_path.clone();
    let cli_writer = thread::spawn(move || {
        let cfg = ToolConfig {
            db_path: cli_db,
            allow_ui: false,
            allow_write: true,
            allow_shape: false,
            allow_archive_export: false,
            audit_db: false,
            emit_stderr_audit: true,
            client_name: "test".to_string(),
        };
        for i in 0..15_i64 {
            tool_add_record(
                &cfg,
                AddRecordArgs::from_json(&json!({
                    "island_id": "vault_notes",
                    "entity": "note",
                    "fields": {
                        "title": format!("cli-{i}"),
                        "score": i + 20,
                        "logged_at": 1_766_202_000_000_i64 + i
                    },
                    "now_ms": 1_766_202_000_000_i64 + i
                }))
                .expect("args"),
            )
            .expect("cli add_record must succeed without SQLITE_BUSY");
        }
    });

    let reader_db = db_path.clone();
    let cli_reader = thread::spawn(move || {
        let cfg = ToolConfig::read_only(reader_db);
        for _ in 0..20 {
            let _ = tool_query_records(
                &cfg,
                QueryRecordsArgs::from_json(&json!({
                    "island_id": "vault_notes",
                    "entity": "note",
                    "limit": 50
                }))
                .expect("args"),
            )
            .expect("concurrent read must succeed");
        }
    });

    app_writer.join().expect("app_writer thread");
    cli_writer.join().expect("cli_writer thread");
    cli_reader.join().expect("cli_reader thread");

    let ro = HolmStorage::open_read_only(&db_path).expect("ro verify");
    let rows = ro
        .list_records("vault_notes", "note", None)
        .expect("list all rows");
    assert_eq!(rows.len(), 30);
}

#[test]
fn export_html_enforces_template_default_payload_limit_and_safe_output_path() {
    let dir = TempDir::new("export-html");
    let (db_path, ir) = create_custom_ir_db(dir.path(), sensitive_island_ir());

    // Insert a private real record to verify template mode omits it.
    let storage = HolmStorage::open(&db_path).expect("open");
    let binding = ir_entity_binding(&ir, "note");
    let mut secret_row = BTreeMap::new();
    secret_row.insert("title".to_string(), json!("TOP_SECRET_REAL_RECORD_XYZ"));
    secret_row.insert("score".to_string(), json!(88));
    secret_row.insert("logged_at".to_string(), json!(1_766_200_000_000_i64));
    storage
        .insert_record(
            "vault_notes",
            "note",
            1,
            secret_row,
            &binding,
            1_766_200_000_000,
        )
        .expect("insert secret row");

    let ro_cfg = ToolConfig::read_only(db_path.clone());

    // 1. Default template mode omits real records
    let tpl = tool_export_html(
        &ro_cfg,
        ExportHtmlArgs::from_json(&json!({
            "island_id": "vault_notes",
            "locale": "en"
        }))
        .expect("args"),
    )
    .expect("template export");
    assert_eq!(tpl["mode"], "template_synthetic");
    let html = tpl["html_content"].as_str().expect("html");
    assert!(!html.contains("TOP_SECRET_REAL_RECORD_XYZ"));

    // 2. full_archive denied without --allow-archive-export
    let err = tool_export_html(
        &ro_cfg,
        ExportHtmlArgs::from_json(&json!({
            "island_id": "vault_notes",
            "mode": "full_archive"
        }))
        .expect("args"),
    )
    .expect_err("must deny full_archive");
    assert_eq!(err.code, "PERMISSION_DENIED");

    // 3. full_archive allowed with flag and includes real record
    let archive_cfg = ToolConfig {
        db_path: db_path.clone(),
        allow_ui: false,
        allow_write: false,
        allow_shape: false,
        allow_archive_export: true,
        audit_db: false,
        emit_stderr_audit: true,
        client_name: "test".to_string(),
    };
    let archived = tool_export_html(
        &archive_cfg,
        ExportHtmlArgs::from_json(&json!({
            "island_id": "vault_notes",
            "mode": "full_archive"
        }))
        .expect("args"),
    )
    .expect("archive export");
    assert_eq!(archived["mode"], "full_archive");
    assert!(archived["html_content"]
        .as_str()
        .expect("html")
        .contains("TOP_SECRET_REAL_RECORD_XYZ"));

    // 4. Reject path traversal, non-.html extension, symlink parent dir, symlink target
    let traversal = dir.path().join("..").join("escape.html");
    let err = tool_export_html(
        &ro_cfg,
        ExportHtmlArgs::from_json(&json!({
            "island_id": "vault_notes",
            "output_path": traversal.to_string_lossy()
        }))
        .expect("args"),
    )
    .expect_err("must reject .. traversal");
    assert_eq!(err.code, "INVALID_OUTPUT_PATH");

    let non_html = dir.path().join("report.txt");
    let err = tool_export_html(
        &ro_cfg,
        ExportHtmlArgs::from_json(&json!({
            "island_id": "vault_notes",
            "output_path": non_html.to_string_lossy()
        }))
        .expect("args"),
    )
    .expect_err("must reject non-.html");
    assert_eq!(err.code, "INVALID_OUTPUT_PATH");

    #[cfg(unix)]
    {
        let real_subdir = dir.path().join("real_out");
        fs::create_dir_all(&real_subdir).expect("mkdir real_out");
        let symlink_dir = dir.path().join("sym_out");
        std::os::unix::fs::symlink(&real_subdir, &symlink_dir).expect("symlink dir");
        let err = tool_export_html(
            &ro_cfg,
            ExportHtmlArgs::from_json(&json!({
                "island_id": "vault_notes",
                "output_path": symlink_dir.join("out.html").to_string_lossy()
            }))
            .expect("args"),
        )
        .expect_err("must reject symlinked parent dir");
        assert_eq!(err.code, "INVALID_OUTPUT_PATH");

        let real_file = real_subdir.join("target.html");
        fs::write(&real_file, "original").expect("write target");
        let sym_file = real_subdir.join("link.html");
        std::os::unix::fs::symlink(&real_file, &sym_file).expect("symlink file");
        let err = tool_export_html(
            &ro_cfg,
            ExportHtmlArgs::from_json(&json!({
                "island_id": "vault_notes",
                "output_path": sym_file.to_string_lossy()
            }))
            .expect("args"),
        )
        .expect_err("must reject symlink target");
        assert_eq!(err.code, "INVALID_OUTPUT_PATH");
        assert_eq!(fs::read_to_string(&real_file).expect("read"), "original");
    }

    // 5. Valid output_path writes canonicalized file
    let good_out = dir.path().join("vault.html");
    let written = tool_export_html(
        &ro_cfg,
        ExportHtmlArgs::from_json(&json!({
            "island_id": "vault_notes",
            "output_path": good_out.to_string_lossy()
        }))
        .expect("args"),
    )
    .expect("valid write");
    assert!(written.get("html_content").is_none());
    assert!(good_out.exists());

    // 6. Oversized HTML (> 256 KiB) inline returns PAYLOAD_TOO_LARGE; output_path succeeds
    for i in 0..180 {
        let mut big = BTreeMap::new();
        big.insert("title".to_string(), json!(format!("BigRow-{i}")));
        big.insert("score".to_string(), json!(i % 100));
        big.insert("logged_at".to_string(), json!(1_766_200_000_000_i64 + i));
        big.insert("body".to_string(), json!("A".repeat(1600)));
        storage
            .insert_record(
                "vault_notes",
                "note",
                1,
                big,
                &binding,
                1_766_200_000_000 + i,
            )
            .expect("insert big row");
    }
    let err = tool_export_html(
        &archive_cfg,
        ExportHtmlArgs::from_json(&json!({
            "island_id": "vault_notes",
            "mode": "full_archive"
        }))
        .expect("args"),
    )
    .expect_err("inline HTML > 256 KiB must return PAYLOAD_TOO_LARGE");
    assert_eq!(err.code, "PAYLOAD_TOO_LARGE");
    let byte_len = err.details.as_ref().unwrap()["byte_len"].as_u64().unwrap() as usize;
    assert!(byte_len > MAX_INLINE_BYTES);

    let big_out = dir.path().join("big_archive.html");
    let ok = tool_export_html(
        &archive_cfg,
        ExportHtmlArgs::from_json(&json!({
            "island_id": "vault_notes",
            "mode": "full_archive",
            "output_path": big_out.to_string_lossy()
        }))
        .expect("args"),
    )
    .expect("output_path succeeds for oversized HTML");
    assert!(ok["byte_len"].as_u64().unwrap() as usize > MAX_INLINE_BYTES);
    assert!(big_out.exists());
}

#[test]
fn sanitize_error_message_scrubs_secrets_emails_and_long_numbers() {
    let raw = "auth failed for alice@example.com with Bearer eyJhbGciOi.123, key sk-test123456, gh ghp_xyz987, rec HLMK1-AAAAA-BBBBB, url https://x.test/a?token=s3cr3t&ok=1, card 4111222233334444\nnextline";
    let clean = sanitize_error_message(raw);
    assert!(!clean.contains("alice@example.com"));
    assert!(!clean.contains("eyJhbGciOi.123"));
    assert!(!clean.contains("sk-test123456"));
    assert!(!clean.contains("ghp_xyz987"));
    assert!(!clean.contains("HLMK1-AAAAA-BBBBB"));
    assert!(!clean.contains("s3cr3t"));
    assert!(!clean.contains("4111222233334444"));
    assert!(!clean.contains('\n'));
    assert!(clean.contains(REDACTED_MARKER));
}

#[test]
fn mcp_stdio_subprocess_enforces_stdout_purity_whitelist_and_roundtrip() {
    let dir = TempDir::new("mcp-e2e");
    let db_path = create_seeded_db(dir.path());
    let bin = env!("CARGO_BIN_EXE_holm");

    // --- Pass 1: Default read-only mode ---
    let mut ro_child = Command::new(bin)
        .args(["mcp", "--db", db_path.to_str().expect("utf8")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn holm mcp read-only");

    {
        let mut stdin = ro_child.stdin.take().expect("stdin");
        let requests = [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
            // Notification must emit ZERO lines on stdout.
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"add_record","arguments":{"island_id":"caffeine_tracker","entity":"drink_log","fields":{"drink":"PRIVATE_BLOCKED_ESPRESSO","mg":80}}}}),
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"execute_sql","arguments":{"sql":"SELECT 1"}}}),
            json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"list_islands","arguments":{}}}),
        ];
        for req in requests {
            writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        }
        writeln!(stdin, "{{not-valid-json").unwrap();
        writeln!(
            stdin,
            "{}",
            serde_json::to_string(&json!({"jsonrpc":"2.0","id":6,"method":"ping"})).unwrap()
        )
        .unwrap();
    }

    let ro_output = ro_child.wait_with_output().expect("wait ro");
    assert!(ro_output.status.success());
    let ro_stdout = String::from_utf8(ro_output.stdout).expect("utf8 stdout");
    let ro_stderr = String::from_utf8(ro_output.stderr).expect("utf8 stderr");
    assert!(!ro_stderr.contains("PRIVATE_BLOCKED_ESPRESSO"));

    let ro_lines: Vec<Value> = ro_stdout
        .lines()
        .map(|line| {
            let v: Value = serde_json::from_str(line)
                .unwrap_or_else(|e| panic!("stdout line not valid JSON-RPC: {e}: {line:?}"));
            assert_eq!(v["jsonrpc"], "2.0");
            v
        })
        .collect();
    // 7 requests with ids (notification skipped)
    assert_eq!(ro_lines.len(), 7);
    assert_eq!(ro_lines[0]["id"], 1);
    assert_eq!(
        ro_lines[0]["result"]["protocolVersion"],
        MCP_PROTOCOL_VERSION
    );

    let ro_tools: Vec<&str> = ro_lines[1]["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(
        ro_tools,
        vec![
            "list_islands",
            "query_records",
            "export_html",
            "get_ir_guide",
            "get_island_spec",
            "validate_island",
        ]
    );

    // add_record rejected in read-only mode
    assert_eq!(ro_lines[2]["result"]["isError"], true);
    let add_err: Value = serde_json::from_str(
        ro_lines[2]["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(add_err["code"], "PERMISSION_DENIED");

    // unknown tool rejected
    assert_eq!(ro_lines[3]["result"]["isError"], true);
    let unknown_err: Value = serde_json::from_str(
        ro_lines[3]["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(unknown_err["code"], "UNKNOWN_TOOL");

    // list_islands succeeded
    assert_eq!(ro_lines[4]["result"]["isError"], false);
    let islands_payload: Value = serde_json::from_str(
        ro_lines[4]["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        islands_payload["islands"][0]["island_id"],
        "caffeine_tracker"
    );

    // parse error recovered cleanly and ping succeeded
    assert_eq!(ro_lines[5]["error"]["code"], -32700);
    assert_eq!(ro_lines[6]["id"], 6);
    assert_eq!(ro_lines[6]["result"], json!({}));

    // --- Pass 2: --allow-write --allow-shape mode exposes exactly 15 whitelisted tools ---
    {
        let st = HolmStorage::open(&db_path).expect("open to grant write");
        st.set_mcp_island_permission(
            "caffeine_tracker",
            true,
            true,
            false,
            1_766_200_000_000,
            None,
        )
        .expect("grant write");
    }
    let mut rw_child = Command::new(bin)
        .args([
            "mcp",
            "--db",
            db_path.to_str().expect("utf8"),
            "--allow-write",
            "--allow-shape",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn holm mcp allow-write");

    let seed_ir: IslandIr = serde_json::from_str(&load_caffeine_seed_json()).expect("parse seed");
    let (entity_name, entity_spec) = seed_ir.schema.entities.iter().next().expect("entity");
    let mut sample_fields = serde_json::Map::new();
    for (fname, fspec) in &entity_spec.fields {
        let val = match fspec.field_type {
            holm_ir::FieldType::Text => json!("MCP_MATCHA_SECRET_TAG"),
            holm_ir::FieldType::Enum => {
                json!(fspec
                    .enum_values
                    .as_ref()
                    .and_then(|v| v.first())
                    .cloned()
                    .unwrap_or_else(|| "other".to_string()))
            }
            holm_ir::FieldType::Number => json!(fspec.min.unwrap_or(0.0).max(1.0)),
            holm_ir::FieldType::Timestamp => json!(1_766_200_999_000_i64),
            holm_ir::FieldType::Bool => json!(true),
        };
        sample_fields.insert(fname.clone(), val);
    }

    {
        let mut stdin = rw_child.stdin.take().expect("stdin");
        let requests = [
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add_record","arguments":{"island_id":"caffeine_tracker","entity":entity_name,"fields":sample_fields}}}),
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"query_records","arguments":{"island_id":"caffeine_tracker","entity":entity_name,"limit":10}}}),
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"export_html","arguments":{"island_id":"caffeine_tracker","mode":"template","locale":"en"}}}),
        ];
        for req in requests {
            writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        }
    }

    let rw_stdout = rw_child.stdout.take().expect("stdout");
    let lines: Vec<String> = BufReader::new(rw_stdout)
        .lines()
        .collect::<Result<_, _>>()
        .expect("read stdout lines");
    let status = rw_child.wait().expect("wait rw");
    assert!(status.success());

    let parsed: Vec<Value> = lines
        .iter()
        .map(|l| serde_json::from_str(l).expect("valid single-line JSON-RPC"))
        .collect();
    assert_eq!(parsed.len(), 4);

    let rw_tools: Vec<&str> = parsed[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(rw_tools.len(), 15);
    for expected in ALLOWED_TOOLS {
        assert!(rw_tools.contains(expected));
    }

    assert_eq!(parsed[1]["result"]["isError"], false);
    assert_eq!(parsed[2]["result"]["isError"], false);
    let q_payload: Value =
        serde_json::from_str(parsed[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(q_payload["total_matched"], 1);
    assert_eq!(parsed[3]["result"]["isError"], false);
}

#[test]
fn cli_add_record_without_allow_write_exits_nonzero() {
    let dir = TempDir::new("cli-ro-guard");
    let db_path = create_seeded_db(dir.path());
    let bin = env!("CARGO_BIN_EXE_holm");

    let output = Command::new(bin)
        .args([
            "add-record",
            "--db",
            db_path.to_str().expect("utf8"),
            "--island-id",
            "caffeine_tracker",
            "--entity",
            "drink_log",
            "--fields",
            "{}",
        ])
        .output()
        .expect("run holm add-record");

    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    let parsed: Value = serde_json::from_str(stderr.trim()).expect("redacted JSON error on stderr");
    assert_eq!(parsed["code"], "PERMISSION_DENIED");
    assert!(output.stdout.is_empty());
}
