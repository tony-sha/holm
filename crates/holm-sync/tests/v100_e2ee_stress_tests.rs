use std::collections::BTreeMap;

use holm_storage::{
    HolmStorage, IndexSlotBinding, MemoryCategory, NewAgentMessage, NewAgentRoutineRun,
    NewMcpAuditLogEntry, UpsertAgentRoutine, GLOBAL_PREFS_ISLAND_ID,
};
use holm_sync::{
    build_canonical_aad, compute_island_tag, compute_key_fingerprint, generate_identity,
    ingest_remote_blobs, open_envelope, prepare_push, prepare_push_with_options, seal_batch,
    MasterKey, RemoteSyncBlob, SyncBlobFailureKind, SyncDeltaBatch, SyncOpEnvelope, BATCH_VERSION,
    BATCH_VERSION_GLOBAL_PREFS, ENVELOPE_MAGIC, ENVELOPE_VERSION,
};
use serde_json::{json, Value};

const TZ_OFFSET_SECS: i32 = 8 * 3600;

fn sample_ir_json(island_id: &str, name: &str) -> String {
    json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": island_id,
            "name": name,
            "icon": "sparkles",
            "accent": "teal"
        },
        "schema": {
            "entities": {
                "note": {
                    "fields": {
                        "title": { "field_type": "text", "required": true, "index_slot": "text_1" },
                        "mood": { "field_type": "text", "required": false },
                        "priority": { "field_type": "number", "required": false, "index_slot": "num_1" },
                        "note_body": { "field_type": "text", "required": false },
                        "logged_at": { "field_type": "timestamp", "required": true, "index_slot": "ts_1" }
                    }
                }
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": name,
                "children": [
                    { "id": "intro_note", "type": "text", "content": name }
                ]
            }
        }
    })
    .to_string()
}

fn note_binding() -> IndexSlotBinding {
    IndexSlotBinding {
        text_1: Some("title".to_string()),
        num_1: Some("priority".to_string()),
        ts_1: Some("logged_at".to_string()),
    }
}

fn push_to_remote(
    from: &HolmStorage,
    dev: &str,
    key: &MasterKey,
    include_global_prefs: bool,
    now_ms: i64,
) -> Vec<RemoteSyncBlob> {
    let blobs = prepare_push_with_options(from, dev, key, include_global_prefs)
        .expect("prepare_push_with_options");
    let op_ids: Vec<String> = blobs.iter().flat_map(|b| b.op_ids.clone()).collect();
    let remote = blobs
        .into_iter()
        .map(|b| RemoteSyncBlob {
            name: b.file_name,
            bytes: b.bytes,
            etag: Some("etag-v100".to_string()),
        })
        .collect();
    from.mark_oplog_synced(&op_ids, now_ms)
        .expect("mark_oplog_synced");
    remote
}

fn converge_three_devices(
    devs: [(&HolmStorage, &str); 3],
    key: &MasterKey,
    include_prefs: bool,
    base_ms: i64,
) {
    let mut all_blobs = Vec::new();
    for (idx, (storage, dev_id)) in devs.iter().enumerate() {
        all_blobs.extend(push_to_remote(
            storage,
            dev_id,
            key,
            include_prefs,
            base_ms + idx as i64,
        ));
    }
    for (idx, (storage, _)) in devs.iter().enumerate() {
        let report = ingest_remote_blobs(
            storage,
            &all_blobs,
            key,
            base_ms + 100 + idx as i64,
            TZ_OFFSET_SECS,
        )
        .expect("ingest_remote_blobs");
        assert!(
            report.blob_failures.is_empty(),
            "unexpected blob failures: {:?}",
            report.blob_failures
        );
    }
}

