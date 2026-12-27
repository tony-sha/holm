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
fn ir_guide_reports_v11_and_41_primitives() {
    let guide = tool_get_ir_guide();
    assert_eq!(guide["ir_version"], "1.1");
    assert_eq!(guide["primitives_count"], 41);
    let prims = guide["primitives"].as_array().expect("primitives array");
    assert_eq!(prims.len(), 41);
    assert!(prims.iter().any(|v| v == "code_diff"));
    assert!(prims.iter().any(|v| v == "log_stream"));
    assert!(prims.iter().any(|v| v == "json_tree"));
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
