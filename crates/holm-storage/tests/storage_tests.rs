use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use holm_storage::{
    op_kind, HlcClock, HolmStorage, IndexSlotBinding, IslandExport, RecordFilter, StorageError,
};
use serde_json::{json, Value};

fn temp_db_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("holm_storage_test_{}_{}", tag, ulid::Ulid::new()));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir.join("holm.sqlite")
}

fn cleanup_db_path(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = fs::remove_dir_all(parent);
    }
}

fn map(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

#[test]
fn file_db_enables_wal_foreign_keys_and_persists_hlc_monotonicity() {
    let db_path = temp_db_path("wal_fk");
    {
        let storage =
            HolmStorage::open_with_node_id(&db_path, Some("mac01")).expect("open file db");
        assert_eq!(storage.journal_mode().unwrap().to_lowercase(), "wal");
        assert!(storage.foreign_keys_enabled().unwrap());

        let rev = storage
            .create_island(
                "caffeine",
                "Caffeine Radar",
                r#"{"ir_version":"0.5","meta":{"name":"Caffeine Radar"}}"#,
                "Initial caffeine island",
                1_700_000_000_000,
            )
            .expect("create island");
        assert_eq!(rev.schema_rev, 1);

        let rec = storage
            .insert_record(
                "caffeine",
                "intakes",
                rev.schema_rev,
                map(&[
                    ("drink", json!("Espresso")),
                    ("mg", json!(75.0)),
                    ("taken_at", json!(1_700_000_000_000_i64)),
                ]),
                &IndexSlotBinding {
                    ts_1: Some("taken_at".into()),
                    num_1: Some("mg".into()),
                    text_1: Some("drink".into()),
                },
                1_700_000_000_500,
            )
            .expect("insert record");
        assert!(rec.hlc_ts.ends_with("-mac01"));

        // Reopen with earlier physical clock: HLC must still advance strictly monotonically.
        let prev_hlc = rec.hlc_ts.clone();
        drop(storage);

        let reopened =
            HolmStorage::open_with_node_id(&db_path, Some("mac01")).expect("reopen file db");
        assert_eq!(reopened.journal_mode().unwrap().to_lowercase(), "wal");
        let rec2 = reopened
            .insert_record(
                "caffeine",
                "intakes",
                1,
                map(&[("drink", json!("Matcha")), ("mg", json!(60.0))]),
                &IndexSlotBinding::empty(),
                1_699_000_000_000, // Simulated backward clock skew
            )
            .expect("insert after reopen");
        assert!(
            rec2.hlc_ts > prev_hlc,
            "reopened HLC {} must be > previous {}",
            rec2.hlc_ts,
            prev_hlc
        );
    }
    cleanup_db_path(&db_path);
}

#[test]
fn hlc_clock_is_strictly_monotonic_and_lexicographically_ordered() {
    let mut clock = HlcClock::new("ios99");
    let t1 = clock.tick(1_700_000_000_000);
    let t2 = clock.tick(1_700_000_000_000);
    let t3 = clock.tick(1_699_999_999_000); // Backward physical clock
    let t4 = clock.tick(1_700_000_000_005);

    assert_eq!(t1, "0001700000000000-0000-ios99");
    assert_eq!(t2, "0001700000000000-0001-ios99");
    assert_eq!(t3, "0001700000000000-0002-ios99");
    assert_eq!(t4, "0001700000000005-0000-ios99");
    assert!(t1 < t2 && t2 < t3 && t3 < t4);

    // Test counter rollover at 9999 -> advances ms and resets counter to 0000.
    clock.observe("0001700000000005-9999-remote");
    let t5 = clock.tick(1_700_000_000_005);
    assert_eq!(t5, "0001700000000006-0000-ios99");
    assert!(t4 < t5);
    assert_eq!(HlcClock::parse(&t5), Some((1_700_000_000_006, 0, "ios99")));
}

#[test]
fn field_level_hlcs_unknown_fields_and_oplog_on_crud() {
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev1")).unwrap();
    let binding = IndexSlotBinding {
        ts_1: Some("taken_at".into()),
        num_1: Some("mg".into()),
        text_1: Some("drink".into()),
    };

    let inserted = storage
        .insert_record(
            "caffeine",
            "intakes",
            2,
            map(&[
                ("drink", json!("Cold Brew")),
                ("mg", json!(180.0)),
                ("taken_at", json!(1_700_000_100_000_i64)),
                ("hidden_origin", json!("Ethiopia Yirgacheffe")),
            ]),
            &binding,
            1_700_000_100_000,
        )
        .unwrap();

    assert_eq!(inserted.field_hlcs.len(), 4);
    let initial_hlc = inserted.hlc_ts.clone();
    assert_eq!(inserted.field_hlcs["drink"], initial_hlc);
    assert_eq!(inserted.field_hlcs["mg"], initial_hlc);
    assert_eq!(inserted.field_hlcs["hidden_origin"], initial_hlc);

    // Partial update: modify `mg`, pass `drink` unchanged, omit `hidden_origin` and `taken_at`.
    let updated = storage
        .update_record(
            "caffeine",
            "intakes",
            &inserted.record_id,
            2,
            map(&[
                ("drink", json!("Cold Brew")), // unchanged
                ("mg", json!(210.0)),          // changed
                ("note", json!("extra shot")), // newly added
            ]),
            &binding,
            1_700_000_200_000,
        )
        .unwrap();

    assert!(updated.hlc_ts > initial_hlc);
    // Changed and newly added fields get the new HLC.
    assert_eq!(updated.field_hlcs["mg"], updated.hlc_ts);
    assert_eq!(updated.field_hlcs["note"], updated.hlc_ts);
    // Unchanged & omitted hidden fields keep their original HLCs and values!
    assert_eq!(updated.field_hlcs["drink"], initial_hlc);
    assert_eq!(updated.field_hlcs["taken_at"], initial_hlc);
    assert_eq!(updated.field_hlcs["hidden_origin"], initial_hlc);
    assert_eq!(
        updated.payload.get("hidden_origin"),
        Some(&json!("Ethiopia Yirgacheffe"))
    );
    // Index slots reflect updated `mg` while retaining omitted `taken_at` and `drink`.
    assert_eq!(updated.idx_num_1, Some(210.0));
    assert_eq!(updated.idx_ts_1, Some(1_700_000_100_000));
    assert_eq!(updated.idx_text_1.as_deref(), Some("Cold Brew"));

    // Soft delete writes tombstone + oplog.
    storage
        .soft_delete_record(
            "caffeine",
            "intakes",
            &inserted.record_id,
            1_700_000_300_000,
        )
        .unwrap();

    assert!(storage
        .get_record("caffeine", "intakes", &inserted.record_id)
        .unwrap()
        .is_none());
    assert!(storage
        .list_records("caffeine", "intakes", None)
        .unwrap()
        .is_empty());

    let with_deleted = storage
        .list_records(
            "caffeine",
            "intakes",
            Some(&RecordFilter {
                include_deleted: true,
                ..Default::default()
            }),
        )
        .unwrap();
    assert_eq!(with_deleted.len(), 1);
    assert_eq!(with_deleted[0].deleted_at, Some(1_700_000_300_000));

    // Updating or deleting an already soft-deleted record fails with RecordNotFound.
    let err = storage
        .update_record(
            "caffeine",
            "intakes",
            &inserted.record_id,
            2,
            map(&[("mg", json!(99.0))]),
            &binding,
            1_700_000_400_000,
        )
        .unwrap_err();
    assert!(matches!(err, StorageError::RecordNotFound { .. }));

    // Verify oplog captured all 3 mutations atomically in monotonic HLC order.
    let ops = storage.list_oplog("caffeine", true).unwrap();
    assert_eq!(ops.len(), 3);
    assert_eq!(ops[0].op_kind, op_kind::RECORD_UPSERT);
    assert_eq!(ops[1].op_kind, op_kind::RECORD_UPSERT);
    assert_eq!(ops[2].op_kind, op_kind::RECORD_DELETE);
    assert!(ops[0].hlc_ts < ops[1].hlc_ts && ops[1].hlc_ts < ops[2].hlc_ts);
    assert!(ops.iter().all(|op| op.synced_at.is_none()));

    // Second oplog entry should only list actually changed fields (`mg`, `note`).
    let update_op_json: Value = serde_json::from_str(&ops[1].payload_json).unwrap();
    let changed_obj = update_op_json["changed_fields"].as_object().unwrap();
    assert_eq!(changed_obj.len(), 2);
    assert_eq!(changed_obj["mg"], json!(210.0));
    assert_eq!(changed_obj["note"], json!("extra shot"));
}

#[test]
fn index_slot_extraction_filter_pushdown_and_backfill() {
    let storage = HolmStorage::open_in_memory().unwrap();
    let initial_binding = IndexSlotBinding {
        ts_1: Some("spent_at".into()),
        num_1: Some("amount".into()),
        text_1: Some("category".into()),
    };

    storage
        .insert_record(
            "ledger",
            "expenses",
            1,
            map(&[
                ("category", json!("Food")),
                ("merchant", json!("Blue Bottle")),
                ("amount", json!(42.5)),
                ("spent_at", json!(1_700_000_100_000_i64)),
            ]),
            &initial_binding,
            1_700_000_100_000,
        )
        .unwrap();

    storage
        .insert_record(
            "ledger",
            "expenses",
            1,
            map(&[
                ("category", json!("Transport")),
                ("merchant", json!("Subway")),
                ("amount", json!(6.0)),
                ("spent_at", json!(1_700_000_200_000_i64)),
            ]),
            &initial_binding,
            1_700_000_200_000,
        )
        .unwrap();

    storage
        .insert_record(
            "ledger",
            "expenses",
            1,
            map(&[
                ("category", json!("Food")),
                ("merchant", json!("Ramen Shop")),
                ("amount", json!(88.0)),
                ("spent_at", json!(1_700_000_300_000_i64)),
            ]),
            &initial_binding,
            1_700_000_300_000,
        )
        .unwrap();

    // Filter by idx_ts_1 >= min_ts AND idx_text_1 = eq
    let filtered = storage
        .list_records(
            "ledger",
            "expenses",
            Some(&RecordFilter {
                ts_1_min: Some(1_700_000_200_000),
                text_1_eq: Some("Food".into()),
                ..Default::default()
            }),
        )
        .unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].payload["merchant"], json!("Ramen Shop"));

    // Filter by idx_num_1 range
    let mid_amount = storage
        .list_records(
            "ledger",
            "expenses",
            Some(&RecordFilter {
                num_1_min: Some(10.0),
                num_1_max: Some(50.0),
                ..Default::default()
            }),
        )
        .unwrap();
    assert_eq!(mid_amount.len(), 1);
    assert_eq!(mid_amount[0].payload["merchant"], json!("Blue Bottle"));

    // Capture oplog count and HLCs before backfill: backfill must NOT touch HLCs or oplog.
    let oplog_count_before = storage.list_oplog("ledger", false).unwrap().len();
    let records_before = storage.list_records("ledger", "expenses", None).unwrap();

    // Rebind text_1 from `category` -> `merchant` and backfill in transaction.
    let new_binding = IndexSlotBinding {
        ts_1: Some("spent_at".into()),
        num_1: Some("amount".into()),
        text_1: Some("merchant".into()),
    };
    let updated_rows = storage
        .backfill_index_slots("ledger", "expenses", &new_binding)
        .unwrap();
    assert_eq!(updated_rows, 3);

    // Oplog and HLCs untouched.
    assert_eq!(
        storage.list_oplog("ledger", false).unwrap().len(),
        oplog_count_before
    );
    let records_after = storage.list_records("ledger", "expenses", None).unwrap();
    for (before, after) in records_before.iter().zip(records_after.iter()) {
        assert_eq!(before.record_id, after.record_id);
        assert_eq!(before.hlc_ts, after.hlc_ts);
        assert_eq!(before.field_hlcs, after.field_hlcs);
        assert_eq!(before.payload, after.payload);
    }

    // Prefix pushdown on rebound `merchant` slot now works immediately.
    let by_prefix = storage
        .list_records(
            "ledger",
            "expenses",
            Some(&RecordFilter {
                text_1_prefix: Some("Blue".into()),
                ..Default::default()
            }),
        )
        .unwrap();
    assert_eq!(by_prefix.len(), 1);
    assert_eq!(by_prefix[0].idx_text_1.as_deref(), Some("Blue Bottle"));
}