#[test]
fn v100_three_device_concurrent_hlc_field_lww_with_clock_rollback() {
    let key = generate_identity().expect("identity").master_key;
    let ir_json = sample_ir_json("decision_lab", "Decision Lab");

    let dev_a = HolmStorage::open_in_memory_with_node_id(Some("dev_a")).unwrap();
    let dev_b = HolmStorage::open_in_memory_with_node_id(Some("dev_b")).unwrap();
    let dev_c = HolmStorage::open_in_memory_with_node_id(Some("dev_c")).unwrap();

    // All 3 devices install the exact same deterministic seed island -> zero false forks.
    for s in [&dev_a, &dev_b, &dev_c] {
        s.install_deterministic_seed("decision_lab", "Decision Lab", &ir_json, "seed", 1_000)
            .expect("install seed");
    }

    // Device A inserts a shared record and syncs to B and C.
    let mut initial = BTreeMap::new();
    initial.insert("title".to_string(), Value::from("Initial Title"));
    initial.insert("mood".to_string(), Value::from("calm"));
    initial.insert("priority".to_string(), Value::from(1));
    initial.insert("note_body".to_string(), Value::from("base"));
    initial.insert("logged_at".to_string(), Value::from(10_000_i64));
    let rec = dev_a
        .insert_record("decision_lab", "note", 1, initial, &note_binding(), 10_000)
        .expect("insert initial record");
    let rec_id = rec.record_id;

    let init_blobs = push_to_remote(&dev_a, "dev_a", &key, false, 10_001);
    for peer in [&dev_b, &dev_c] {
        ingest_remote_blobs(peer, &init_blobs, &key, 10_002, TZ_OFFSET_SECS)
            .expect("sync initial record");
    }

    // Concurrent offline edits:
    // - Device A updates `mood` (non-conflicting) and `title` at t=20_000.
    // - Device B suffers physical clock rollback to t=5_000 (HLC must stay monotonic!) and updates `note_body` (non-conflicting) + `title`.
    // - Device C updates `priority` (non-conflicting) and `title` at t=25_000 (highest HLC winner).
    let mut patch_a = BTreeMap::new();
    patch_a.insert("mood".to_string(), Value::from("focused"));
    patch_a.insert("title".to_string(), Value::from("Title From A"));
    dev_a
        .update_record(
            "decision_lab",
            "note",
            &rec_id,
            1,
            patch_a,
            &note_binding(),
            20_000,
        )
        .unwrap();

    let mut patch_b = BTreeMap::new();
    patch_b.insert(
        "note_body".to_string(),
        Value::from("Body From B (rollback)"),
    );
    patch_b.insert("title".to_string(), Value::from("Title From B"));
    dev_b
        .update_record(
            "decision_lab",
            "note",
            &rec_id,
            1,
            patch_b,
            &note_binding(),
            5_000, // intentional physical clock rollback
        )
        .unwrap();

    let mut patch_c = BTreeMap::new();
    patch_c.insert("priority".to_string(), Value::from(9));
    patch_c.insert("title".to_string(), Value::from("Title From C"));
    dev_c
        .update_record(
            "decision_lab",
            "note",
            &rec_id,
            1,
            patch_c,
            &note_binding(),
            25_000,
        )
        .unwrap();

    converge_three_devices(
        [(&dev_a, "dev_a"), (&dev_b, "dev_b"), (&dev_c, "dev_c")],
        &key,
        false,
        30_000,
    );

    // Verify Strong Eventual Consistency across all 3 devices: zero lost non-conflicting fields,
    // and deterministic winning title from highest HLC (Device C).
    let snapshots: Vec<BTreeMap<String, Value>> = [&dev_a, &dev_b, &dev_c]
        .iter()
        .map(|s| {
            s.get_record("decision_lab", "note", &rec_id)
                .unwrap()
                .expect("record exists")
                .payload
        })
        .collect();

    assert_eq!(snapshots[0], snapshots[1]);
    assert_eq!(snapshots[1], snapshots[2]);
    let merged = &snapshots[0];
    assert_eq!(merged["title"], json!("Title From C"));
    assert_eq!(merged["mood"], json!("focused"));
    assert_eq!(merged["note_body"], json!("Body From B (rollback)"));
    assert_eq!(merged["priority"], json!(9));
}

