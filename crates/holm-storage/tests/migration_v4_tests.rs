use std::path::PathBuf;

use holm_storage::{
    CrossIslandCapability, HolmStorage, IslandReminderPrefs, ReminderFireLogEntry,
    GLOBAL_REMINDER_SCOPE_ID, SCHEMA_DDL, SCHEMA_V2_DDL, SCHEMA_V3_DDL, SCHEMA_VERSION,
};
use rusqlite::Connection;

fn temp_db_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "holm_mig_v4_test_{}_{}",
        tag,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir.join("db.sqlite")
}

fn assert_foreign_key_check_clean(db_path: &PathBuf) {
    let conn = Connection::open(db_path).expect("open sqlite for fk check");
    let mut stmt = conn.prepare("PRAGMA foreign_key_check;").unwrap();
    let violations: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(
        violations.is_empty(),
        "unexpected foreign key violations: {violations:?}"
    );
}

#[test]
fn v2_database_migrates_through_v3_to_v4_without_skipping_v4() {
    let db_path = temp_db_path("v2_to_v4");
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
        conn.execute_batch("PRAGMA user_version = 2;").unwrap();
    }

    let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_v4")).unwrap();
    assert_eq!(SCHEMA_VERSION, 6);
    assert!(storage.list_shaper_memories(true).unwrap().is_empty());
    assert!(storage.list_cross_island_grants(None).unwrap().is_empty());

    let conn = Connection::open(&db_path).unwrap();
    let ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, SCHEMA_VERSION);
    for table in [
        "shaper_memories",
        "cross_island_grants",
        "reminder_fire_log",
        "island_reminder_prefs",
        "media_attachments",
        "attachment_refs",
    ] {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(exists, 1, "expected table {table} to exist after v2 -> v4");
    }

    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}

#[test]
fn v3_database_migrates_to_v4_and_rolls_back_atomically_on_failure() {
    let ok_path = temp_db_path("v3_to_v4_ok");
    {
        let conn = Connection::open(&ok_path).unwrap();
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
        conn.execute_batch(SCHEMA_V3_DDL).unwrap();
        conn.execute_batch("PRAGMA user_version = 3;").unwrap();
    }

    let storage = HolmStorage::open(&ok_path).unwrap();
    storage
        .set_cross_island_grant(
            "isl_a",
            "isl_b",
            CrossIslandCapability::WriteRecord,
            true,
            Some("log caffeine expense"),
            100,
        )
        .unwrap();
    assert!(storage
        .has_active_cross_island_grant("isl_a", "isl_b", CrossIslandCapability::WriteRecord)
        .unwrap());
    drop(storage);

    let conn = Connection::open(&ok_path).unwrap();
    let ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, SCHEMA_VERSION);

    // Incompatible pre-existing table forces rollback and keeps user_version at 3.
    let bad_path = temp_db_path("v3_to_v4_rollback");
    {
        let conn = Connection::open(&bad_path).unwrap();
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
        conn.execute_batch(SCHEMA_V3_DDL).unwrap();
        conn.execute("CREATE TABLE cross_island_grants (bad_col INTEGER);", [])
            .unwrap();
        conn.execute_batch("PRAGMA user_version = 3;").unwrap();
    }
    assert!(HolmStorage::open(&bad_path).is_err());
    let conn = Connection::open(&bad_path).unwrap();
    let bad_ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(bad_ver, 3);

    let _ = std::fs::remove_dir_all(ok_path.parent().unwrap());
    let _ = std::fs::remove_dir_all(bad_path.parent().unwrap());
}

