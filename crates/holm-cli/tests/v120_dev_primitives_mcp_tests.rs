use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use holm_cli::tools::{
    tool_get_ir_guide, tool_render_a2ui_island, RenderA2uiIslandArgs, RequestHumanDecisionArgs,
    ToolConfig,
};
use holm_ir::{lower_a2ui_to_island_ir, lower_a2ui_to_panel_spec, A2uiIslandOptions, ViewNodeKind};
use holm_storage::HolmStorage;
use serde_json::{json, Value};

#[test]
fn ir_guide_reports_v12_and_44_primitives() {
    let guide = tool_get_ir_guide();
    assert_eq!(guide["ir_version"], "1.2");
    assert_eq!(guide["primitives_count"], 44);
    let prims = guide["primitives"].as_array().expect("primitives array");
    assert_eq!(prims.len(), 44);
    for expected in [
        "code_diff",
        "log_stream",
        "json_tree",
        "artifact_canvas",
        "node_graph",
        "interval_track",
    ] {
        assert!(prims.iter().any(|v| v == expected), "missing {expected}");
    }
}

#[test]
fn request_human_decision_accepts_dev_sections_without_items_and_enforces_24k_cap() {
    let args = RequestHumanDecisionArgs::from_json(&json!({
        "kind": "approval",
        "title": "Approve SQLite Index Migration",
        "summary": "Review migration diff before applying.",
        "sections": [
            {
                "title": "Schema Diff",
                "kind": "code_diff",
                "code_diff": {
                    "file_path": "crates/holm-storage/src/schema.rs",
                    "language": "rust",
                    "diff_text": "@@ -1,2 +1,3 @@\n fn migrate() {\n+    add_index();\n }\n"
                }
            },
            {
                "title": "Gate Logs",
                "kind": "log_stream",
                "log_stream": {
                    "raw_log": "12:00:01 [OK] Shadow dry-run passed"
                }
            },
            {
                "title": "Audit Payload",
                "kind": "json_tree",
                "json_tree": {
                    "json_text": "{\"channel\":\"canary\",\"rollout_pct\":10}",
                    "initial_expand_depth": 2
                }
            }
        ],
        "actions": [
            { "id": "approve", "label": "Approve", "style": "primary" },
            { "id": "reject", "label": "Reject", "style": "destructive" }
        ]
    }))
    .expect("valid dev-primitive panel request");

    assert_eq!(args.spec.sections.len(), 3);
    assert_eq!(args.spec.sections[0].kind.as_deref(), Some("code_diff"));
    assert!(args.spec.sections[0].items.is_empty());
    assert!(args.spec.sections[0].code_diff.is_some());
    assert_eq!(args.spec.sections[1].kind.as_deref(), Some("log_stream"));
    assert_eq!(args.spec.sections[2].kind.as_deref(), Some("json_tree"));

    // Oversized diff (> 24 KiB) is rejected cleanly.
    let huge = "a".repeat(25_000);
    let err = RequestHumanDecisionArgs::from_json(&json!({
        "title": "Too big",
        "sections": [{
            "title": "Diff",
            "kind": "code_diff",
            "code_diff": { "diff_text": huge }
        }],
        "actions": [{ "id": "ok", "label": "OK", "style": "primary" }]
    }))
    .expect_err("must reject >24 KiB section text");
    assert!(err.to_string().contains("24576"));
}

