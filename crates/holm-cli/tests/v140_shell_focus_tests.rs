use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use holm_cli::{
    build_demo_panel_json, execute_cli, parse_args, run_demo, run_setup, tool_definitions,
    DemoArgs, RequestHumanDecisionArgs, SetupArgs, ToolConfig,
};
use holm_storage::{HolmStorage, NewMcpPanelRequest};
use serde_json::json;

fn temp_dir(prefix: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn swatches_validation_and_preset_default_actions_and_override() {
    // 1. Valid preset + explicit #RGB and #RRGGBB swatches, omitted actions -> tailored defaults.
    let req = RequestHumanDecisionArgs::from_json(&json!({
        "kind": "decision",
        "preset": "compare_options",
        "title": "Pick Theme",
        "sections": [
            {
                "id": "palette",
                "title": "Palettes",
                "kind": "choice_cards",
                "choice_cards": {
                    "options": [
                        {
                            "id": "pine",
                            "title": "Pine",
                            "swatches": ["#0f0", "#1F4E46", "#2D6A5E"]
                        },
                        {
                            "id": "slate",
                            "title": "Slate",
                            "swatches": ["#334155"]
                        }
                    ]
                }
            }
        ]
    }))
    .expect("valid preset + swatches request");
    assert_eq!(req.spec.preset.as_deref(), Some("compare_options"));
    assert_eq!(req.spec.actions.len(), 2);
    assert_eq!(req.spec.actions[0].id, "confirm");
    assert_eq!(req.spec.actions[1].id, "revise");
    assert_eq!(req.spec.actions[1].label, "Revise Options");

    // 2. All other presets populate domain-tailored default actions when actions is omitted or empty.
    for (preset, expected_ids) in [
        ("visual_qa", vec!["approve", "request_changes"]),
        ("blast_radius_gate", vec!["approve", "abort"]),
        ("architecture_brief", vec!["sign_off", "revise"]),
    ] {
        let r = RequestHumanDecisionArgs::from_json(&json!({
            "kind": "decision",
            "preset": preset,
            "title": "Gate",
            "actions": []
        }))
        .expect("preset with empty actions");
        let ids: Vec<&str> = r.spec.actions.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, expected_ids, "preset {preset}");
    }

    // 3. Explicit caller actions ALWAYS override preset defaults.
    let overridden = RequestHumanDecisionArgs::from_json(&json!({
        "kind": "decision",
        "preset": "blast_radius_gate",
        "title": "Override",
        "actions": [
            { "id": "ship_later", "label": "Ship Later", "style": "secondary" }
        ]
    }))
    .expect("explicit override");
    assert_eq!(overridden.spec.actions.len(), 1);
    assert_eq!(overridden.spec.actions[0].id, "ship_later");

    // 4. Unknown preset rejected with explicit error listing all 4 valid presets.
    let bad_preset = RequestHumanDecisionArgs::from_json(&json!({
        "kind": "decision",
        "preset": "bogus_preset",
        "title": "Bad"
    }))
    .unwrap_err();
    assert!(bad_preset.message.contains("compare_options"));
    assert!(bad_preset.message.contains("visual_qa"));
    assert!(bad_preset.message.contains("blast_radius_gate"));
    assert!(bad_preset.message.contains("architecture_brief"));

    // 5. Invalid swatch string rejected.
    let bad_hex = RequestHumanDecisionArgs::from_json(&json!({
        "kind": "decision",
        "title": "Bad Swatch",
        "sections": [{
            "id": "c",
            "title": "Cards",
            "kind": "choice_cards",
            "choice_cards": {
                "options": [
                    { "id": "a", "title": "A", "swatches": ["not-a-hex"] },
                    { "id": "b", "title": "B" }
                ]
            }
        }]
    }))
    .unwrap_err();
    assert!(bad_hex.message.contains("#RGB or #RRGGBB"));

    // 6. More than 6 swatches rejected.
    let too_many = RequestHumanDecisionArgs::from_json(&json!({
        "kind": "decision",
        "title": "Too Many Swatches",
        "sections": [{
            "id": "c",
            "title": "Cards",
            "kind": "choice_cards",
            "choice_cards": {
                "options": [
                    { "id": "a", "title": "A", "swatches": ["#111", "#222", "#333", "#444", "#555", "#666", "#777"] },
                    { "id": "b", "title": "B" }
                ]
            }
        }]
    }))
    .unwrap_err();
    assert!(too_many.message.contains("at most 6"));
}

#[test]
fn mcp_tool_schema_exposes_preset_and_swatches_with_additional_properties_false() {
    let mut cfg = ToolConfig::read_only(PathBuf::from("/tmp/dummy.sqlite"));
    cfg.allow_ui = true;
    let tools = tool_definitions(&cfg);
    let tool = tools
        .iter()
        .find(|t| t["name"] == "request_human_decision")
        .expect("request_human_decision tool");
    assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    assert_eq!(
        tool["inputSchema"]["properties"]["preset"]["enum"],
        json!([
            "compare_options",
            "visual_qa",
            "blast_radius_gate",
            "architecture_brief"
        ])
    );
    let desc = tool["description"].as_str().expect("description");
    assert!(desc.contains("preset"));
    assert!(desc.contains("swatches"));
    assert!(
        tool["inputSchema"]["properties"]["sections"]["items"]["properties"]["choice_cards"]
            ["properties"]["options"]["items"]["properties"]["swatches"]
            .is_object()
    );
}

