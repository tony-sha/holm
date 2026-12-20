use std::collections::BTreeMap;
use std::io::Write;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use flate2::write::DeflateEncoder;
use flate2::Compression;
use holm_ir::IslandIr;
use holm_storage::{branch_status, op_kind, HolmStorage};
use holm_sync::{
    build_canonical_aad, compute_island_tag, compute_key_fingerprint, crc16_ccitt_false,
    derive_island_sync_key, describe_master_key, generate_identity, import_key_material,
    ingest_remote_blobs, prepare_push, seal_batch, MasterKey, RemoteSyncBlob, SyncBlobFailureKind,
    SyncDeltaBatch, SyncOpEnvelope, BATCH_VERSION, CODEC_DEFLATE, ENVELOPE_MAGIC, ENVELOPE_VERSION,
    MAX_DECOMPRESSED_BYTES,
};
use serde_json::{json, Value};

fn load_seed(name: &str) -> String {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let path = format!("{manifest_dir}/../../seeds/{name}.json");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read seed {path}: {e}"))
}

fn sync_roundtrip(
    from: &HolmStorage,
    from_dev: &str,
    to: &HolmStorage,
    key: &MasterKey,
    now_ms: i64,
) -> holm_sync::SyncApplyReport {
    let blobs = prepare_push(from, from_dev, key).expect("prepare_push");
    let op_ids: Vec<String> = blobs.iter().flat_map(|b| b.op_ids.clone()).collect();
    let remote: Vec<RemoteSyncBlob> = blobs
        .into_iter()
        .map(|b| RemoteSyncBlob {
            name: b.file_name,
            bytes: b.bytes,
            etag: Some("e1".to_string()),
        })
        .collect();
    let report = ingest_remote_blobs(to, &remote, key, now_ms, 0).expect("ingest_remote_blobs");
    from.mark_oplog_synced(&op_ids, now_ms)
        .expect("mark_pushed");
    report
}

fn two_way_sync(
    a: &HolmStorage,
    dev_a: &str,
    b: &HolmStorage,
    dev_b: &str,
    key: &MasterKey,
    now_ms: i64,
) {
    let _ = sync_roundtrip(a, dev_a, b, key, now_ms);
    let _ = sync_roundtrip(b, dev_b, a, key, now_ms + 1);
}

#[test]
fn t_crypto_01_bip39_base32_crc16_and_pairing_uri() {
    assert_eq!(crc16_ccitt_false(b"123456789"), 0x29B1);

    let id = generate_identity().expect("generate identity");
    let phrase = id.mnemonic.as_ref().expect("12-word mnemonic");
    assert_eq!(phrase.split_whitespace().count(), 12);
    assert_eq!(id.recovery_code.len(), 71);
    assert!(id.recovery_code.starts_with("HLMK1-"));
    assert!(id.pairing_uri.starts_with("holm://pair/v1?k="));
    assert_eq!(id.key_fingerprint_hex.len(), 16);

    // Import via mnemonic, Base32 recovery code, and pairing URI -> identical MasterKey.
    let from_phrase = import_key_material(&phrase.to_uppercase()).expect("import mnemonic");
    let from_code = import_key_material(&id.recovery_code).expect("import recovery code");
    let from_uri = import_key_material(&id.pairing_uri).expect("import pairing URI");
    let described = describe_master_key(id.master_key.as_bytes()).expect("describe");

    assert_eq!(from_phrase.master_key.as_bytes(), id.master_key.as_bytes());
    assert_eq!(from_code.master_key.as_bytes(), id.master_key.as_bytes());
    assert_eq!(from_uri.master_key.as_bytes(), id.master_key.as_bytes());
    assert_eq!(described.recovery_code, id.recovery_code);
    assert_eq!(described.key_fingerprint_hex, id.key_fingerprint_hex);

    // Flip 1 character in the 71-char Base32 code -> CRC-16/CCITT-FALSE rejects immediately.
    let mut chars: Vec<char> = id.recovery_code.chars().collect();
    let idx = chars.len() - 1;
    chars[idx] = if chars[idx] == 'A' { 'B' } else { 'A' };
    let corrupted_code: String = chars.into_iter().collect();
    assert!(import_key_material(&corrupted_code).is_err());
}

