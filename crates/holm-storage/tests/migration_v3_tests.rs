use std::collections::BTreeMap;
use std::path::PathBuf;

use holm_storage::{
    blob_status, op_kind, validate_memory_input, DownloadedBlob, HolmStorage, IndexSlotBinding,
    MemoryCategory, GLOBAL_PREFS_ISLAND_ID, META_MEMORY_SYNC_V2_RESCAN_DONE, SCHEMA_DDL,
    SCHEMA_V2_DDL, SCHEMA_VERSION,
};
use rusqlite::Connection;
use serde_json::{json, Value};

fn temp_db_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "holm_mig_v3_test_{}_{}",
        tag,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir.join("db.sqlite")
}

#[test]
fn v1_empty_and_populated_migrate_losslessly_to_v3() {
    let db_path = temp_db_path("v1_to_v3");
    let raw_ir = r#"{"ir_version":"0.5","meta":{"island_id":"isl_1","name":"旧岛"}}"#;
    let raw_payload = r#"{"title":"咖啡","mg":120,"note":"保留原字节\u2713"}"#;

    {
        let conn = Connection::open(&db_path).expect("open raw sqlite");
        conn.execute_batch(SCHEMA_DDL).expect("apply v1 DDL");
        conn.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at)
             VALUES ('isl_1', '旧岛', 'rev_1', 100, 200, NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at)
             VALUES ('rev_1', 'isl_1', NULL, 1, ?1, NULL, 'init', 100)",
            [raw_ir],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO records (island_id, entity, record_id, schema_rev, payload_json, field_hlcs_json, hlc_ts, created_at, updated_at, deleted_at)
             VALUES ('isl_1', 'drink', 'rec_1', 1, ?1, '{\"mg\":\"0000000000000500-0000-old\"}', '0000000000000500-0000-old', 100, 500, NULL)",
            [raw_payload],
        )
        .unwrap();
    }

    let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_v3")).expect("migrate v1->v3");
    assert_eq!(storage.device_id().unwrap(), "dev_v3");
    assert!(storage.list_shaper_memories(true).unwrap().is_empty());

    // Byte-for-byte preservation of legacy revisions and records.
    let conn = Connection::open(&db_path).unwrap();
    let ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, SCHEMA_VERSION);
    assert_eq!(ver, SCHEMA_VERSION);
    let stored_ir: String = conn
        .query_row(
            "SELECT ir_json FROM revisions WHERE rev_id = 'rev_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored_ir, raw_ir);
    let stored_payload: String = conn
        .query_row(
            "SELECT payload_json FROM records WHERE record_id = 'rec_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored_payload, raw_payload);

    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}

#[test]
fn v2_migrates_losslessly_to_v3_and_seeds_clock_from_memories() {
    let db_path = temp_db_path("v2_to_v3");
    let raw_payload = r#"{"amount":42.5,"memo":"原样保留"}"#;

    {
        let conn = Connection::open(&db_path).expect("open raw v2");
        conn.execute_batch(SCHEMA_DDL).unwrap();
        conn.execute("ALTER TABLE records ADD COLUMN deleted_hlc TEXT", [])
            .unwrap();
        conn.execute("ALTER TABLE revisions ADD COLUMN hlc_ts TEXT", [])
            .unwrap();
        conn.execute("ALTER TABLE revisions ADD COLUMN device_id TEXT", [])
            .unwrap();
        conn.execute(
            "ALTER TABLE revisions ADD COLUMN rollback_target_rev_id TEXT",
            [],
        )
        .unwrap();
        conn.execute_batch(SCHEMA_V2_DDL).unwrap();
        conn.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at)
             VALUES ('ledger', '账本', 'rev_l1', 100, 100, NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at, hlc_ts, device_id)
             VALUES ('rev_l1', 'ledger', NULL, 1, '{}', NULL, 'init', 100, '0000000000000100-0000-dev_a', 'dev_a')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO records (island_id, entity, record_id, schema_rev, payload_json, field_hlcs_json, hlc_ts, created_at, updated_at, deleted_at, deleted_hlc)
             VALUES ('ledger', 'tx', 't1', 1, ?1, '{}', '0000000000000200-0000-dev_a', 100, 200, NULL, NULL)",
            [raw_payload],
        )
        .unwrap();
        conn.execute_batch("PRAGMA user_version = 2;").unwrap();
    }

    // First open migrates v2 -> v3.
    {
        let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_v3")).unwrap();
        let mem = storage
            .upsert_shaper_memory(
                Some("mem_clock_1"),
                MemoryCategory::UnitThreshold,
                "unit.volume",
                "Default water unit ml",
                true,
                9_000,
            )
            .unwrap();
        storage.delete_shaper_memory(&mem.memory_id, 9_500).unwrap();
    }

    // Reopen with lower wall clock: HLC must stay strictly > deleted_hlc (9_500).
    {
        let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_v3")).unwrap();
        let rec = storage
            .insert_record(
                "ledger",
                "tx",
                1,
                BTreeMap::from([("amount".to_string(), json!(10))]),
                &IndexSlotBinding::empty(),
                1_000,
            )
            .unwrap();
        assert!(
            rec.hlc_ts.as_str() > "0000000000009500-0000-dev_v3",
            "expected clock > memory deleted_hlc, got {}",
            rec.hlc_ts
        );
    }

    let conn = Connection::open(&db_path).unwrap();
    let ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, SCHEMA_VERSION);
    let stored_payload: String = conn
        .query_row(
            "SELECT payload_json FROM records WHERE record_id = 't1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored_payload, raw_payload);

    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}