#[test]
fn v100_out_of_order_duplicate_replay_v1_and_v2() {
    let key = generate_identity().expect("identity").master_key;
    let src = HolmStorage::open_in_memory_with_node_id(Some("dev_src")).unwrap();
    let ordered_dst = HolmStorage::open_in_memory_with_node_id(Some("dev_ord")).unwrap();
    let shuffled_dst = HolmStorage::open_in_memory_with_node_id(Some("dev_shf")).unwrap();

    let ir_json = sample_ir_json("life_lab", "Life Lab");
    src.create_island("life_lab", "Life Lab", &ir_json, "init", 1_000)
        .unwrap();
    let mut blobs = push_to_remote(&src, "dev_src", &key, true, 1_001);

    for i in 0..5 {
        let mut row = BTreeMap::new();
        row.insert("title".to_string(), Value::from(format!("Entry {i}")));
        row.insert("logged_at".to_string(), Value::from(2_000 + i * 100));
        src.insert_record("life_lab", "note", 1, row, &note_binding(), 2_000 + i * 100)
            .unwrap();
        blobs.extend(push_to_remote(&src, "dev_src", &key, true, 2_010 + i * 100));
    }
    // Add global prefs (batch_version = 2).
    src.upsert_shaper_memory(
        Some("mem_pref_1"),
        MemoryCategory::UnitThreshold,
        "unit.sleep",
        "Prefer hours",
        true,
        3_000,
    )
    .unwrap();
    blobs.extend(push_to_remote(&src, "dev_src", &key, true, 3_001));

    // Confirm both batch_version = 1 and batch_version = 2 appear.
    let mut versions = Vec::new();
    for b in &blobs {
        let batch = open_envelope(&b.bytes, &key).expect("open_envelope");
        versions.push(batch.batch_version);
    }
    assert!(versions.contains(&BATCH_VERSION));
    assert!(versions.contains(&BATCH_VERSION_GLOBAL_PREFS));

    // Ordered delivery.
    let ord_report = ingest_remote_blobs(&ordered_dst, &blobs, &key, 4_000, TZ_OFFSET_SECS)
        .expect("ordered ingest");
    assert!(ord_report.blob_failures.is_empty());
    assert!(
        ord_report.warnings.is_empty(),
        "unexpected warnings: {:?}",
        ord_report.warnings
    );

    // Reverse/shuffle order and replay 3 times.
    let mut shuffled = blobs.clone();
    shuffled.reverse();
    let half = shuffled.len() / 2;
    shuffled.rotate_left(half);
    for round in 0..3 {
        let r = ingest_remote_blobs(
            &shuffled_dst,
            &shuffled,
            &key,
            4_100 + round,
            TZ_OFFSET_SECS,
        )
        .expect("shuffled replay");
        assert!(r.blob_failures.is_empty());
    }

    let ord_recs = ordered_dst.list_records("life_lab", "note", None).unwrap();
    let shf_recs = shuffled_dst.list_records("life_lab", "note", None).unwrap();
    assert_eq!(ord_recs.len(), 5);
    assert_eq!(shf_recs.len(), 5);
    let ord_titles: Vec<&Value> = ord_recs.iter().map(|r| &r.payload["title"]).collect();
    let shf_titles: Vec<&Value> = shf_recs.iter().map(|r| &r.payload["title"]).collect();
    assert_eq!(ord_titles, shf_titles);

    let ord_mems = ordered_dst.list_shaper_memories(false).unwrap();
    let shf_mems = shuffled_dst.list_shaper_memories(false).unwrap();
    assert_eq!(ord_mems.len(), 1);
    assert_eq!(shf_mems.len(), 1);
    assert_eq!(ord_mems[0].content, shf_mems[0].content);
}