#[test]
fn t_crypto_02_blinded_header_tamper_zip_bomb_and_wrong_key() {
    let id = generate_identity().expect("id");
    let wrong_id = generate_identity().expect("wrong id");
    let key = &id.master_key;
    let wrong_key = &wrong_id.master_key;

    let s = HolmStorage::open_in_memory_with_node_id(Some("dev_mac")).unwrap();
    let ir_json = load_seed("caffeine_tracker");
    let mut ir: IslandIr = serde_json::from_str(&ir_json).unwrap();
    ir.meta.island_id = "secret_health_diary".to_string();
    let custom_ir = serde_json::to_string(&ir).unwrap();
    s.create_island("secret_health_diary", "Health", &custom_ir, "init", 100)
        .unwrap();

    let blobs = prepare_push(&s, "dev_mac", key).unwrap();
    assert_eq!(blobs.len(), 1);
    let blob = &blobs[0];

    // 1. Plaintext island_id must NEVER appear in the wire envelope or filename.
    assert!(!blob.file_name.contains("secret_health_diary"));
    assert!(!blob
        .bytes
        .windows(b"secret_health_diary".len())
        .any(|w| w == b"secret_health_diary"));

    // 2. Wrong MasterKey hits KeyFingerprintMismatch immediately.
    let receiver = HolmStorage::open_in_memory_with_node_id(Some("dev_ios")).unwrap();
    let r_wrong = ingest_remote_blobs(
        &receiver,
        &[RemoteSyncBlob {
            name: blob.file_name.clone(),
            bytes: blob.bytes.clone(),
            etag: None,
        }],
        wrong_key,
        200,
        0,
    )
    .unwrap();
    assert_eq!(r_wrong.blob_failures.len(), 1);
    assert_eq!(
        r_wrong.blob_failures[0].kind,
        SyncBlobFailureKind::KeyFingerprintMismatch
    );

    // 3. Tampered ciphertext -> AuthenticationFailed.
    let mut tampered_ct = blob.bytes.clone();
    let last = tampered_ct.len() - 1;
    tampered_ct[last] ^= 0xFF;
    let r_ct = ingest_remote_blobs(
        &receiver,
        &[RemoteSyncBlob {
            name: blob.file_name.clone(),
            bytes: tampered_ct,
            etag: None,
        }],
        key,
        200,
        0,
    )
    .unwrap();
    assert_eq!(
        r_ct.blob_failures[0].kind,
        SyncBlobFailureKind::AuthenticationFailed
    );

    // 4. Tampered AAD header fields (island_tag / seq / device_id) -> AuthenticationFailed.
    for offset in [15usize, 31 + "dev_mac".len() + 4] {
        let mut tampered_hdr = blob.bytes.clone();
        tampered_hdr[offset] ^= 0x01;
        let r_hdr = ingest_remote_blobs(
            &receiver,
            &[RemoteSyncBlob {
                name: blob.file_name.clone(),
                bytes: tampered_hdr,
                etag: None,
            }],
            key,
            200,
            0,
        )
        .unwrap();
        assert_eq!(
            r_hdr.blob_failures[0].kind,
            SyncBlobFailureKind::AuthenticationFailed
        );
    }

    // 5. Authenticated >8 MiB zip bomb inside inner codec_byte = 0x01 -> CorruptPayload.
    let bomb_raw = vec![b' '; MAX_DECOMPRESSED_BYTES + 1024];
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
    enc.write_all(&bomb_raw).unwrap();
    let compressed_bomb = enc.finish().unwrap();
    let mut pt = Vec::with_capacity(1 + compressed_bomb.len());
    pt.push(CODEC_DEFLATE);
    pt.extend_from_slice(&compressed_bomb);

    let fp = compute_key_fingerprint(key);
    let tag = compute_island_tag(key, "secret_health_diary");
    let ikey = derive_island_sync_key(key, &tag);
    let dev = "dev_evil";
    let seq = 42u64;
    let aad = build_canonical_aad(ENVELOPE_VERSION, &fp, &tag, dev, seq);
    let nonce = [7u8; 24];
    let cipher = XChaCha20Poly1305::new(ikey.as_ref().into());
    let ct = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &pt,
                aad: &aad,
            },
        )
        .unwrap();
    let mut bomb_frame = Vec::new();
    bomb_frame.extend_from_slice(ENVELOPE_MAGIC);
    bomb_frame.push(ENVELOPE_VERSION);
    bomb_frame.extend_from_slice(&fp);
    bomb_frame.extend_from_slice(&tag);
    bomb_frame.extend_from_slice(&(dev.len() as u16).to_be_bytes());
    bomb_frame.extend_from_slice(dev.as_bytes());
    bomb_frame.extend_from_slice(&seq.to_be_bytes());
    bomb_frame.extend_from_slice(&nonce);
    bomb_frame.extend_from_slice(&ct);

    let r_bomb = ingest_remote_blobs(
        &receiver,
        &[RemoteSyncBlob {
            name: "0000000000000999-0000-dev_evil.holmblob".to_string(),
            bytes: bomb_frame,
            etag: None,
        }],
        key,
        200,
        0,
    )
    .unwrap();
    assert_eq!(r_bomb.blob_failures.len(), 1);
    assert_eq!(
        r_bomb.blob_failures[0].kind,
        SyncBlobFailureKind::CorruptPayload
    );

    // 6. Path traversal blob name -> InvalidFrame.
    let r_traversal = ingest_remote_blobs(
        &receiver,
        &[RemoteSyncBlob {
            name: "../evil.holmblob".to_string(),
            bytes: blob.bytes.clone(),
            etag: None,
        }],
        key,
        200,
        0,
    )
    .unwrap();
    assert_eq!(
        r_traversal.blob_failures[0].kind,
        SyncBlobFailureKind::InvalidFrame
    );

    // 7. Sequence gaps are tolerated (seq=99 arrives without 1..98).
    let gapped_batch = SyncDeltaBatch {
        batch_version: BATCH_VERSION,
        island_id: "secret_health_diary".to_string(),
        device_id: "dev_mac".to_string(),
        seq: 99,
        min_hlc: "0000000000000100-0000-dev_mac".to_string(),
        max_hlc: "0000000000000100-0000-dev_mac".to_string(),
        ops: vec![],
    };
    let gapped_bytes = seal_batch(key, &gapped_batch).unwrap();
    let r_gap = ingest_remote_blobs(
        &receiver,
        &[RemoteSyncBlob {
            name: "0000000000000100-0000-dev_mac.holmblob".to_string(),
            bytes: gapped_bytes,
            etag: None,
        }],
        key,
        200,
        0,
    )
    .unwrap();
    assert!(r_gap.blob_failures.is_empty());
}

