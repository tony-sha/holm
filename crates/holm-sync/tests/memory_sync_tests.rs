use std::collections::BTreeMap;

use holm_storage::{
    blob_status, op_kind, DownloadedBlob, HolmStorage, MemoryCategory, GLOBAL_PREFS_ISLAND_ID,
    META_MEMORY_SYNC_V2_RESCAN_DONE,
};
use holm_sync::{
    generate_identity, ingest_remote_blobs, open_envelope, prepare_push, prepare_push_with_options,
    rescan_quarantined_blobs_for_v2_once, seal_batch, RemoteSyncBlob, SyncBlobFailureKind,
    SyncDeltaBatch, SyncOpEnvelope, BATCH_VERSION, BATCH_VERSION_GLOBAL_PREFS,
};
use serde_json::json;

const TZ_OFFSET_SECS: i32 = 8 * 3600;

#[test]
fn prepare_push_defaults_off_and_emits_batch_version_2_only_for_global_prefs() {
    let key = generate_identity().unwrap().master_key;
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_a")).unwrap();
    storage
        .create_island("water", "饮水", r#"{"ir_version":"0.5","meta":{"island_id":"water","name":"饮水","icon":"drop.fill","accent":"cyan"},"schema":{"entities":{}},"state":{},"queries":{},"views":{"home":{"id":"h","type":"page","title":"饮水","children":[]}},"actions":{}}"#, "init", 1_000)
        .unwrap();
    storage
        .upsert_shaper_memory(
            Some("mem_1"),
            MemoryCategory::UnitThreshold,
            "unit.volume",
            "Water unit ml",
            true,
            1_100,
        )
        .unwrap();

    // Default prepare_push must NOT emit global prefs blobs.
    let default_blobs = prepare_push(&storage, "dev_a", &key).unwrap();
    assert_eq!(default_blobs.len(), 1);
    let business_batch = open_envelope(&default_blobs[0].bytes, &key).unwrap();
    assert_eq!(business_batch.island_id, "water");
    assert_eq!(business_batch.batch_version, BATCH_VERSION);
    assert_eq!(business_batch.batch_version, 1);

    // Explicit opt-in emits global prefs blob with batch_version = 2 and business island with 1.
    let opt_in_blobs = prepare_push_with_options(&storage, "dev_a", &key, true).unwrap();
    assert_eq!(opt_in_blobs.len(), 2);

    let mut seen_versions = BTreeMap::new();
    for blob in &opt_in_blobs {
        let batch = open_envelope(&blob.bytes, &key).unwrap();
        seen_versions.insert(batch.island_id, batch.batch_version);
    }
    assert_eq!(seen_versions.get("water"), Some(&BATCH_VERSION));
    assert_eq!(
        seen_versions.get(GLOBAL_PREFS_ISLAND_ID),
        Some(&BATCH_VERSION_GLOBAL_PREFS)
    );
    assert_eq!(seen_versions.get(GLOBAL_PREFS_ISLAND_ID), Some(&2));
}

#[test]
fn open_envelope_enforces_batch_version_vs_island_scope() {
    let key = generate_identity().unwrap().master_key;

    // Business island claiming batch_version = 2 must be rejected.
    let bad_business = seal_batch(
        &key,
        &SyncDeltaBatch {
            batch_version: BATCH_VERSION_GLOBAL_PREFS,
            island_id: "water".to_string(),
            device_id: "dev_a".to_string(),
            seq: 1,
            min_hlc: "0000000000001000-0000-dev_a".to_string(),
            max_hlc: "0000000000001000-0000-dev_a".to_string(),
            ops: Vec::new(),
        },
    )
    .unwrap();
    assert_eq!(
        open_envelope(&bad_business, &key).unwrap_err().0,
        SyncBlobFailureKind::CorruptPayload
    );

    // Global prefs claiming batch_version = 1 must be rejected.
    let bad_prefs = seal_batch(
        &key,
        &SyncDeltaBatch {
            batch_version: BATCH_VERSION,
            island_id: GLOBAL_PREFS_ISLAND_ID.to_string(),
            device_id: "dev_a".to_string(),
            seq: 2,
            min_hlc: "0000000000001000-0000-dev_a".to_string(),
            max_hlc: "0000000000001000-0000-dev_a".to_string(),
            ops: Vec::new(),
        },
    )
    .unwrap();
    assert_eq!(
        open_envelope(&bad_prefs, &key).unwrap_err().0,
        SyncBlobFailureKind::CorruptPayload
    );
}

#[test]
fn two_device_memory_sync_field_lww_and_hlc_delete_revive() {
    let key = generate_identity().unwrap().master_key;
    let dev_a = HolmStorage::open_in_memory_with_node_id(Some("dev_a")).unwrap();
    let dev_b = HolmStorage::open_in_memory_with_node_id(Some("dev_b")).unwrap();

    // Device A creates a memory and syncs to Device B.
    let mem = dev_a
        .upsert_shaper_memory(
            Some("mem_shared"),
            MemoryCategory::UnitThreshold,
            "unit.caffeine",
            "Caffeine alert 300mg",
            true,
            1_000,
        )
        .unwrap();
    let a_blobs_1 = prepare_push_with_options(&dev_a, "dev_a", &key, true).unwrap();
    let remote_1: Vec<RemoteSyncBlob> = a_blobs_1
        .iter()
        .map(|b| RemoteSyncBlob {
            name: b.file_name.clone(),
            bytes: b.bytes.clone(),
            etag: None,
        })
        .collect();
    let report = ingest_remote_blobs(&dev_b, &remote_1, &key, 1_100, TZ_OFFSET_SECS).unwrap();
    assert!(report.blob_failures.is_empty());
    assert_eq!(report.applied_ops_count, 1);
    assert_eq!(
        dev_b
            .get_shaper_memory(&mem.memory_id)
            .unwrap()
            .unwrap()
            .content,
        "Caffeine alert 300mg"
    );
    dev_a
        .mark_oplog_synced(&a_blobs_1[0].op_ids, 1_100)
        .unwrap();

    // Concurrent edits: Device A updates content (t=2000), Device B toggles enabled=false (t=2500).
    dev_a
        .upsert_shaper_memory(
            Some(&mem.memory_id),
            MemoryCategory::UnitThreshold,
            "unit.caffeine",
            "Caffeine alert 250mg",
            true,
            2_000,
        )
        .unwrap();
    dev_b
        .upsert_shaper_memory(
            Some(&mem.memory_id),
            MemoryCategory::UnitThreshold,
            "unit.caffeine",
            "Caffeine alert 300mg",
            false,
            2_500,
        )
        .unwrap();

    let a_blobs_2 = prepare_push_with_options(&dev_a, "dev_a", &key, true).unwrap();
    let b_blobs_2 = prepare_push_with_options(&dev_b, "dev_b", &key, true).unwrap();

    ingest_remote_blobs(
        &dev_a,
        &[RemoteSyncBlob {
            name: b_blobs_2[0].file_name.clone(),
            bytes: b_blobs_2[0].bytes.clone(),
            etag: None,
        }],
        &key,
        3_000,
        TZ_OFFSET_SECS,
    )
    .unwrap();
    ingest_remote_blobs(
        &dev_b,
        &[RemoteSyncBlob {
            name: a_blobs_2[0].file_name.clone(),
            bytes: a_blobs_2[0].bytes.clone(),
            etag: None,
        }],
        &key,
        3_000,
        TZ_OFFSET_SECS,
    )
    .unwrap();

    let final_a = dev_a.get_shaper_memory(&mem.memory_id).unwrap().unwrap();
    let final_b = dev_b.get_shaper_memory(&mem.memory_id).unwrap().unwrap();
    assert_eq!(final_a.content, "Caffeine alert 250mg");
    assert_eq!(final_b.content, "Caffeine alert 250mg");
    assert!(!final_a.enabled);
    assert!(!final_b.enabled);

    dev_a
        .mark_oplog_synced(&a_blobs_2[0].op_ids, 3_000)
        .unwrap();
    dev_b
        .mark_oplog_synced(&b_blobs_2[0].op_ids, 3_000)
        .unwrap();

    // Device A deletes at t=4000; stale upsert at t=3500 must NOT revive it.
    dev_a.delete_shaper_memory(&mem.memory_id, 4_000).unwrap();
    let a_del = prepare_push_with_options(&dev_a, "dev_a", &key, true).unwrap();
    ingest_remote_blobs(
        &dev_b,
        &[RemoteSyncBlob {
            name: a_del[0].file_name.clone(),
            bytes: a_del[0].bytes.clone(),
            etag: None,
        }],
        &key,
        4_100,
        TZ_OFFSET_SECS,
    )
    .unwrap();
    assert!(dev_b.get_shaper_memory(&mem.memory_id).unwrap().is_none());

    let stale_upsert = seal_batch(
        &key,
        &SyncDeltaBatch {
            batch_version: BATCH_VERSION_GLOBAL_PREFS,
            island_id: GLOBAL_PREFS_ISLAND_ID.to_string(),
            device_id: "dev_c".to_string(),
            seq: 1,
            min_hlc: "0000000000003500-0000-dev_c".to_string(),
            max_hlc: "0000000000003500-0000-dev_c".to_string(),
            ops: vec![SyncOpEnvelope {
                op_id: "op_stale_revive".to_string(),
                op_kind: op_kind::MEMORY_UPSERT.to_string(),
                hlc_ts: "0000000000003500-0000-dev_c".to_string(),
                payload_json: json!({
                    "memory_id": mem.memory_id,
                    "category": "unit_threshold",
                    "key_slug": "unit.caffeine",
                    "content": "Stale content should not revive",
                    "enabled": true,
                    "field_hlcs": {
                        "category": "0000000000003500-0000-dev_c",
                        "key_slug": "0000000000003500-0000-dev_c",
                        "content": "0000000000003500-0000-dev_c",
                        "enabled": "0000000000003500-0000-dev_c"
                    },
                    "hlc_ts": "0000000000003500-0000-dev_c",
                    "updated_at": 3500
                })
                .to_string(),
            }],
        },
    )
    .unwrap();
    ingest_remote_blobs(
        &dev_b,
        &[RemoteSyncBlob {
            name: "0000000000003500-0000-dev_c-dev_c.holmblob".to_string(),
            bytes: stale_upsert,
            etag: None,
        }],
        &key,
        4_200,
        TZ_OFFSET_SECS,
    )
    .unwrap();
    assert!(
        dev_b.get_shaper_memory(&mem.memory_id).unwrap().is_none(),
        "stale upsert must not revive newer tombstone"
    );

    // Strictly newer upsert at t=5000 MUST revive the deleted memory entry (HLC LWW delete/revive).
    dev_a
        .upsert_shaper_memory(
            Some(&mem.memory_id),
            MemoryCategory::UnitThreshold,
            "unit.caffeine",
            "Revived caffeine limit 200mg",
            true,
            5_000,
        )
        .unwrap();
    dev_a.mark_oplog_synced(&a_del[0].op_ids, 4_100).unwrap();
    let a_revive = prepare_push_with_options(&dev_a, "dev_a", &key, true).unwrap();
    ingest_remote_blobs(
        &dev_b,
        &[RemoteSyncBlob {
            name: a_revive[0].file_name.clone(),
            bytes: a_revive[0].bytes.clone(),
            etag: None,
        }],
        &key,
        5_100,
        TZ_OFFSET_SECS,
    )
    .unwrap();
    let revived = dev_b.get_shaper_memory(&mem.memory_id).unwrap().unwrap();
    assert_eq!(revived.content, "Revived caffeine limit 200mg");
    assert!(revived.enabled);
    assert!(revived.deleted_at.is_none());
    assert!(revived.deleted_hlc.is_none());

    // Out-of-order stale delete (t=4500 < t=5000) must NOT delete the revived memory.
    let stale_delete = seal_batch(
        &key,
        &SyncDeltaBatch {
            batch_version: BATCH_VERSION_GLOBAL_PREFS,
            island_id: GLOBAL_PREFS_ISLAND_ID.to_string(),
            device_id: "dev_d".to_string(),
            seq: 1,
            min_hlc: "0000000000004500-0000-dev_d".to_string(),
            max_hlc: "0000000000004500-0000-dev_d".to_string(),
            ops: vec![SyncOpEnvelope {
                op_id: "op_stale_del".to_string(),
                op_kind: op_kind::MEMORY_DELETE.to_string(),
                hlc_ts: "0000000000004500-0000-dev_d".to_string(),
                payload_json: json!({
                    "memory_id": mem.memory_id,
                    "deleted_at": 4500,
                    "hlc_ts": "0000000000004500-0000-dev_d"
                })
                .to_string(),
            }],
        },
    )
    .unwrap();
    ingest_remote_blobs(
        &dev_b,
        &[RemoteSyncBlob {
            name: "0000000000004500-0000-dev_d-dev_d.holmblob".to_string(),
            bytes: stale_delete,
            etag: None,
        }],
        &key,
        5_200,
        TZ_OFFSET_SECS,
    )
    .unwrap();
    assert!(
        dev_b.get_shaper_memory(&mem.memory_id).unwrap().is_some(),
        "stale delete must not override strictly newer active memory"
    );
}

#[test]
fn unknown_op_kind_is_parked_in_sync_pending_ops_without_marking_applied() {
    let key = generate_identity().unwrap().master_key;
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_local")).unwrap();

    let future_blob = seal_batch(
        &key,
        &SyncDeltaBatch {
            batch_version: BATCH_VERSION_GLOBAL_PREFS,
            island_id: GLOBAL_PREFS_ISLAND_ID.to_string(),
            device_id: "dev_future".to_string(),
            seq: 1,
            min_hlc: "0000000000009000-0000-dev_future".to_string(),
            max_hlc: "0000000000009000-0000-dev_future".to_string(),
            ops: vec![SyncOpEnvelope {
                op_id: "op_future_v3_001".to_string(),
                op_kind: "future_pref_v3_op".to_string(),
                hlc_ts: "0000000000009000-0000-dev_future".to_string(),
                payload_json: json!({"example": true}).to_string(),
            }],
        },
    )
    .unwrap();

    let report = ingest_remote_blobs(
        &storage,
        &[RemoteSyncBlob {
            name: "0000000000009000-0000-dev_future-dev_future.holmblob".to_string(),
            bytes: future_blob,
            etag: None,
        }],
        &key,
        9_100,
        TZ_OFFSET_SECS,
    )
    .unwrap();

    assert!(report.blob_failures.is_empty());
    assert_eq!(report.applied_ops_count, 0);
    assert_eq!(report.pending_ops_count, 1);
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("unknown op_kind") && w.contains("future_pref_v3_op")),
        "expected warning for unknown op_kind: {:?}",
        report.warnings
    );

    storage
        .sync_transaction::<(), holm_storage::StorageError, _>(|tx| {
            assert!(
                !tx.is_op_applied("op_future_v3_001")?,
                "unknown op_kind must NEVER be marked in sync_applied_ops"
            );
            let pending = tx.list_pending_ops()?;
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].op_id, "op_future_v3_001");
            assert_eq!(pending[0].reason, "unknown_op_kind");
            Ok(())
        })
        .unwrap();
}

