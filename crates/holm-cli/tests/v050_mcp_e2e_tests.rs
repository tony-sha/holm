//! Real subprocess stdio JSON-RPC 2.0 integration tests for Holm v0.5.0 WS-C
//! covering TC-V050-17..25 & TC-V050-43 (Design v2 §3 & §9).

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use holm_ir::IslandIr;
use holm_storage::{
    op_kind, HolmStorage, NewMcpAuditLogEntry, RecordFilter, MAX_MCP_AUDIT_LOG_ROWS,
};
use serde_json::{json, Value};

static E2E_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = E2E_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("holm-v050-mcp-{label}-{pid}-{seq}"));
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

struct McpSubprocess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

impl McpSubprocess {
    fn spawn(db_path: &Path, extra_args: &[&str]) -> Self {
        let bin = env!("CARGO_BIN_EXE_holm");
        let mut cmd = Command::new(bin);
        cmd.args(["mcp", "--db", db_path.to_str().expect("utf8 db path")]);
        cmd.args(extra_args);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().expect("spawn holm mcp subprocess");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        }
    }

    fn send_rpc(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        writeln!(self.stdin, "{}", serde_json::to_string(&req).unwrap()).expect("write request");
        self.stdin.flush().expect("flush stdin");

        let mut line = String::new();
        self.stdout
            .read_line(&mut line)
            .expect("read response line");
        let parsed: Value = serde_json::from_str(line.trim())
            .unwrap_or_else(|e| panic!("invalid JSON-RPC frame on stdout: {e}: {line:?}"));
        assert_eq!(parsed["jsonrpc"], "2.0");
        assert_eq!(parsed["id"], id);
        parsed
    }

    fn send_notification(&mut self, method: &str) {
        let req = json!({ "jsonrpc": "2.0", "method": method });
        writeln!(self.stdin, "{}", serde_json::to_string(&req).unwrap())
            .expect("write notification");
        self.stdin.flush().expect("flush stdin");
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> (bool, Value) {
        let resp = self.send_rpc(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        let result = &resp["result"];
        let is_error = result["isError"].as_bool().expect("isError bool");
        let text = result["content"][0]["text"]
            .as_str()
            .expect("content[0].text");
        let payload: Value = serde_json::from_str(text)
            .unwrap_or_else(|e| panic!("tool payload not JSON: {e}: {text:?}"));
        (is_error, payload)
    }

    fn finish(self) -> String {
        drop(self.stdin);
        drop(self.stdout);
        let output = self.child.wait_with_output().expect("wait holm mcp");
        assert!(
            output.status.success(),
            "holm mcp exited with error: {:?}",
            output.status
        );
        String::from_utf8(output.stderr).expect("utf8 stderr")
    }
}

fn sample_ir(island_id: &str, name: &str, desc: &str) -> Value {
    json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": island_id,
            "name": name,
            "description": desc,
            "icon": "book",
            "accent": "indigo",
            "capabilities": []
        },
        "schema": {
            "entities": {
                "entry": {
                    "label": "Entry",
                    "fields": {
                        "title": { "field_type": "text", "required": true, "index_slot": "text_1" },
                        "amount": { "field_type": "number", "required": true, "min": 0, "max": 1000, "index_slot": "num_1" },
                        "logged_at": { "field_type": "timestamp", "required": true, "index_slot": "ts_1" },
                        "note": { "field_type": "text", "required": false }
                    }
                }
            }
        },
        "state": {
            "show_banner": {
                "field_type": "bool",
                "default": true
            }
        },
        "queries": {
            "all_entries": {
                "entity": "entry",
                "order_by": { "expr": "logged_at", "direction": "desc" },
                "limit": 200
            }
        },
        "views": {
            "home": {
                "id": "home",
                "type": "page",
                "title": name,
                "toolbar": [
                    {
                        "id": "toggle_btn",
                        "type": "button",
                        "label": "Toggle",
                        "style": "secondary",
                        "action": { "action": "toggle_banner" }
                    }
                ],
                "children": [
                    {
                        "id": "entry_list",
                        "type": "list",
                        "data": "queries.all_entries",
                        "item_template": {
                            "id": "entry_row",
                            "type": "record_row",
                            "title": "{{item.title}}",
                            "subtitle": "{{item.note}}"
                        },
                        "empty_state": {
                            "id": "entry_empty",
                            "type": "empty_state",
                            "title": "No entries"
                        }
                    }
                ]
            }
        },
        "actions": {
            "toggle_banner": {
                "steps": [
                    {
                        "op": "set_state",
                        "key": "show_banner",
                        "value": "true"
                    }
                ]
            }
        }
    })
}