#[test]
fn t_merge_01_out_of_order_update_parking_and_concurrent_field_lww() {
    let key = generate_identity().unwrap().master_key;
    let mac = HolmStorage::open_in_memory_with_node_id(Some("dev_mac")).unwrap();
    let ios = HolmStorage::open_in_memory_with_node_id(Some("dev_ios")).unwrap();

    let ledger_json = load_seed("daily_ledger");
    let ledger_ir: IslandIr = serde_json::from_str(&ledger_json).unwrap();
    let binding = holm_runtime::ir_entity_binding(&ledger_ir, "transaction");

    mac.install_deterministic_seed("daily_ledger", "记账", &ledger_json, "seed", 100)
        .unwrap();
    ios.install_deterministic_seed("daily_ledger", "记账", &ledger_json, "seed", 100)
        .unwrap();
    two_way_sync(&mac, "dev_mac", &ios, "dev_ios", &key, 150);

    // Mac inserts R1, pushes blob1; then Mac updates R1.note, pushes blob2.
    let r1 = mac
        .insert_record(
            "daily_ledger",
            "transaction",
            1,
            BTreeMap::from([
                ("title".into(), json!("Lunch")),
                ("amount".into(), json!(35.0)),
                ("kind".into(), json!("expense")),
                ("category".into(), json!("餐饮")),
                ("spent_at".into(), json!(1000)),
                ("note".into(), json!("v1")),
            ]),
            &binding,
            1000,
        )
        .unwrap();
    let blob_create = prepare_push(&mac, "dev_mac", &key).unwrap();
    assert_eq!(blob_create.len(), 1);
    mac.mark_oplog_synced(&blob_create[0].op_ids, 1001).unwrap();

    mac.update_record(
        "daily_ledger",
        "transaction",
        &r1.record_id,
        1,
        BTreeMap::from([("note".into(), json!("v2_after_update"))]),
        &binding,
        1100,
    )
    .unwrap();
    let blob_update = prepare_push(&mac, "dev_mac", &key).unwrap();
    assert_eq!(blob_update.len(), 1);
    mac.mark_oplog_synced(&blob_update[0].op_ids, 1101).unwrap();

    // Deliver blob_update BEFORE blob_create to iPhone -> must park without partial row!
    let rep1 = ingest_remote_blobs(
        &ios,
        &[RemoteSyncBlob {
            name: blob_update[0].file_name.clone(),
            bytes: blob_update[0].bytes.clone(),
            etag: None,
        }],
        &key,
        1200,
        0,
    )
    .unwrap();
    assert_eq!(rep1.pending_ops_count, 1);
    assert!(
        ios.get_record("daily_ledger", "transaction", &r1.record_id)
            .unwrap()
            .is_none(),
        "must not insert partial half-row before insert_record arrives"
    );

    // Now deliver blob_create -> fixed-point replay inserts R1 AND replays parked update!
    let rep2 = ingest_remote_blobs(
        &ios,
        &[RemoteSyncBlob {
            name: blob_create[0].file_name.clone(),
            bytes: blob_create[0].bytes.clone(),
            etag: None,
        }],
        &key,
        1300,
        0,
    )
    .unwrap();
    assert_eq!(rep2.pending_ops_count, 0);
    let ios_r1 = ios
        .get_record("daily_ledger", "transaction", &r1.record_id)
        .unwrap()
        .expect("R1 hydrated after fixed-point replay");
    assert_eq!(ios_r1.created_at, 1000);
    assert_eq!(ios_r1.payload.get("title"), Some(&json!("Lunch")));
    assert_eq!(ios_r1.payload.get("note"), Some(&json!("v2_after_update")));

    // Concurrent offline field edits: Mac edits `category`, iPhone edits `amount` (later HLC on Mac or vice versa).
    mac.update_record(
        "daily_ledger",
        "transaction",
        &r1.record_id,
        1,
        BTreeMap::from([("category".into(), json!("交通"))]),
        &binding,
        2000,
    )
    .unwrap();
    ios.update_record(
        "daily_ledger",
        "transaction",
        &r1.record_id,
        1,
        BTreeMap::from([("amount".into(), json!(88.5))]),
        &binding,
        2100,
    )
    .unwrap();

    two_way_sync(&mac, "dev_mac", &ios, "dev_ios", &key, 2200);

    let mac_final = mac
        .get_record("daily_ledger", "transaction", &r1.record_id)
        .unwrap()
        .unwrap();
    let ios_final = ios
        .get_record("daily_ledger", "transaction", &r1.record_id)
        .unwrap()
        .unwrap();

    assert_eq!(mac_final.payload, ios_final.payload);
    assert_eq!(mac_final.payload.get("category"), Some(&json!("交通")));
    assert_eq!(mac_final.payload.get("amount"), Some(&json!(88.5)));
    assert_eq!(mac_final.idx_text_1.as_deref(), Some("交通"));
    assert_eq!(mac_final.idx_num_1, Some(88.5));
    assert_eq!(ios_final.idx_text_1.as_deref(), Some("交通"));
    assert_eq!(ios_final.idx_num_1, Some(88.5));
}