#[test]
fn a2ui_lowers_code_diff_log_stream_and_json_tree_with_zero_degradation() {
    let surface = json!({
        "surfaceId": "dev_audit_surface",
        "root": "root_col",
        "components": [
            { "id": "root_col", "component": { "Column": { "children": { "explicitList": ["c_diff", "c_log", "c_json"] } } } },
            { "id": "c_diff", "component": { "CodeDiff": { "title": "Patch", "filePath": "src/main.rs", "language": "rust", "diff": "+let x = 1;" } } },
            { "id": "c_log", "component": { "LogStream": { "title": "CI Trace", "rawLog": "10:00:00 [OK] Build green" } } },
            { "id": "c_json", "component": { "JsonTree": { "title": "Config", "json": { "accent": "pine", "primitives": 41 } } } }
        ]
    });

    // Target A: panel spec
    let panel = lower_a2ui_to_panel_spec(&surface, Some("Dev Audit"), None).expect("panel lower");
    assert!(panel.degraded_components.is_empty());
    assert_eq!(panel.sections.len(), 3);
    assert_eq!(panel.sections[0].kind.as_deref(), Some("code_diff"));
    assert_eq!(panel.sections[1].kind.as_deref(), Some("log_stream"));
    assert_eq!(panel.sections[2].kind.as_deref(), Some("json_tree"));

    // Target B: persistent IR island
    let lowered = lower_a2ui_to_island_ir(
        &surface,
        &A2uiIslandOptions {
            island_id: Some("a2ui_dev_bench".to_string()),
            title: Some("A2UI Dev Bench".to_string()),
            description: None,
            icon: Some("sparkles".to_string()),
            accent: Some("pine".to_string()),
        },
    )
    .expect("island lower");
    assert!(lowered.degraded_components.is_empty());
    assert_eq!(lowered.ir.meta.accent, "pine");

    let home = lowered.ir.views.get("home").expect("home view");
    let children = home.all_child_nodes();
    assert!(children
        .iter()
        .any(|(_, n)| matches!(n.kind, ViewNodeKind::CodeDiff { .. })));
    assert!(children
        .iter()
        .any(|(_, n)| matches!(n.kind, ViewNodeKind::LogStream { .. })));
    assert!(children
        .iter()
        .any(|(_, n)| matches!(n.kind, ViewNodeKind::JsonTree { .. })));

    // E2E-3: create via tool_render_a2ui_island into real SQLite DB
    let tmp = std::env::temp_dir().join(format!("holm-v120-a2ui-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let _ = HolmStorage::open(&tmp).expect("init sqlite");
    let cfg = ToolConfig {
        db_path: tmp.clone(),
        allow_write: false,
        allow_shape: true,
        allow_archive_export: false,
        allow_ui: false,
        audit_db: false,
        emit_stderr_audit: false,
        client_name: "test".to_string(),
    };
    let args = RenderA2uiIslandArgs::from_json(&json!({
        "a2ui": surface,
        "mode": "create",
        "island_id": "a2ui_dev_bench",
        "title": "A2UI Dev Bench",
        "accent": "pine"
    }))
    .expect("parse render_a2ui_island");
    let out = tool_render_a2ui_island(&cfg, args).expect("create a2ui island");
    assert_eq!(out["ok"], true);
    assert_eq!(out["degraded_components"], json!([]));
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn mcp_subprocess_roundtrips_code_diff_decision_panel() {
    let tmp =
        std::env::temp_dir().join(format!("holm-v120-mcp-diff-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let _ = HolmStorage::open(&tmp).expect("init sqlite");

    let bin = env!("CARGO_BIN_EXE_holm");
    let mut child = Command::new(bin)
        .args(["--db", tmp.to_str().unwrap(), "mcp", "--allow-ui"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn holm mcp");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);

    // Initialize
    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1.2.0"}}})
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();

    // Resolver thread simulates Swift McpDecisionPanel submitting after reading code_diff section
    let db_clone = tmp.clone();
    let resolver = thread::spawn(move || {
        let storage = HolmStorage::open(&db_clone).expect("open db");
        for _ in 0..80 {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let pending = storage
                .list_pending_mcp_panel_requests(now_ms)
                .unwrap_or_default();
            if let Some(req) = pending.first() {
                let payload: Value = serde_json::from_str(&req.payload_json).expect("payload json");
                assert_eq!(payload["sections"][0]["kind"], "code_diff");
                assert!(payload["sections"][0]["code_diff"]["diff_text"]
                    .as_str()
                    .unwrap()
                    .contains("+pub const IR_VERSION_V1_1"));
                let resp =
                    json!({"action_id": "approve", "values": {}, "comment": "LGTM"}).to_string();
                storage
                    .resolve_mcp_panel_request(
                        &req.request_id,
                        "submitted",
                        Some(&resp),
                        1_700_000_001_000,
                    )
                    .expect("resolve");
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out waiting for pending panel request");
    });

    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "request_human_decision",
                "arguments": {
                    "title": "Review v1.2.0 IR Bump",
                    "sections": [{
                        "title": "ir.rs Diff",
                        "kind": "code_diff",
                        "code_diff": {
                            "file_path": "crates/holm-ir/src/ir.rs",
                            "language": "rust",
                            "diff_text": "@@ -8,2 +8,3 @@\n pub const IR_VERSION_V1_0: &str = \"1.0\";\n+pub const IR_VERSION_V1_1: &str = \"1.1\";\n"
                        }
                    }],
                    "actions": [{"id": "approve", "label": "Approve", "style": "primary"}],
                    "timeout_sec": 15
                }
            }
        })
    )
    .unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    resolver.join().expect("resolver joined");
    drop(stdin);
    let _ = child.wait();
    let _ = std::fs::remove_file(&tmp);

    let rpc: Value = serde_json::from_str(&line).expect("parse rpc response");
    let text = rpc["result"]["content"][0]["text"]
        .as_str()
        .expect("content text");
    let parsed: Value = serde_json::from_str(text).expect("tool result json");
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["status"], "submitted");
    assert_eq!(parsed["action_id"], "approve");
}

#[test]
fn request_human_decision_v12_sections_and_feedback_envelope_roundtrip() {
    let tmp = std::env::temp_dir().join(format!(
        "holm-v12-mcp-feedback-{}.sqlite",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp);
    let storage = HolmStorage::open(&tmp).expect("open temp db");
    drop(storage);

    let bin = env!("CARGO_BIN_EXE_holm");
    let mut child = Command::new(bin)
        .args(["mcp", "--db", tmp.to_str().unwrap(), "--allow-ui"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn holm mcp");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "v12-test", "version": "1.0" }
            }
        })
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();

    // First verify invalid local_image_path (traversal) is strictly rejected!
    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "request_human_decision",
                "arguments": {
                    "title": "Bad Path",
                    "sections": [{
                        "id": "proof_bad",
                        "title": "Bad",
                        "kind": "artifact_canvas",
                        "artifact_canvas": {
                            "items": [{ "id": "x", "label": "X", "local_image_path": "/var/tmp/../etc/passwd.png" }]
                        }
                    }]
                }
            }
        })
    )
    .unwrap();
    stdin.flush().unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let bad_rpc: Value = serde_json::from_str(&line).expect("parse bad rpc");
    assert!(bad_rpc.get("error").is_some() || bad_rpc["result"]["isError"] == true);

    // Spawn resolver simulating Swift McpDecisionPanelCoordinator returning selections + annotations.
    let db_path = tmp.clone();
    let resolver = std::thread::spawn(move || {
        for _ in 0..80 {
            if let Ok(st) = HolmStorage::open(&db_path) {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                let pending = st
                    .list_pending_mcp_panel_requests(now_ms)
                    .unwrap_or_default();
                if let Some(req) = pending.first() {
                    let resp = json!({
                        "action_id": "approve",
                        "action_label": "Approve",
                        "values": {},
                        "comment": "Looks crisp",
                        "selections": {
                            "plan_cards": ["opt_b"],
                            "arch_map": ["core_engine"]
                        },
                        "annotations": [
                            {
                                "section_id": "qa_shot",
                                "target_type": "point",
                                "target_id": "shot_main",
                                "x": 0.42,
                                "y": 0.68,
                                "note": "Tighten header padding"
                            },
                            {
                                "section_id": "arch_map",
                                "target_type": "node",
                                "target_id": "core_engine",
                                "note": "Double-check lock scope"
                            },
                            {
                                "section_id": "perf_trace",
                                "target_type": "span",
                                "target_id": "span_build",
                                "note": "Cache candidate"
                            }
                        ]
                    });
                    st.resolve_mcp_panel_request(
                        &req.request_id,
                        "submitted",
                        Some(&resp.to_string()),
                        req.created_at_ms + 50,
                    )
                    .expect("resolve panel");
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("panel request never appeared");
    });

    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "request_human_decision",
                "arguments": {
                    "kind": "decision",
                    "title": "v1.3 Command Review",
                    "sections": [
                        {
                            "id": "qa_shot",
                            "title": "Visual QA",
                            "kind": "artifact_canvas",
                            "artifact_canvas": {
                                "mode": "single",
                                "items": [{ "id": "shot_main", "label": "Main", "local_image_path": "/var/tmp/holm-qa/shot.png" }],
                                "checks": [{ "id": "c1", "label": "AA contrast", "status": "pass" }]
                            }
                        },
                        {
                            "id": "arch_map",
                            "title": "Architecture",
                            "kind": "node_graph",
                            "node_graph": {
                                "layout": "dag",
                                "direction": "lr",
                                "selectable": true,
                                "nodes": [{ "id": "core_engine", "label": "Engine", "status": "healthy" }],
                                "edges": []
                            }
                        },
                        {
                            "id": "perf_trace",
                            "title": "Build Trace",
                            "kind": "interval_track",
                            "interval_track": {
                                "mode": "waterfall",
                                "intervals": [{ "id": "span_build", "label": "Build", "start_ms": 0, "duration_ms": 640, "status": "ok" }]
                            }
                        },
                        {
                            "id": "plan_cards",
                            "title": "Rollout Option",
                            "kind": "choice_cards",
                            "choice_cards": {
                                "selection_mode": "single",
                                "options": [
                                    { "id": "opt_a", "title": "Conservative", "pros": ["Lowest risk"] },
                                    { "id": "opt_b", "title": "Balanced", "recommended": true, "pros": ["Fast feedback"] }
                                ]
                            }
                        }
                    ],
                    "actions": [{ "id": "approve", "label": "Approve", "style": "primary" }],
                    "timeout_sec": 15
                }
            }
        })
    )
    .unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    resolver.join().expect("resolver joined");
    drop(stdin);
    let _ = child.wait();
    let _ = std::fs::remove_file(&tmp);

    let rpc: Value = serde_json::from_str(&line).expect("parse rpc");
    let text = rpc["result"]["content"][0]["text"].as_str().expect("text");
    let parsed: Value = serde_json::from_str(text).expect("json");
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["selections"]["plan_cards"], json!(["opt_b"]));
    assert_eq!(parsed["selections"]["arch_map"], json!(["core_engine"]));
    let ann = parsed["annotations"].as_array().expect("annotations array");
    assert_eq!(ann.len(), 3);
    assert_eq!(ann[0]["target_type"], "point");
    assert_eq!(ann[0]["x"], 0.42);
    assert_eq!(ann[1]["target_type"], "node");
    assert_eq!(ann[2]["target_type"], "span");
}