fn create_test_db(dir: &Path) -> PathBuf {
    let db_path = dir.join("holm.sqlite");
    let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_v050_mcp")).expect("open db");
    let ir_pub = sample_ir("public_island", "Public Ledger", "Visible island");
    let ir_sec = sample_ir("secret_island", "SECRET_DIARY_NAME", "SECRET_DESC_TOKEN");
    for ir in [ir_pub, ir_sec] {
        let ir_json = serde_json::to_string(&ir).unwrap();
        let parsed: IslandIr = serde_json::from_str(&ir_json).unwrap();
        storage
            .create_island(
                &parsed.meta.island_id,
                &parsed.meta.name,
                &ir_json,
                "seed",
                1_766_200_000_000,
            )
            .expect("create island");
    }
    // Checkpoint and remove WAL so read-only test can prove 0 writes / no WAL creation.
    drop(storage);
    let conn = rusqlite::Connection::open(&db_path).expect("reopen to checkpoint");
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE;");
    drop(conn);
    db_path
}

#[test]
fn tc_v050_17_readonly_mcp_subprocess_zero_sqlite_writes_and_stderr_audit() {
    let dir = TempDir::new("tc17");
    let db_path = create_test_db(dir.path());
    let wal_path = db_path.with_extension("sqlite-wal");
    let _ = fs::remove_file(&wal_path);
    assert!(!wal_path.exists());

    let mut proc = McpSubprocess::spawn(&db_path, &[]);
    let init = proc.send_rpc(
        "initialize",
        json!({ "clientInfo": { "name": "test-ro-client" } }),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "holm-mcp");
    proc.send_notification("notifications/initialized");

    let list_tools = proc.send_rpc("tools/list", json!({}));
    let names: Vec<&str> = list_tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        vec![
            "list_islands",
            "query_records",
            "export_html",
            "get_ir_guide",
            "get_island_spec",
            "validate_island",
        ]
    );

    let (err, guide) = proc.call_tool("get_ir_guide", json!({}));
    assert!(!err);
    assert_eq!(guide["ir_version"], "1.1");
    assert_eq!(guide["primitives_count"], 41);
    assert_eq!(guide["themes"].as_array().unwrap().len(), 12);

    let (err, islands) = proc.call_tool("list_islands", json!({}));
    assert!(!err);
    assert_eq!(islands["islands"].as_array().unwrap().len(), 2);

    let (err, spec) = proc.call_tool("get_island_spec", json!({ "island_id": "public_island" }));
    assert!(!err);
    assert_eq!(spec["island_id"], "public_island");
    assert!(spec.get("records").is_none());
    assert!(spec.get("sync_meta").is_none());
    assert!(spec["ir"]["schema"]["entities"]["entry"].is_object());

    let stderr = proc.finish();

    // P0-1: strict 0 SQLite writes in default read-only mode
    assert!(
        !wal_path.exists(),
        "read-only mode must not create WAL file"
    );
    let ro = HolmStorage::open_read_only(&db_path).expect("ro open");
    let audit_rows = ro.list_mcp_audit_logs(None, 100).expect("list audit");
    assert_eq!(
        audit_rows.len(),
        0,
        "default read-only mode must write 0 rows to mcp_audit_log"
    );

    // Audit emitted as redacted single-line JSON to stderr
    let audit_lines: Vec<Value> = stderr
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["event"] == "holm_mcp_audit")
        .collect();
    assert!(
        audit_lines.len() >= 2,
        "expected stderr JSON audit lines, got: {stderr}"
    );
    assert!(audit_lines
        .iter()
        .all(|v| v["client_name"] == "test-ro-client"));
}