#[test]
fn t_seed_01_cold_start_three_seeds_zero_false_forks() {
    let key = generate_identity().unwrap().master_key;
    let mac = HolmStorage::open_in_memory_with_node_id(Some("dev_mac")).unwrap();

    for name in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
        let json = load_seed(name);
        let ir: IslandIr = serde_json::from_str(&json).unwrap();
        mac.install_deterministic_seed(&ir.meta.island_id, &ir.meta.name, &json, "seed", 1000)
            .unwrap();
    }

    // Mac evolves caffeine_tracker to rev_mac_2 BEFORE iPhone even installs anything!
    let mut caf_ir: IslandIr = serde_json::from_str(&load_seed("caffeine_tracker")).unwrap();
    caf_ir.meta.description = Some("Evolved on Mac".to_string());
    let rev_mac_2 = mac
        .commit_revision(
            "caffeine_tracker",
            None,
            &serde_json::to_string(&caf_ir).unwrap(),
            None,
            "Mac evolved description",
            true,
            2000,
        )
        .unwrap();

    // iPhone cold-starts later and installs the 3 seeds locally at a different timestamp.
    let ios = HolmStorage::open_in_memory_with_node_id(Some("dev_ios")).unwrap();
    for name in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
        let json = load_seed(name);
        let ir: IslandIr = serde_json::from_str(&json).unwrap();
        ios.install_deterministic_seed(&ir.meta.island_id, &ir.meta.name, &json, "seed", 9999)
            .unwrap();
    }

    // Two-way sync between evolved Mac and fresh iPhone.
    let rep_to_ios = sync_roundtrip(&mac, "dev_mac", &ios, &key, 10_000);
    let rep_to_mac = sync_roundtrip(&ios, "dev_ios", &mac, &key, 10_001);

    assert!(rep_to_ios.new_fork_branch_rev_ids.is_empty());
    assert!(rep_to_mac.new_fork_branch_rev_ids.is_empty());
    assert_eq!(
        ios.get_head_revision("caffeine_tracker").unwrap().rev_id,
        rev_mac_2.rev_id
    );
    assert_eq!(
        mac.get_head_revision("caffeine_tracker").unwrap().rev_id,
        rev_mac_2.rev_id
    );
    assert!(mac
        .list_revision_branches("caffeine_tracker")
        .unwrap()
        .is_empty());
    assert!(ios
        .list_revision_branches("caffeine_tracker")
        .unwrap()
        .is_empty());
    let mac_exp = mac.export_island("caffeine_tracker").unwrap();
    let ios_exp = ios.export_island("caffeine_tracker").unwrap();
    assert_eq!(mac_exp.island.head_rev_id, ios_exp.island.head_rev_id);
    assert_eq!(mac_exp.revisions, ios_exp.revisions);
    assert_eq!(mac_exp.records, ios_exp.records);
}

#[test]
fn t_tomb_01_delete_wins_semilattice_prevents_resurrection() {
    let key = generate_identity().unwrap().master_key;
    let mac = HolmStorage::open_in_memory_with_node_id(Some("dev_mac")).unwrap();
    let ios = HolmStorage::open_in_memory_with_node_id(Some("dev_ios")).unwrap();

    let ledger_json = load_seed("daily_ledger");
    let ledger_ir: IslandIr = serde_json::from_str(&ledger_json).unwrap();
    let binding = holm_runtime::ir_entity_binding(&ledger_ir, "transaction");

    mac.install_deterministic_seed("daily_ledger", "记账", &ledger_json, "seed", 100)
        .unwrap();
    ios.install_deterministic_seed("daily_ledger", "记账", &ledger_json, "seed", 100)
        .unwrap();
    two_way_sync(&mac, "dev_mac", &ios, "dev_ios", &key, 150);

    // Case A: Delete arrives before Create on iPhone (out of order).
    let r2 = mac
        .insert_record(
            "daily_ledger",
            "transaction",
            1,
            BTreeMap::from([
                ("title".into(), json!("Temp")),
                ("amount".into(), json!(10.0)),
                ("kind".into(), json!("expense")),
                ("category".into(), json!("餐饮")),
                ("spent_at".into(), json!(1000)),
            ]),
            &binding,
            1000,
        )
        .unwrap();
    let blob_create = prepare_push(&mac, "dev_mac", &key).unwrap();
    mac.mark_oplog_synced(&blob_create[0].op_ids, 1001).unwrap();

    mac.soft_delete_record("daily_ledger", "transaction", &r2.record_id, 1100)
        .unwrap();
    let blob_del = prepare_push(&mac, "dev_mac", &key).unwrap();
    mac.mark_oplog_synced(&blob_del[0].op_ids, 1101).unwrap();

    // Deliver delete first, then lagging create.
    ingest_remote_blobs(
        &ios,
        &[RemoteSyncBlob {
            name: blob_del[0].file_name.clone(),
            bytes: blob_del[0].bytes.clone(),
            etag: None,
        }],
        &key,
        1200,
        0,
    )
    .unwrap();
    ingest_remote_blobs(
        &ios,
        &[RemoteSyncBlob {
            name: blob_create[0].file_name.clone(),
            bytes: blob_create[0].bytes.clone(),
            etag: None,
        }],
        &key,
        1201,
        0,
    )
    .unwrap();
    assert!(ios
        .get_record("daily_ledger", "transaction", &r2.record_id)
        .unwrap()
        .is_none());

    // Case B: Concurrent edit with HIGHER HLC (`T_edit > T_del`) arrives against existing tombstone.
    let mut payload = serde_json::Map::new();
    payload.insert("entity".into(), json!("transaction"));
    payload.insert("record_id".into(), json!(r2.record_id));
    payload.insert("schema_rev".into(), json!(1));
    payload.insert("changed_fields".into(), json!({"title": "Resurrect?"}));
    payload.insert(
        "field_hlcs".into(),
        json!({"title": "0000000000999999-0000-dev_other"}),
    );
    payload.insert("hlc_ts".into(), json!("0000000000999999-0000-dev_other"));
    payload.insert("created_at".into(), json!(1000));
    payload.insert("updated_at".into(), json!(999_999));
    payload.insert("is_create".into(), json!(false));

    let future_edit = SyncDeltaBatch {
        batch_version: BATCH_VERSION,
        island_id: "daily_ledger".to_string(),
        device_id: "dev_other".to_string(),
        seq: 1,
        min_hlc: "0000000000999999-0000-dev_other".to_string(),
        max_hlc: "0000000000999999-0000-dev_other".to_string(),
        ops: vec![SyncOpEnvelope {
            op_id: "01JRESURRECTATTEMPT0000000".to_string(),
            op_kind: op_kind::RECORD_UPSERT.to_string(),
            hlc_ts: "0000000000999999-0000-dev_other".to_string(),
            payload_json: Value::Object(payload).to_string(),
        }],
    };
    let future_bytes = seal_batch(&key, &future_edit).unwrap();
    ingest_remote_blobs(
        &ios,
        &[RemoteSyncBlob {
            name: "0000000000999999-0000-dev_other.holmblob".to_string(),
            bytes: future_bytes,
            etag: None,
        }],
        &key,
        1_000_000,
        0,
    )
    .unwrap();

    // Tombstone must NEVER be cleared!
    assert!(ios
        .get_record("daily_ledger", "transaction", &r2.record_id)
        .unwrap()
        .is_none());
}