#[test]
fn v3_migration_rolls_back_atomically_on_failure() {
    let db_path = temp_db_path("v3_rollback");

    // Prepare a valid v2 DB with an incompatible pre-existing `shaper_memories` table so the
    // v3 index creation fails inside the migration transaction.
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(SCHEMA_DDL).unwrap();
        conn.execute("ALTER TABLE records ADD COLUMN deleted_hlc TEXT", [])
            .unwrap();
        conn.execute("ALTER TABLE revisions ADD COLUMN hlc_ts TEXT", [])
            .unwrap();
        conn.execute("ALTER TABLE revisions ADD COLUMN device_id TEXT", [])
            .unwrap();
        conn.execute(
            "ALTER TABLE revisions ADD COLUMN rollback_target_rev_id TEXT",
            [],
        )
        .unwrap();
        conn.execute_batch(SCHEMA_V2_DDL).unwrap();
        conn.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at)
             VALUES ('safe', 'Safe', 'r1', 10, 10, NULL)",
            [],
        )
        .unwrap();
        conn.execute("CREATE TABLE shaper_memories (bad_col INTEGER);", [])
            .unwrap();
        conn.execute_batch("PRAGMA user_version = 2;").unwrap();
    }

    let err = HolmStorage::open(&db_path).err();
    assert!(
        err.is_some(),
        "migration must fail on incompatible shaper_memories schema"
    );

    let conn = Connection::open(&db_path).unwrap();
    let ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        ver, 2,
        "PRAGMA user_version must stay 2 after rolled-back migration"
    );
    let island_name: String = conn
        .query_row(
            "SELECT name FROM islands WHERE island_id = 'safe'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(island_name, "Safe");

    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}