#[test]
fn choice_cards_allow_custom_defaults_true_and_custom_item_roundtrips() {
    let args = RequestHumanDecisionArgs::from_json(&json!({
        "kind": "decision",
        "title": "Choose Strategy",
        "sections": [{
            "id": "next_step",
            "title": "Next Step",
            "kind": "choice_cards",
            "choice_cards": {
                "selection_mode": "single",
                "options": [
                    { "id": "polish_first", "title": "Polish first" },
                    { "id": "ship_now", "title": "Ship now" }
                ]
            }
        }]
    }))
    .expect("parse choice_cards with omitted allow_custom");

    let cards = args.spec.sections[0]
        .choice_cards
        .as_ref()
        .expect("choice_cards spec");
    assert!(cards.allow_custom, "allow_custom must default to true");

    // Verify "__custom__" selection + item annotation round-trip cleanly via holm mcp subprocess.
    let tmp = std::env::temp_dir().join(format!(
        "holm-v13-custom-choice-{}.sqlite",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp);
    let _ = HolmStorage::open(&tmp).expect("open temp db");

    let bin = env!("CARGO_BIN_EXE_holm");
    let mut child = Command::new(bin)
        .args(["mcp", "--db", tmp.to_str().unwrap(), "--allow-ui"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn holm mcp");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "custom-choice-test", "version": "1.0" }
            }
        })
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();

    let db_path = tmp.clone();
    let resolver = std::thread::spawn(move || {
        for _ in 0..80 {
            if let Ok(st) = HolmStorage::open(&db_path) {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                let pending = st
                    .list_pending_mcp_panel_requests(now_ms)
                    .unwrap_or_default();
                if let Some(req) = pending.first() {
                    let payload: Value =
                        serde_json::from_str(&req.payload_json).expect("payload json");
                    assert_eq!(payload["sections"][0]["choice_cards"]["allow_custom"], true);
                    let resp = json!({
                        "action_id": "confirm",
                        "values": {},
                        "comment": "",
                        "selections": { "next_step": ["__custom__"] },
                        "annotations": [{
                            "section_id": "next_step",
                            "target_type": "item",
                            "target_id": "__custom__",
                            "note": "Ship behind local flag and test on real DB first"
                        }]
                    });
                    st.resolve_mcp_panel_request(
                        &req.request_id,
                        "submitted",
                        Some(&resp.to_string()),
                        req.created_at_ms + 20,
                    )
                    .expect("resolve panel");
                    return;
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("panel request never appeared");
    });

    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "request_human_decision",
                "arguments": {
                    "kind": "decision",
                    "title": "Next Step",
                    "sections": [{
                        "id": "next_step",
                        "title": "Next Step",
                        "kind": "choice_cards",
                        "choice_cards": {
                            "selection_mode": "single",
                            "options": [
                                { "id": "polish_first", "title": "Polish first" },
                                { "id": "ship_now", "title": "Ship now" }
                            ]
                        }
                    }],
                    "actions": [{ "id": "confirm", "label": "Confirm", "style": "primary" }],
                    "timeout_sec": 15
                }
            }
        })
    )
    .unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    resolver.join().expect("resolver joined");
    drop(stdin);
    let _ = child.wait();
    let _ = std::fs::remove_file(&tmp);

    let rpc: Value = serde_json::from_str(&line).expect("parse rpc");
    let text = rpc["result"]["content"][0]["text"].as_str().expect("text");
    let parsed: Value = serde_json::from_str(text).expect("json");
    assert_eq!(parsed["selections"]["next_step"], json!(["__custom__"]));
    assert_eq!(parsed["annotations"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["annotations"][0]["target_type"], "item");
    assert_eq!(parsed["annotations"][0]["target_id"], "__custom__");
    assert_eq!(
        parsed["annotations"][0]["note"],
        "Ship behind local flag and test on real DB first"
    );
}