#[test]
fn t_rev_01_gate3_quarantine_auto_resolve_backfill_and_rollback() {
    let key = generate_identity().unwrap().master_key;
    let mac = HolmStorage::open_in_memory_with_node_id(Some("dev_mac")).unwrap();
    let ios = HolmStorage::open_in_memory_with_node_id(Some("dev_ios")).unwrap();

    // Start both devices on a custom daily_ledger rev_1 where category includes "手冲".
    let mut base_ir: IslandIr = serde_json::from_str(&load_seed("daily_ledger")).unwrap();
    base_ir
        .schema
        .entities
        .get_mut("transaction")
        .unwrap()
        .fields
        .get_mut("category")
        .unwrap()
        .enum_values
        .as_mut()
        .unwrap()
        .push("手冲".to_string());
    let ir1_json = serde_json::to_string(&base_ir).unwrap();
    let binding1 = holm_runtime::ir_entity_binding(&base_ir, "transaction");

    mac.install_deterministic_seed("daily_ledger", "记账", &ir1_json, "rev1", 100)
        .unwrap();
    ios.install_deterministic_seed("daily_ledger", "记账", &ir1_json, "rev1", 100)
        .unwrap();
    two_way_sync(&mac, "dev_mac", &ios, "dev_ios", &key, 150);
    let rev1_id = mac.get_head_revision("daily_ledger").unwrap().rev_id;

    // 1. iPhone offline inserts R_ios with category = "手冲".
    let r_ios = ios
        .insert_record(
            "daily_ledger",
            "transaction",
            1,
            BTreeMap::from([
                ("title".into(), json!("V60 Coffee")),
                ("amount".into(), json!(42.0)),
                ("kind".into(), json!("expense")),
                ("category".into(), json!("手冲")),
                ("spent_at".into(), json!(2000)),
            ]),
            &binding1,
            2000,
        )
        .unwrap();

    // 2. Mac offline deletes "手冲" in rev_2.
    let mut ir2 = base_ir.clone();
    ir2.schema
        .entities
        .get_mut("transaction")
        .unwrap()
        .fields
        .get_mut("category")
        .unwrap()
        .enum_values
        .as_mut()
        .unwrap()
        .retain(|v| v != "手冲");
    let rev2 = mac
        .commit_revision(
            "daily_ledger",
            None,
            &serde_json::to_string(&ir2).unwrap(),
            None,
            "remove pour-over enum",
            true,
            2100,
        )
        .unwrap();

    // Mac sends rev_2 to iPhone -> iPhone Gate 3 quarantines rev_2 and stays on rev_1!
    let rep_rev2 = sync_roundtrip(&mac, "dev_mac", &ios, &key, 2200);
    assert_eq!(rep_rev2.quarantined_rev_ids, vec![rev2.rev_id.clone()]);
    assert_eq!(
        ios.get_head_revision("daily_ledger").unwrap().rev_id,
        rev1_id
    );
    let ios_branches = ios.list_revision_branches("daily_ledger").unwrap();
    assert_eq!(ios_branches.len(), 1);
    assert_eq!(ios_branches[0].status, branch_status::QUARANTINED);

    // iPhone sends R_ios to Mac -> Mac (at rev_2) flags SchemaRecordConflict!
    let rep_rec = sync_roundtrip(&ios, "dev_ios", &mac, &key, 2300);
    assert!(
        rep_rec
            .schema_record_conflicts
            .iter()
            .any(|c| c.entity == "transaction"
                && c.field_name == "category"
                && c.code == "record_enum_value_conflict"),
        "expected redacted schema_record_conflict, got {:?}",
        rep_rec.schema_record_conflicts
    );

    // 3. Mac publishes compatible patch rev_3 (parent = rev_2): restores "手冲" AND switches text_1 index to `title`.
    let mut ir3 = base_ir.clone();
    let tx_fields = &mut ir3.schema.entities.get_mut("transaction").unwrap().fields;
    tx_fields.get_mut("category").unwrap().index_slot = None;
    tx_fields.get_mut("title").unwrap().index_slot = Some(holm_ir::IndexSlot::Text1);

    let rev3 = mac
        .commit_revision(
            "daily_ledger",
            None,
            &serde_json::to_string(&ir3).unwrap(),
            None,
            "restore enum & reindex title",
            true,
            2400,
        )
        .unwrap();

    // iPhone ingests rev_3 -> DAG ancestry is_ancestor(rev_1, rev_3) fast-forwards head to rev_3,
    // auto-resolves quarantined rev_2, and backfills idx_text_1 = "V60 Coffee"!
    let rep_rev3 = sync_roundtrip(&mac, "dev_mac", &ios, &key, 2500);
    assert!(rep_rev3.quarantined_rev_ids.is_empty());
    assert_eq!(
        ios.get_head_revision("daily_ledger").unwrap().rev_id,
        rev3.rev_id
    );
    let ios_branches_after = ios.list_revision_branches("daily_ledger").unwrap();
    assert_eq!(ios_branches_after[0].status, branch_status::RESOLVED);
    let rec_after = ios
        .get_record("daily_ledger", "transaction", &r_ios.record_id)
        .unwrap()
        .unwrap();
    assert_eq!(rec_after.idx_text_1.as_deref(), Some("V60 Coffee"));

    // 4. Legal Time Machine rollback on Mac -> remote validate_rollback accepts cleanly.
    let rb = mac
        .append_rollback_revision("daily_ledger", &rev1_id, 2600)
        .unwrap();
    let rep_rb = sync_roundtrip(&mac, "dev_mac", &ios, &key, 2700);
    assert!(rep_rb.quarantined_rev_ids.is_empty());
    assert_eq!(
        ios.get_head_revision("daily_ledger").unwrap().rev_id,
        rb.rev_id
    );
    let rec_after_rb = ios
        .get_record("daily_ledger", "transaction", &r_ios.record_id)
        .unwrap()
        .unwrap();
    // Rollback backfilled index slot back to rev1's category index.
    assert_eq!(rec_after_rb.idx_text_1.as_deref(), Some("手冲"));
}