#[test]
fn shaper_memory_crud_and_oplog_emission() {
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_mem")).unwrap();

    let created = storage
        .upsert_shaper_memory(
            None,
            MemoryCategory::StyleLayout,
            "layout.columns",
            "Prefer compact 2-column grid layout",
            true,
            1_000,
        )
        .unwrap();
    assert_eq!(created.category, MemoryCategory::StyleLayout);
    assert_eq!(created.key_slug, "layout.columns");
    assert!(created.enabled);
    assert!(created.deleted_at.is_none());

    let updated = storage
        .upsert_shaper_memory(
            Some(&created.memory_id),
            MemoryCategory::StyleLayout,
            "layout.columns",
            "Prefer compact 2-column grid layout",
            false,
            2_000,
        )
        .unwrap();
    assert_eq!(updated.memory_id, created.memory_id);
    assert!(!updated.enabled);
    assert!(storage.list_shaper_memories(false).unwrap().is_empty());
    assert_eq!(storage.list_shaper_memories(true).unwrap().len(), 1);

    storage
        .delete_shaper_memory(&created.memory_id, 3_000)
        .unwrap();
    assert!(storage
        .get_shaper_memory(&created.memory_id)
        .unwrap()
        .is_none());
    let tomb = storage
        .get_shaper_memory_raw(&created.memory_id)
        .unwrap()
        .unwrap();
    assert_eq!(tomb.deleted_at, Some(3_000));
    assert!(tomb.deleted_hlc.is_some());

    // Explicit upsert revives a soft-deleted entry.
    let revived = storage
        .upsert_shaper_memory(
            Some(&created.memory_id),
            MemoryCategory::StyleLayout,
            "layout.columns",
            "Revived compact layout",
            true,
            4_000,
        )
        .unwrap();
    assert!(revived.deleted_at.is_none());
    assert!(revived.deleted_hlc.is_none());
    assert_eq!(storage.list_shaper_memories(false).unwrap().len(), 1);

    let oplog = storage.list_oplog(GLOBAL_PREFS_ISLAND_ID, false).unwrap();
    let kinds: Vec<&str> = oplog.iter().map(|o| o.op_kind.as_str()).collect();
    assert_eq!(
        kinds,
        vec![
            op_kind::MEMORY_UPSERT,
            op_kind::MEMORY_UPSERT,
            op_kind::MEMORY_DELETE,
            op_kind::MEMORY_UPSERT,
        ]
    );
    let first_payload: Value = serde_json::from_str(&oplog[0].payload_json).unwrap();
    assert_eq!(first_payload["is_create"], json!(true));
}

#[test]
fn privacy_guard_blocks_secrets_emails_urls_and_long_numbers_and_allows_valid_prefs() {
    let blocked_samples = [
        "Use key sk-proj1234567890abcdef for formatting",
        "ghp_1234567890abcdefABCDEF",
        "github_pat_11ABCDE1234567890",
        "AKIAIOSFODNN7EXAMPLE",
        "AIzaSyD-1234567890abcdef",
        "xoxb-1234567890-abcdef",
        "-----BEGIN PRIVATE KEY-----",
        "Authorization: Bearer supersecrettoken123",
        "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc",
        "Contact me at alice@example.com",
        "Callback https://api.example.com/hook?api_key=abc123",
        "Callback http://example.com?token=xyz987",
        "Phone 13800138000",
        "Phone 138-0013-8000",
        "Card 4111 1111 1111 1111",
        "Order 12345678",
        "Line one\nLine two",
    ];
    for sample in blocked_samples {
        assert!(
            validate_memory_input("pref.test", sample).is_err(),
            "privacy guard must reject: {sample}"
        );
    }

    // Over 240 Unicode chars must be rejected.
    let too_long: String = "偏".repeat(241);
    assert!(validate_memory_input("pref.len", &too_long).is_err());

    // Valid preferences must pass (including normal numbers, hyphens like task-1, and units).
    let allowed_samples = [
        "Default caffeine unit mg, alert at 300mg",
        "Water goal 2000ml per day",
        "Prefer compact 2-column grid for task-1 style cards",
        "Currency ¥, show 2 decimals",
        "默认双列卡片布局，折线图优先",
    ];
    for sample in allowed_samples {
        assert!(
            validate_memory_input("unit.pref", sample).is_ok(),
            "privacy guard should allow safe pref: {sample}"
        );
    }
}