#[test]
fn delete_island_cleans_bidirectional_grants_and_reminder_state() {
    let db_path = temp_db_path("delete_island_v4");
    let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_del")).unwrap();

    for id in ["isl_a", "isl_b", "isl_c"] {
        storage
            .create_island(id, id, "{}", "init", 100)
            .expect("create island");
    }

    // Grants involving isl_a as source AND target, plus an unrelated grant isl_c -> isl_b.
    storage
        .set_cross_island_grant(
            "isl_a",
            "isl_b",
            CrossIslandCapability::WriteRecord,
            true,
            None,
            101,
        )
        .unwrap();
    storage
        .set_cross_island_grant(
            "isl_b",
            "isl_a",
            CrossIslandCapability::DispatchAction,
            true,
            None,
            102,
        )
        .unwrap();
    storage
        .set_cross_island_grant(
            "isl_c",
            "isl_b",
            CrossIslandCapability::WriteRecord,
            true,
            None,
            103,
        )
        .unwrap();

    // Reminder fire logs & prefs for isl_a, isl_b, and __global__.
    assert!(storage
        .record_reminder_fire(&ReminderFireLogEntry {
            dedup_key: "k_a".to_string(),
            island_id: "isl_a".to_string(),
            reminder_id: "r1".to_string(),
            fired_at: 200,
            window_bucket: "2026-12-21".to_string(),
        })
        .unwrap());
    assert!(storage
        .record_reminder_fire(&ReminderFireLogEntry {
            dedup_key: "k_b".to_string(),
            island_id: "isl_b".to_string(),
            reminder_id: "r2".to_string(),
            fired_at: 201,
            window_bucket: "2026-12-21".to_string(),
        })
        .unwrap());
    storage
        .upsert_island_reminder_prefs(&IslandReminderPrefs {
            scope_id: "isl_a".to_string(),
            enabled: false,
            quiet_start_min: Some(1380),
            quiet_end_min: Some(420),
            updated_at: 200,
        })
        .unwrap();
    storage
        .upsert_island_reminder_prefs(&IslandReminderPrefs {
            scope_id: GLOBAL_REMINDER_SCOPE_ID.to_string(),
            enabled: true,
            quiet_start_min: Some(1320),
            quiet_end_min: Some(480),
            updated_at: 200,
        })
        .unwrap();

    storage.delete_island("isl_a", 300).unwrap();

    let remaining = storage.list_cross_island_grants(None).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].source_island_id, "isl_c");
    assert_eq!(remaining[0].target_island_id, "isl_b");
    assert!(!storage.has_reminder_fired("k_a").unwrap());
    assert!(storage.has_reminder_fired("k_b").unwrap());
    assert!(storage
        .get_island_reminder_prefs("isl_a")
        .unwrap()
        .is_none());
    assert!(storage
        .get_island_reminder_prefs(GLOBAL_REMINDER_SCOPE_ID)
        .unwrap()
        .is_some());

    // Recreating isl_a with the same ID must NOT resurrect ghost grants.
    storage
        .create_island("isl_a", "isl_a_reborn", "{}", "recreate", 400)
        .unwrap();
    assert!(!storage
        .has_active_cross_island_grant("isl_a", "isl_b", CrossIslandCapability::WriteRecord)
        .unwrap());
    assert!(!storage
        .has_active_cross_island_grant("isl_b", "isl_a", CrossIslandCapability::DispatchAction)
        .unwrap());
    assert_foreign_key_check_clean(&db_path);

    // Also test delete_island_rows (sync delete path) on isl_b.
    storage
        .upsert_island_reminder_prefs(&IslandReminderPrefs {
            scope_id: "isl_b".to_string(),
            enabled: true,
            quiet_start_min: None,
            quiet_end_min: None,
            updated_at: 405,
        })
        .unwrap();
    storage
        .sync_transaction::<_, holm_storage::StorageError, _>(|tx| {
            assert!(tx.delete_island_rows("isl_b")?);
            Ok(())
        })
        .unwrap();

    assert!(storage.list_cross_island_grants(None).unwrap().is_empty());
    assert!(!storage.has_reminder_fired("k_b").unwrap());
    assert!(storage
        .get_island_reminder_prefs("isl_b")
        .unwrap()
        .is_none());
    assert!(storage
        .get_island_reminder_prefs(GLOBAL_REMINDER_SCOPE_ID)
        .unwrap()
        .is_some());
    assert_foreign_key_check_clean(&db_path);

    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}

#[test]
fn v4_local_helpers_validate_inputs_and_stay_read_only_safe_on_v1() {
    let storage = HolmStorage::open_in_memory().unwrap();
    assert!(storage
        .set_cross_island_grant("a", "a", CrossIslandCapability::WriteRecord, true, None, 1)
        .is_err());
    assert!(storage
        .set_cross_island_grant(" ", "b", CrossIslandCapability::WriteRecord, true, None, 1)
        .is_err());
    assert!(storage
        .upsert_island_reminder_prefs(&IslandReminderPrefs {
            scope_id: "a".to_string(),
            enabled: true,
            quiet_start_min: Some(1440),
            quiet_end_min: None,
            updated_at: 1,
        })
        .is_err());

    storage
        .set_cross_island_grant(
            "a",
            "b",
            CrossIslandCapability::WriteRecord,
            true,
            Some("init"),
            10,
        )
        .unwrap();
    assert!(storage
        .has_active_cross_island_grant("a", "b", CrossIslandCapability::WriteRecord)
        .unwrap());
    storage
        .set_cross_island_grant(
            "a",
            "b",
            CrossIslandCapability::WriteRecord,
            false,
            Some("revoked"),
            20,
        )
        .unwrap();
    assert!(!storage
        .has_active_cross_island_grant("a", "b", CrossIslandCapability::WriteRecord)
        .unwrap());
    assert_eq!(
        storage.list_cross_island_grants(Some("a")).unwrap()[0].revoked_at,
        Some(20)
    );

    let entry = ReminderFireLogEntry {
        dedup_key: "dup_1".to_string(),
        island_id: "a".to_string(),
        reminder_id: "rem_1".to_string(),
        fired_at: 100,
        window_bucket: "2026-12-21".to_string(),
    };
    assert!(storage.record_reminder_fire(&entry).unwrap());
    assert!(!storage.record_reminder_fire(&entry).unwrap());
    assert_eq!(storage.list_reminder_fire_log("a", 10).unwrap().len(), 1);

    // Read-only legacy v1 DB safety (no v4 tables, must not migrate).
    let v1_path = temp_db_path("ro_v1_v4");
    {
        let conn = Connection::open(&v1_path).unwrap();
        conn.execute_batch(SCHEMA_DDL).unwrap();
    }
    let ro = HolmStorage::open_read_only(&v1_path).unwrap();
    assert!(ro.list_cross_island_grants(None).unwrap().is_empty());
    assert!(!ro
        .has_active_cross_island_grant("a", "b", CrossIslandCapability::WriteRecord)
        .unwrap());
    assert!(!ro.has_reminder_fired("dup_1").unwrap());
    assert!(ro.list_reminder_fire_log("a", 10).unwrap().is_empty());
    assert!(ro.get_island_reminder_prefs("a").unwrap().is_none());
    let conn = Connection::open(&v1_path).unwrap();
    let ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, 0);

    let _ = std::fs::remove_dir_all(v1_path.parent().unwrap());
}