#[test]
fn memory_op_in_business_island_and_sensitive_remote_memory_are_rejected() {
    let key = generate_identity().unwrap().master_key;
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_guard")).unwrap();

    let wrong_scope = seal_batch(
        &key,
        &SyncDeltaBatch {
            batch_version: BATCH_VERSION,
            island_id: "water".to_string(),
            device_id: "dev_x".to_string(),
            seq: 1,
            min_hlc: "0000000000001000-0000-dev_x".to_string(),
            max_hlc: "0000000000001000-0000-dev_x".to_string(),
            ops: vec![SyncOpEnvelope {
                op_id: "op_bad_scope".to_string(),
                op_kind: op_kind::MEMORY_UPSERT.to_string(),
                hlc_ts: "0000000000001000-0000-dev_x".to_string(),
                payload_json: json!({
                    "memory_id": "m_bad",
                    "category": "style_layout",
                    "key_slug": "k",
                    "content": "Safe text",
                    "enabled": true,
                    "hlc_ts": "0000000000001000-0000-dev_x",
                    "updated_at": 1000
                })
                .to_string(),
            }],
        },
    )
    .unwrap();

    let r1 = ingest_remote_blobs(
        &storage,
        &[RemoteSyncBlob {
            name: "0000000000001000-0000-dev_x-dev_x.holmblob".to_string(),
            bytes: wrong_scope,
            etag: None,
        }],
        &key,
        1_100,
        TZ_OFFSET_SECS,
    )
    .unwrap();
    assert_eq!(r1.blob_failures.len(), 1);
    assert_eq!(
        r1.blob_failures[0].kind,
        SyncBlobFailureKind::CorruptPayload
    );

    // Tampered remote memory carrying an API key must be blocked by privacy guard.
    let leaky_remote = seal_batch(
        &key,
        &SyncDeltaBatch {
            batch_version: BATCH_VERSION_GLOBAL_PREFS,
            island_id: GLOBAL_PREFS_ISLAND_ID.to_string(),
            device_id: "dev_x".to_string(),
            seq: 2,
            min_hlc: "0000000000002000-0000-dev_x".to_string(),
            max_hlc: "0000000000002000-0000-dev_x".to_string(),
            ops: vec![SyncOpEnvelope {
                op_id: "op_leaky".to_string(),
                op_kind: op_kind::MEMORY_UPSERT.to_string(),
                hlc_ts: "0000000000002000-0000-dev_x".to_string(),
                payload_json: json!({
                    "memory_id": "m_leaky",
                    "category": "style_layout",
                    "key_slug": "secret",
                    "content": "api key sk-secret1234567890",
                    "enabled": true,
                    "hlc_ts": "0000000000002000-0000-dev_x",
                    "updated_at": 2000
                })
                .to_string(),
            }],
        },
    )
    .unwrap();
    let r2 = ingest_remote_blobs(
        &storage,
        &[RemoteSyncBlob {
            name: "0000000000002000-0000-dev_x-dev_x.holmblob".to_string(),
            bytes: leaky_remote,
            etag: None,
        }],
        &key,
        2_100,
        TZ_OFFSET_SECS,
    )
    .unwrap();
    assert!(storage.list_shaper_memories(true).unwrap().is_empty());
    assert!(r2.warnings.iter().any(|w| w.contains("privacy guard")));
}

#[test]
fn sync_rescan_quarantined_blobs_for_v2_runs_once() {
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_r")).unwrap();
    storage
        .mark_blobs_downloaded(
            &[DownloadedBlob {
                blob_name: "q1.holmblob".to_string(),
                etag: None,
                size_bytes: 12,
                status: blob_status::CORRUPT_QUARANTINED.to_string(),
            }],
            100,
        )
        .unwrap();
    assert_eq!(
        rescan_quarantined_blobs_for_v2_once(&storage).unwrap(),
        vec!["q1.holmblob".to_string()]
    );
    assert_eq!(
        storage
            .get_sync_meta(META_MEMORY_SYNC_V2_RESCAN_DONE)
            .unwrap()
            .as_deref(),
        Some("1")
    );
    assert!(rescan_quarantined_blobs_for_v2_once(&storage)
        .unwrap()
        .is_empty());
}
