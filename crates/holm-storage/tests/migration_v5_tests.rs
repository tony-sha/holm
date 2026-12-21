use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use holm_storage::{
    attachment_rel_paths, is_valid_attachment_id, resolve_safe_attachment_path,
    sniff_allowed_image_mime, unlink_safe_paths, HolmStorage, IndexSlotBinding,
    ATTACHMENT_GC_GRACE_MS, SCHEMA_DDL, SCHEMA_V2_DDL, SCHEMA_V3_DDL, SCHEMA_V4_DDL,
    SCHEMA_VERSION,
};
use rusqlite::Connection;
use serde_json::json;

const MIN_JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01,
];
const MIN_JPEG_2: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x02,
];
const MIN_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
];
const MIN_WEBP: &[u8] = b"RIFF\x24\x00\x00\x00WEBPVP8 ";

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("holm_v5_{label}_{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn check_fk_zero(conn: &Connection) {
    let fk_issues: i64 = conn
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check;", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(fk_issues, 0, "PRAGMA foreign_key_check must return 0 rows");
}

#[test]
fn v4_to_v5_migration_preserves_island_order_and_fk_integrity() {
    let dir = temp_dir("v4_to_v5");
    let db_path = dir.join("holm.sqlite");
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
        conn.execute_batch(SCHEMA_V3_DDL).unwrap();
        conn.execute_batch(SCHEMA_V4_DDL).unwrap();
        // Insert 3 pre-v5 islands with distinct updated_at values.
        conn.execute(
            "INSERT INTO islands (island_id, name, head_rev_id, created_at, updated_at, archived_at)
             VALUES ('isl_old', 'Old', 'r1', 10, 100, NULL),
                    ('isl_mid', 'Mid', 'r2', 20, 200, NULL),
                    ('isl_new', 'New', 'r3', 30, 300, NULL)",
            [],
        )
        .unwrap();
        conn.execute_batch("PRAGMA user_version = 4;").unwrap();
    }

    let storage = HolmStorage::open(&db_path).unwrap();
    assert_eq!(SCHEMA_VERSION, 8);
    let ids: Vec<String> = storage
        .list_islands()
        .unwrap()
        .into_iter()
        .map(|r| r.island_id)
        .collect();
    // Pre-v5 visual order (`updated_at DESC`) is preserved as sort_order 0, 1, 2.
    assert_eq!(ids, vec!["isl_new", "isl_mid", "isl_old"]);

    // New island created after migration appends to the end.
    storage
        .create_island("isl_extra", "Extra", "{}", "init", 400)
        .unwrap();
    let ids_after_create: Vec<String> = storage
        .list_islands()
        .unwrap()
        .into_iter()
        .map(|r| r.island_id)
        .collect();
    assert_eq!(
        ids_after_create,
        vec!["isl_new", "isl_mid", "isl_old", "isl_extra"]
    );
    drop(storage);

    let conn = Connection::open(&db_path).unwrap();
    let ver: i64 = conn
        .query_row("PRAGMA user_version;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ver, SCHEMA_VERSION);
    check_fk_zero(&conn);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reorder_islands_persists_across_reopen_and_survives_middle_delete() {
    let dir = temp_dir("reorder");
    let db_path = dir.join("holm.sqlite");

    {
        let storage = HolmStorage::open(&db_path).unwrap();
        storage.create_island("a", "A", "{}", "init", 10).unwrap();
        storage.create_island("b", "B", "{}", "init", 20).unwrap();
        storage.create_island("c", "C", "{}", "init", 30).unwrap();
        storage.create_island("d", "D", "{}", "init", 40).unwrap();

        // Partial list + unknown id + duplicate id: listed come first in order, omitted keep relative order.
        storage
            .reorder_islands(&["c".into(), "missing".into(), "a".into(), "c".into()])
            .unwrap();
        let ids: Vec<String> = storage
            .list_islands()
            .unwrap()
            .into_iter()
            .map(|r| r.island_id)
            .collect();
        assert_eq!(ids, vec!["c", "a", "b", "d"]);

        // Idempotent second call.
        storage
            .reorder_islands(&["c".into(), "a".into(), "b".into(), "d".into()])
            .unwrap();
    }

    // Reopen and verify persistence.
    {
        let storage = HolmStorage::open(&db_path).unwrap();
        let ids: Vec<String> = storage
            .list_islands()
            .unwrap()
            .into_iter()
            .map(|r| r.island_id)
            .collect();
        assert_eq!(ids, vec!["c", "a", "b", "d"]);

        // Deleting a middle island keeps remaining islands ordered cleanly.
        storage.delete_island("a", 100).unwrap();
        let after_del: Vec<String> = storage
            .list_islands()
            .unwrap()
            .into_iter()
            .map(|r| r.island_id)
            .collect();
        assert_eq!(after_del, vec!["c", "b", "d"]);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn attachment_validation_rejects_bad_ids_mimes_traversal_and_symlinks() {
    assert_eq!(
        sniff_allowed_image_mime(MIN_JPEG),
        Some(("image/jpeg", "jpg"))
    );
    assert_eq!(
        sniff_allowed_image_mime(MIN_PNG),
        Some(("image/png", "png"))
    );
    assert_eq!(
        sniff_allowed_image_mime(MIN_WEBP),
        Some(("image/webp", "webp"))
    );
    assert_eq!(
        sniff_allowed_image_mime(b"<svg xmlns='http://www.w3.org/2000/svg'>"),
        None
    );
    assert_eq!(sniff_allowed_image_mime(b"GIF89a"), None);
    assert_eq!(sniff_allowed_image_mime(b"<!DOCTYPE html>"), None);

    assert!(!is_valid_attachment_id("not-hex"));
    assert!(!is_valid_attachment_id(&"A".repeat(64)));
    assert!(!is_valid_attachment_id(&"a".repeat(63)));
    assert!(is_valid_attachment_id(&"a".repeat(64)));
    assert!(attachment_rel_paths("../escape", "jpg").is_err());

    let dir = temp_dir("att_security");
    let root = dir.join("media");
    assert!(resolve_safe_attachment_path(&root, "attachments/../secret").is_err());
    assert!(resolve_safe_attachment_path(&root, "/etc/passwd").is_err());

    #[cfg(unix)]
    {
        let shard = root.join("attachments/aa");
        std::fs::create_dir_all(&shard).unwrap();
        let target = dir.join("outside.jpg");
        std::fs::write(&target, MIN_JPEG).unwrap();
        let link = shard.join(format!("{}.jpg", "a".repeat(64)));
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let rel = format!("attachments/aa/{}.jpg", "a".repeat(64));
        assert!(resolve_safe_attachment_path(&root, &rel).is_err());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn soft_delete_retains_attachments_until_grace_period_and_delete_island_cleans_exclusive_only() {
    let dir = temp_dir("att_gc");
    let db_path = dir.join("holm.sqlite");
    let root = dir.join("media");
    let storage = HolmStorage::open(&db_path).unwrap();

    storage
        .create_island("isl_1", "One", "{}", "init", 100)
        .unwrap();
    storage
        .create_island("isl_2", "Two", "{}", "init", 100)
        .unwrap();

    let exclusive = storage
        .store_media_attachment_files(&root, MIN_JPEG, MIN_JPEG, 800, 600, 1_000)
        .unwrap();
    let shared = storage
        .store_media_attachment_files(&root, MIN_JPEG_2, MIN_JPEG, 800, 600, 1_000)
        .unwrap();

    let mut payload_excl = BTreeMap::new();
    payload_excl.insert("photo".to_string(), json!(exclusive.attachment_id));
    let rec_1 = storage
        .insert_record(
            "isl_1",
            "entry",
            1,
            payload_excl,
            &IndexSlotBinding::empty(),
            1_000,
        )
        .unwrap();
    storage
        .bind_attachment_ref(
            "isl_1",
            "entry",
            &rec_1.record_id,
            "photo",
            &exclusive.attachment_id,
            1_000,
        )
        .unwrap();

    let mut payload_shared = BTreeMap::new();
    payload_shared.insert("photo".to_string(), json!(shared.attachment_id));
    let rec_shared_1 = storage
        .insert_record(
            "isl_1",
            "entry",
            1,
            payload_shared.clone(),
            &IndexSlotBinding::empty(),
            1_000,
        )
        .unwrap();
    let rec_shared_2 = storage
        .insert_record(
            "isl_2",
            "entry",
            1,
            payload_shared,
            &IndexSlotBinding::empty(),
            1_000,
        )
        .unwrap();
    storage
        .bind_attachment_ref(
            "isl_1",
            "entry",
            &rec_shared_1.record_id,
            "photo",
            &shared.attachment_id,
            1_000,
        )
        .unwrap();
    storage
        .bind_attachment_ref(
            "isl_2",
            "entry",
            &rec_shared_2.record_id,
            "photo",
            &shared.attachment_id,
            1_000,
        )
        .unwrap();

    // 1. Soft-delete rec_1 -> attachment_refs and disk files MUST remain intact (for 4s undo toast).
    storage
        .soft_delete_record("isl_1", "entry", &rec_1.record_id, 2_000)
        .unwrap();
    assert_eq!(
        storage
            .list_attachment_refs_for_record("isl_1", "entry", &rec_1.record_id)
            .unwrap()
            .len(),
        1
    );
    assert!(storage
        .resolve_media_attachment_path(&root, &exclusive.attachment_id, false)
        .unwrap()
        .is_some());

    // 2. Running GC within the grace period retains the soft-deleted attachment.
    let early_gc = storage
        .gc_orphan_attachments(&root, 2_000 + 4_000, ATTACHMENT_GC_GRACE_MS)
        .unwrap();
    assert_eq!(early_gc.removed_refs, 0);
    assert_eq!(early_gc.removed_metadata, 0);
    assert!(storage
        .resolve_media_attachment_path(&root, &exclusive.attachment_id, false)
        .unwrap()
        .is_some());

    // 3. Running GC after grace period expires removes ref, metadata, and files.
    let late_gc = storage
        .gc_orphan_attachments(
            &root,
            2_000 + ATTACHMENT_GC_GRACE_MS + 1,
            ATTACHMENT_GC_GRACE_MS,
        )
        .unwrap();
    assert_eq!(late_gc.removed_refs, 1);
    assert_eq!(late_gc.removed_metadata, 1);
    assert_eq!(late_gc.removed_files, 2);
    assert!(storage
        .get_media_attachment(&exclusive.attachment_id)
        .unwrap()
        .is_none());
    assert!(storage
        .resolve_media_attachment_path(&root, &shared.attachment_id, false)
        .unwrap()
        .is_some());

    // 4. Delete isl_1 while isl_2 still shares `shared` -> `shared` survives!
    let outcome_1 = storage.delete_island_with_orphans("isl_1", 5_000).unwrap();
    assert!(outcome_1.deleted);
    assert!(outcome_1.orphan_paths.is_empty());
    assert!(storage
        .get_media_attachment(&shared.attachment_id)
        .unwrap()
        .is_some());

    // 5. Delete isl_2 -> now `shared` becomes orphan and is returned for post-commit unlink.
    let outcome_2 = storage.delete_island_with_orphans("isl_2", 6_000).unwrap();
    assert!(outcome_2.deleted);
    assert_eq!(outcome_2.orphan_paths.len(), 2);
    assert!(storage
        .get_media_attachment(&shared.attachment_id)
        .unwrap()
        .is_none());
    let skipped = unlink_safe_paths(&root, &outcome_2.orphan_paths);
    assert!(skipped.is_empty());
    assert!(!root.join(&shared.rel_path).exists());
    assert!(!root.join(&shared.thumb_path).exists());

    drop(storage);
    let conn = Connection::open(&db_path).unwrap();
    check_fk_zero(&conn);
    let _ = std::fs::remove_dir_all(&dir);
}