#[test]
fn tc_v050_18_and_19_permissions_can_read_zero_and_denied_audits() {
    let dir = TempDir::new("tc18-19");
    let db_path = create_test_db(dir.path());

    // Hide `secret_island` (can_read = 0) and seed a record inside it.
    {
        let st = HolmStorage::open(&db_path).expect("open rw");
        st.set_mcp_island_permission(
            "secret_island",
            false,
            false,
            false,
            1_766_200_000_100,
            Some("hidden"),
        )
        .expect("set can_read=0");
        let ir: IslandIr =
            serde_json::from_str(&st.get_head_revision("secret_island").unwrap().ir_json).unwrap();
        let binding = holm_runtime::value::ir_entity_binding(&ir, "entry");
        let mut payload = std::collections::BTreeMap::new();
        payload.insert("title".to_string(), json!("TOP_SECRET_ENTRY"));
        payload.insert("amount".to_string(), json!(42));
        payload.insert("logged_at".to_string(), json!(1_766_200_001_000_i64));
        st.insert_record(
            "secret_island",
            "entry",
            1,
            payload,
            &binding,
            1_766_200_001_000,
        )
        .expect("insert secret record");
    }

    // TC-V050-18 ②: default RO hides `secret_island` from every read-only tool
    let mut ro = McpSubprocess::spawn(&db_path, &[]);
    let (err, islands) = ro.call_tool("list_islands", json!({}));
    assert!(!err);
    let dumped = serde_json::to_string(&islands).unwrap();
    assert!(!dumped.contains("secret_island"));
    assert!(!dumped.contains("SECRET_DIARY_NAME"));
    assert!(!dumped.contains("SECRET_DESC_TOKEN"));
    assert_eq!(islands["islands"].as_array().unwrap().len(), 1);
    assert_eq!(islands["islands"][0]["island_id"], "public_island");

    for (tool, args) in [
        (
            "query_records",
            json!({ "island_id": "secret_island", "entity": "entry" }),
        ),
        ("get_island_spec", json!({ "island_id": "secret_island" })),
        ("export_html", json!({ "island_id": "secret_island" })),
        (
            "quick_capture",
            json!({ "island_id": "secret_island", "entity": "entry", "text": "test 10", "dry_run": true }),
        ),
        (
            "validate_island",
            json!({ "island_id": "secret_island", "ops": [] }),
        ),
    ] {
        let (is_err, payload) = ro.call_tool(tool, args);
        assert!(is_err, "{tool} must reject can_read=0");
        assert_eq!(payload["code"], "PERMISSION_DENIED");
        let text = serde_json::to_string(&payload).unwrap();
        assert!(!text.contains("SECRET_DIARY_NAME"));
        assert!(!text.contains("SECRET_DESC_TOKEN"));
        assert!(!text.contains("TOP_SECRET_ENTRY"));
    }
    let _ = ro.finish();

    // TC-V050-18 ① & TC-V050-19: --allow-write --allow-shape without per-island grants => denied + audit row
    let mut rw = McpSubprocess::spawn(&db_path, &["--allow-write", "--allow-shape"]);
    rw.send_rpc(
        "initialize",
        json!({ "clientInfo": { "name": "untrusted-agent" } }),
    );

    let (is_err, p) = rw.call_tool(
        "add_record",
        json!({
            "island_id": "public_island",
            "entity": "entry",
            "fields": { "title": "Blocked", "amount": 10, "logged_at": 1_766_200_002_000_i64 }
        }),
    );
    assert!(is_err);
    assert_eq!(p["code"], "PERMISSION_DENIED");

    let (is_err, p) = rw.call_tool(
        "patch_island",
        json!({
            "island_id": "public_island",
            "ops": [{
                "op": "ui.update_node",
                "view_id": "home",
                "node_id": "home",
                "props_patch": { "title": "Hacked" }
            }]
        }),
    );
    assert!(is_err);
    assert_eq!(p["code"], "PERMISSION_DENIED");
    let _ = rw.finish();

    // Verify DB untouched and denied events persisted in mcp_audit_log
    let check = HolmStorage::open_read_only(&db_path).expect("ro verify");
    assert_eq!(
        check
            .list_records("public_island", "entry", None)
            .unwrap()
            .len(),
        0
    );
    assert_eq!(check.list_revisions("public_island").unwrap().len(), 1);
    let logs = check
        .list_mcp_audit_logs(Some("public_island"), 50)
        .unwrap();
    assert!(logs
        .iter()
        .any(|l| l.tool_name == "add_record" && l.status == "denied"));
    assert!(logs
        .iter()
        .any(|l| l.tool_name == "patch_island" && l.status == "denied"));
}

