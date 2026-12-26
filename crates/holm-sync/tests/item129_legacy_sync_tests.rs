//! Item 129 R2 regression: pre-Item129 legacy islands (such as the R4 DeepSeek travel wishlist
//! whose `edit_wish` Form lacks `record_id`) must sync cleanly from an existing device to a
//! freshly paired blank peer device without root-revision rejection or quarantine.

use holm_storage::HolmStorage;
use holm_sync::{generate_identity, ingest_remote_blobs, prepare_push, RemoteSyncBlob};

const NOW_MS: i64 = 1_798_194_600_000;
const TZ_PLUS_8: i32 = 8 * 3600;

#[test]
fn r2_sync_replays_pre_item129_legacy_root_revision_to_blank_peer_without_quarantine() {
    let legacy_ir_json =
        include_str!("../../holm-runtime/tests/fixtures/r4_qa5_travel_wishlist.json");
    let identity = generate_identity().expect("generate sync identity");
    let key = &identity.master_key;

    // Device A: existing pre-Item129 island committed in storage (emits revision_commit oplog).
    let dev_a = HolmStorage::open_in_memory_with_node_id(Some("dev_a")).expect("open dev_a");
    let created_rev = dev_a
        .create_island(
            "travel_wishlist",
            "旅行愿望清单",
            legacy_ir_json,
            "pre-item129 create",
            NOW_MS - 5_000,
        )
        .expect("create legacy island on dev_a");

    let blobs = prepare_push(&dev_a, "dev_a", key).expect("prepare_push from dev_a");
    assert!(
        !blobs.is_empty(),
        "expected at least one encrypted sync blob"
    );
    let remote: Vec<RemoteSyncBlob> = blobs
        .into_iter()
        .map(|b| RemoteSyncBlob {
            name: b.file_name,
            bytes: b.bytes,
            etag: Some("etag_1".to_string()),
        })
        .collect();

    // Device B: brand-new blank device ingesting Device A's legacy root revision.
    let dev_b = HolmStorage::open_in_memory_with_node_id(Some("dev_b")).expect("open dev_b");
    let report =
        ingest_remote_blobs(&dev_b, &remote, key, NOW_MS, TZ_PLUS_8).expect("ingest on dev_b");

    assert!(
        report.quarantined_rev_ids.is_empty(),
        "legacy root revision must not be quarantined: {:?}",
        report.quarantined_rev_ids
    );
    assert!(
        !report
            .warnings
            .iter()
            .any(|w| w.contains("rejected invalid root revision")),
        "legacy root revision must not be dropped: {:?}",
        report.warnings
    );
    assert!(
        report
            .new_island_ids
            .iter()
            .any(|id| id == "travel_wishlist"),
        "travel_wishlist must appear as a synced new island on dev_b: {:?}",
        report.new_island_ids
    );

    let synced_island = dev_b
        .get_island("travel_wishlist")
        .expect("get_island on dev_b")
        .expect("travel_wishlist must exist on dev_b");
    assert_eq!(synced_island.head_rev_id, created_rev.rev_id);
}