#[test]
fn t_rev_02_concurrent_fork_preservation_and_time_machine_convergence() {
    let key = generate_identity().unwrap().master_key;
    let mac = HolmStorage::open_in_memory_with_node_id(Some("dev_mac")).unwrap();
    let ios = HolmStorage::open_in_memory_with_node_id(Some("dev_ios")).unwrap();

    let ir1: IslandIr = serde_json::from_str(&load_seed("habit_pulse")).unwrap();
    let ir1_json = serde_json::to_string(&ir1).unwrap();
    mac.install_deterministic_seed("habit_pulse", "Habit", &ir1_json, "rev1", 100)
        .unwrap();
    ios.install_deterministic_seed("habit_pulse", "Habit", &ir1_json, "rev1", 100)
        .unwrap();
    two_way_sync(&mac, "dev_mac", &ios, "dev_ios", &key, 150);

    // Offline concurrent revisions from rev_1 on both devices.
    let mut ir2a = ir1.clone();
    ir2a.meta.description = Some("Mac Branch A".to_string());
    let rev2a = mac
        .commit_revision(
            "habit_pulse",
            None,
            &serde_json::to_string(&ir2a).unwrap(),
            None,
            "Mac branch",
            true,
            1000,
        )
        .unwrap();

    let mut ir2b = ir1.clone();
    ir2b.meta.description = Some("iPhone Branch B".to_string());
    let rev2b = ios
        .commit_revision(
            "habit_pulse",
            None,
            &serde_json::to_string(&ir2b).unwrap(),
            None,
            "iPhone branch",
            true,
            2000, // later HLC -> wins fork deterministically
        )
        .unwrap();

    two_way_sync(&mac, "dev_mac", &ios, "dev_ios", &key, 2500);

    // Both devices preserve both revisions and agree on rev2b as head + rev2a as active_fork.
    assert_eq!(
        mac.get_head_revision("habit_pulse").unwrap().rev_id,
        rev2b.rev_id
    );
    assert_eq!(
        ios.get_head_revision("habit_pulse").unwrap().rev_id,
        rev2b.rev_id
    );
    let mac_branches = mac.list_revision_branches("habit_pulse").unwrap();
    let ios_branches = ios.list_revision_branches("habit_pulse").unwrap();
    assert_eq!(mac_branches.len(), 1);
    assert_eq!(ios_branches.len(), 1);
    assert_eq!(mac_branches[0].branch_rev_id, rev2a.rev_id);
    assert_eq!(mac_branches[0].status, branch_status::ACTIVE_FORK);
    assert_eq!(ios_branches[0].branch_rev_id, rev2a.rev_id);
    assert_eq!(ios_branches[0].status, branch_status::ACTIVE_FORK);

    // Switch via Time Machine on Mac onto retained fork rev2a -> creates rev3 and settles fork on both!
    let rev3 = mac
        .append_rollback_revision("habit_pulse", &rev2a.rev_id, 3000)
        .unwrap();
    two_way_sync(&mac, "dev_mac", &ios, "dev_ios", &key, 3100);

    assert_eq!(
        mac.get_head_revision("habit_pulse").unwrap().rev_id,
        rev3.rev_id
    );
    assert_eq!(
        ios.get_head_revision("habit_pulse").unwrap().rev_id,
        rev3.rev_id
    );
    assert_eq!(
        mac.list_revision_branches("habit_pulse").unwrap()[0].status,
        branch_status::RESOLVED
    );
    assert_eq!(
        ios.list_revision_branches("habit_pulse").unwrap()[0].status,
        branch_status::RESOLVED
    );
}