#[test]
fn backup_clone_to_memory_is_complete_and_strictly_isolated() {
    let db_path = temp_db_path("shadow_clone");
    {
        let primary = HolmStorage::open_with_node_id(&db_path, Some("primary")).unwrap();
        let binding = IndexSlotBinding {
            ts_1: Some("checked_at".into()),
            num_1: None,
            text_1: Some("habit".into()),
        };

        primary
            .create_island(
                "habits",
                "Habit Pulse",
                r#"{"ir_version":"0.5","meta":{"name":"Habit Pulse"}}"#,
                "v1",
                1_700_000_000_000,
            )
            .unwrap();

        // Insert 120 rows across multiple SQLite pages to guarantee zero sampling blind spots.
        for i in 0..120_i64 {
            primary
                .insert_record(
                    "habits",
                    "checkins",
                    1,
                    map(&[
                        ("habit", json!(if i % 2 == 0 { "Run" } else { "Read" })),
                        ("checked_at", json!(1_700_000_000_000_i64 + i * 1_000)),
                        ("note", json!(format!("session #{i}"))),
                    ]),
                    &binding,
                    1_700_000_000_000 + i * 1_000,
                )
                .unwrap();
        }

        // Page-level clone to memory via rusqlite::backup::Backup.
        let shadow = primary.clone_to_memory().unwrap();
        assert_eq!(shadow.journal_mode().unwrap().to_lowercase(), "memory");
        assert!(shadow.foreign_keys_enabled().unwrap());

        let shadow_records = shadow.list_records("habits", "checkins", None).unwrap();
        assert_eq!(shadow_records.len(), 120);

        // Mutate shadow heavily: commit revision, insert new record, soft-delete existing record.
        shadow
            .commit_revision(
                "habits",
                Some("Habit Pulse Shadow"),
                r#"{"ir_version":"0.5","meta":{"name":"Habit Pulse Shadow"}}"#,
                Some(r#"{"ops":[]}"#),
                "shadow candidate",
                true,
                1_700_001_000_000,
            )
            .unwrap();
        shadow
            .insert_record(
                "habits",
                "checkins",
                2,
                map(&[
                    ("habit", json!("Swim")),
                    ("checked_at", json!(1_700_001_000_000_i64)),
                ]),
                &binding,
                1_700_001_000_000,
            )
            .unwrap();
        shadow
            .soft_delete_record(
                "habits",
                "checkins",
                &shadow_records[0].record_id,
                1_700_001_000_500,
            )
            .unwrap();

        // Primary must be 100% untouched!
        assert_eq!(
            primary
                .list_records("habits", "checkins", None)
                .unwrap()
                .len(),
            120
        );
        assert!(primary
            .get_record("habits", "checkins", &shadow_records[0].record_id)
            .unwrap()
            .is_some());
        assert_eq!(primary.list_revisions("habits").unwrap().len(), 1);
        assert_eq!(
            primary.get_island("habits").unwrap().unwrap().name,
            "Habit Pulse"
        );

        // Conversely, mutating primary after clone does not leak into shadow.
        primary
            .insert_record(
                "habits",
                "checkins",
                1,
                map(&[
                    ("habit", json!("Yoga")),
                    ("checked_at", json!(1_700_002_000_000_i64)),
                ]),
                &binding,
                1_700_002_000_000,
            )
            .unwrap();
        assert_eq!(
            primary
                .list_records("habits", "checkins", None)
                .unwrap()
                .len(),
            121
        );
        assert_eq!(
            shadow
                .list_records("habits", "checkins", None)
                .unwrap()
                .len(),
            120 // 120 - 1 deleted + 1 inserted in shadow
        );
    }
    cleanup_db_path(&db_path);
}

#[test]
fn time_machine_rollback_preserves_all_records_and_hidden_fields_and_exports_json() {
    let storage = HolmStorage::open_in_memory_with_node_id(Some("tm_node")).unwrap();
    let binding = IndexSlotBinding {
        ts_1: Some("taken_at".into()),
        num_1: Some("mg".into()),
        text_1: Some("drink".into()),
    };

    let ir_v1 = r#"{"ir_version":"0.5","schema":{"intakes":["drink","mg","taken_at"]}}"#;
    let ir_v2 =
        r#"{"ir_version":"0.5","schema":{"intakes":["drink","mg","taken_at","roast_level"]}}"#;
    let ir_v3 = r#"{"ir_version":"0.5","schema":{"intakes":["drink","mg","taken_at","roast_level"]},"ui":"compact"}"#;

    let rev1 = storage
        .create_island("caffeine", "Caffeine Radar", ir_v1, "Initial v1", 1_000)
        .unwrap();
    assert_eq!(rev1.schema_rev, 1);

    let r_v1 = storage
        .insert_record(
            "caffeine",
            "intakes",
            rev1.schema_rev,
            map(&[
                ("drink", json!("Latte")),
                ("mg", json!(75.0)),
                ("taken_at", json!(1_100)),
            ]),
            &binding,
            1_100,
        )
        .unwrap();

    // Commit v2 with schema bump (adds `roast_level`).
    let rev2 = storage
        .commit_revision(
            "caffeine",
            None,
            ir_v2,
            Some(r#"{"op":"schema.add_field","field":"roast_level"}"#),
            "Add roast_level field",
            true,
            2_000,
        )
        .unwrap();
    assert_eq!(rev2.schema_rev, 2);
    assert_eq!(rev2.parent_rev_id.as_deref(), Some(rev1.rev_id.as_str()));

    // Insert a record using the v2 field `roast_level`.
    let r_v2 = storage
        .insert_record(
            "caffeine",
            "intakes",
            rev2.schema_rev,
            map(&[
                ("drink", json!("Pour Over")),
                ("mg", json!(140.0)),
                ("taken_at", json!(2_100)),
                ("roast_level", json!("light")),
            ]),
            &binding,
            2_100,
        )
        .unwrap();

    // Commit v3 UI-only revision (no schema bump).
    let rev3 = storage
        .commit_revision(
            "caffeine",
            Some("Caffeine Radar Pro"),
            ir_v3,
            Some(r#"{"op":"ui.update_node"}"#),
            "Compact layout",
            false,
            3_000,
        )
        .unwrap();
    assert_eq!(rev3.schema_rev, 2);
    assert_eq!(rev3.parent_rev_id.as_deref(), Some(rev2.rev_id.as_str()));

    // Also add a second entity + one soft-deleted record to verify export filtering.
    storage
        .insert_record(
            "caffeine",
            "goals",
            rev3.schema_rev,
            map(&[("daily_limit_mg", json!(300))]),
            &IndexSlotBinding::empty(),
            3_100,
        )
        .unwrap();
    let deleted_rec = storage
        .insert_record(
            "caffeine",
            "intakes",
            rev3.schema_rev,
            map(&[("drink", json!("Mistake")), ("mg", json!(999.0))]),
            &binding,
            3_200,
        )
        .unwrap();
    storage
        .soft_delete_record("caffeine", "intakes", &deleted_rec.record_id, 3_300)
        .unwrap();

    // Time Machine rollback back to rev1!
    let rev4_rollback = storage
        .append_rollback_revision("caffeine", &rev1.rev_id, 4_000)
        .unwrap();

    // Verify immutable head append with new ULID and strictly monotonic schema_rev (3, NOT 1!).
    assert_ne!(rev4_rollback.rev_id, rev1.rev_id);
    assert_ne!(rev4_rollback.rev_id, rev3.rev_id);
    assert_eq!(
        rev4_rollback.parent_rev_id.as_deref(),
        Some(rev3.rev_id.as_str())
    );
    assert_eq!(rev4_rollback.schema_rev, 3);
    assert_eq!(rev4_rollback.ir_json, ir_v1);
    assert_eq!(
        storage.get_head_revision("caffeine").unwrap(),
        rev4_rollback
    );
    assert_eq!(storage.list_revisions("caffeine").unwrap().len(), 4);
    assert_eq!(
        storage.get_revision(&rev2.rev_id).unwrap(),
        Some(rev2.clone())
    );
    assert_eq!(storage.list_islands().unwrap().len(), 1);

    // Zero data loss: both r_v1 and r_v2 are intact, including `roast_level`!
    let active_intakes = storage.list_records("caffeine", "intakes", None).unwrap();
    assert_eq!(active_intakes.len(), 2);
    let loaded_v2 = storage
        .get_record("caffeine", "intakes", &r_v2.record_id)
        .unwrap()
        .expect("v2 record must still exist after rollback");
    assert_eq!(loaded_v2.payload.get("roast_level"), Some(&json!("light")));

    // Editing r_v2 under the rolled-back v1 schema (which doesn't know `roast_level`)
    // MUST preserve `roast_level` and its original field HLC!
    let roast_hlc_before = loaded_v2.field_hlcs["roast_level"].clone();
    let edited_after_rollback = storage
        .update_record(
            "caffeine",
            "intakes",
            &r_v2.record_id,
            rev4_rollback.schema_rev,
            map(&[("mg", json!(155.0))]),
            &binding,
            4_100,
        )
        .unwrap();
    assert_eq!(
        edited_after_rollback.payload.get("roast_level"),
        Some(&json!("light"))
    );
    assert_eq!(
        edited_after_rollback.field_hlcs["roast_level"],
        roast_hlc_before
    );
    assert_eq!(edited_after_rollback.payload.get("mg"), Some(&json!(155.0)));

    // Verify Day-1 JSON export includes island metadata, all 4 revisions, and all 3 active records
    // across both entities (`goals` + `intakes`), preserving hidden `roast_level` and omitting deleted.
    let json_str = storage.export_island_json("caffeine").unwrap();
    let parsed: IslandExport = serde_json::from_str(&json_str).unwrap();
    assert_eq!(parsed.export_version, 1);
    assert_eq!(parsed.island.island_id, "caffeine");
    assert_eq!(parsed.island.head_rev_id, rev4_rollback.rev_id);
    assert_eq!(parsed.revisions.len(), 4);
    assert_eq!(parsed.revisions[0].rev_id, rev1.rev_id);
    assert_eq!(parsed.revisions[3].rev_id, rev4_rollback.rev_id);
    assert_eq!(parsed.records.len(), 3);
    assert!(parsed
        .records
        .iter()
        .all(|r| r.record_id != deleted_rec.record_id));
    let exported_v2 = parsed
        .records
        .iter()
        .find(|r| r.record_id == r_v2.record_id)
        .expect("exported v2 record");
    assert_eq!(
        exported_v2.payload.get("roast_level"),
        Some(&json!("light"))
    );
    assert_eq!(exported_v2.payload.get("mg"), Some(&json!(155.0)));

    // Verify r_v1 also exported cleanly.
    assert!(parsed.records.iter().any(|r| r.record_id == r_v1.record_id));

    // Verify oplog has all 4 revision_commits + record ops.
    let ops = storage.list_oplog("caffeine", false).unwrap();
    let rev_ops = ops
        .iter()
        .filter(|o| o.op_kind == op_kind::REVISION_COMMIT)
        .count();
    assert_eq!(rev_ops, 4);
}

#[test]
fn storage_is_send_sync_and_handles_edge_cases() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<HolmStorage>();

    let storage = HolmStorage::open_in_memory().unwrap();
    storage
        .create_island(
            "island_a",
            "Island A",
            r#"{"ir_version":"0.5"}"#,
            "init",
            100,
        )
        .unwrap();

    // Duplicate island_id returns IslandAlreadyExists.
    let dup = storage.create_island("island_a", "Dup", r#"{"ir_version":"0.5"}"#, "dup", 200);
    assert!(matches!(dup, Err(StorageError::IslandAlreadyExists(_))));

    // Missing island returns IslandNotFound.
    assert!(matches!(
        storage.get_head_revision("missing"),
        Err(StorageError::IslandNotFound(_))
    ));
    assert!(matches!(
        storage.export_island_json("missing"),
        Err(StorageError::IslandNotFound(_))
    ));

    // Rollback to nonexistent revision returns RevisionNotFound.
    assert!(matches!(
        storage.append_rollback_revision("island_a", "01NONEXISTENT0000000000000", 300),
        Err(StorageError::RevisionNotFound(_))
    ));

    // Archive hides island from `list_islands` while `get_island` still retains archived_at.
    storage.archive_island("island_a", 400).unwrap();
    assert!(storage.list_islands().unwrap().is_empty());
    let archived = storage.get_island("island_a").unwrap().unwrap();
    assert_eq!(archived.archived_at, Some(400));
}

#[test]
fn delete_island_cleans_children_writes_tombstone_and_allows_seed_restore() {
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_del")).unwrap();
    let seed_ir = r#"{
        "ir_version": "0.5",
        "meta": { "island_id": "caffeine_tracker", "name": "Caffeine", "description": "d", "icon": "cup", "accent": "amber" },
        "entities": { "entry": { "fields": { "drink": { "type": "text", "required": true } } } },
        "state": {},
        "queries": {},
        "actions": {},
        "views": { "home": { "id": "page_home", "type": "page", "title": "Home", "children": [] } }
    }"#;

    storage
        .install_deterministic_seed("caffeine_tracker", "Caffeine", seed_ir, "init", 100)
        .unwrap();
    storage
        .commit_revision("caffeine_tracker", None, seed_ir, None, "v2", true, 150)
        .unwrap();
    let mut payload = std::collections::BTreeMap::new();
    payload.insert("drink".to_string(), serde_json::json!("Espresso"));
    storage
        .insert_record(
            "caffeine_tracker",
            "entry",
            1,
            payload,
            &holm_storage::IndexSlotBinding::empty(),
            160,
        )
        .unwrap();

    // Nonexistent delete returns IslandNotFound.
    assert!(matches!(
        storage.delete_island("does_not_exist", 200),
        Err(StorageError::IslandNotFound(_))
    ));
    // Blank id returns InvalidArgument.
    assert!(matches!(
        storage.delete_island("   ", 200),
        Err(StorageError::InvalidArgument(_))
    ));

    // Delete removes island, revisions, and records atomically and emits island_delete oplog.
    storage.delete_island("caffeine_tracker", 300).unwrap();
    assert!(storage.get_island("caffeine_tracker").unwrap().is_none());
    assert!(storage.list_islands().unwrap().is_empty());
    assert!(storage
        .list_revisions("caffeine_tracker")
        .unwrap()
        .is_empty());
    assert!(storage
        .list_records(
            "caffeine_tracker",
            "entry",
            Some(&holm_storage::RecordFilter {
                include_deleted: true,
                ..Default::default()
            })
        )
        .unwrap()
        .is_empty());
    let unsynced = storage.list_unsynced_oplog().unwrap();
    let tombstone = unsynced
        .iter()
        .find(|e| {
            e.island_id == "caffeine_tracker" && e.op_kind == holm_storage::op_kind::ISLAND_DELETE
        })
        .expect("expected island_delete tombstone in oplog");
    assert!(tombstone.payload_json.contains("caffeine_tracker"));

    // Deleting again returns IslandNotFound.
    assert!(matches!(
        storage.delete_island("caffeine_tracker", 350),
        Err(StorageError::IslandNotFound(_))
    ));

    // Re-installing the deterministic seed restores it cleanly and second call is idempotent.
    let restored = storage
        .install_deterministic_seed("caffeine_tracker", "Caffeine", seed_ir, "restore", 400)
        .unwrap();
    assert!(restored.is_some());
    assert_eq!(storage.list_islands().unwrap().len(), 1);
    let second = storage
        .install_deterministic_seed("caffeine_tracker", "Caffeine", seed_ir, "restore", 401)
        .unwrap();
    assert!(second.is_none());
}

#[test]
fn delete_island_on_migrated_v1_to_v3_db_with_full_relations_passes_fk_check() {
    let dir = std::env::temp_dir().join(format!(
        "holm_del_mig_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("holm.sqlite");

    // 1. Create a legacy schema v1 DB with multi-gen revisions, records, and oplog rows.
    let seed_ir = include_str!("../../../seeds/caffeine_tracker.json");
    let ledger_ir = include_str!("../../../seeds/daily_ledger.json");
    let habit_ir = include_str!("../../../seeds/habit_pulse.json");
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        conn.execute_batch(holm_storage::SCHEMA_DDL).unwrap();
        conn.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at)
             VALUES ('caffeine_tracker', 'Caffeine', 'rev_3', 100, 300, NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at)
             VALUES ('rev_1', 'caffeine_tracker', NULL, 1, ?1, NULL, 'v1', 100)",
            [seed_ir],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at)
             VALUES ('rev_2', 'caffeine_tracker', 'rev_1', 2, ?1, NULL, 'v2', 200)",
            [seed_ir],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO revisions (rev_id, island_id, parent_rev_id, schema_rev, ir_json, patch_json, summary, created_at)
             VALUES ('rev_3', 'caffeine_tracker', 'rev_2', 3, ?1, NULL, 'v3', 300)",
            [seed_ir],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO records (island_id, entity, record_id, schema_rev, payload_json, field_hlcs_json, hlc_ts, created_at, updated_at, deleted_at)
             VALUES ('caffeine_tracker', 'entry', 'r_active', 3, '{\"drink\":\"Latte\",\"mg\":100}', '{}', '0000000000000300-0000-old', 300, 300, NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO records (island_id, entity, record_id, schema_rev, payload_json, field_hlcs_json, hlc_ts, created_at, updated_at, deleted_at)
             VALUES ('caffeine_tracker', 'entry', 'r_tomb', 3, '{\"drink\":\"Tea\",\"mg\":50}', '{}', '0000000000000310-0000-old', 300, 310, 310)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
             VALUES ('op_old_1', 'caffeine_tracker', '0000000000000100-0000-old', 'revision_commit', '{\"rev_id\":\"rev_1\"}', 150)",
            [],
        )
        .unwrap();
    }

    // 2. Open via HolmStorage (runs v1 -> v2 -> v3 migration + PRAGMA foreign_keys = ON).
    let storage = HolmStorage::open_with_node_id(&db_path, Some("dev_mig")).unwrap();
    assert!(storage.foreign_keys_enabled().unwrap());

    // Add remaining two seeds, a rollback revision, shaper memory, revision_branches, and sync rows.
    storage
        .install_deterministic_seed("daily_ledger", "Ledger", ledger_ir, "seed", 400)
        .unwrap();
    storage
        .install_deterministic_seed("habit_pulse", "Habit", habit_ir, "seed", 400)
        .unwrap();
    let rollback = storage
        .append_rollback_revision("caffeine_tracker", "rev_1", 450)
        .unwrap();
    assert_eq!(rollback.schema_rev, 4);
    storage
        .upsert_shaper_memory(
            None,
            holm_storage::MemoryCategory::StyleLayout,
            "compact_cards",
            "Prefer compact cards",
            true,
            460,
        )
        .unwrap();
    storage
        .sync_transaction::<(), StorageError, _>(|tx| {
            tx.upsert_branch(&holm_storage::RevisionBranch {
                branch_rev_id: "rev_2".to_string(),
                island_id: "caffeine_tracker".to_string(),
                base_rev_id: Some("rev_1".to_string()),
                hlc_ts: "0000000000000200-0000-old".to_string(),
                device_id: "old".to_string(),
                summary: "fork".to_string(),
                status: holm_storage::branch_status::ACTIVE_FORK.to_string(),
                diagnostic_json: None,
                detected_at: 470,
            })?;
            tx.upsert_pending_op(&holm_storage::PendingOp {
                op_id: "op_pend_1".to_string(),
                island_id: "caffeine_tracker".to_string(),
                device_id: "peer".to_string(),
                hlc_ts: "0000000000000480-0000-peer".to_string(),
                op_kind: "record_upsert".to_string(),
                payload_json: "{}".to_string(),
                reason: "missing_parent".to_string(),
                received_at: 480,
            })?;
            tx.mark_op_applied(
                "op_app_1",
                "caffeine_tracker",
                "peer",
                "0000000000000490-0000-peer",
                490,
            )?;
            Ok(())
        })
        .unwrap();

    // 3. Delete all 3 islands to 0, verify PRAGMA foreign_key_check is empty.
    storage.delete_island("caffeine_tracker", 500).unwrap();
    storage.delete_island("daily_ledger", 501).unwrap();
    storage.delete_island("habit_pulse", 502).unwrap();
    assert!(storage.list_islands().unwrap().is_empty());
    assert_eq!(storage.list_shaper_memories(true).unwrap().len(), 1);

    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        let fk_violations: i64 = conn
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(fk_violations, 0, "expected zero FK violations after delete");
    }

    // 4. Restore 3 built-in seeds and delete all again cleanly.
    assert!(storage
        .install_deterministic_seed("caffeine_tracker", "Caffeine", seed_ir, "restore", 600)
        .unwrap()
        .is_some());
    assert!(storage
        .install_deterministic_seed("daily_ledger", "Ledger", ledger_ir, "restore", 601)
        .unwrap()
        .is_some());
    assert!(storage
        .install_deterministic_seed("habit_pulse", "Habit", habit_ir, "restore", 602)
        .unwrap()
        .is_some());
    assert_eq!(storage.list_islands().unwrap().len(), 3);

    storage.delete_island("caffeine_tracker", 700).unwrap();
    storage.delete_island("daily_ledger", 701).unwrap();
    storage.delete_island("habit_pulse", 702).unwrap();
    assert!(storage.list_islands().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn seed_missing_starter_islands_once_skips_local_and_remote_tombstones_and_writes_zero_marker_oplog(
) {
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_starter")).unwrap();
    let make_ir = |id: &str, name: &str| {
        format!(
            r#"{{
                "ir_version": "1.0",
                "meta": {{ "island_id": "{id}", "name": "{name}", "description": "d", "icon": "sparkles", "accent": "blue" }},
                "schema": {{ "entities": {{ "item": {{ "fields": {{ "title": {{ "field_type": "text", "required": true }} }} }} }} }},
                "state": {{}},
                "queries": {{}},
                "actions": {{}},
                "views": {{ "home": {{ "id": "page_home", "type": "page", "title": "{name}", "children": [] }} }}
            }}"#
        )
    };

    let ir_existing = make_ir("existing_island", "Existing");
    let ir_local_del = make_ir("local_deleted_island", "LocalDeleted");
    let ir_remote_del = make_ir("remote_deleted_island", "RemoteDeleted");
    let ir_fresh = make_ir("fresh_island", "Fresh");

    // 1. Pre-existing island remains untouched.
    storage
        .install_deterministic_seed("existing_island", "Existing", &ir_existing, "init", 100)
        .unwrap();
    // 2. Locally deleted island leaves an `island_delete` row in `oplog`.
    storage
        .install_deterministic_seed(
            "local_deleted_island",
            "LocalDeleted",
            &ir_local_del,
            "init",
            110,
        )
        .unwrap();
    storage.delete_island("local_deleted_island", 120).unwrap();
    // 3. Remotely deleted island is absent from `islands` but present in `sync_applied_ops`.
    storage
        .sync_transaction::<(), StorageError, _>(|tx| {
            tx.mark_op_applied(
                "remote_op_1",
                "remote_deleted_island",
                "peer_dev",
                "0000000000000130-0000-peer",
                130,
            )?;
            Ok(())
        })
        .unwrap();

    let seeds = [
        ("existing_island", "Existing", ir_existing.as_str(), "seed"),
        (
            "local_deleted_island",
            "LocalDeleted",
            ir_local_del.as_str(),
            "seed",
        ),
        (
            "remote_deleted_island",
            "RemoteDeleted",
            ir_remote_del.as_str(),
            "seed",
        ),
        ("fresh_island", "Fresh", ir_fresh.as_str(), "seed"),
    ];

    let installed = storage
        .seed_missing_starter_islands_once(
            HolmStorage::STARTER_ISLANDS_SEEDED_META_KEY,
            &seeds,
            200,
        )
        .unwrap();
    assert_eq!(installed, vec!["fresh_island".to_string()]);
    assert_eq!(
        storage
            .get_sync_meta(HolmStorage::STARTER_ISLANDS_SEEDED_META_KEY)
            .unwrap()
            .as_deref(),
        Some("1")
    );

    // Marker writes zero oplog entries of its own; only island operations exist in oplog.
    let oplog_before = storage.list_unsynced_oplog().unwrap().len();
    // Deleting `fresh_island` and calling again must NOT resurrect anything because marker == "1".
    storage.delete_island("fresh_island", 250).unwrap();
    let second = storage
        .seed_missing_starter_islands_once(
            HolmStorage::STARTER_ISLANDS_SEEDED_META_KEY,
            &seeds,
            300,
        )
        .unwrap();
    assert!(second.is_empty());
    assert!(storage.get_island("fresh_island").unwrap().is_none());
    // Exactly +1 oplog from `delete_island`, +0 from the no-op second call.
    assert_eq!(
        storage.list_unsynced_oplog().unwrap().len(),
        oplog_before + 1
    );
}
