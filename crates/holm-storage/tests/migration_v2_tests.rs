use std::collections::BTreeMap;
use std::path::PathBuf;

use holm_storage::{op_kind, HolmStorage, IndexSlotBinding, SCHEMA_DDL, SEED_HLC};
use rusqlite::Connection;
use serde_json::{json, Value};

fn temp_db_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "holm_mig_test_{}_{}",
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
fn legacy_v1_database_migrates_idempotently_and_persists_device_id() {
    let db_path = temp_db_path("legacy_v1");

    // 1. Create a pure Phase-1 v1 database (no deleted_hlc, no sync_* tables, user_version = 0).
    {
        let conn = Connection::open(&db_path).expect("open raw sqlite");
        conn.execute_batch(SCHEMA_DDL).expect("apply v1 DDL");

        conn.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at)
             VALUES ('isl_1', 'Legacy Island', 'rev_1', 100, 200, NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at)
             VALUES ('rev_1', 'isl_1', NULL, 1, '{}', NULL, 'init', 100)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
             VALUES ('op_rev_1', 'isl_1', '0000000000005000-0002-oldnode', 'revision_commit',
                     '{\"rev_id\":\"rev_1\",\"parent_rev_id\":null,\"schema_rev\":1,\"name\":\"Legacy Island\",\"summary\":\"init\",\"ir_json\":\"{}\",\"created_at\":100}', NULL)",
            [],
        )
        .unwrap();
        // Active record + soft-deleted record without deleted_hlc column.
        conn.execute(
            "INSERT INTO records (island_id, entity, record_id, schema_rev, payload_json, field_hlcs_json, hlc_ts, created_at, updated_at, deleted_at)
             VALUES ('isl_1', 'item', 'r_del', 1, '{\"a\":1}', '{\"a\":\"0000000000000300-0000-oldnode\"}', '0000000000000400-0000-oldnode', 100, 400, 400)",
            [],
        )
        .unwrap();
        let ver: i64 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, 0);
    }

    // 2. Open via HolmStorage::open_with_node_id -> triggers v1 -> v2 migration.
    {
        let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_migrated"))
            .expect("migrate v1 to v2");
        assert_eq!(storage.device_id().unwrap(), "dev_migrated");

        // Clock must have observed `revisions.hlc_ts` backfilled from oplog (ts=5000, counter=2).
        let rec = storage
            .insert_record(
                "isl_1",
                "item",
                1,
                BTreeMap::from([("a".to_string(), json!(2))]),
                &IndexSlotBinding::empty(),
                1000, // wall clock behind 5000!
            )
            .unwrap();
        assert!(
            rec.hlc_ts.as_str() > "0000000000005000-0002-oldnode",
            "clock must stay strictly > backfilled revision HLC: {}",
            rec.hlc_ts
        );
    }

    // 3. Verify raw columns & tables after migration, plus device_id persistence on plain open().
    {
        let conn = Connection::open(&db_path).expect("inspect migrated sqlite");
        let ver: i64 = conn
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ver, holm_storage::SCHEMA_VERSION);

        let deleted_hlc: Option<String> = conn
            .query_row(
                "SELECT deleted_hlc FROM records WHERE record_id = 'r_del'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            deleted_hlc.as_deref(),
            Some("0000000000000400-0000-oldnode")
        );

        let (rev_hlc, rev_dev): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT hlc_ts, device_id FROM revisions WHERE rev_id = 'rev_1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(rev_hlc.as_deref(), Some("0000000000005000-0002-oldnode"));
        assert_eq!(rev_dev.as_deref(), Some("oldnode"));
    }

    // Plain open() without node_id must reuse persisted device_id.
    let reopened = HolmStorage::open(&db_path).expect("reopen");
    assert_eq!(reopened.device_id().unwrap(), "dev_migrated");
    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}

#[test]
fn update_record_oplog_includes_created_at_and_is_create_flags() {
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_a")).unwrap();
    storage
        .create_island("isl", "Island", "{}", "init", 100)
        .unwrap();

    let rec = storage
        .insert_record(
            "isl",
            "entry",
            1,
            BTreeMap::from([("title".to_string(), json!("hello"))]),
            &IndexSlotBinding::empty(),
            1000,
        )
        .unwrap();

    storage
        .update_record(
            "isl",
            "entry",
            &rec.record_id,
            1,
            BTreeMap::from([("note".to_string(), json!("world"))]),
            &IndexSlotBinding::empty(),
            2000,
        )
        .unwrap();

    let oplog = storage.list_oplog("isl", false).unwrap();
    let upserts: Vec<Value> = oplog
        .iter()
        .filter(|e| e.op_kind == op_kind::RECORD_UPSERT)
        .map(|e| serde_json::from_str(&e.payload_json).unwrap())
        .collect();
    assert_eq!(upserts.len(), 2);
    assert_eq!(upserts[0]["is_create"], json!(true));
    assert_eq!(upserts[0]["created_at"], json!(1000));
    assert_eq!(upserts[1]["is_create"], json!(false));
    assert_eq!(upserts[1]["created_at"], json!(1000));
    assert_eq!(upserts[1]["updated_at"], json!(2000));
}

#[test]
fn deterministic_seed_matches_across_independent_storages() {
    let s1 = HolmStorage::open_in_memory_with_node_id(Some("dev_mac")).unwrap();
    let s2 = HolmStorage::open_in_memory_with_node_id(Some("dev_ios")).unwrap();
    let ir_a = r#"{ "meta": { "island_id": "seed_1", "name": "Seed" } }"#;
    let ir_b = r#"{"meta":{"island_id":"seed_1","name":"Seed"}}"#;

    let r1 = s1
        .install_deterministic_seed("seed_1", "Seed", ir_a, "seed", 1_700_000_000_000)
        .unwrap()
        .unwrap();
    let r2 = s2
        .install_deterministic_seed("seed_1", "Seed", ir_b, "seed", 1_800_000_000_000)
        .unwrap()
        .unwrap();

    assert_eq!(r1.rev_id, r2.rev_id);
    assert_eq!(r1.created_at, 0);
    assert_eq!(r2.created_at, 0);
    assert_eq!(
        s1.list_oplog("seed_1", false).unwrap()[0].op_id,
        s2.list_oplog("seed_1", false).unwrap()[0].op_id
    );
    assert_eq!(s1.list_oplog("seed_1", false).unwrap()[0].hlc_ts, SEED_HLC);
}