#[test]
fn prepare_push_splits_batches_at_200_ops_and_legacy_upsert_parks_without_is_create() {
    let key = generate_identity().unwrap().master_key;
    let mac = HolmStorage::open_in_memory_with_node_id(Some("dev_mac")).unwrap();
    let ios = HolmStorage::open_in_memory_with_node_id(Some("dev_ios")).unwrap();

    let ir_json = load_seed("caffeine_tracker");
    let ir: IslandIr = serde_json::from_str(&ir_json).unwrap();
    let binding = holm_runtime::ir_entity_binding(&ir, "entry");
    mac.install_deterministic_seed("caffeine_tracker", "Coffee", &ir_json, "seed", 100)
        .unwrap();
    ios.install_deterministic_seed("caffeine_tracker", "Coffee", &ir_json, "seed", 100)
        .unwrap();
    two_way_sync(&mac, "dev_mac", &ios, "dev_ios", &key, 150);

    // Insert 205 records -> must split across 2 blobs (200 + 5).
    for i in 0..205 {
        mac.insert_record(
            "caffeine_tracker",
            "entry",
            1,
            BTreeMap::from([
                ("drink".into(), json!(format!("Latte {i}"))),
                ("mg".into(), json!(80)),
                ("size_ml".into(), json!(240)),
                ("taken_at".into(), json!(1000 + i)),
            ]),
            &binding,
            1000 + i,
        )
        .unwrap();
    }
    let blobs = prepare_push(&mac, "dev_mac", &key).unwrap();
    assert_eq!(blobs.len(), 2);
    assert_eq!(blobs[0].op_ids.len(), 200);
    assert_eq!(blobs[1].op_ids.len(), 5);

    // Legacy Phase-1 record_upsert (missing `is_create` and `created_at`) arriving without base row must park.
    let legacy_batch = SyncDeltaBatch {
        batch_version: BATCH_VERSION,
        island_id: "caffeine_tracker".to_string(),
        device_id: "dev_legacy".to_string(),
        seq: 1,
        min_hlc: "0000000000009000-0000-dev_legacy".to_string(),
        max_hlc: "0000000000009000-0000-dev_legacy".to_string(),
        ops: vec![SyncOpEnvelope {
            op_id: "01JLEGACYUPSERT00000000000".to_string(),
            op_kind: op_kind::RECORD_UPSERT.to_string(),
            hlc_ts: "0000000000009000-0000-dev_legacy".to_string(),
            payload_json: json!({
                "entity": "entry",
                "record_id": "rec_legacy_1",
                "schema_rev": 1,
                "changed_fields": { "drink": "Mocha" },
                "field_hlcs": { "drink": "0000000000009000-0000-dev_legacy" },
                "hlc_ts": "0000000000009000-0000-dev_legacy",
                "updated_at": 9000
            })
            .to_string(),
        }],
    };
    let legacy_bytes = seal_batch(&key, &legacy_batch).unwrap();
    let rep_legacy = ingest_remote_blobs(
        &ios,
        &[RemoteSyncBlob {
            name: "0000000000009000-0000-dev_legacy.holmblob".to_string(),
            bytes: legacy_bytes,
            etag: None,
        }],
        &key,
        1000, // wall clock far behind 9000 -> no >24h skew yet
        0,
    )
    .unwrap();
    assert_eq!(rep_legacy.pending_ops_count, 1);
    assert!(ios
        .get_record("caffeine_tracker", "entry", "rec_legacy_1")
        .unwrap()
        .is_none());

    // Clock >24h ahead triggers warning once per remote device.
    let skew_hlc = format!("{:016}-0000-dev_fast", 200_000_000u64);
    let skew_batch = SyncDeltaBatch {
        batch_version: BATCH_VERSION,
        island_id: "caffeine_tracker".to_string(),
        device_id: "dev_fast".to_string(),
        seq: 1,
        min_hlc: skew_hlc.clone(),
        max_hlc: skew_hlc.clone(),
        ops: vec![SyncOpEnvelope {
            op_id: "01JSKEWRECORD0000000000000".to_string(),
            op_kind: op_kind::RECORD_UPSERT.to_string(),
            hlc_ts: skew_hlc.clone(),
            payload_json: json!({
                "entity": "entry",
                "record_id": "rec_skew_1",
                "schema_rev": 1,
                "changed_fields": { "drink": "Matcha", "mg": 60, "size_ml": 200, "taken_at": 1000 },
                "field_hlcs": { "drink": skew_hlc, "mg": skew_hlc, "size_ml": skew_hlc, "taken_at": skew_hlc },
                "hlc_ts": skew_hlc,
                "created_at": 1000,
                "updated_at": 1000,
                "is_create": true
            })
            .to_string(),
        }],
    };
    let skew_bytes = seal_batch(&key, &skew_batch).unwrap();
    let rep_skew = ingest_remote_blobs(
        &ios,
        &[RemoteSyncBlob {
            name: "0000000200000000-0000-dev_fast.holmblob".to_string(),
            bytes: skew_bytes,
            etag: None,
        }],
        &key,
        1000,
        0,
    )
    .unwrap();
    assert_eq!(rep_skew.warnings.len(), 1);
    assert!(rep_skew.warnings[0].contains("dev_fast"));
}