#[test]
fn v100_island_delete_tombstone_isolates_siblings_and_global_v8_rows() {
    let key = generate_identity().expect("identity").master_key;
    let dev_a = HolmStorage::open_in_memory_with_node_id(Some("dev_a")).unwrap();
    let dev_b = HolmStorage::open_in_memory_with_node_id(Some("dev_b")).unwrap();

    let islands = [
        "life_lab",
        "weekend_handoff",
        "decision_journal",
        "object_afterlife",
        "temp_rule_lab",
        "user_manual",
    ];
    for id in islands {
        let ir_json = sample_ir_json(id, id);
        dev_a
            .install_deterministic_seed(id, id, &ir_json, "seed", 1_000)
            .unwrap();
        dev_b
            .install_deterministic_seed(id, id, &ir_json, "seed", 1_000)
            .unwrap();
    }

    // Seed both island-scoped and global (island_id = NULL) local v8 routines on Device B.
    dev_b
        .upsert_agent_routine(&UpsertAgentRoutine {
            routine_id: "r_island_scoped",
            island_id: Some("temp_rule_lab"),
            title: "Island Routine",
            prompt_text: "Review rule",
            trigger_kind: "schedule",
            trigger_json: r#"{"hour":20,"minute":0}"#,
            cooldown_bucket: "day",
            enabled: true,
            now_ms: 1_500,
        })
        .unwrap();
    dev_b
        .upsert_agent_routine(&UpsertAgentRoutine {
            routine_id: "r_global_null",
            island_id: None,
            title: "Global Morning Brief",
            prompt_text: "Cross-island digest",
            trigger_kind: "schedule",
            trigger_json: r#"{"hour":8,"minute":0}"#,
            cooldown_bucket: "day",
            enabled: true,
            now_ms: 1_500,
        })
        .unwrap();
    dev_b
        .upsert_shaper_memory(
            Some("mem_keep"),
            MemoryCategory::StyleLayout,
            "tone.style",
            "Concise",
            true,
            1_500,
        )
        .unwrap();

    // Device B offline appends a record to `temp_rule_lab` while Device A deletes `temp_rule_lab`.
    let mut offline_row = BTreeMap::new();
    offline_row.insert("title".to_string(), Value::from("Offline write"));
    offline_row.insert("logged_at".to_string(), Value::from(2_000_i64));
    dev_b
        .insert_record(
            "temp_rule_lab",
            "note",
            1,
            offline_row,
            &note_binding(),
            2_000,
        )
        .unwrap();

    dev_a.delete_island("temp_rule_lab", 3_000).unwrap();

    let a_delete_blobs = push_to_remote(&dev_a, "dev_a", &key, true, 3_001);
    let b_offline_blobs = push_to_remote(&dev_b, "dev_b", &key, true, 3_002);

    // Sync Device A's delete tombstone to Device B, then replay Device B's old write on both.
    let del_report =
        ingest_remote_blobs(&dev_b, &a_delete_blobs, &key, 4_000, TZ_OFFSET_SECS).unwrap();
    assert!(del_report.blob_failures.is_empty());

    let _ = ingest_remote_blobs(&dev_b, &b_offline_blobs, &key, 4_001, TZ_OFFSET_SECS).unwrap();
    let _ = ingest_remote_blobs(&dev_a, &b_offline_blobs, &key, 4_002, TZ_OFFSET_SECS).unwrap();

    // Deleted island must remain gone on both devices; other 5 islands remain intact.
    for s in [&dev_a, &dev_b] {
        let remaining: Vec<String> = s
            .list_islands()
            .unwrap()
            .into_iter()
            .map(|r| r.island_id)
            .collect();
        assert!(!remaining.contains(&"temp_rule_lab".to_string()));
        assert_eq!(remaining.len(), 5);
    }

    // Island-scoped routine removed, global NULL routine and shaper memory preserved.
    assert!(dev_b
        .get_agent_routine("r_island_scoped")
        .unwrap()
        .is_none());
    assert!(dev_b.get_agent_routine("r_global_null").unwrap().is_some());
    assert_eq!(dev_b.list_shaper_memories(false).unwrap().len(), 1);
}

