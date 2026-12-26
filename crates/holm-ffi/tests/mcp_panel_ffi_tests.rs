use holm_ffi::HolmEngine;
use holm_storage::{HolmStorage, NewMcpPanelRequest};

fn temp_db_path(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "holm-v110-ffi-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("holm.sqlite")
}

#[test]
fn ffi_mcp_panel_list_resolve_expire_and_watermark_roundtrip() {
    let db_path = temp_db_path("panel-roundtrip");
    let engine = HolmEngine::open(db_path.to_string_lossy().to_string()).unwrap();

    // Seed one island so content watermark is non-trivial.
    let seed = include_str!("../../../seeds/caffeine_tracker.json");
    engine.install_seed_if_empty(seed.to_string()).unwrap();
    let wm_before = engine.get_content_change_watermark().unwrap();

    // Simulate external holm-cli inserting two pending panel requests into the shared WAL DB.
    let external = HolmStorage::open(&db_path).unwrap();
    let r1 = external
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: None,
            client_name: "claude-code",
            panel_kind: "approval",
            title: "Approve migration",
            summary: "Adds v9 table",
            island_id: Some("caffeine_tracker"),
            payload_json: r#"{"schema_version":1}"#,
            created_at_ms: 10_000,
            expires_at_ms: 60_000,
        })
        .unwrap();
    let r2 = external
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: None,
            client_name: "codex",
            panel_kind: "form",
            title: "Short lived",
            summary: "",
            island_id: None,
            payload_json: r#"{"schema_version":1}"#,
            created_at_ms: 10_500,
            expires_at_ms: 20_000,
        })
        .unwrap();

    // Watermark must remain identical despite panel inserts.
    assert_eq!(engine.get_content_change_watermark().unwrap(), wm_before);

    // FIFO listing via FFI.
    let pending = engine.list_pending_mcp_panel_requests(15_000).unwrap();
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0].request_id, r1.request_id);
    assert_eq!(pending[1].request_id, r2.request_id);

    // Expire r2 at t = 25_000.
    let expired = engine
        .dismiss_all_expired_mcp_panel_requests(25_000)
        .unwrap();
    assert_eq!(expired, 1);
    let remaining = engine.list_pending_mcp_panel_requests(25_000).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].request_id, r1.request_id);

    // Resolve r1 once -> true; replay -> false.
    let won = engine
        .resolve_mcp_panel_request(
            r1.request_id.clone(),
            "submitted".to_string(),
            Some(r#"{"action_id":"approve","values":{}}"#.to_string()),
            26_000,
        )
        .unwrap();
    assert!(won);
    let replay = engine
        .resolve_mcp_panel_request(r1.request_id.clone(), "cancelled".to_string(), None, 26_100)
        .unwrap();
    assert!(!replay);

    // Still identical content watermark & zero oplog writes.
    assert_eq!(engine.get_content_change_watermark().unwrap(), wm_before);

    let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
}
