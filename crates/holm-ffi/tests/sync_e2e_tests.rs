use std::collections::HashMap;
use std::path::PathBuf;

use holm_ffi::{
    sync_describe_master_key, sync_generate_identity, sync_import_key_material, FfiActionRequest,
    FfiDownloadedBlobRecord, FfiDownloadedBlobStatus, FfiHolmValue, FfiRemoteSyncBlob,
    FfiRevisionBranchStatus, FfiShapeMode, FfiShapeRequest, FfiShapeStep, HolmEngine, HolmFfiError,
};
use serde_json::Value;

fn temp_db_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "holm_ffi_sync_{}_{}",
        tag,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir.join("holm.sqlite")
}

fn load_seed(name: &str) -> String {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let path = format!("{manifest_dir}/../../seeds/{name}.json");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read seed {path}: {e}"))
}

fn normalized_island_state(json_str: &str) -> (Value, Value, Value) {
    let v: Value = serde_json::from_str(json_str).expect("parse export json");
    (
        v["island"]["head_rev_id"].clone(),
        v["revisions"].clone(),
        v["records"].clone(),
    )
}

#[test]
fn ffi_sync_key_helpers_and_device_id_validation() {
    let bundle = sync_generate_identity().expect("generate identity");
    assert_eq!(bundle.master_key.len(), 32);
    assert_eq!(bundle.recovery_code.len(), 71);
    assert!(bundle.mnemonic.is_some());

    let from_code = sync_import_key_material(bundle.recovery_code.clone()).expect("import code");
    assert_eq!(from_code.master_key, bundle.master_key);
    assert!(from_code.mnemonic.is_none());

    let from_uri = sync_import_key_material(bundle.pairing_uri.clone()).expect("import uri");
    assert_eq!(from_uri.master_key, bundle.master_key);

    let described = sync_describe_master_key(bundle.master_key.clone()).expect("describe key");
    assert_eq!(described.key_fingerprint_hex, bundle.key_fingerprint_hex);

    // Unsafe device_ids must be rejected cleanly.
    let bad_path = temp_db_path("bad_dev");
    let err = HolmEngine::open_with_device_id(
        bad_path.to_string_lossy().to_string(),
        "../evil".to_string(),
    )
    .err()
    .expect("reject path traversal device_id");
    assert!(matches!(err, HolmFfiError::InvalidInput { .. }));
    let _ = std::fs::remove_dir_all(bad_path.parent().unwrap());
}

