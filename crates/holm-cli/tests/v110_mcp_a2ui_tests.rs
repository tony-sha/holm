use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use holm_cli::{
    handle_json_rpc_line, rpc_id_matches, run_mcp_loop_with_stdin_rx, tool_definitions,
    tool_render_a2ui_island, tool_request_human_decision_with_wait, PanelWaitResult,
    RenderA2uiIslandArgs, RequestHumanDecisionArgs, StdinEvent, ToolConfig, MAX_A2UI_INITIAL_ROWS,
    MAX_MCP_RESOURCE_BYTES,
};
use holm_storage::{HolmStorage, IndexSlotBinding};
use serde_json::{json, Value};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "holm-v110-cli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn create_seeded_db(dir: &Path) -> std::path::PathBuf {
    let db_path = dir.join("holm.sqlite");
    let st = HolmStorage::open_with_node_id(&db_path, Some("dev_v110")).unwrap();
    let seed_json = include_str!("../../../seeds/caffeine_tracker.json");
    st.create_island(
        "caffeine_tracker",
        "Caffeine Tracker",
        seed_json,
        "init",
        1_766_200_000_000,
    )
    .unwrap();
    st.create_island(
        "hidden_vault",
        "Hidden Vault",
        &seed_json.replace("caffeine_tracker", "hidden_vault"),
        "init",
        1_766_200_000_000,
    )
    .unwrap();
    st.set_mcp_island_permission("hidden_vault", false, false, false, 1_766_200_000_100, None)
        .unwrap();

    // Insert a private real record logged right now to verify fail-closed resources/read privacy.
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let mut rec = BTreeMap::new();
    rec.insert(
        "drink".to_string(),
        json!("SECRET_PRIVATE_ESPRESSO_MARKER_991"),
    );
    rec.insert("mg".to_string(), json!(120));
    rec.insert("taken_at".to_string(), json!(now_ms));
    st.insert_record(
        "caffeine_tracker",
        "entry",
        1,
        rec,
        &IndexSlotBinding {
            text_1: Some("drink".to_string()),
            num_1: Some("mg".to_string()),
            ts_1: Some("taken_at".to_string()),
        },
        now_ms,
    )
    .unwrap();
    db_path
}

#[test]
fn tools_list_counts_and_meta_ui_match_v110_contract() {
    let dummy = std::path::PathBuf::from("/tmp/dummy.sqlite");

    // Default read-only: 6 tools
    let ro = ToolConfig::read_only(dummy.clone());
    let ro_defs = tool_definitions(&ro);
    assert_eq!(ro_defs.len(), 6);

    // --allow-ui only: 7 tools
    let mut ui_only = ToolConfig::read_only(dummy.clone());
    ui_only.allow_ui = true;
    assert_eq!(tool_definitions(&ui_only).len(), 7);

    // --allow-write only: 12 tools (6 + 5 write + request_human_decision)
    let mut write_only = ToolConfig::read_only(dummy.clone());
    write_only.allow_write = true;
    assert_eq!(tool_definitions(&write_only).len(), 12);

    // --allow-shape only: 10 tools (6 + 3 shape + request_human_decision)
    let mut shape_only = ToolConfig::read_only(dummy.clone());
    shape_only.allow_shape = true;
    assert_eq!(tool_definitions(&shape_only).len(), 10);

    // --allow-write --allow-shape: 15 tools
    let mut full = ToolConfig::read_only(dummy);
    full.allow_write = true;
    full.allow_shape = true;
    let full_defs = tool_definitions(&full);
    assert_eq!(full_defs.len(), 15);

    // Verify _meta.ui progressive annotations
    let find_meta = |name: &str| {
        full_defs
            .iter()
            .find(|t| t["name"] == name)
            .unwrap()
            .get("_meta")
            .cloned()
    };
    for island_tool in [
        "get_island_spec",
        "create_island",
        "patch_island",
        "render_a2ui_island",
    ] {
        let meta = find_meta(island_tool).expect("island tool must carry _meta.ui");
        assert_eq!(
            meta["ui"]["resourceUriTemplate"],
            "ui://holm/islands/{island_id}"
        );
    }
    let panel_meta = find_meta("request_human_decision").expect("panel tool must carry _meta.ui");
    assert_eq!(panel_meta["ui"]["nativeShell"], "holm-macos");

    // Verify initialize advertises resources capability
    let init_resp = handle_json_rpc_line(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"codex"}}}"#,
        &ro,
    )
    .unwrap();
    assert!(init_resp["result"]["capabilities"]["resources"].is_object());
    assert!(init_resp["result"]["capabilities"]["tools"].is_object());

    // Verify rpc_id_matches handles string & numeric cross-matching and rejects null
    assert!(rpc_id_matches(&json!(42), &json!(42)));
    assert!(rpc_id_matches(&json!(42), &json!("42")));
    assert!(rpc_id_matches(&json!("42"), &json!(42)));
    assert!(rpc_id_matches(&json!("req-a"), &json!("req-a")));
    assert!(!rpc_id_matches(&json!(42), &json!(43)));
    assert!(!rpc_id_matches(&Value::Null, &Value::Null));
}