#[test]
fn island_delete_tombstone_replicates_and_is_idempotent() {
    let key = MasterKey::from_bytes([7u8; 32]);
    let dev_a = HolmStorage::open_in_memory_with_node_id(Some("dev_a")).unwrap();
    let dev_b = HolmStorage::open_in_memory_with_node_id(Some("dev_b")).unwrap();

    let ir = include_str!("../../../seeds/caffeine_tracker.json");
    dev_a
        .install_deterministic_seed("caffeine_tracker", "Caffeine", ir, "seed", 100)
        .unwrap();
    dev_b
        .install_deterministic_seed("caffeine_tracker", "Caffeine", ir, "seed", 100)
        .unwrap();

    // Add a record on A, delete the island on A, push all ops to B.
    let mut payload = std::collections::BTreeMap::new();
    payload.insert("drink".to_string(), json!("Americano"));
    payload.insert("mg".to_string(), json!(120));
    payload.insert("category".to_string(), json!("coffee"));
    payload.insert("size_ml".to_string(), json!(240));
    payload.insert("taken_at".to_string(), json!(200));
    dev_a
        .insert_record(
            "caffeine_tracker",
            "entry",
            1,
            payload,
            &holm_storage::IndexSlotBinding::empty(),
            200,
        )
        .unwrap();
    dev_a.delete_island("caffeine_tracker", 300).unwrap();

    let blobs = prepare_push(&dev_a, "dev_a", &key).unwrap();
    assert!(
        blobs.len() >= 2,
        "expected ordinary ops (v1) and island_delete (v2) to be split into separate blobs"
    );

    let mut saw_v1_ordinary = false;
    let mut saw_v2_island_delete = false;
    for b in &blobs {
        let batch =
            holm_sync::open_envelope(&b.bytes, &key).expect("pushed blob must open cleanly");
        if batch.batch_version == holm_sync::BATCH_VERSION {
            assert!(
                batch
                    .ops
                    .iter()
                    .all(|op| op.op_kind != holm_storage::op_kind::ISLAND_DELETE),
                "v1 batch must never contain island_delete"
            );
            saw_v1_ordinary = true;
        } else if batch.batch_version == holm_sync::BATCH_VERSION_GLOBAL_PREFS {
            assert!(
                !batch.ops.is_empty()
                    && batch
                        .ops
                        .iter()
                        .all(|op| op.op_kind == holm_storage::op_kind::ISLAND_DELETE),
                "v2 business-island batch must contain only island_delete ops"
            );
            saw_v2_island_delete = true;
        } else {
            panic!("unexpected batch_version {}", batch.batch_version);
        }
    }
    assert!(saw_v1_ordinary, "expected a v1 batch for ordinary ops");
    assert!(
        saw_v2_island_delete,
        "expected a v2 batch for island_delete"
    );

    // Forged v1 batch containing island_delete must be rejected by open_envelope.
    let forged_v1 = seal_batch(
        &key,
        &SyncDeltaBatch {
            batch_version: holm_sync::BATCH_VERSION,
            island_id: "caffeine_tracker".to_string(),
            device_id: "dev_a".to_string(),
            seq: 900,
            min_hlc: "0000000000000300-0000-dev_a".to_string(),
            max_hlc: "0000000000000300-0000-dev_a".to_string(),
            ops: vec![SyncOpEnvelope {
                op_id: "01FORGED000000000000000001".to_string(),
                op_kind: holm_storage::op_kind::ISLAND_DELETE.to_string(),
                hlc_ts: "0000000000000300-0000-dev_a".to_string(),
                payload_json: json!({
                    "island_id": "caffeine_tracker",
                    "deleted_at": 300,
                    "hlc_ts": "0000000000000300-0000-dev_a"
                })
                .to_string(),
            }],
        },
    )
    .unwrap();
    assert!(holm_sync::open_envelope(&forged_v1, &key).is_err());

    // Forged v2 batch mixing island_delete with record_upsert must be rejected by open_envelope.
    let forged_v2_mixed = seal_batch(
        &key,
        &SyncDeltaBatch {
            batch_version: holm_sync::BATCH_VERSION_GLOBAL_PREFS,
            island_id: "caffeine_tracker".to_string(),
            device_id: "dev_a".to_string(),
            seq: 901,
            min_hlc: "0000000000000300-0000-dev_a".to_string(),
            max_hlc: "0000000000000301-0000-dev_a".to_string(),
            ops: vec![
                SyncOpEnvelope {
                    op_id: "01FORGED000000000000000002".to_string(),
                    op_kind: holm_storage::op_kind::ISLAND_DELETE.to_string(),
                    hlc_ts: "0000000000000300-0000-dev_a".to_string(),
                    payload_json: json!({
                        "island_id": "caffeine_tracker",
                        "deleted_at": 300,
                        "hlc_ts": "0000000000000300-0000-dev_a"
                    })
                    .to_string(),
                },
                SyncOpEnvelope {
                    op_id: "01FORGED000000000000000003".to_string(),
                    op_kind: holm_storage::op_kind::RECORD_UPSERT.to_string(),
                    hlc_ts: "0000000000000301-0000-dev_a".to_string(),
                    payload_json: "{}".to_string(),
                },
            ],
        },
    )
    .unwrap();
    assert!(holm_sync::open_envelope(&forged_v2_mixed, &key).is_err());

    let remote_blobs: Vec<RemoteSyncBlob> = blobs
        .into_iter()
        .map(|b| RemoteSyncBlob {
            name: b.file_name,
            bytes: b.bytes,
            etag: None,
        })
        .collect();

    let rep = ingest_remote_blobs(&dev_b, &remote_blobs, &key, 400, 0).unwrap();
    assert!(dev_b.get_island("caffeine_tracker").unwrap().is_none());
    assert!(dev_b.list_islands().unwrap().is_empty());
    assert!(dev_b.list_revisions("caffeine_tracker").unwrap().is_empty());
    assert!(rep
        .affected_island_ids
        .contains(&"caffeine_tracker".to_string()));
    assert!(rep.schema_record_conflicts.is_empty());

    // Re-ingesting the same delete blob is a clean idempotent duplicate skip.
    let rep2 = ingest_remote_blobs(&dev_b, &remote_blobs, &key, 500, 0).unwrap();
    assert_eq!(rep2.applied_ops_count, 0);
    assert!(rep2.skipped_duplicate_ops_count > 0);
}