#[test]
fn t_e2e_rs_01_two_file_dbs_concurrent_sync_shuffled_duplicates_and_baseline_resync() {
    let mac_db = temp_db_path("mac");
    let ios_db = temp_db_path("ios");
    let ipad_db = temp_db_path("ipad");

    let bundle = sync_generate_identity().expect("identity");
    let key = bundle.master_key.clone();

    let mac = HolmEngine::open_with_device_id(
        mac_db.to_string_lossy().to_string(),
        "dev_mac".to_string(),
    )
    .expect("open mac");
    let ios = HolmEngine::open_with_device_id(
        ios_db.to_string_lossy().to_string(),
        "dev_ios".to_string(),
    )
    .expect("open ios");

    // 1. Both devices install the 3 built-in seeds independently.
    for seed in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
        let json = load_seed(seed);
        mac.install_seed_if_empty(json.clone()).expect("mac seed");
        ios.install_seed_if_empty(json).expect("ios seed");
    }

    // 2. Concurrent mutations on both devices before first pairing sync:
    //    Mac adds caffeine entry via action + evolves daily_ledger via Shaper;
    //    iPhone adds daily_ledger transaction + habit entry via action.
    mac.execute_action(FfiActionRequest {
        island_id: "caffeine_tracker".to_string(),
        action_id: "quick_add".to_string(),
        active_view_id: "home".to_string(),
        args: HashMap::from([
            (
                "drink".to_string(),
                FfiHolmValue::Text {
                    value: "Espresso".to_string(),
                },
            ),
            ("mg".to_string(), FfiHolmValue::Int { value: 95 }),
            ("size_ml".to_string(), FfiHolmValue::Int { value: 60 }),
        ]),
        form_draft: HashMap::new(),
        view_state: HashMap::new(),
        route_params: HashMap::new(),
        now_ms: 1_700_000_001_000,
        tz_offset_secs: 0,
        snapshot_seq: 1,
    })
    .expect("mac quick_add");

    let step = mac
        .begin_shape(FfiShapeRequest {
            mode: FfiShapeMode::PatchIsland {
                island_id: "daily_ledger".to_string(),
                selected_ir_node_id: None,
            },
            instruction: "Add memo field".to_string(),
            inject_memories: true,
        })
        .expect("begin_shape");
    let session_id = match step {
        FfiShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("unexpected shape step: {other:?}"),
    };
    let patch = serde_json::json!({
        "kind": "patch",
        "summary": "Add optional merchant field",
        "ops": [{
            "op": "schema.add_field",
            "entity": "transaction",
            "field": "merchant",
            "spec": { "field_type": "text", "required": false, "default": "" }
        }]
    })
    .to_string();
    let step2 = mac
        .step_shape(session_id.clone(), patch, 1_700_000_002_100, 0)
        .expect("step_shape");
    assert!(matches!(step2, FfiShapeStep::ReadyForPreview { .. }));
    mac.commit_shape(session_id, 1_700_000_002_200)
        .expect("commit_shape");

    // iPhone creates a transaction & a habit log offline.
    ios.execute_action(FfiActionRequest {
        island_id: "daily_ledger".to_string(),
        action_id: "create_tx".to_string(),
        active_view_id: "create_tx".to_string(),
        args: HashMap::new(),
        form_draft: HashMap::from([
            (
                "title".to_string(),
                FfiHolmValue::Text {
                    value: "Subway".to_string(),
                },
            ),
            ("amount".to_string(), FfiHolmValue::Float { value: 6.0 }),
            (
                "kind".to_string(),
                FfiHolmValue::Text {
                    value: "expense".to_string(),
                },
            ),
            (
                "category".to_string(),
                FfiHolmValue::Text {
                    value: "交通".to_string(),
                },
            ),
            (
                "spent_at".to_string(),
                FfiHolmValue::TimestampMs {
                    value: 1_700_000_003_000,
                },
            ),
        ]),
        view_state: HashMap::new(),
        route_params: HashMap::new(),
        now_ms: 1_700_000_003_000,
        tz_offset_secs: 0,
        snapshot_seq: 1,
    })
    .expect("ios create_entry");

    // 3. Prepare push from both sides, reverse order, and duplicate-deliver!
    assert!(mac.sync_pending_push_count().unwrap() >= 4);
    let mac_blobs = mac
        .sync_prepare_push("dev_mac".to_string(), key.clone())
        .expect("mac prepare_push");
    let ios_blobs = ios
        .sync_prepare_push("dev_ios".to_string(), key.clone())
        .expect("ios prepare_push");

    let mac_op_ids: Vec<String> = mac_blobs.iter().flat_map(|b| b.op_ids.clone()).collect();
    let ios_op_ids: Vec<String> = ios_blobs.iter().flat_map(|b| b.op_ids.clone()).collect();

    // Reverse + duplicate delivery to iOS.
    let mut remote_for_ios: Vec<FfiRemoteSyncBlob> = mac_blobs
        .iter()
        .rev()
        .map(|b| FfiRemoteSyncBlob {
            name: b.file_name.clone(),
            bytes: b.bytes.clone(),
            etag: Some("etag1".to_string()),
        })
        .collect();
    remote_for_ios.extend(mac_blobs.iter().map(|b| FfiRemoteSyncBlob {
        name: b.file_name.clone(),
        bytes: b.bytes.clone(),
        etag: Some("etag1".to_string()),
    }));

    let rep_ios = ios
        .sync_ingest_remote_blobs(remote_for_ios, key.clone(), 1_700_000_010_000, 0)
        .expect("ios ingest");
    assert!(rep_ios.blob_failures.is_empty());
    assert!(rep_ios.skipped_duplicate_ops_count >= mac_op_ids.len() as u64);
    assert_eq!(rep_ios.pending_ops_count, 0);

    // Reverse + duplicate delivery to Mac.
    let remote_for_mac: Vec<FfiRemoteSyncBlob> = ios_blobs
        .iter()
        .rev()
        .chain(ios_blobs.iter())
        .map(|b| FfiRemoteSyncBlob {
            name: b.file_name.clone(),
            bytes: b.bytes.clone(),
            etag: Some("etag2".to_string()),
        })
        .collect();
    let rep_mac = mac
        .sync_ingest_remote_blobs(remote_for_mac, key.clone(), 1_700_000_010_100, 0)
        .expect("mac ingest");
    assert!(rep_mac.blob_failures.is_empty());
    assert_eq!(rep_mac.pending_ops_count, 0);

    // Mark pushed + verify zero echo loop (second prepare_push must be empty!).
    mac.sync_mark_pushed(mac_op_ids, 1_700_000_010_200)
        .expect("mac mark_pushed");
    ios.sync_mark_pushed(ios_op_ids, 1_700_000_010_200)
        .expect("ios mark_pushed");

    assert_eq!(mac.sync_pending_push_count().unwrap(), 0);
    assert_eq!(ios.sync_pending_push_count().unwrap(), 0);
    assert!(mac
        .sync_prepare_push("dev_mac".to_string(), key.clone())
        .unwrap()
        .is_empty());
    assert!(ios
        .sync_prepare_push("dev_ios".to_string(), key.clone())
        .unwrap()
        .is_empty());

    // Record downloaded blobs ledger and check listing.
    ios.sync_mark_blobs_downloaded(
        vec![FfiDownloadedBlobRecord {
            blob_name: mac_blobs[0].file_name.clone(),
            etag: Some("etag1".to_string()),
            size_bytes: mac_blobs[0].bytes.len() as i64,
            status: FfiDownloadedBlobStatus::Ingested,
        }],
        1_700_000_010_300,
    )
    .expect("mark blobs downloaded");
    assert_eq!(
        ios.sync_list_downloaded_blobs().unwrap(),
        vec![mac_blobs[0].file_name.clone()]
    );

    // All 3 islands converge identically across Mac and iPhone!
    for island in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
        let mac_exp = mac.export_island_json(island.to_string()).unwrap();
        let ios_exp = ios.export_island_json(island.to_string()).unwrap();
        assert_eq!(
            normalized_island_state(&mac_exp),
            normalized_island_state(&ios_exp),
            "island {island} state diverged"
        );
        assert!(mac
            .sync_list_revision_branches(island.to_string())
            .unwrap()
            .is_empty());
    }

    // 4. Baseline synthesis on iOS (switching to an empty backend for a 3rd device iPad).
    let baseline_count = ios
        .sync_synthesize_full_oplog_baseline(1_700_000_020_000)
        .expect("synthesize baseline");
    assert!(baseline_count >= 5);
    assert!(
        ios.sync_list_downloaded_blobs().unwrap().is_empty(),
        "baseline synthesis must clear downloaded blobs ledger"
    );

    let baseline_blobs = ios
        .sync_prepare_push("dev_ios".to_string(), key.clone())
        .expect("ios baseline prepare_push");
    assert!(!baseline_blobs.is_empty());

    let ipad = HolmEngine::open_with_device_id(
        ipad_db.to_string_lossy().to_string(),
        "dev_ipad".to_string(),
    )
    .expect("open ipad");
    let ipad_remote: Vec<FfiRemoteSyncBlob> = baseline_blobs
        .into_iter()
        .map(|b| FfiRemoteSyncBlob {
            name: b.file_name,
            bytes: b.bytes,
            etag: None,
        })
        .collect();
    let rep_ipad = ipad
        .sync_ingest_remote_blobs(ipad_remote, key.clone(), 1_700_000_020_500, 0)
        .expect("ipad ingest baseline");
    assert!(rep_ipad.blob_failures.is_empty());
    assert_eq!(rep_ipad.pending_ops_count, 0);

    for island in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
        let mac_exp = mac.export_island_json(island.to_string()).unwrap();
        let ipad_exp = ipad.export_island_json(island.to_string()).unwrap();
        assert_eq!(
            normalized_island_state(&mac_exp),
            normalized_island_state(&ipad_exp),
            "ipad failed to reconstruct full island {island} from baseline"
        );
    }

    // 5. Verify reset_push_cursor works and branch list/resolve API roundtrips cleanly.
    let reset_count = mac.sync_reset_push_cursor().unwrap();
    assert!(reset_count > 0);
    assert_eq!(mac.sync_pending_push_count().unwrap(), reset_count);
    assert!(matches!(
        ios.sync_list_revision_branches("caffeine_tracker".to_string())
            .unwrap()
            .first()
            .map(|b| b.status),
        None | Some(FfiRevisionBranchStatus::Resolved)
    ));

    let _ = std::fs::remove_dir_all(mac_db.parent().unwrap());
    let _ = std::fs::remove_dir_all(ios_db.parent().unwrap());
    let _ = std::fs::remove_dir_all(ipad_db.parent().unwrap());
}

