use std::collections::BTreeMap;

use holm_storage::{
    op_kind, CrossIslandCapability, HolmStorage, IndexSlotBinding, IslandReminderPrefs,
    NewMcpAuditLogEntry, ReminderFireLogEntry, MAX_MCP_AUDIT_LOG_ROWS, SCHEMA_DDL, SCHEMA_VERSION,
};
use rusqlite::{params, Connection};
use serde_json::json;

fn make_temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "holm-v6-test-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn upgrade_v1_to_v6_preserves_data_and_sets_user_version_6() {
    let dir = make_temp_dir("v1-to-v6");
    let db_path = dir.join("legacy.db");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(SCHEMA_DDL).unwrap();
        conn.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at)
             VALUES ('legacy_island', '旧岛', 'rev_1', 100, 200)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at)
             VALUES ('rev_1', 'legacy_island', NULL, 1, '{}', NULL, 'init', 100)",
            [],
        )
        .unwrap();
        conn.execute_batch("PRAGMA user_version = 0;").unwrap();
    }

    let storage = HolmStorage::open(&db_path).unwrap();
    assert_eq!(SCHEMA_VERSION, 6);
    let islands = storage.list_islands().unwrap();
    assert_eq!(islands.len(), 1);
    assert_eq!(islands[0].island_id, "legacy_island");

    // Re-open read-only and verify user_version = 6 and all v6 tables exist.
    drop(storage);
    let conn = Connection::open(&db_path).unwrap();
    let ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, 6);
    for table in ["mcp_island_permissions", "mcp_audit_log", "theme_packs"] {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                params![table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "expected table {table}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn local_v6_tables_never_write_oplog_and_trim_audit_log_to_5000() {
    let storage = HolmStorage::open_in_memory().unwrap();
    storage
        .create_island("island_a", "Island A", "{}", "init", 1000)
        .unwrap();

    let oplog_before = storage.list_oplog("island_a", false).unwrap().len();

    // Permissions default least-privilege
    let def_perm = storage.get_mcp_island_permission("island_a").unwrap();
    assert!(def_perm.can_read);
    assert!(!def_perm.can_write_data);
    assert!(!def_perm.can_shape_island);

    storage
        .set_mcp_island_permission("island_a", true, true, false, 1100, Some("trusted"))
        .unwrap();
    let perm = storage.get_mcp_island_permission("island_a").unwrap();
    assert!(perm.can_write_data);
    assert!(!perm.can_shape_island);
    assert_eq!(storage.list_mcp_island_permissions().unwrap().len(), 1);

    // Theme pack CRUD
    storage
        .upsert_theme_pack(
            "kyoto_matcha",
            "京都抹茶",
            "Kyoto Matcha",
            "Holm",
            "{}",
            1200,
        )
        .unwrap();
    assert_eq!(storage.list_theme_packs().unwrap().len(), 1);
    assert!(storage.get_theme_pack("kyoto_matcha").unwrap().is_some());
    assert!(storage.delete_theme_pack("kyoto_matcha").unwrap());
    assert!(storage.get_theme_pack("kyoto_matcha").unwrap().is_none());

    // Audit log rolling cap: insert 5,050 rows and verify oldest 50 are trimmed.
    for i in 0..5_050i64 {
        storage
            .append_mcp_audit_log(NewMcpAuditLogEntry {
                ts_ms: 10_000 + i,
                client_name: "claude-desktop",
                tool_name: "list_islands",
                island_id: Some("island_a"),
                target_id: None,
                action_kind: "read",
                before_rev_id: None,
                after_rev_id: None,
                status: "ok",
                summary: &format!("entry-{i}"),
                error_code: None,
            })
            .unwrap();
    }
    let logs = storage
        .list_mcp_audit_logs(None, MAX_MCP_AUDIT_LOG_ROWS as u32)
        .unwrap();
    assert_eq!(logs.len() as i64, MAX_MCP_AUDIT_LOG_ROWS);
    assert_eq!(logs[0].summary, "entry-5049");
    assert_eq!(logs.last().unwrap().summary, "entry-50");

    // Strictly 0 oplog writes across all v6 mutations.
    let oplog_after = storage.list_oplog("island_a", false).unwrap().len();
    assert_eq!(oplog_after, oplog_before);
}

#[test]
fn restore_record_clears_tombstone_writes_upsert_oplog_and_handles_gc_attachments() {
    let storage = HolmStorage::open_in_memory().unwrap();
    storage
        .create_island("notes", "Notes", "{}", "init", 1000)
        .unwrap();

    let mut payload = BTreeMap::new();
    payload.insert("title".to_string(), json!("Hello"));
    payload.insert(
        "photo".to_string(),
        json!("deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef"),
    );

    let binding = IndexSlotBinding::default();
    let rec = storage
        .insert_record("notes", "entry", 1, payload, &binding, 1100)
        .unwrap();
    let hlc_insert = rec.hlc_ts.clone();

    storage
        .soft_delete_record("notes", "entry", &rec.record_id, 1200)
        .unwrap();
    assert!(storage
        .get_record("notes", "entry", &rec.record_id)
        .unwrap()
        .is_none());

    // Restore succeeds even though the referenced 64-hex attachment is missing on disk / GC'd.
    storage
        .restore_record("notes", "entry", &rec.record_id, 1300)
        .unwrap();

    let restored = storage
        .get_record("notes", "entry", &rec.record_id)
        .unwrap()
        .expect("record must be active after restore");
    assert!(restored.deleted_at.is_none());
    assert!(restored.hlc_ts > hlc_insert);
    assert_eq!(restored.payload.get("title"), Some(&json!("Hello")));

    let oplog = storage.list_oplog("notes", false).unwrap();
    let last = oplog.last().unwrap();
    assert_eq!(last.op_kind, op_kind::RECORD_UPSERT);
    let op_json: serde_json::Value = serde_json::from_str(&last.payload_json).unwrap();
    assert_eq!(op_json["record_id"], rec.record_id);
    assert_eq!(op_json["changed_fields"]["title"], "Hello");

    // Restoring an active record returns RecordNotFound.
    assert!(storage
        .restore_record("notes", "entry", &rec.record_id, 1400)
        .is_err());
}

#[test]
fn delete_island_cascades_v4_v5_v6_and_preserves_shared_attachment() {
    let dir = make_temp_dir("cascade-v6");
    let db_path = dir.join("holm.db");
    let storage = HolmStorage::open(&db_path).unwrap();

    storage
        .create_island("island_del", "Delete Me", "{}", "init", 1000)
        .unwrap();
    storage
        .create_island("island_keep", "Keep Me", "{}", "init", 1000)
        .unwrap();

    // v4 rows
    storage
        .set_cross_island_grant(
            "island_del",
            "island_keep",
            CrossIslandCapability::WriteRecord,
            true,
            Some("note"),
            1050,
        )
        .unwrap();
    storage
        .record_reminder_fire(&ReminderFireLogEntry {
            dedup_key: "island_del:rem_1:2026-12-21".to_string(),
            island_id: "island_del".to_string(),
            reminder_id: "rem_1".to_string(),
            fired_at: 1060,
            window_bucket: "2026-12-21".to_string(),
        })
        .unwrap();
    storage
        .upsert_island_reminder_prefs(&IslandReminderPrefs {
            scope_id: "island_del".to_string(),
            enabled: true,
            quiet_start_min: None,
            quiet_end_min: None,
            updated_at: 1070,
        })
        .unwrap();

    // v5 media: one exclusive, one shared with island_keep
    let shared_bytes = b"\x89PNG\r\n\x1a\nshared-image-bytes";
    let exclusive_bytes = b"\x89PNG\r\n\x1a\nexclusive-image-bytes";
    let thumb_jpeg =
        b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00\xFF\xD9";
    let shared_att = storage
        .store_media_attachment_files(&dir, shared_bytes, thumb_jpeg, 10, 10, 1080)
        .unwrap();
    let exclusive_att = storage
        .store_media_attachment_files(&dir, exclusive_bytes, thumb_jpeg, 10, 10, 1080)
        .unwrap();
    storage
        .bind_attachment_ref(
            "island_del",
            "note",
            "r1",
            "photo",
            &exclusive_att.attachment_id,
            1090,
        )
        .unwrap();
    storage
        .bind_attachment_ref(
            "island_del",
            "note",
            "r2",
            "photo",
            &shared_att.attachment_id,
            1090,
        )
        .unwrap();
    storage
        .bind_attachment_ref(
            "island_keep",
            "note",
            "r3",
            "photo",
            &shared_att.attachment_id,
            1090,
        )
        .unwrap();

    // v6 rows
    storage
        .set_mcp_island_permission("island_del", true, true, true, 1100, None)
        .unwrap();
    storage
        .append_mcp_audit_log(NewMcpAuditLogEntry {
            ts_ms: 1110,
            client_name: "cursor",
            tool_name: "patch_island",
            island_id: Some("island_del"),
            target_id: None,
            action_kind: "shape_island",
            before_rev_id: Some("r1"),
            after_rev_id: Some("r2"),
            status: "ok",
            summary: "ok",
            error_code: None,
        })
        .unwrap();

    let outcome = storage
        .delete_island_with_orphans("island_del", 2000)
        .unwrap();
    assert!(outcome.deleted);
    assert!(outcome
        .orphan_paths
        .iter()
        .any(|p| p.contains(&exclusive_att.attachment_id)));
    assert!(!outcome
        .orphan_paths
        .iter()
        .any(|p| p.contains(&shared_att.attachment_id)));

    // Verify v6 tables cleared for island_del and shared attachment still exists.
    assert!(storage.list_mcp_island_permissions().unwrap().is_empty());
    assert!(storage
        .list_mcp_audit_logs(Some("island_del"), 10)
        .unwrap()
        .is_empty());
    assert!(storage
        .get_media_attachment(&shared_att.attachment_id)
        .unwrap()
        .is_some());
    assert!(storage
        .get_media_attachment(&exclusive_att.attachment_id)
        .unwrap()
        .is_none());

    // Foreign key check via direct connection.
    drop(storage);
    let conn = Connection::open(&db_path).unwrap();
    let fk_issues: i64 = conn
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check;", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(fk_issues, 0);

    // Also verify SyncTx::delete_island_rows_with_orphans cascades v6 tables.
    let storage2 = HolmStorage::open(&db_path).unwrap();
    storage2
        .set_mcp_island_permission("island_keep", true, false, false, 2100, None)
        .unwrap();
    storage2
        .append_mcp_audit_log(NewMcpAuditLogEntry {
            ts_ms: 2110,
            client_name: "codex",
            tool_name: "add_record",
            island_id: Some("island_keep"),
            target_id: None,
            action_kind: "write_data",
            before_rev_id: None,
            after_rev_id: None,
            status: "ok",
            summary: "ok",
            error_code: None,
        })
        .unwrap();
    let sync_outcome = storage2
        .sync_transaction::<_, holm_storage::StorageError, _>(|tx| {
            let outcome = tx.delete_island_rows_with_orphans("island_keep")?;
            Ok(outcome)
        })
        .unwrap();
    assert!(sync_outcome.deleted);
    assert!(storage2.list_mcp_island_permissions().unwrap().is_empty());
    assert!(storage2
        .list_mcp_audit_logs(Some("island_keep"), 10)
        .unwrap()
        .is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