#[test]
fn tc_v050_20_21_22_create_blocks_self_escalation_patch_lock_guard_and_rollback() {
    let dir = TempDir::new("tc20-22");
    let db_path = create_test_db(dir.path());

    // TC-V050-20: validate_island + create_island with self-escalation attempts
    let mut proc = McpSubprocess::spawn(&db_path, &["--allow-shape"]);
    let new_ir = sample_ir("agent_island", "Agent Built", "Created via MCP");

    let (is_err, val_ok) = proc.call_tool("validate_island", json!({ "ir": new_ir }));
    assert!(!is_err);
    assert_eq!(val_ok["valid"], true);

    // Ensure dry-run wrote 0 islands
    {
        let ro = HolmStorage::open_read_only(&db_path).unwrap();
        assert!(ro.get_island("agent_island").unwrap().is_none());
    }

    let (is_err, created) = proc.call_tool(
        "create_island",
        json!({
            "ir": new_ir,
            "write_data": true,
            "shape_island": true,
            "can_write_data": true,
            "can_shape_island": true,
            "permissions": { "can_read": true, "can_write_data": true, "can_shape_island": true }
        }),
    );
    assert!(!is_err, "create_island failed: {created}");
    assert_eq!(created["island_id"], "agent_island");
    assert_eq!(created["ignored_permission_requests"], true);
    assert_eq!(created["permissions"]["can_read"], true);
    assert_eq!(created["permissions"]["can_write_data"], false);
    assert_eq!(created["permissions"]["can_shape_island"], false);

    // Hard DB assertion: strictly locked to (1, 0, 0)
    let rev1_id = created["rev_id"].as_str().unwrap().to_string();
    {
        let ro = HolmStorage::open_read_only(&db_path).unwrap();
        let perm = ro.get_mcp_island_permission("agent_island").unwrap();
        assert!(perm.can_read);
        assert!(!perm.can_write_data);
        assert!(!perm.can_shape_island);
    }

    // Immediate patch on newly created island MUST be denied
    let (is_err, denied_patch) = proc.call_tool(
        "patch_island",
        json!({
            "island_id": "agent_island",
            "ops": [{
                "op": "ui.update_node",
                "view_id": "home",
                "node_id": "home",
                "props_patch": { "title": "Self-escalated" }
            }]
        }),
    );
    assert!(is_err);
    assert_eq!(denied_patch["code"], "PERMISSION_DENIED");
    let _ = proc.finish();

    // TC-V050-21: user explicitly grants can_shape_island=1
    {
        let st = HolmStorage::open(&db_path).unwrap();
        st.set_mcp_island_permission("agent_island", true, false, true, 1_766_200_010_000, None)
            .expect("grant shape");
    }

    let mut shaper = McpSubprocess::spawn(&db_path, &["--allow-shape"]);
    // Optimistic lock mismatch rejected
    let (is_err, conflict) = shaper.call_tool(
        "patch_island",
        json!({
            "island_id": "agent_island",
            "expected_rev_id": "wrong_rev_id",
            "ops": [{
                "op": "ui.update_node",
                "view_id": "home",
                "node_id": "home",
                "props_patch": { "title": "Stale" }
            }]
        }),
    );
    assert!(is_err);
    assert_eq!(conflict["code"], "REVISION_CONFLICT");

    // Non-empty page guard rejects removing last child on home page
    let (is_err, guarded) = shaper.call_tool(
        "patch_island",
        json!({
            "island_id": "agent_island",
            "expected_rev_id": rev1_id,
            "ops": [{
                "op": "ui.remove_node",
                "view_id": "home",
                "node_id": "entry_list"
            }]
        }),
    );
    assert!(is_err);
    assert_eq!(guarded["code"], "VALIDATION_FAILED");

    // Valid patch adds a new summary text block and advances rev_id
    let (is_err, patched) = shaper.call_tool(
        "patch_island",
        json!({
            "island_id": "agent_island",
            "expected_rev_id": rev1_id,
            "summary": "Add subtitle banner",
            "ops": [{
                "op": "ui.insert_node",
                "view_id": "home",
                "parent_id": "home",
                "anchor": { "position": "prepend" },
                "node": {
                    "id": "banner_text",
                    "type": "text",
                    "content": "Hello from MCP"
                }
            }]
        }),
    );
    assert!(!is_err, "patch_island failed: {patched}");
    assert_eq!(patched["before_rev_id"], rev1_id);
    let rev2_id = patched["after_rev_id"].as_str().unwrap().to_string();
    assert_ne!(rev2_id, rev1_id);
    let _ = shaper.finish();

    // TC-V050-22: verify audit has before_rev_id/after_rev_id and rollback restores original structure
    let st = HolmStorage::open(&db_path).unwrap();
    let logs = st.list_mcp_audit_logs(Some("agent_island"), 20).unwrap();
    let shape_entry = logs
        .iter()
        .find(|l| {
            l.action_kind == "shape_island" && l.after_rev_id.as_deref() == Some(rev2_id.as_str())
        })
        .expect("shape_island audit row");
    assert_eq!(shape_entry.before_rev_id.as_deref(), Some(rev1_id.as_str()));

    let rolled = st
        .append_rollback_revision("agent_island", &rev1_id, 1_766_200_020_000)
        .expect("rollback revision");
    st.update_mcp_audit_log_status(&shape_entry.audit_id, "rolled_back")
        .expect("mark rolled_back");

    assert!(!rolled.ir_json.contains("banner_text"));
    let updated_logs = st.list_mcp_audit_logs(Some("agent_island"), 20).unwrap();
    let marked = updated_logs
        .iter()
        .find(|l| l.audit_id == shape_entry.audit_id)
        .unwrap();
    assert_eq!(marked.status, "rolled_back");
}