#[test]
fn request_human_decision_denied_in_read_only_mode_with_zero_db_writes() {
    let dir = temp_dir("ro-panel-denied");
    let db_path = create_seeded_db(&dir);
    let mut cfg = ToolConfig::read_only(db_path.clone());
    cfg.emit_stderr_audit = false;

    let resp = handle_json_rpc_line(
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "request_human_decision",
                "arguments": {
                    "kind": "approval",
                    "title": "Approve PR"
                }
            }
        })
        .to_string(),
        &cfg,
    )
    .unwrap();
    assert_eq!(resp["result"]["isError"], true);
    let err_body: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(err_body["code"], "PERMISSION_DENIED");
    assert!(err_body["message"].as_str().unwrap().contains("--allow-ui"));

    let ro = HolmStorage::open_read_only(&db_path).unwrap();
    assert!(ro.list_pending_mcp_panel_requests(0).unwrap().is_empty());
    assert!(ro.list_mcp_audit_logs(None, 50).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn e2e1_bidirectional_human_decision_roundtrip_redacts_audit_and_preserves_watermark() {
    let dir = temp_dir("e2e1-roundtrip");
    let db_path = create_seeded_db(&dir);
    let mut cfg = ToolConfig::read_only(db_path.clone());
    cfg.allow_ui = true;
    cfg.emit_stderr_audit = false;

    let (wm_before, oplog_before) = {
        let st = HolmStorage::open_read_only(&db_path).unwrap();
        (
            st.get_content_change_watermark().unwrap(),
            st.list_oplog("caffeine_tracker", false).unwrap().len(),
        )
    };

    let (tx, rx) = mpsc::channel();
    let tx_after_resolve = tx.clone();

    // Simulate Holm.app resolving the pending panel request from another thread.
    let app_db = db_path.clone();
    let app_sim = thread::spawn(move || {
        for _ in 0..80 {
            let st = HolmStorage::open(&app_db).unwrap();
            let pending = st.list_pending_mcp_panel_requests(0).unwrap();
            if let Some(req) = pending.first() {
                assert_eq!(req.client_name, "claude-code");
                assert_eq!(req.title, "Deploy v1.1.0");
                let resp = json!({
                    "action_id": "approve",
                    "action_label": "Approve",
                    "values": { "rollout_mode": "canary", "secret_note": "TOP_SECRET_VALUE" },
                    "comment": "PRIVATE_HUMAN_COMMENT"
                })
                .to_string();
                let won = st
                    .resolve_mcp_panel_request(
                        &req.request_id,
                        "submitted",
                        Some(&resp),
                        req.created_at_ms + 50,
                    )
                    .unwrap();
                assert!(won);
                // Anti-replay check: second resolve must return false.
                let replay = st
                    .resolve_mcp_panel_request(
                        &req.request_id,
                        "cancelled",
                        None,
                        req.created_at_ms + 60,
                    )
                    .unwrap();
                assert!(!replay);
                // Wait briefly for the 150ms poll to observe `submitted`, then close stdin cleanly.
                thread::sleep(Duration::from_millis(300));
                let _ = tx_after_resolve.send(StdinEvent::Eof);
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let _ = tx_after_resolve.send(StdinEvent::Eof);
        panic!("timed out waiting for pending panel request");
    });

    tx.send(StdinEvent::Line(
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "clientInfo": { "name": "claude-code" } }
        })
        .to_string(),
    ))
    .unwrap();
    tx.send(StdinEvent::Line(
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "request_human_decision",
                "arguments": {
                    "kind": "approval",
                    "title": "Deploy v1.1.0",
                    "summary": "Review checks before rollout.",
                    "island_id": "caffeine_tracker",
                    "sections": [{
                        "title": "Checks",
                        "items": [{ "label": "Rust Tests", "value": "passed", "tone": "positive" }]
                    }],
                    "fields": [{
                        "id": "rollout_mode",
                        "label": "Rollout Mode",
                        "field_type": "enum",
                        "required": true,
                        "default_value": "canary",
                        "options": [
                            { "value": "canary", "label": "Canary (10%)" },
                            { "value": "full", "label": "Full" }
                        ]
                    }],
                    "actions": [
                        { "id": "approve", "label": "Approve", "style": "primary" },
                        { "id": "reject", "label": "Reject", "style": "destructive" }
                    ],
                    "timeout_sec": 30
                }
            }
        })
        .to_string(),
    ))
    .unwrap();
    drop(tx);

    let mut out = Vec::new();
    run_mcp_loop_with_stdin_rx(&rx, &mut out, &cfg).unwrap();
    app_sim.join().unwrap();

    let stdout_str = String::from_utf8(out).unwrap();
    let frames: Vec<Value> = stdout_str
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[1]["id"], 2);
    assert_eq!(frames[1]["result"]["isError"], false);

    let tool_payload: Value =
        serde_json::from_str(frames[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(tool_payload["ok"], true);
    assert_eq!(tool_payload["status"], "submitted");
    assert_eq!(tool_payload["action_id"], "approve");
    assert_eq!(tool_payload["values"]["rollout_mode"], "canary");
    assert_eq!(tool_payload["comment"], "PRIVATE_HUMAN_COMMENT");

    // Verify 0 oplog writes, unchanged watermark, and redacted audit log (never stores values/comment).
    let st = HolmStorage::open_read_only(&db_path).unwrap();
    assert_eq!(st.get_content_change_watermark().unwrap(), wm_before);
    assert_eq!(
        st.list_oplog("caffeine_tracker", false).unwrap().len(),
        oplog_before
    );
    let logs = st.list_mcp_audit_logs(None, 20).unwrap();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].action_kind, "interact");
    assert!(!logs[0].summary.contains("TOP_SECRET_VALUE"));
    assert!(!logs[0].summary.contains("PRIVATE_HUMAN_COMMENT"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn e2e2_cancel_notification_queued_ping_eof_cleanup_and_timeout() {
    let dir = temp_dir("e2e2-cancel-eof-timeout");
    let db_path = create_seeded_db(&dir);
    let mut cfg = ToolConfig::read_only(db_path.clone());
    cfg.allow_ui = true;
    cfg.emit_stderr_audit = false;

    // 1. notifications/cancelled with stringified "42" matching numeric id 42 + queued ping mid-wait!
    {
        let (tx, rx) = mpsc::channel();
        tx.send(StdinEvent::Line(
            json!({
                "jsonrpc": "2.0",
                "id": 42,
                "method": "tools/call",
                "params": {
                    "name": "request_human_decision",
                    "arguments": { "kind": "approval", "title": "Cancel Me", "timeout_sec": 30 }
                }
            })
            .to_string(),
        ))
        .unwrap();

        let tx_bg = tx.clone();
        let db_bg = db_path.clone();
        let bg = thread::spawn(move || {
            for _ in 0..80 {
                let st = HolmStorage::open_read_only(&db_bg).unwrap();
                if !st.list_pending_mcp_panel_requests(0).unwrap().is_empty() {
                    // Queue a ping BEFORE sending cancel to prove zero dropped requests!
                    tx_bg
                        .send(StdinEvent::Line(
                            r#"{"jsonrpc":"2.0","id":99,"method":"ping"}"#.to_string(),
                        ))
                        .unwrap();
                    tx_bg
                        .send(StdinEvent::Line(
                            json!({
                                "jsonrpc": "2.0",
                                "method": "notifications/cancelled",
                                "params": { "requestId": "42" }
                            })
                            .to_string(),
                        ))
                        .unwrap();
                    tx_bg.send(StdinEvent::Eof).unwrap();
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            panic!("panel row never appeared");
        });

        let mut out = Vec::new();
        run_mcp_loop_with_stdin_rx(&rx, &mut out, &cfg).unwrap();
        bg.join().unwrap();

        let frames: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(
            frames.len(),
            2,
            "expected cancel result + queued ping response"
        );
        assert_eq!(frames[0]["id"], 42);
        assert_eq!(frames[0]["result"]["isError"], false);
        let cancel_body: Value =
            serde_json::from_str(frames[0]["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(cancel_body["ok"], false);
        assert_eq!(cancel_body["status"], "cancelled");
        assert_eq!(cancel_body["reason"], "client_cancelled");
        assert_eq!(frames[1]["id"], 99);
        assert_eq!(frames[1]["result"], json!({}));

        let st = HolmStorage::open_read_only(&db_path).unwrap();
        assert!(st.list_pending_mcp_panel_requests(0).unwrap().is_empty());
    }

    // 2. Stdin EOF mid-wait cleans up pending row and writes 0 frames to stdout.
    {
        let (tx, rx) = mpsc::channel();
        tx.send(StdinEvent::Line(
            json!({
                "jsonrpc": "2.0",
                "id": "eof-1",
                "method": "tools/call",
                "params": {
                    "name": "request_human_decision",
                    "arguments": { "kind": "approval", "title": "EOF Cleanup", "timeout_sec": 30 }
                }
            })
            .to_string(),
        ))
        .unwrap();

        let tx_bg = tx.clone();
        let db_bg = db_path.clone();
        let bg = thread::spawn(move || {
            for _ in 0..80 {
                let st = HolmStorage::open_read_only(&db_bg).unwrap();
                if !st.list_pending_mcp_panel_requests(0).unwrap().is_empty() {
                    tx_bg.send(StdinEvent::Eof).unwrap();
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            panic!("eof panel row never appeared");
        });

        let mut out = Vec::new();
        run_mcp_loop_with_stdin_rx(&rx, &mut out, &cfg).unwrap();
        bg.join().unwrap();
        assert!(out.is_empty(), "EOF mid-wait must not write to stdout");

        let st = HolmStorage::open_read_only(&db_path).unwrap();
        assert!(st.list_pending_mcp_panel_requests(0).unwrap().is_empty());
    }

    // 3. Fast deterministic timeout via timeout_override_ms.
    {
        let args = RequestHumanDecisionArgs::from_json(&json!({
            "kind": "approval",
            "title": "Timeout Test",
            "timeout_sec": 5
        }))
        .unwrap();
        let res = tool_request_human_decision_with_wait(&cfg, args, None, 15, Some(60)).unwrap();
        let PanelWaitResult::Response(val) = res else {
            panic!("expected timeout response");
        };
        assert_eq!(val["ok"], false);
        assert_eq!(val["status"], "timed_out");
        assert!(val["hint"].as_str().unwrap().contains("Holm"));
        let st = HolmStorage::open_read_only(&db_path).unwrap();
        assert!(st.list_pending_mcp_panel_requests(0).unwrap().is_empty());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn e2e3_render_a2ui_island_dry_run_create_initial_rows_lock_and_limits() {
    let dir = temp_dir("e2e3-a2ui");
    let db_path = create_seeded_db(&dir);

    let a2ui_surface = json!({
        "updateComponents": {
            "surfaceId": "Sprint Board",
            "components": [
                { "id": "root", "component": "Column", "children": ["h1", "list1", "f1", "f2", "btn1", "vid1"] },
                { "id": "h1", "component": "Text", "text": "Sprint Board", "usageHint": "h1" },
                { "id": "list1", "component": "List", "dataBinding": "/tasks" },
                { "id": "f1", "component": "TextField", "name": "task_title", "label": "Task", "required": true },
                { "id": "f2", "component": "ChoicePicker", "name": "lane", "label": "Lane", "options": ["Todo", "Doing", "Done"] },
                { "id": "btn1", "component": "Button", "label": "Add Task", "primary": true },
                { "id": "vid1", "component": "Video", "url": "https://example.com/v.mp4" }
            ]
        },
        "updateDataModel": {
            "tasks": [
                { "title": "Ship SQLite v9", "owner": "core" },
                { "title": "Verify 2x PNGs", "owner": "apple" }
            ]
        }
    });

    // 1. Read-only dry_run works without --allow-shape and writes 0 DB rows.
    let mut ro_cfg = ToolConfig::read_only(db_path.clone());
    ro_cfg.emit_stderr_audit = false;
    let dry = tool_render_a2ui_island(
        &ro_cfg,
        RenderA2uiIslandArgs::from_json(&json!({ "a2ui": a2ui_surface })).unwrap(),
    )
    .unwrap();
    assert_eq!(dry["ok"], true);
    assert_eq!(dry["mode"], "dry_run");
    assert_eq!(dry["island_id"], "sprint_board");
    assert_eq!(dry["initial_rows_preview_count"], 2);
    assert_eq!(dry["degraded_components"], json!(["Video(vid1)"]));

    // 2. create denied without --allow-shape.
    let denied = tool_render_a2ui_island(
        &ro_cfg,
        RenderA2uiIslandArgs::from_json(&json!({ "a2ui": a2ui_surface, "mode": "create" }))
            .unwrap(),
    )
    .unwrap_err();
    assert_eq!(denied.code, "PERMISSION_DENIED");

    // 3. create succeeds with --allow-shape, seeds 2 rows, and unconditionally locks (1,0,0).
    let mut shape_cfg = ToolConfig::read_only(db_path.clone());
    shape_cfg.allow_shape = true;
    shape_cfg.emit_stderr_audit = false;
    let created = tool_render_a2ui_island(
        &shape_cfg,
        RenderA2uiIslandArgs::from_json(&json!({ "a2ui": a2ui_surface, "mode": "create" }))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(created["ok"], true);
    assert_eq!(created["island_id"], "sprint_board");
    assert_eq!(created["inserted_rows_count"], 2);

    let st = HolmStorage::open_read_only(&db_path).unwrap();
    let perm = st.get_mcp_island_permission("sprint_board").unwrap();
    assert!(perm.can_read);
    assert!(!perm.can_write_data);
    assert!(!perm.can_shape_island);
    let rows = st.list_records("sprint_board", "a2ui_item", None).unwrap();
    assert_eq!(rows.len(), 2);

    // 4. Reject > 100 initial rows with BATCH_LIMIT_EXCEEDED.
    let too_many_tasks: Vec<Value> = (0..=MAX_A2UI_INITIAL_ROWS)
        .map(|i| json!({ "title": format!("Task {i}") }))
        .collect();
    let overflow_surface = json!({
        "updateComponents": {
            "surfaceId": "overflow_board",
            "components": [
                { "id": "root", "component": "List", "dataBinding": "/tasks" }
            ]
        },
        "updateDataModel": { "tasks": too_many_tasks }
    });
    let err = tool_render_a2ui_island(
        &shape_cfg,
        RenderA2uiIslandArgs::from_json(&json!({ "a2ui": overflow_surface, "mode": "create" }))
            .unwrap(),
    )
    .unwrap_err();
    assert_eq!(err.code, "BATCH_LIMIT_EXCEEDED");
    assert!(st.get_island("overflow_board").unwrap().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn e2e4_mcp_resources_privacy_fail_closed_and_1mib_cap() {
    let dir = temp_dir("e2e4-resources");
    let db_path = create_seeded_db(&dir);
    let mut ro_cfg = ToolConfig::read_only(db_path.clone());
    ro_cfg.emit_stderr_audit = false;

    // 1. resources/list returns readable island only (hides hidden_vault with can_read=0).
    let list_resp = handle_json_rpc_line(
        r#"{"jsonrpc":"2.0","id":1,"method":"resources/list","params":{}}"#,
        &ro_cfg,
    )
    .unwrap();
    let resources = list_resp["result"]["resources"].as_array().unwrap();
    assert_eq!(resources.len(), 1);
    assert_eq!(resources[0]["uri"], "ui://holm/islands/caffeine_tracker");
    assert_eq!(resources[0]["mimeType"], "text/html;profile=mcp-app");

    // 2. resources/read defaults to TemplateSynthetic (0 real private records leaked).
    let read_ro = handle_json_rpc_line(
        r#"{"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"ui://holm/islands/caffeine_tracker"}}"#,
        &ro_cfg,
    )
    .unwrap();
    let html_ro = read_ro["result"]["contents"][0]["text"].as_str().unwrap();
    assert_eq!(
        read_ro["result"]["contents"][0]["mimeType"],
        "text/html;profile=mcp-app"
    );
    assert!(html_ro.contains("<!DOCTYPE html>"));
    assert!(
        !html_ro.contains("SECRET_PRIVATE_ESPRESSO_MARKER_991"),
        "default resources/read must never leak real user records"
    );

    // 3. hidden_vault is denied.
    let read_hidden = handle_json_rpc_line(
        r#"{"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"ui://holm/islands/hidden_vault"}}"#,
        &ro_cfg,
    )
    .unwrap();
    assert_eq!(read_hidden["error"]["code"], -32603);
    assert!(read_hidden["error"]["message"]
        .as_str()
        .unwrap()
        .contains("PERMISSION_DENIED"));

    // 4. With --allow-archive-export, real records ARE included.
    let mut arch_cfg = ro_cfg.clone();
    arch_cfg.allow_archive_export = true;
    let read_arch = handle_json_rpc_line(
        r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"ui://holm/islands/caffeine_tracker"}}"#,
        &arch_cfg,
    )
    .unwrap();
    let html_arch = read_arch["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(html_arch.contains("SECRET_PRIVATE_ESPRESSO_MARKER_991"));

    // 5. > 1 MiB HTML resource returns JSON-RPC -32603 PAYLOAD_TOO_LARGE.
    {
        let st = HolmStorage::open(&db_path).unwrap();
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        let big_chunk = "A".repeat(40_000);
        for i in 0..30_i64 {
            let mut rec = BTreeMap::new();
            rec.insert("drink".to_string(), json!(format!("Big-{i}-{big_chunk}")));
            rec.insert("mg".to_string(), json!(80));
            rec.insert("taken_at".to_string(), json!(now_ms + i));
            st.insert_record(
                "caffeine_tracker",
                "entry",
                1,
                rec,
                &IndexSlotBinding {
                    text_1: Some("drink".to_string()),
                    num_1: Some("mg".to_string()),
                    ts_1: Some("taken_at".to_string()),
                },
                now_ms + i,
            )
            .unwrap();
        }
    }
    let read_big = handle_json_rpc_line(
        r#"{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"ui://holm/islands/caffeine_tracker"}}"#,
        &arch_cfg,
    )
    .unwrap();
    assert_eq!(read_big["error"]["code"], -32603);
    let err_msg = read_big["error"]["message"].as_str().unwrap();
    assert!(err_msg.contains("PAYLOAD_TOO_LARGE"));
    assert_eq!(MAX_MCP_RESOURCE_BYTES, 1024 * 1024);

    let _ = std::fs::remove_dir_all(&dir);
}
