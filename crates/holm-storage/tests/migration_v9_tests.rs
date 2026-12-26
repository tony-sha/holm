use std::collections::BTreeMap;

use holm_storage::{
    HolmStorage, IndexSlotBinding, NewMcpAuditLogEntry, NewMcpPanelRequest,
    MAX_MCP_PANEL_PAYLOAD_BYTES, MAX_MCP_PANEL_RESPONSE_BYTES, MAX_PENDING_MCP_PANEL_REQUESTS,
    MAX_RESOLVED_MCP_PANEL_REQUESTS, MCP_PANEL_QUEUE_FULL_PREFIX, SCHEMA_DDL, SCHEMA_V2_DDL,
    SCHEMA_V3_DDL, SCHEMA_V4_DDL, SCHEMA_V5_DDL, SCHEMA_V6_DDL, SCHEMA_V7_DDL, SCHEMA_V8_DDL,
    SCHEMA_VERSION,
};
use rusqlite::{params, Connection};
use serde_json::json;

fn temp_dir(prefix: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "{prefix}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn create_v8_db(path: &std::path::Path) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    conn.execute_batch(SCHEMA_DDL).unwrap();
    conn.execute_batch(
        "ALTER TABLE records ADD COLUMN deleted_hlc TEXT;
         ALTER TABLE revisions ADD COLUMN hlc_ts TEXT;
         ALTER TABLE revisions ADD COLUMN device_id TEXT;
         ALTER TABLE revisions ADD COLUMN rollback_target_rev_id TEXT;
         ALTER TABLE islands ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;",
    )
    .unwrap();
    conn.execute_batch(SCHEMA_V2_DDL).unwrap();
    conn.execute_batch(SCHEMA_V3_DDL).unwrap();
    conn.execute_batch(SCHEMA_V4_DDL).unwrap();
    conn.execute_batch(SCHEMA_V5_DDL).unwrap();
    conn.execute_batch(SCHEMA_V6_DDL).unwrap();
    conn.execute_batch(SCHEMA_V7_DDL).unwrap();
    conn.execute_batch(SCHEMA_V8_DDL).unwrap();
    conn.execute(
        "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at)
         VALUES ('legacy_v8', 'Legacy V8', 'rev_1', 100, 200)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at, hlc_ts, device_id)
         VALUES ('rev_1', 'legacy_v8', NULL, 1, '{}', NULL, 'init', 100, '0000000000000100-0000-dev', 'dev')",
        [],
    )
    .unwrap();
    conn.execute_batch("PRAGMA user_version = 8;").unwrap();
}