#[test]
fn v100_weak_network_truncated_frame_resume_and_wrong_key_tamper() {
    let key = generate_identity().expect("key").master_key;
    let wrong_key = generate_identity().expect("wrong key").master_key;

    let sender = HolmStorage::open_in_memory_with_node_id(Some("dev_tx")).unwrap();
    let receiver = HolmStorage::open_in_memory_with_node_id(Some("dev_rx")).unwrap();

    let ir_json = sample_ir_json("life_lab", "Life Lab");
    sender
        .create_island("life_lab", "Life Lab", &ir_json, "init", 1_000)
        .unwrap();
    let mut row = BTreeMap::new();
    row.insert("title".to_string(), Value::from("Survives drop"));
    row.insert("logged_at".to_string(), Value::from(1_100_i64));
    sender
        .insert_record("life_lab", "note", 1, row, &note_binding(), 1_100)
        .unwrap();

    let blobs = prepare_push(&sender, "dev_tx", &key).unwrap();
    assert_eq!(blobs.len(), 1);
    let full = &blobs[0];

    // 1a. Weak network: header-truncated frame is rejected as InvalidFrame without advancing cursor.
    let truncated_hdr = RemoteSyncBlob {
        name: full.file_name.clone(),
        bytes: full.bytes[..20].to_vec(),
        etag: Some("partial-hdr".to_string()),
    };
    let r_trunc_hdr =
        ingest_remote_blobs(&receiver, &[truncated_hdr], &key, 2_000, TZ_OFFSET_SECS).unwrap();
    assert_eq!(r_trunc_hdr.blob_failures.len(), 1);
    assert_eq!(
        r_trunc_hdr.blob_failures[0].kind,
        SyncBlobFailureKind::InvalidFrame
    );
    assert!(
        receiver.list_downloaded_blob_names().unwrap().is_empty(),
        "cursor must not advance on header-truncated frame"
    );

    // 1b. Weak network: mid-ciphertext truncated frame fails AEAD auth without advancing cursor.
    let truncated_ct = RemoteSyncBlob {
        name: full.file_name.clone(),
        bytes: full.bytes[..full.bytes.len() / 2].to_vec(),
        etag: Some("partial-ct".to_string()),
    };
    let r_trunc_ct =
        ingest_remote_blobs(&receiver, &[truncated_ct], &key, 2_001, TZ_OFFSET_SECS).unwrap();
    assert_eq!(r_trunc_ct.blob_failures.len(), 1);
    assert_eq!(
        r_trunc_ct.blob_failures[0].kind,
        SyncBlobFailureKind::AuthenticationFailed
    );
    assert!(
        receiver.list_downloaded_blob_names().unwrap().is_empty(),
        "cursor must not advance on ciphertext-truncated frame"
    );

    // 2. Wrong passphrase / key rejected immediately via constant-time fingerprint mismatch.
    assert_eq!(
        open_envelope(&full.bytes, &wrong_key).unwrap_err().0,
        SyncBlobFailureKind::KeyFingerprintMismatch
    );

    // 3. 1-byte header/AAD tampering rejected by XChaCha20-Poly1305 AEAD.
    for byte_idx in [15_usize, 31 + "dev_tx".len() + 4, full.bytes.len() - 1] {
        let mut tampered = full.bytes.clone();
        tampered[byte_idx] ^= 0x01;
        assert_eq!(
            open_envelope(&tampered, &key).unwrap_err().0,
            SyncBlobFailureKind::AuthenticationFailed,
            "tampered byte at {byte_idx} must fail AEAD auth"
        );
    }

    // 4. Key rotation boundary: new key produces distinct blobs undecryptable by old key.
    let rotated = seal_batch(
        &wrong_key,
        &SyncDeltaBatch {
            batch_version: BATCH_VERSION,
            island_id: "life_lab".to_string(),
            device_id: "dev_tx".to_string(),
            seq: 9,
            min_hlc: "0000000000002000-0000-dev_tx".to_string(),
            max_hlc: "0000000000002000-0000-dev_tx".to_string(),
            ops: Vec::new(),
        },
    )
    .unwrap();
    assert_eq!(
        open_envelope(&rotated, &key).unwrap_err().0,
        SyncBlobFailureKind::KeyFingerprintMismatch
    );

    // 5. After network recovers, re-delivering full blob resumes and converges cleanly.
    let resumed = RemoteSyncBlob {
        name: full.file_name.clone(),
        bytes: full.bytes.clone(),
        etag: Some("full".to_string()),
    };
    let r_ok = ingest_remote_blobs(&receiver, &[resumed], &key, 2_500, TZ_OFFSET_SECS).unwrap();
    assert!(r_ok.blob_failures.is_empty());
    assert!(
        r_ok.warnings.is_empty(),
        "unexpected warnings: {:?}",
        r_ok.warnings
    );
    let recs = receiver.list_records("life_lab", "note", None).unwrap();
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0].payload["title"], json!("Survives drop"));
}

