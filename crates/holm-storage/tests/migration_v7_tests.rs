use std::collections::BTreeMap;

use holm_storage::{
    BatchMutationOp, HolmStorage, IndexSlotBinding, NewAgentMessage, ATTACHMENT_GC_GRACE_MS,
    SCHEMA_DDL, SCHEMA_V2_DDL, SCHEMA_V3_DDL, SCHEMA_V4_DDL, SCHEMA_V5_DDL, SCHEMA_V6_DDL,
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

fn minimal_jpeg() -> Vec<u8> {
    vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0xFF, 0xD9,
    ]
}

fn create_legacy_db(path: &std::path::Path, target_version: i64) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    conn.execute_batch(SCHEMA_DDL).unwrap();
    conn.execute_batch(
        "ALTER TABLE records ADD COLUMN deleted_hlc TEXT;
         ALTER TABLE revisions ADD COLUMN hlc_ts TEXT;
         ALTER TABLE revisions ADD COLUMN device_id TEXT;
         ALTER TABLE revisions ADD COLUMN rollback_target_rev_id TEXT;",
    )
    .unwrap();
    conn.execute_batch(SCHEMA_V2_DDL).unwrap();
    conn.execute_batch(SCHEMA_V3_DDL).unwrap();
    conn.execute_batch(SCHEMA_V4_DDL).unwrap();
    if target_version >= 5 {
        conn.execute_batch("ALTER TABLE islands ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;")
            .unwrap();
        conn.execute_batch(SCHEMA_V5_DDL).unwrap();
    }
    if target_version >= 6 {
        conn.execute_batch(SCHEMA_V6_DDL).unwrap();
    }
    conn.execute(
        "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at)
         VALUES ('legacy_island', 'Legacy Island', 'rev_1', 100, 200)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at, hlc_ts, device_id)
         VALUES ('rev_1', 'legacy_island', NULL, 1, '{}', NULL, 'init', 100, '0000000000000100-0000-dev', 'dev')",
        [],
    )
    .unwrap();
    conn.execute_batch(&format!("PRAGMA user_version = {target_version};"))
        .unwrap();
}