#[test]
fn v8_to_v9_migration_is_idempotent_zero_oplog_and_readonly_safe_on_v8() {
    assert_eq!(SCHEMA_VERSION, 9);
    let dir = temp_dir("holm-mig-v8-v9");
    let db_path = dir.join("holm.sqlite");
    create_v8_db(&db_path);

    // 1. Legacy v8 opened read-only must not migrate and must return None/empty safely.
    {
        let ro = HolmStorage::open_read_only(&db_path).unwrap();
        assert!(ro.get_mcp_panel_request("missing").unwrap().is_none());
        assert!(ro
            .list_pending_mcp_panel_requests(1_000)
            .unwrap()
            .is_empty());
        let wm = ro.get_content_change_watermark().unwrap();
        assert_eq!(wm, "0:1:200:0:0:1:1");
    }
    {
        let conn = Connection::open(&db_path).unwrap();
        let ver: i64 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 8, "open_read_only must not advance user_version");
    }

    // 2. RW open migrates v8 -> v9 cleanly with zero oplog writes.
    {
        let storage = HolmStorage::open(&db_path).unwrap();
        assert!(storage.list_oplog("legacy_v8", false).unwrap().is_empty());
        assert_eq!(storage.list_islands().unwrap().len(), 1);
    }
    // Re-open idempotently.
    {
        let storage = HolmStorage::open(&db_path).unwrap();
        assert!(storage.list_oplog("legacy_v8", false).unwrap().is_empty());
    }
    {
        let conn = Connection::open(&db_path).unwrap();
        let ver: i64 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 9);
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                params!["mcp_panel_requests"],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(exists, 1);
        let fk_issues: i64 = conn
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check;", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(fk_issues, 0);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_panel_requests_fifo_anti_replay_bounds_retention_and_zero_oplog() {
    let storage = HolmStorage::open_in_memory().unwrap();
    storage
        .create_island("isl_1", "Island 1", "{}", "init", 1_000)
        .unwrap();
    let oplog_before = storage.list_oplog("isl_1", false).unwrap().len();

    // Payload cap (128 KiB) & response cap (64 KiB).
    let oversized_payload = "x".repeat(MAX_MCP_PANEL_PAYLOAD_BYTES + 1);
    assert!(storage
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: None,
            client_name: "codex",
            panel_kind: "approval",
            title: "Too big",
            summary: "",
            island_id: Some("isl_1"),
            payload_json: &oversized_payload,
            created_at_ms: 2_000,
            expires_at_ms: 10_000,
        })
        .is_err());

    // FIFO insert & resolve anti-replay.
    let r1 = storage
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: None,
            client_name: "claude-code",
            panel_kind: "approval",
            title: "First",
            summary: "Summary 1",
            island_id: Some("isl_1"),
            payload_json: r#"{"schema_version":1}"#,
            created_at_ms: 2_000,
            expires_at_ms: 20_000,
        })
        .unwrap();
    let r2 = storage
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: None,
            client_name: "codex",
            panel_kind: "form",
            title: "Second",
            summary: "Summary 2",
            island_id: None,
            payload_json: r#"{"schema_version":1}"#,
            created_at_ms: 2_500,
            expires_at_ms: 25_000,
        })
        .unwrap();

    let pending = storage.list_pending_mcp_panel_requests(3_000).unwrap();
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0].request_id, r1.request_id);
    assert_eq!(pending[1].request_id, r2.request_id);

    // Oversized response rejected without altering row.
    let oversized_resp = "y".repeat(MAX_MCP_PANEL_RESPONSE_BYTES + 1);
    assert!(storage
        .resolve_mcp_panel_request(&r1.request_id, "submitted", Some(&oversized_resp), 3_100)
        .is_err());
    assert_eq!(
        storage
            .get_mcp_panel_request(&r1.request_id)
            .unwrap()
            .unwrap()
            .status,
        "pending"
    );

    // First resolve succeeds, second replay returns Ok(false) and preserves first response.
    assert!(storage
        .resolve_mcp_panel_request(
            &r1.request_id,
            "submitted",
            Some(r#"{"action_id":"approve"}"#),
            3_200,
        )
        .unwrap());
    assert!(!storage
        .resolve_mcp_panel_request(
            &r1.request_id,
            "cancelled",
            Some(r#"{"reason":"replay"}"#),
            3_300,
        )
        .unwrap());
    let fetched = storage
        .get_mcp_panel_request(&r1.request_id)
        .unwrap()
        .unwrap();
    assert_eq!(fetched.status, "submitted");
    assert_eq!(
        fetched.response_json.as_deref(),
        Some(r#"{"action_id":"approve"}"#)
    );
    assert_eq!(fetched.resolved_at_ms, Some(3_200));

    // Expire stale pending row r2.
    assert_eq!(storage.expire_stale_mcp_panel_requests(30_000).unwrap(), 1);
    assert_eq!(
        storage
            .get_mcp_panel_request(&r2.request_id)
            .unwrap()
            .unwrap()
            .status,
        "timed_out"
    );

    // Enforce 16 concurrent pending limit, and verify stale rows expire before cap check.
    for i in 0..MAX_PENDING_MCP_PANEL_REQUESTS {
        storage
            .insert_mcp_panel_request(NewMcpPanelRequest {
                request_id: None,
                client_name: "codex",
                panel_kind: "decision",
                title: &format!("Pending {i}"),
                summary: "",
                island_id: None,
                payload_json: "{}",
                created_at_ms: 40_000 + i,
                expires_at_ms: 50_000,
            })
            .unwrap();
    }
    let full_err = storage
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: None,
            client_name: "codex",
            panel_kind: "decision",
            title: "Overflow",
            summary: "",
            island_id: None,
            payload_json: "{}",
            created_at_ms: 45_000,
            expires_at_ms: 55_000,
        })
        .unwrap_err();
    assert!(
        full_err.to_string().contains(MCP_PANEL_QUEUE_FULL_PREFIX),
        "unexpected error: {full_err}"
    );

    // At t = 50_001 the 16 stale rows auto-expire inside insert_mcp_panel_request so insert succeeds!
    let fresh = storage
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: None,
            client_name: "codex",
            panel_kind: "decision",
            title: "After expiry",
            summary: "",
            island_id: None,
            payload_json: "{}",
            created_at_ms: 50_001,
            expires_at_ms: 60_001,
        })
        .unwrap();
    assert!(storage
        .resolve_mcp_panel_request(&fresh.request_id, "cancelled", None, 50_002)
        .unwrap());

    // Rolling retention cap: create and resolve 515 rows -> only 500 resolved remain.
    for i in 0..515_i64 {
        let row = storage
            .insert_mcp_panel_request(NewMcpPanelRequest {
                request_id: None,
                client_name: "codex",
                panel_kind: "approval",
                title: &format!("Hist {i}"),
                summary: "",
                island_id: None,
                payload_json: "{}",
                created_at_ms: 100_000 + i * 2,
                expires_at_ms: 200_000 + i * 2,
            })
            .unwrap();
        assert!(storage
            .resolve_mcp_panel_request(&row.request_id, "submitted", Some("{}"), 100_001 + i * 2)
            .unwrap());
    }
    // Confirm strictly 0 oplog writes across all panel mutations.
    assert_eq!(
        storage.list_oplog("isl_1", false).unwrap().len(),
        oplog_before
    );
    // Confirm the earliest resolved row (`r1`) was pruned and newest remains.
    assert!(storage
        .get_mcp_panel_request(&r1.request_id)
        .unwrap()
        .is_none());
    assert_eq!(MAX_RESOLVED_MCP_PANEL_REQUESTS, 500);
}