#[test]
fn v100_zero_leak_across_all_10_local_only_v6_v7_v8_tables() {
    let key = generate_identity().expect("key").master_key;
    let storage = HolmStorage::open_in_memory_with_node_id(Some("dev_sec")).unwrap();

    let ir_json = sample_ir_json("life_lab", "Life Lab");
    storage
        .create_island("life_lab", "Life Lab", &ir_json, "init", 1_000)
        .unwrap();

    // Baseline oplog count before writing to all 10 local-only tables.
    let oplog_before = storage.list_unsynced_oplog().unwrap().len();

    let sentinels = [
        // v6 (3 tables)
        "LOCAL_ONLY_SENTINEL_V6_MCP_PERM",
        "LOCAL_ONLY_SENTINEL_V6_MCP_AUDIT",
        "LOCAL_ONLY_SENTINEL_V6_THEME_PACK",
        // v7 (4 tables)
        "LOCAL_ONLY_SENTINEL_V7_AGENT_SESSION",
        "LOCAL_ONLY_SENTINEL_V7_AGENT_MESSAGE",
        "LOCAL_ONLY_SENTINEL_V7_AGENT_TODO",
        "LOCAL_ONLY_SENTINEL_V7_AGENT_REMINDER",
        // v8 (3 tables)
        "LOCAL_ONLY_SENTINEL_V8_AGENT_ROUTINE",
        "LOCAL_ONLY_SENTINEL_V8_ROUTINE_RUN",
        "LOCAL_ONLY_SENTINEL_V8_TODAY_PIN",
    ];

    // v6: mcp_island_permissions, mcp_audit_log, theme_packs
    storage
        .set_mcp_island_permission("life_lab", true, false, false, 2_000, Some(sentinels[0]))
        .unwrap();
    storage
        .append_mcp_audit_log(NewMcpAuditLogEntry {
            ts_ms: 2_001,
            client_name: "audit_test",
            tool_name: "list_islands",
            island_id: Some("life_lab"),
            target_id: None,
            action_kind: "read",
            before_rev_id: None,
            after_rev_id: None,
            status: "ok",
            summary: sentinels[1],
            error_code: None,
        })
        .unwrap();
    storage
        .upsert_theme_pack(
            "sentinel_pack",
            sentinels[2],
            "Sentinel Pack",
            "Tester",
            &json!({ "note": sentinels[2] }).to_string(),
            2_002,
        )
        .unwrap();

    // v7: agent_sessions, agent_messages, agent_todos, agent_one_shot_reminders
    let session = storage
        .create_agent_session(Some("life_lab"), sentinels[3], 2_003)
        .unwrap();
    storage
        .append_agent_message(NewAgentMessage {
            session_id: &session.session_id,
            role: "user",
            content_text: sentinels[4],
            tool_calls_json: None,
            tool_call_id: None,
            tool_name: None,
            ui_meta_json: None,
            created_at: 2_004,
        })
        .unwrap();
    storage
        .create_agent_todo(
            sentinels[5],
            Some("local note"),
            Some("life_lab"),
            None,
            2_005,
        )
        .unwrap();
    storage
        .create_agent_one_shot_reminder(sentinels[6], Some("life_lab"), 3_000, 2_006)
        .unwrap();

    // v8: agent_routines, agent_routine_runs, today_space_pins
    storage
        .upsert_agent_routine(&UpsertAgentRoutine {
            routine_id: "r_sec",
            island_id: Some("life_lab"),
            title: sentinels[7],
            prompt_text: sentinels[7],
            trigger_kind: "schedule",
            trigger_json: r#"{"hour":9,"minute":0}"#,
            cooldown_bucket: "day",
            enabled: true,
            now_ms: 2_007,
        })
        .unwrap();
    storage
        .insert_agent_routine_run(&NewAgentRoutineRun {
            run_id: "run_sec",
            routine_id: "r_sec",
            island_id: Some("life_lab"),
            dedup_key: "r_sec:2026-12-22",
            status: "unread",
            title: sentinels[8],
            summary_markdown: sentinels[8],
            widget_json: None,
            engine_mode: "offline_template",
            created_at: 2_008,
        })
        .unwrap();
    storage
        .upsert_today_space_pin(sentinels[9], 0, "1", true, 2_009)
        .unwrap();

    // Assert oplog gained strictly 0 rows.
    let oplog_after = storage.list_unsynced_oplog().unwrap().len();
    assert_eq!(
        oplog_after, oplog_before,
        "writes to v6/v7/v8 local-only tables must produce 0 oplog entries"
    );

    // Prepare push (including global prefs) and inspect every decrypted plaintext batch JSON.
    let blobs = prepare_push_with_options(&storage, "dev_sec", &key, true).unwrap();
    assert!(!blobs.is_empty());
    for blob in &blobs {
        let batch = open_envelope(&blob.bytes, &key).expect("decrypt blob");
        let plaintext_json = serde_json::to_string(&batch).unwrap();
        for sentinel in sentinels {
            assert!(
                !plaintext_json.contains(sentinel),
                "LEAK: local-only sentinel `{sentinel}` appeared in decrypted sync batch!"
            );
            assert!(
                !blob
                    .bytes
                    .windows(sentinel.len())
                    .any(|w| w == sentinel.as_bytes()),
                "LEAK: local-only sentinel `{sentinel}` appeared in raw blob bytes!"
            );
        }
    }
}