#[test]
fn migrates_v4_v5_v6_to_v7_smoothly_with_zero_oplog_writes() {
    assert_eq!(SCHEMA_VERSION, 7);
    for from_ver in [4_i64, 5, 6] {
        let dir = temp_dir(&format!("holm-mig-v{from_ver}-v7"));
        let db_path = dir.join("holm.sqlite");
        create_legacy_db(&db_path, from_ver);

        let storage = HolmStorage::open(&db_path).unwrap();
        let islands = storage.list_islands().unwrap();
        assert_eq!(islands.len(), 1);
        assert_eq!(islands[0].island_id, "legacy_island");
        assert!(storage
            .list_oplog("legacy_island", false)
            .unwrap()
            .is_empty());

        let sess = storage
            .create_agent_session(Some("legacy_island"), "测试会话", 1_000)
            .unwrap();
        let _msg = storage
            .append_agent_message(NewAgentMessage {
                session_id: &sess.session_id,
                role: "user",
                content_text: "你好",
                tool_calls_json: None,
                tool_call_id: None,
                tool_name: None,
                ui_meta_json: None,
                created_at: 1_001,
            })
            .unwrap();
        let _todo = storage
            .create_agent_todo("买豆子", None, Some("legacy_island"), Some(2_000), 1_002)
            .unwrap();
        let _rem = storage
            .create_agent_one_shot_reminder("喝水", Some("legacy_island"), 3_000, 1_003)
            .unwrap();

        // Zero oplog writes from local v7 tables.
        assert!(storage
            .list_oplog("legacy_island", false)
            .unwrap()
            .is_empty());
        drop(storage);

        let conn = Connection::open(&db_path).unwrap();
        let ver: i64 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 7);
        for table in [
            "agent_sessions",
            "agent_messages",
            "agent_todos",
            "agent_one_shot_reminders",
        ] {
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    params![table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "expected table {table} after v{from_ver}->v7");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn open_read_only_on_v6_db_guards_all_local_v7_reads() {
    let dir = temp_dir("holm-ro-v6");
    let db_path = dir.join("holm.sqlite");
    create_legacy_db(&db_path, 6);

    let ro = HolmStorage::open_read_only(&db_path).unwrap();
    assert!(ro.get_active_agent_session(None).unwrap().is_none());
    assert!(ro
        .get_active_agent_session(Some("legacy_island"))
        .unwrap()
        .is_none());
    assert!(ro.get_agent_session("missing").unwrap().is_none());
    assert!(ro.list_agent_sessions(None, 10).unwrap().is_empty());
    assert!(ro.list_agent_messages("missing").unwrap().is_empty());
    assert!(ro.get_agent_todo("missing").unwrap().is_none());
    assert!(ro
        .list_agent_todos(Some("all"), None, 10)
        .unwrap()
        .is_empty());
    assert!(ro.get_agent_one_shot_reminder("missing").unwrap().is_none());
    assert!(ro
        .list_agent_one_shot_reminders(Some("all"), None)
        .unwrap()
        .is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delete_island_both_paths_cascade_v7_sessions_and_null_todos_and_reminders() {
    // Path 1: delete_island_with_orphans
    let s1 = HolmStorage::open_in_memory().unwrap();
    s1.create_island("isl_a", "A", "{}", "init", 100).unwrap();
    let sess = s1
        .create_agent_session(Some("isl_a"), "A chat", 200)
        .unwrap();
    s1.append_agent_message(NewAgentMessage {
        session_id: &sess.session_id,
        role: "user",
        content_text: "hi",
        tool_calls_json: None,
        tool_call_id: None,
        tool_name: None,
        ui_meta_json: None,
        created_at: 201,
    })
    .unwrap();
    let todo = s1
        .create_agent_todo("keep me", None, Some("isl_a"), None, 202)
        .unwrap();
    let rem = s1
        .create_agent_one_shot_reminder("remind me", Some("isl_a"), 5_000, 203)
        .unwrap();

    let oplog_before = s1.list_oplog("isl_a", false).unwrap().len();
    let out = s1.delete_island_with_orphans("isl_a", 300).unwrap();
    assert!(out.deleted);
    assert!(s1.get_agent_session(&sess.session_id).unwrap().is_none());
    assert!(s1.list_agent_messages(&sess.session_id).unwrap().is_empty());
    assert_eq!(
        s1.get_agent_todo(&todo.todo_id).unwrap().unwrap().island_id,
        None
    );
    assert_eq!(
        s1.get_agent_one_shot_reminder(&rem.reminder_id)
            .unwrap()
            .unwrap()
            .island_id,
        None
    );
    // Only the single island_delete tombstone was appended to oplog.
    assert_eq!(
        s1.list_oplog("isl_a", false).unwrap().len(),
        oplog_before + 1
    );

    // Path 2: sync::delete_island_rows_with_orphans
    let s2 = HolmStorage::open_in_memory().unwrap();
    s2.create_island("isl_b", "B", "{}", "init", 100).unwrap();
    let sess2 = s2
        .create_agent_session(Some("isl_b"), "B chat", 200)
        .unwrap();
    s2.append_agent_message(NewAgentMessage {
        session_id: &sess2.session_id,
        role: "user",
        content_text: "hello",
        tool_calls_json: None,
        tool_call_id: None,
        tool_name: None,
        ui_meta_json: None,
        created_at: 201,
    })
    .unwrap();
    let todo2 = s2
        .create_agent_todo("keep me too", None, Some("isl_b"), None, 202)
        .unwrap();
    let rem2 = s2
        .create_agent_one_shot_reminder("remind me too", Some("isl_b"), 5_000, 203)
        .unwrap();

    let out2: holm_storage::DeleteIslandOutcome = s2
        .sync_transaction::<_, holm_storage::StorageError, _>(|tx| {
            tx.delete_island_rows_with_orphans("isl_b")
        })
        .unwrap();
    assert!(out2.deleted);
    assert!(s2.get_agent_session(&sess2.session_id).unwrap().is_none());
    assert!(s2
        .list_agent_messages(&sess2.session_id)
        .unwrap()
        .is_empty());
    assert_eq!(
        s2.get_agent_todo(&todo2.todo_id)
            .unwrap()
            .unwrap()
            .island_id,
        None
    );
    assert_eq!(
        s2.get_agent_one_shot_reminder(&rem2.reminder_id)
            .unwrap()
            .unwrap()
            .island_id,
        None
    );
}

#[test]
fn gc_protects_unbound_attachments_referenced_in_agent_messages() {
    let dir = temp_dir("holm-agent-gc");
    let db_path = dir.join("holm.sqlite");
    let storage = HolmStorage::open(&db_path).unwrap();
    let root = storage.attachments_root().unwrap().to_path_buf();

    let img = minimal_jpeg();
    let t0 = 1_700_000_000_000_i64;
    let meta = storage
        .store_media_attachment_files(&root, &img, &img, 100, 100, t0)
        .unwrap();
    let sess = storage
        .create_agent_session(None, "photo chat", t0)
        .unwrap();

    // Base64 URI in ui_meta_json must be rejected.
    let err = storage
        .append_agent_message(NewAgentMessage {
            session_id: &sess.session_id,
            role: "user",
            content_text: "bad",
            tool_calls_json: None,
            tool_call_id: None,
            tool_name: None,
            ui_meta_json: Some(r#"{"img":"data:image/jpeg;base64,AAAA"}"#),
            created_at: t0 + 1,
        })
        .unwrap_err();
    assert!(err.to_string().contains("base64"));

    // Reference only the 64-hex attachment_id in ui_meta_json (not bound to any record).
    let meta_json = json!({ "attachment_id": meta.attachment_id }).to_string();
    storage
        .append_agent_message(NewAgentMessage {
            session_id: &sess.session_id,
            role: "user",
            content_text: "这是什么饮品",
            tool_calls_json: None,
            tool_call_id: None,
            tool_name: None,
            ui_meta_json: Some(&meta_json),
            created_at: t0 + 2,
        })
        .unwrap();

    // Advance past 7-day grace period: active session protects the attachment.
    let after_grace = t0 + ATTACHMENT_GC_GRACE_MS + 10_000;
    let report_protected = storage
        .gc_orphan_attachments(&root, after_grace, ATTACHMENT_GC_GRACE_MS)
        .unwrap();
    assert_eq!(report_protected.removed_metadata, 0);
    assert!(storage
        .get_media_attachment(&meta.attachment_id)
        .unwrap()
        .is_some());

    // Delete session and run GC again: now the unreferenced image is safely collected.
    assert!(storage.delete_agent_session(&sess.session_id).unwrap());
    let report_collected = storage
        .gc_orphan_attachments(&root, after_grace, ATTACHMENT_GC_GRACE_MS)
        .unwrap();
    assert_eq!(report_collected.removed_metadata, 1);
    assert!(storage
        .get_media_attachment(&meta.attachment_id)
        .unwrap()
        .is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn apply_and_undo_mixed_batch_mutations_tx() {
    let storage = HolmStorage::open_in_memory().unwrap();
    let binding = IndexSlotBinding {
        text_1: Some("title".to_string()),
        num_1: Some("amount".to_string()),
        ts_1: Some("ts".to_string()),
    };
    let mut r1_fields = BTreeMap::new();
    r1_fields.insert("title".to_string(), json!("Old"));
    r1_fields.insert("amount".to_string(), json!(10));
    let r1 = storage
        .insert_record("isl", "item", 1, r1_fields, &binding, 100)
        .unwrap();
    let mut r2_fields = BTreeMap::new();
    r2_fields.insert("title".to_string(), json!("RemoveMe"));
    let r2 = storage
        .insert_record("isl", "item", 1, r2_fields, &binding, 101)
        .unwrap();

    let mut create_fields = BTreeMap::new();
    create_fields.insert("title".to_string(), json!("NewItem"));
    let mut update_fields = BTreeMap::new();
    update_fields.insert("title".to_string(), json!("Updated"));
    update_fields.insert("amount".to_string(), json!(99));

    let outcome = storage
        .apply_batch_mutations_tx(
            &[
                BatchMutationOp::Create {
                    island_id: "isl".to_string(),
                    entity: "item".to_string(),
                    schema_rev: 1,
                    fields: create_fields,
                    binding: binding.clone(),
                },
                BatchMutationOp::Update {
                    island_id: "isl".to_string(),
                    entity: "item".to_string(),
                    record_id: r1.record_id.clone(),
                    schema_rev: 1,
                    fields: update_fields,
                    binding: binding.clone(),
                },
                BatchMutationOp::Delete {
                    island_id: "isl".to_string(),
                    entity: "item".to_string(),
                    record_id: r2.record_id.clone(),
                },
            ],
            200,
        )
        .unwrap();
    assert_eq!(outcome.created_ids.len(), 1);
    assert_eq!(outcome.updated_ids, vec![r1.record_id.clone()]);
    assert_eq!(outcome.deleted_ids, vec![r2.record_id.clone()]);
    assert_eq!(
        storage
            .get_record("isl", "item", &r1.record_id)
            .unwrap()
            .unwrap()
            .payload
            .get("title"),
        Some(&json!("Updated"))
    );
    assert!(storage
        .get_record("isl", "item", &r2.record_id)
        .unwrap()
        .is_none());

    let reverted = storage
        .undo_batch_mutations_tx(&outcome.undo_entries, 300)
        .unwrap();
    assert_eq!(reverted, 3);
    assert!(storage
        .get_record("isl", "item", &outcome.created_ids[0])
        .unwrap()
        .is_none());
    assert_eq!(
        storage
            .get_record("isl", "item", &r1.record_id)
            .unwrap()
            .unwrap()
            .payload
            .get("title"),
        Some(&json!("Old"))
    );
    assert!(storage
        .get_record("isl", "item", &r2.record_id)
        .unwrap()
        .is_some());
}