#[test]
fn ffi_sync_revision_branch_fork_and_resolve_roundtrip() {
    let key = sync_generate_identity().unwrap().master_key;
    let mac = HolmEngine::open_in_memory_with_device_id("dev_mac").unwrap();
    let ios = HolmEngine::open_in_memory_with_device_id("dev_ios").unwrap();

    let seed = load_seed("habit_pulse");
    mac.install_seed_if_empty(seed.clone()).unwrap();
    ios.install_seed_if_empty(seed).unwrap();

    // Sync initial deterministic seed cleanly.
    let b0 = mac
        .sync_prepare_push("dev_mac".to_string(), key.clone())
        .unwrap();
    let b0_ids: Vec<String> = b0.iter().flat_map(|b| b.op_ids.clone()).collect();
    ios.sync_ingest_remote_blobs(
        b0.into_iter()
            .map(|b| FfiRemoteSyncBlob {
                name: b.file_name,
                bytes: b.bytes,
                etag: None,
            })
            .collect(),
        key.clone(),
        1000,
        0,
    )
    .unwrap();
    mac.sync_mark_pushed(b0_ids, 1000).unwrap();
    let b1 = ios
        .sync_prepare_push("dev_ios".to_string(), key.clone())
        .unwrap();
    let b1_ids: Vec<String> = b1.iter().flat_map(|b| b.op_ids.clone()).collect();
    ios.sync_mark_pushed(b1_ids, 1000).unwrap();

    // Both devices concurrently shape habit_pulse offline -> creates a revision fork.
    let shape_patch = |engine: &HolmEngine, field: &str, ts: i64| {
        let step = engine
            .begin_shape(FfiShapeRequest {
                mode: FfiShapeMode::PatchIsland {
                    island_id: "habit_pulse".to_string(),
                    selected_ir_node_id: None,
                },
                instruction: format!("Add {field}"),
                inject_memories: true,
            })
            .unwrap();
        let sid = match step {
            FfiShapeStep::NeedLlm { session_id, .. } => session_id,
            other => panic!("unexpected step: {other:?}"),
        };
        let patch = serde_json::json!({
            "kind": "patch",
            "summary": format!("Add {field}"),
            "ops": [{
                "op": "schema.add_field",
                "entity": "checkins",
                "field": field,
                "spec": { "field_type": "text", "required": false, "default": "" }
            }]
        })
        .to_string();
        let s2 = engine.step_shape(sid.clone(), patch, ts, 0).unwrap();
        assert!(matches!(s2, FfiShapeStep::ReadyForPreview { .. }));
        engine.commit_shape(sid, ts + 10).unwrap()
    };

    let _mac_rev = shape_patch(&mac, "mac_tag", 2000);
    let _ios_rev = shape_patch(&ios, "ios_tag", 3000);

    let mb = mac
        .sync_prepare_push("dev_mac".to_string(), key.clone())
        .unwrap();
    let ib = ios
        .sync_prepare_push("dev_ios".to_string(), key.clone())
        .unwrap();
    let rep_ios = ios
        .sync_ingest_remote_blobs(
            mb.into_iter()
                .map(|b| FfiRemoteSyncBlob {
                    name: b.file_name,
                    bytes: b.bytes,
                    etag: None,
                })
                .collect(),
            key.clone(),
            3500,
            0,
        )
        .unwrap();
    let rep_mac = mac
        .sync_ingest_remote_blobs(
            ib.into_iter()
                .map(|b| FfiRemoteSyncBlob {
                    name: b.file_name,
                    bytes: b.bytes,
                    etag: None,
                })
                .collect(),
            key,
            3500,
            0,
        )
        .unwrap();

    assert_eq!(rep_ios.new_fork_branch_rev_ids.len(), 1);
    assert_eq!(rep_mac.new_fork_branch_rev_ids.len(), 1);
    assert_eq!(
        rep_ios.new_fork_branch_rev_ids,
        rep_mac.new_fork_branch_rev_ids
    );

    let branches = ios
        .sync_list_revision_branches("habit_pulse".to_string())
        .unwrap();
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].status, FfiRevisionBranchStatus::ActiveFork);

    ios.sync_resolve_revision_branch(branches[0].branch_rev_id.clone())
        .unwrap();
    let resolved = ios
        .sync_list_revision_branches("habit_pulse".to_string())
        .unwrap();
    assert_eq!(resolved[0].status, FfiRevisionBranchStatus::Resolved);
}