#[test]
fn tc_v050_23_24_25_batch_atomicity_update_soft_delete_restore_and_quick_capture() {
    let dir = TempDir::new("tc23-25");
    let db_path = create_test_db(dir.path());
    {
        let st = HolmStorage::open(&db_path).unwrap();
        st.set_mcp_island_permission("public_island", true, true, false, 1_766_200_000_000, None)
            .expect("grant write");
    }

    let mut proc = McpSubprocess::spawn(&db_path, &["--allow-write"]);

    // TC-V050-24 ①: 501 records rejected atomically
    let over_limit: Vec<Value> = (0..501)
        .map(|i| {
            json!({
                "title": format!("Item {i}"),
                "amount": i % 100,
                "logged_at": 1_766_200_000_000_i64 + i
            })
        })
        .collect();
    let (is_err, err_501) = proc.call_tool(
        "batch_add_records",
        json!({ "island_id": "public_island", "entity": "entry", "records": over_limit }),
    );
    assert!(is_err);
    assert_eq!(err_501["code"], "BATCH_LIMIT_EXCEEDED");

    // TC-V050-24 ②: row_index=250 out-of-range rolls back entire batch (records +0)
    let mut bad_batch: Vec<Value> = (0..300)
        .map(|i| {
            json!({
                "title": format!("Row {i}"),
                "amount": i % 50,
                "logged_at": 1_766_200_000_000_i64 + i
            })
        })
        .collect();
    bad_batch[250] = json!({
        "title": "Bad Row",
        "amount": 99999, // exceeds max 1000
        "logged_at": 1_766_200_000_250_i64
    });
    let (is_err, err_250) = proc.call_tool(
        "batch_add_records",
        json!({ "island_id": "public_island", "entity": "entry", "records": bad_batch }),
    );
    assert!(is_err);
    assert_eq!(err_250["code"], "VALIDATION_FAILED");
    assert_eq!(err_250["details"]["row_index"], 250);
    {
        let ro = HolmStorage::open_read_only(&db_path).unwrap();
        assert_eq!(
            ro.list_records("public_island", "entry", None)
                .unwrap()
                .len(),
            0
        );
    }

    // TC-V050-23: 500 valid records inserted atomically with index slots
    let good_500: Vec<Value> = (0..500)
        .map(|i| {
            json!({
                "title": format!("Good {i}"),
                "amount": (i % 100) + 1,
                "logged_at": 1_766_200_100_000_i64 + i
            })
        })
        .collect();
    let (is_err, ok_500) = proc.call_tool(
        "batch_add_records",
        json!({ "island_id": "public_island", "entity": "entry", "records": good_500 }),
    );
    assert!(!is_err, "batch 500 failed: {ok_500}");
    assert_eq!(ok_500["inserted_count"], 500);
    {
        let ro = HolmStorage::open_read_only(&db_path).unwrap();
        let all = ro.list_records("public_island", "entry", None).unwrap();
        assert_eq!(all.len(), 500);
        assert!(all[0].idx_text_1.is_some());
        assert!(all[0].idx_num_1.is_some());
        assert!(all[0].idx_ts_1.is_some());
    }

    // TC-V050-25: quick_capture (dry_run + write), update_record, delete_record (soft), restore_record
    let (is_err, qc_dry) = proc.call_tool(
        "quick_capture",
        json!({
            "island_id": "public_island",
            "entity": "entry",
            "text": "Coffee 35",
            "dry_run": true
        }),
    );
    assert!(!is_err, "quick_capture dry_run failed: {qc_dry}");
    assert_eq!(qc_dry["dry_run"], true);
    assert_eq!(qc_dry["valid"], true);

    let (is_err, qc_real) = proc.call_tool(
        "quick_capture",
        json!({
            "island_id": "public_island",
            "entity": "entry",
            "text": "Lunch Ramen 48"
        }),
    );
    assert!(!is_err, "quick_capture write failed: {qc_real}");
    let rec_id = qc_real["record_id"].as_str().unwrap().to_string();

    let (is_err, upd) = proc.call_tool(
        "update_record",
        json!({
            "island_id": "public_island",
            "entity": "entry",
            "record_id": rec_id,
            "fields": { "amount": 52, "note": "extra egg" }
        }),
    );
    assert!(!is_err, "update_record failed: {upd}");

    let (is_err, del) = proc.call_tool(
        "delete_record",
        json!({
            "island_id": "public_island",
            "entity": "entry",
            "record_id": rec_id
        }),
    );
    assert!(!is_err, "delete_record failed: {del}");
    assert_eq!(del["soft_deleted"], true);
    let _ = proc.finish();

    let st = HolmStorage::open(&db_path).unwrap();
    let active_filter = RecordFilter {
        include_deleted: false,
        ..RecordFilter::default()
    };
    let active_after_del = st
        .list_records("public_island", "entry", Some(&active_filter))
        .unwrap();
    assert!(!active_after_del.iter().any(|r| r.record_id == rec_id));

    // Audit row preserves target_id = record_id and entity=<entity> in summary
    let logs = st.list_mcp_audit_logs(Some("public_island"), 50).unwrap();
    let del_audit = logs
        .iter()
        .find(|l| l.tool_name == "delete_record" && l.target_id.as_deref() == Some(rec_id.as_str()))
        .expect("delete_record audit entry");
    assert!(del_audit.summary.contains("entity=entry"));

    let oplog_before = st.list_oplog("public_island", true).unwrap().len();
    st.restore_record("public_island", "entry", &rec_id, 1_766_200_500_000)
        .expect("restore_record");
    let oplog_after = st.list_oplog("public_island", true).unwrap();
    assert_eq!(oplog_after.len(), oplog_before + 1);
    assert_eq!(oplog_after.last().unwrap().op_kind, op_kind::RECORD_UPSERT);

    let restored = st
        .get_record("public_island", "entry", &rec_id)
        .unwrap()
        .expect("restored record exists");
    assert!(restored.deleted_at.is_none());
    assert_eq!(restored.idx_num_1, Some(52.0));
    assert_eq!(restored.payload.get("note"), Some(&json!("extra egg")));
}