#[test]
fn demo_dry_run_emits_valid_showcase_payload_without_touching_db() {
    let dir = temp_dir("holm-demo-dry-run");
    let db_path = dir.join("nonexistent.sqlite");
    let cfg = ToolConfig::read_only(db_path.clone());
    let payload = run_demo(
        &cfg,
        &DemoArgs {
            timeout_sec: 120,
            dry_run: true,
        },
    )
    .expect("demo dry-run");
    assert_eq!(payload["preset"], "compare_options");
    assert_eq!(
        payload["sections"][0]["choice_cards"]["options"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(payload["sections"][0]["choice_cards"]["allow_custom"], true);
    assert_eq!(
        payload["sections"][1]["node_graph"]["nodes"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        payload["sections"][2]["interval_track"]["intervals"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // Validate the dry-run payload through the real parser too.
    let parsed = RequestHumanDecisionArgs::from_json(&build_demo_panel_json(120))
        .expect("demo payload must pass real validator");
    assert_eq!(parsed.spec.preset.as_deref(), Some("compare_options"));
    assert!(!db_path.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn setup_claude_code_dry_run_apply_merge_and_safety_guards() {
    let dir = temp_dir("holm-setup-test");
    let config_path = dir.join("claude.json");

    // 1. Dry-run touches 0 files.
    let dry = run_setup(&SetupArgs {
        client: "claude-code".to_string(),
        apply: false,
        with_hook: true,
        config_path: Some(config_path.clone()),
    })
    .expect("dry-run setup");
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["applied"], false);
    assert!(dry["hook_snippet"].is_object());
    assert!(!config_path.exists());

    // 2. Apply merges ONLY mcpServers.holm while preserving sibling keys verbatim.
    fs::write(
        &config_path,
        r#"{
  "theme": "light",
  "mcpServers": {
    "other": { "command": "echo", "args": ["hi"] }
  }
}"#,
    )
    .expect("seed config");
    let applied = run_setup(&SetupArgs {
        client: "claude-code".to_string(),
        apply: true,
        with_hook: false,
        config_path: Some(config_path.clone()),
    })
    .expect("apply setup");
    assert_eq!(applied["applied"], true);
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&config_path).unwrap()).unwrap();
    assert_eq!(saved["theme"], "light");
    assert_eq!(saved["mcpServers"]["other"]["command"], "echo");
    assert_eq!(
        saved["mcpServers"]["holm"],
        json!({ "command": "npx", "args": ["-y", "holm-mcp"] })
    );

    // 3. Invalid JSON leaves file bit-for-bit untouched.
    let corrupt_path = dir.join("corrupt.json");
    let corrupt_raw = "{ not valid json";
    fs::write(&corrupt_path, corrupt_raw).unwrap();
    assert!(run_setup(&SetupArgs {
        client: "claude-code".to_string(),
        apply: true,
        with_hook: false,
        config_path: Some(corrupt_path.clone()),
    })
    .is_err());
    assert_eq!(fs::read_to_string(&corrupt_path).unwrap(), corrupt_raw);

    // 4. Refuse .npmrc and .pi/ paths unconditionally.
    let npmrc = dir.join(".npmrc");
    assert!(run_setup(&SetupArgs {
        client: "claude-code".to_string(),
        apply: true,
        with_hook: false,
        config_path: Some(npmrc.clone()),
    })
    .is_err());
    assert!(!npmrc.exists());

    let pi_cfg = dir.join(".pi").join("agent.json");
    assert!(run_setup(&SetupArgs {
        client: "claude-code".to_string(),
        apply: true,
        with_hook: false,
        config_path: Some(pi_cfg.clone()),
    })
    .is_err());
    assert!(!pi_cfg.exists());

    // 5. CLI parser accepts demo --dry-run and setup claude-code --with-hook.
    let parsed_demo = parse_args(["demo", "--dry-run"].into_iter().map(String::from)).unwrap();
    execute_cli(parsed_demo).expect("execute demo --dry-run");
    let parsed_setup = parse_args(
        ["setup", "claude-code", "--with-hook"]
            .into_iter()
            .map(String::from),
    )
    .unwrap();
    execute_cli(parsed_setup).expect("execute setup dry-run");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn recent_panel_history_excludes_pending_and_orders_newest_first() {
    let storage = HolmStorage::open_in_memory().expect("open db");
    let r1 = storage
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: Some("h_old"),
            client_name: "claude-code",
            panel_kind: "decision",
            title: "Old",
            summary: "",
            island_id: Some("agent_approvals"),
            payload_json: "{}",
            created_at_ms: 1000,
            expires_at_ms: 99_999,
        })
        .unwrap();
    storage
        .resolve_mcp_panel_request(
            &r1.request_id,
            "submitted",
            Some("{\"action_id\":\"confirm\"}"),
            1100,
        )
        .unwrap();

    let r2 = storage
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: Some("h_new"),
            client_name: "codex",
            panel_kind: "approval",
            title: "New",
            summary: "",
            island_id: None,
            payload_json: "{}",
            created_at_ms: 1050,
            expires_at_ms: 99_999,
        })
        .unwrap();
    storage
        .resolve_mcp_panel_request(&r2.request_id, "timed_out", None, 1500)
        .unwrap();

    storage
        .insert_mcp_panel_request(NewMcpPanelRequest {
            request_id: Some("h_pending"),
            client_name: "codex",
            panel_kind: "decision",
            title: "Still Open",
            summary: "",
            island_id: None,
            payload_json: "{}",
            created_at_ms: 2000,
            expires_at_ms: 99_999,
        })
        .unwrap();

    let rows = storage.list_recent_mcp_panel_requests(10).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r.request_id.as_str())
            .collect::<Vec<_>>(),
        vec!["h_new", "h_old"]
    );
}