#[test]
fn content_change_watermark_ignores_local_panel_and_audit_writes_but_detects_content_mutations() {
    let storage = HolmStorage::open_in_memory().unwrap();
    storage
        .create_island("isl_wm", "Watermark", "{}", "init", 1_000)
        .unwrap();

    let wm0 = storage.get_content_change_watermark().unwrap();

    // Local-only panel + audit mutations MUST NOT change content watermark.
    let req = storage
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: None,
            client_name: "claude-code",
            panel_kind: "approval",
            title: "Approve",
            summary: "",
            island_id: Some("isl_wm"),
            payload_json: "{}",
            created_at_ms: 2_000,
            expires_at_ms: 20_000,
        })
        .unwrap();
    assert_eq!(storage.get_content_change_watermark().unwrap(), wm0);

    storage
        .resolve_mcp_panel_request(&req.request_id, "submitted", Some("{}"), 2_100)
        .unwrap();
    assert_eq!(storage.get_content_change_watermark().unwrap(), wm0);

    storage
        .append_mcp_audit_log(NewMcpAuditLogEntry {
            ts_ms: 2_200,
            client_name: "claude-code",
            tool_name: "request_human_decision",
            island_id: Some("isl_wm"),
            target_id: Some(&req.request_id),
            action_kind: "interact",
            before_rev_id: None,
            after_rev_id: None,
            status: "ok",
            summary: "approval: Approve -> submitted",
            error_code: None,
        })
        .unwrap();
    assert_eq!(storage.get_content_change_watermark().unwrap(), wm0);

    // Real content mutation (inserting a record) MUST advance the watermark.
    let mut payload = BTreeMap::new();
    payload.insert("title".to_string(), json!("Hello"));
    storage
        .insert_record(
            "isl_wm",
            "note",
            1,
            payload,
            &IndexSlotBinding::empty(),
            3_000,
        )
        .unwrap();
    let wm1 = storage.get_content_change_watermark().unwrap();
    assert_ne!(wm1, wm0);

    // Revision commit MUST also advance the watermark.
    storage
        .commit_revision(
            "isl_wm",
            Some("Watermark v2"),
            "{}",
            None,
            "update",
            false,
            4_000,
        )
        .unwrap();
    let wm2 = storage.get_content_change_watermark().unwrap();
    assert_ne!(wm2, wm1);
}