#[test]
fn v100_hlm1_wire_protocol_golden_frame_v1_and_v2() {
    let key = generate_identity().expect("key").master_key;
    let fp = compute_key_fingerprint(&key);

    // batch_version = 1 (regular island).
    let b1 = SyncDeltaBatch {
        batch_version: BATCH_VERSION,
        island_id: "life_lab".to_string(),
        device_id: "dev_golden".to_string(),
        seq: 42,
        min_hlc: "0000000000001000-0000-dev_golden".to_string(),
        max_hlc: "0000000000001001-0000-dev_golden".to_string(),
        ops: vec![SyncOpEnvelope {
            op_id: "01J00000000000000000000001".to_string(),
            op_kind: "record_upsert".to_string(),
            hlc_ts: "0000000000001000-0000-dev_golden".to_string(),
            payload_json: "{}".to_string(),
        }],
    };
    let frame1 = seal_batch(&key, &b1).expect("seal v1");
    assert_eq!(&frame1[0..4], ENVELOPE_MAGIC);
    assert_eq!(frame1[4], ENVELOPE_VERSION);
    assert_eq!(&frame1[5..13], &fp);
    assert_eq!(&frame1[13..29], &compute_island_tag(&key, "life_lab"));
    let dev_len = u16::from_be_bytes([frame1[29], frame1[30]]) as usize;
    assert_eq!(dev_len, "dev_golden".len());
    assert_eq!(&frame1[31..31 + dev_len], b"dev_golden");
    let seq = u64::from_be_bytes(frame1[31 + dev_len..31 + dev_len + 8].try_into().unwrap());
    assert_eq!(seq, 42);
    assert_eq!(
        build_canonical_aad(
            ENVELOPE_VERSION,
            &fp,
            &compute_island_tag(&key, "life_lab"),
            "dev_golden",
            42
        )
        .len(),
        1 + 8 + 16 + 4 + "dev_golden".len() + 8
    );
    assert_eq!(open_envelope(&frame1, &key).expect("open v1"), b1);

    // batch_version = 2 (global prefs).
    let b2 = SyncDeltaBatch {
        batch_version: BATCH_VERSION_GLOBAL_PREFS,
        island_id: GLOBAL_PREFS_ISLAND_ID.to_string(),
        device_id: "dev_golden".to_string(),
        seq: 43,
        min_hlc: "0000000000002000-0000-dev_golden".to_string(),
        max_hlc: "0000000000002000-0000-dev_golden".to_string(),
        ops: Vec::new(),
    };
    let frame2 = seal_batch(&key, &b2).expect("seal v2");
    assert_eq!(&frame2[0..4], ENVELOPE_MAGIC);
    assert_eq!(frame2[4], ENVELOPE_VERSION);
    assert_eq!(open_envelope(&frame2, &key).expect("open v2"), b2);
}