#[test]
fn open_read_only_reads_without_mutating_and_rejects_writes() {
    let db_path = temp_db_path("read_only");
    {
        let rw = HolmStorage::open_with_node_id(&db_path, Some("dev_rw")).unwrap();
        rw.create_island("isl_ro", "Read Only", "{}", "init", 100)
            .unwrap();
        rw.upsert_shaper_memory(
            Some("mem_ro"),
            MemoryCategory::UnitThreshold,
            "unit.currency",
            "Currency ¥",
            true,
            200,
        )
        .unwrap();
    }

    let ro = HolmStorage::open_read_only(&db_path).expect("open read only");
    assert_eq!(ro.device_id().unwrap(), "dev_rw");
    assert!(ro.get_island("isl_ro").unwrap().is_some());
    assert_eq!(ro.list_shaper_memories(true).unwrap().len(), 1);
    assert!(
        ro.upsert_shaper_memory(
            None,
            MemoryCategory::StyleLayout,
            "bad",
            "Should fail on read-only",
            true,
            300,
        )
        .is_err(),
        "write on read-only handle must fail"
    );

    // Also verifies read-only can open a legacy v1 DB without migrating or failing.
    let v1_path = temp_db_path("read_only_v1");
    {
        let conn = Connection::open(&v1_path).unwrap();
        conn.execute_batch(SCHEMA_DDL).unwrap();
        conn.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at)
             VALUES ('legacy_ro', 'Legacy', 'r0', 1, 1, NULL)",
            [],
        )
        .unwrap();
    }
    let ro_v1 = HolmStorage::open_read_only(&v1_path).expect("open legacy v1 read only");
    assert!(ro_v1.get_island("legacy_ro").unwrap().is_some());
    let conn = Connection::open(&v1_path).unwrap();
    let ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, 0, "open_read_only must not migrate schema");

    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
    let _ = std::fs::remove_dir_all(v1_path.parent().unwrap());
}

#[test]
fn rescan_quarantined_blobs_for_v2_runs_once_and_records_meta() {
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_rescan")).unwrap();
    storage
        .mark_blobs_downloaded(
            &[
                DownloadedBlob {
                    blob_name: "good.holmblob".to_string(),
                    etag: None,
                    size_bytes: 10,
                    status: blob_status::INGESTED.to_string(),
                },
                DownloadedBlob {
                    blob_name: "legacy_v2_mem.holmblob".to_string(),
                    etag: None,
                    size_bytes: 20,
                    status: blob_status::CORRUPT_QUARANTINED.to_string(),
                },
            ],
            100,
        )
        .unwrap();

    let released = storage.rescan_quarantined_blobs_for_v2_once().unwrap();
    assert_eq!(released, vec!["legacy_v2_mem.holmblob".to_string()]);
    assert_eq!(
        storage
            .get_sync_meta(META_MEMORY_SYNC_V2_RESCAN_DONE)
            .unwrap()
            .as_deref(),
        Some("1")
    );
    assert_eq!(
        storage.list_downloaded_blob_names().unwrap(),
        vec!["good.holmblob".to_string()]
    );
    assert!(storage.list_quarantined_blob_names().unwrap().is_empty());

    // Subsequent quarantine entries are NOT cleared because rescan only runs once.
    storage
        .mark_blobs_downloaded(
            &[DownloadedBlob {
                blob_name: "later_bad.holmblob".to_string(),
                etag: None,
                size_bytes: 30,
                status: blob_status::CORRUPT_QUARANTINED.to_string(),
            }],
            200,
        )
        .unwrap();
    assert!(storage
        .rescan_quarantined_blobs_for_v2_once()
        .unwrap()
        .is_empty());
    assert_eq!(
        storage.list_quarantined_blob_names().unwrap(),
        vec!["later_bad.holmblob".to_string()]
    );
}

#[test]
fn clone_to_memory_copies_memories_while_sync_shadow_clone_excludes_them() {
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_clone")).unwrap();
    storage
        .upsert_shaper_memory(
            Some("mem_clone"),
            MemoryCategory::StyleLayout,
            "layout.test",
            "Compact cards",
            true,
            1_000,
        )
        .unwrap();

    // `clone_to_memory` uses SQLite Backup API (page-level copy) so it includes `shaper_memories`.
    let backup_clone = storage.clone_to_memory().unwrap();
    assert_eq!(backup_clone.list_shaper_memories(true).unwrap().len(), 1);

    // `SyncTx::shadow_clone` uses explicit SQL copy of business tables only and excludes `shaper_memories`.
    storage
        .sync_transaction::<(), holm_storage::StorageError, _>(|tx| {
            let shadow = tx.shadow_clone()?;
            assert!(shadow.list_shaper_memories(true)?.is_empty());
            Ok(())
        })
        .unwrap();
}