#[test]
fn local_only_push_to_a_then_switch_to_empty_b_preserves_deletes_and_revisions() {
    let key = sync_generate_identity().unwrap().master_key;
    let dev_a = HolmEngine::open_in_memory_with_device_id("dev_a").unwrap();
    dev_a
        .install_seed_if_empty(load_seed("caffeine_tracker"))
        .unwrap();

    // Local create, update, soft delete, and revision change (never pulled any remote blob).
    let added = dev_a
        .execute_action(FfiActionRequest {
            island_id: "caffeine_tracker".to_string(),
            action_id: "quick_add".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::from([
                (
                    "drink".to_string(),
                    FfiHolmValue::Text {
                        value: "Temp-Shot".to_string(),
                    },
                ),
                ("mg".to_string(), FfiHolmValue::Int { value: 80 }),
                ("size_ml".to_string(), FfiHolmValue::Int { value: 60 }),
            ]),
            form_draft: HashMap::new(),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            now_ms: 1_700_000_001_000,
            tz_offset_secs: 0,
            snapshot_seq: 1,
        })
        .unwrap();
    assert!(added.mutated);
    let kept = dev_a
        .execute_action(FfiActionRequest {
            island_id: "caffeine_tracker".to_string(),
            action_id: "quick_add".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::from([
                (
                    "drink".to_string(),
                    FfiHolmValue::Text {
                        value: "Kept-Latte".to_string(),
                    },
                ),
                ("mg".to_string(), FfiHolmValue::Int { value: 120 }),
                ("size_ml".to_string(), FfiHolmValue::Int { value: 250 }),
            ]),
            form_draft: HashMap::new(),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            now_ms: 1_700_000_002_000,
            tz_offset_secs: 0,
            snapshot_seq: 2,
        })
        .unwrap();
    assert!(kept.mutated);

    // Find Temp-Shot's record_id and delete it.
    let exp_before = dev_a
        .export_island_json("caffeine_tracker".to_string())
        .unwrap();
    let val_before: serde_json::Value = serde_json::from_str(&exp_before).unwrap();
    let temp_id = val_before["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["payload"]["drink"] == "Temp-Shot")
        .unwrap()["record_id"]
        .as_str()
        .unwrap()
        .to_string();
    let del_res = dev_a
        .execute_action(FfiActionRequest {
            island_id: "caffeine_tracker".to_string(),
            action_id: "delete_entry".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::from([(
                "record_id".to_string(),
                FfiHolmValue::Text { value: temp_id },
            )]),
            form_draft: HashMap::new(),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            now_ms: 1_700_000_003_000,
            tz_offset_secs: 0,
            snapshot_seq: 3,
        })
        .unwrap();
    assert!(del_res.mutated);

    // Push to backend A -> downloaded ledger is still empty, but has_pushed_oplog is true.
    let a_blobs = dev_a
        .sync_prepare_push("dev_a".to_string(), key.clone())
        .unwrap();
    let a_ids: Vec<String> = a_blobs.iter().flat_map(|b| b.op_ids.clone()).collect();
    dev_a.sync_mark_pushed(a_ids, 1_700_000_004_000).unwrap();
    assert!(dev_a.sync_list_downloaded_blobs().unwrap().is_empty());
    assert!(dev_a.sync_has_pushed_oplog().unwrap());
    assert_eq!(dev_a.sync_pending_push_count().unwrap(), 0);

    // Switch to empty backend B: idempotent baseline synthesis must make full history available.
    let p1 = dev_a
        .sync_synthesize_full_oplog_baseline(1_700_000_005_000)
        .unwrap();
    let p2 = dev_a
        .sync_synthesize_full_oplog_baseline(1_700_000_005_001)
        .unwrap();
    assert_eq!(p1, p2);
    assert!(p1 > 0);
    assert!(!dev_a.sync_has_pushed_oplog().unwrap());

    let b_blobs = dev_a
        .sync_prepare_push("dev_a".to_string(), key.clone())
        .unwrap();
    assert!(!b_blobs.is_empty());

    let dev_c = HolmEngine::open_in_memory_with_device_id("dev_c").unwrap();
    let report = dev_c
        .sync_ingest_remote_blobs(
            b_blobs
                .into_iter()
                .map(|b| FfiRemoteSyncBlob {
                    name: b.file_name,
                    bytes: b.bytes,
                    etag: None,
                })
                .collect(),
            key,
            1_700_000_006_000,
            0,
        )
        .unwrap();
    assert!(report.blob_failures.is_empty());
    assert_eq!(report.pending_ops_count, 0);

    let exp_a = dev_a
        .export_island_json("caffeine_tracker".to_string())
        .unwrap();
    let exp_c = dev_c
        .export_island_json("caffeine_tracker".to_string())
        .unwrap();
    assert_eq!(
        normalized_island_state(&exp_a),
        normalized_island_state(&exp_c)
    );
}