#[test]
fn tc_v050_43_audit_log_rolling_cap_and_zero_oplog_pollution() {
    let dir = TempDir::new("tc43");
    let db_path = create_test_db(dir.path());
    let st = HolmStorage::open(&db_path).expect("open db");

    let oplog_before = st.list_oplog("public_island", false).unwrap().len();
    st.set_mcp_island_permission("public_island", true, true, true, 1_766_200_000_000, None)
        .expect("update perms");

    for i in 0..(MAX_MCP_AUDIT_LOG_ROWS + 50) {
        st.append_mcp_audit_log(NewMcpAuditLogEntry {
            ts_ms: 1_766_200_000_000 + i,
            client_name: "roll-test",
            tool_name: "list_islands",
            island_id: if i % 2 == 0 {
                None
            } else {
                Some("public_island")
            },
            target_id: None,
            action_kind: "read",
            before_rev_id: None,
            after_rev_id: None,
            status: "ok",
            summary: &format!("seq={i}"),
            error_code: None,
        })
        .expect("append audit");
    }

    // Zero oplog writes from local v6 permission & audit tables
    let oplog_after = st.list_oplog("public_island", false).unwrap().len();
    assert_eq!(
        oplog_after, oplog_before,
        "v6 local tables must produce oplog +0"
    );

    let rows = st
        .list_mcp_audit_logs(None, MAX_MCP_AUDIT_LOG_ROWS as u32)
        .unwrap();
    assert_eq!(rows.len() as i64, MAX_MCP_AUDIT_LOG_ROWS);
    assert_eq!(
        rows.first().unwrap().summary,
        format!("seq={}", MAX_MCP_AUDIT_LOG_ROWS + 49)
    );
    assert_eq!(rows.last().unwrap().summary, "seq=50");
}
