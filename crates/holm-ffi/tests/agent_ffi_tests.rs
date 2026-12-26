use holm_ffi::{
    agent_compact_tools_menu, agent_compact_tools_menu_for_mode, agent_system_prompt,
    agent_tool_schemas_json, agent_tool_schemas_json_for_mode, hub_build_agent_chat_request,
    hub_parse_agent_chat_response, hub_parse_agent_sse_chunk, hub_should_fallback_to_json_protocol,
    hub_should_strip_images_on_error, validate_path_in_allowed_roots, FfiAgentChatMessage,
    FfiAgentChatParseOutcome, FfiAgentChatRequestParams, FfiAgentMessageRole, FfiAgentToolContext,
    FfiAgentToolProfile, FfiProtocolFamily, FfiSessionEntryMode, FfiSessionEntryRequest,
    HolmEngine,
};
use serde_json::Value;

const DAILY_LEDGER_SEED: &str = include_str!("../../../seeds/daily_ledger.json");

#[test]
fn path_validation_blocks_traversal_wrong_ext_and_outside_roots() {
    let dir = std::env::temp_dir().join(format!("holm-agent-ffi-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let root = dir.to_string_lossy().to_string();

    let ok_path = dir.join("export.html").to_string_lossy().to_string();
    assert!(validate_path_in_allowed_roots(&ok_path, std::slice::from_ref(&root), true).is_ok());

    let bad_ext = dir.join("export.txt").to_string_lossy().to_string();
    assert!(validate_path_in_allowed_roots(&bad_ext, std::slice::from_ref(&root), true).is_err());

    let traversal = format!("{root}/../evil.html");
    assert!(validate_path_in_allowed_roots(&traversal, std::slice::from_ref(&root), true).is_err());

    let outside = std::env::temp_dir()
        .join("outside-holm-test.html")
        .to_string_lossy()
        .to_string();
    assert!(validate_path_in_allowed_roots(&outside, &[root], true).is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn agent_ffi_roundtrip_and_multimodal_protocol_codecs() {
    assert!(!agent_system_prompt().is_empty());
    assert!(agent_tool_schemas_json(FfiAgentToolProfile::Full).contains("sync_markdown"));
    assert!(agent_compact_tools_menu(FfiAgentToolProfile::Core).contains("add_record"));

    let engine = HolmEngine::open_in_memory().unwrap();
    let sess = engine
        .create_agent_session(None, "Phase-0 test".to_string(), 1_000)
        .unwrap();
    let msg = engine
        .append_agent_message(
            sess.session_id.clone(),
            "user".to_string(),
            "你好".to_string(),
            None,
            None,
            None,
            None,
            1_001,
        )
        .unwrap();
    assert_eq!(msg.seq, 1);
    assert_eq!(
        engine.list_agent_messages(sess.session_id).unwrap().len(),
        1
    );

    let out = engine
        .dispatch_agent_tool(
            FfiAgentToolContext {
                active_island_id: None,
                focused_node_id: None,
                focused_record_id: None,
                attached_image_ref: None,
                allowed_export_roots: vec![],
                session_id: None,
                now_ms: 1_000,
                tz_offset_secs: 28_800,
                locale: "zh-Hans".to_string(),
                run_mutation_count: 0,
                platform_uses_file_picker: true,
                user_turn_text: None,
                user_turn_has_image: false,
            },
            "create_todo".to_string(),
            r#"{"title":"Verify Phase-0"}"#.to_string(),
        )
        .unwrap();
    assert!(out.ok);
    assert_eq!(engine.list_agent_todos(None, None, 10).unwrap().len(), 1);
    assert!(engine
        .undo_agent_action(out.undo_token.unwrap(), 1_002)
        .unwrap());
    assert!(engine.list_agent_todos(None, None, 10).unwrap().is_empty());

    // OpenAI / Anthropic / Gemini multi-turn & fallback helpers
    for proto in [
        FfiProtocolFamily::OpenAiCompatible,
        FfiProtocolFamily::AnthropicMessages,
        FfiProtocolFamily::GeminiGenerateContent,
    ] {
        let req = hub_build_agent_chat_request(FfiAgentChatRequestParams {
            protocol: proto,
            base_url: "https://example.com/v1".to_string(),
            model_id: "test-model".to_string(),
            system_prompt: "sys".to_string(),
            messages: vec![FfiAgentChatMessage {
                role: FfiAgentMessageRole::User,
                content_text: "hello".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
                image_data_url: Some("data:image/jpeg;base64,AA==".to_string()),
            }],
            tools_json: Some(agent_tool_schemas_json(FfiAgentToolProfile::Core)),
            stream: true,
            temperature: 0.2,
            max_tokens: Some(512),
            timeout_secs: 30,
            has_api_key: true,
            is_reasoning_model: None,
            reasoning_effort: None,
            reasoning_style: None,
        })
        .unwrap();
        assert!(req.body_json.is_some());
    }

    let parsed = hub_parse_agent_chat_response(
        FfiProtocolFamily::AnthropicMessages,
        r#"{"content":[{"type":"text","text":"hi"},{"type":"tool_use","id":"t1","name":"list_islands","input":{}}],"stop_reason":"tool_use"}"#.to_string(),
    );
    assert!(matches!(parsed, FfiAgentChatParseOutcome::Parsed { .. }));

    let sse = hub_parse_agent_sse_chunk(
        FfiProtocolFamily::OpenAiCompatible,
        r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":null}]}"#.to_string(),
    );
    assert_eq!(sse.text_delta, "ok");
    assert!(hub_should_fallback_to_json_protocol(
        Some(400),
        "tools parameter is not supported".to_string()
    ));
    assert!(hub_should_strip_images_on_error(
        Some(422),
        "model does not support image_url".to_string()
    ));
}

fn entry_request(
    mode: FfiSessionEntryMode,
    active_island_id: Option<String>,
) -> FfiSessionEntryRequest {
    FfiSessionEntryRequest {
        mode,
        active_island_id,
        focused_node_id: None,
        focused_record_id: None,
        focused_entity: None,
        focused_display_label: None,
        include_memories: true,
        locale: "zh-Hans".to_string(),
        now_ms: 1_766_200_000_000,
        tz_offset_secs: 28_800,
    }
}

#[test]
fn session_entry_context_and_mode_narrowed_tools_over_ffi() {
    let create_schemas: Value = serde_json::from_str(&agent_tool_schemas_json_for_mode(
        FfiAgentToolProfile::Full,
        FfiSessionEntryMode::CreateIsland,
    ))
    .unwrap();
    let create_names: Vec<&str> = create_schemas
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();
    assert!(create_names.contains(&"create_island"));
    assert!(!create_names.contains(&"add_record"));
    assert!(!create_names.contains(&"delete_record"));
    let create_menu = agent_compact_tools_menu_for_mode(
        FfiAgentToolProfile::Full,
        FfiSessionEntryMode::CreateIsland,
    );
    assert!(create_menu.contains("create_island("));
    assert!(!create_menu.contains("add_record("));

    let talk_menu =
        agent_compact_tools_menu_for_mode(FfiAgentToolProfile::Full, FfiSessionEntryMode::TalkBar);
    assert!(talk_menu.contains("add_record("));
    assert!(talk_menu.contains("set_theme("));

    let engine = HolmEngine::open_in_memory().unwrap();
    let island_id = engine
        .install_seed_if_empty(DAILY_LEDGER_SEED.to_string())
        .expect("seed daily_ledger");
    assert_eq!(island_id, "daily_ledger");

    for (mode, expected_tool) in [
        (FfiSessionEntryMode::TalkBar, "add_record"),
        (FfiSessionEntryMode::CreateIsland, "create_island"),
        (FfiSessionEntryMode::ShapeIsland, "set_theme"),
        (FfiSessionEntryMode::ShapeNode, "set_theme"),
        (FfiSessionEntryMode::RecordFocus, "update_record"),
    ] {
        let mut req = entry_request(mode, Some(island_id.clone()));
        if mode == FfiSessionEntryMode::ShapeNode {
            req.focused_node_id = Some("home".to_string());
        }
        if mode == FfiSessionEntryMode::RecordFocus {
            req.focused_record_id = Some("rec_1".to_string());
            req.focused_entity = Some("transaction".to_string());
            req.focused_display_label = Some("午餐 28.5".to_string());
        }
        let ctx = engine.build_session_entry_context(req).unwrap();
        assert_eq!(ctx.mode, mode);
        assert!(!ctx.context_envelope.is_empty());
        assert_eq!(ctx.active_island_name.as_deref(), Some("极简日常记账"));
        assert!(ctx.estimated_tokens > 0);
        assert!(
            ctx.allowed_tool_names.iter().any(|n| n == expected_tool),
            "{mode:?} must allow {expected_tool}: {:?}",
            ctx.allowed_tool_names
        );
    }
}

#[test]
fn ffi_guardrail_preview_render_and_undo_roundtrip() {
    let engine = HolmEngine::open_in_memory().unwrap();
    let island_id = engine
        .install_seed_if_empty(DAILY_LEDGER_SEED.to_string())
        .expect("seed daily_ledger");

    let base_ctx = |turn_text: Option<&str>, has_image: bool| FfiAgentToolContext {
        active_island_id: Some(island_id.clone()),
        focused_node_id: None,
        focused_record_id: None,
        attached_image_ref: None,
        allowed_export_roots: vec![],
        session_id: None,
        now_ms: 1_766_200_000_000,
        tz_offset_secs: 28_800,
        locale: "zh-Hans".to_string(),
        run_mutation_count: 0,
        platform_uses_file_picker: true,
        user_turn_text: turn_text.map(str::to_string),
        user_turn_has_image: has_image,
    };
    let add_args = r#"{"island_id":"daily_ledger","entity":"transaction","fields":{"title":"午餐","amount":28.5,"kind":"expense","category":"餐饮","spent_at":1766200000000,"note":""}}"#;

    let blocked = engine
        .dispatch_agent_tool(
            base_ctx(Some("abc"), false),
            "add_record".to_string(),
            add_args.to_string(),
        )
        .unwrap();
    assert!(!blocked.ok);
    assert_eq!(
        blocked.error_code.as_deref(),
        Some("AMOUNT_NOT_PROVIDED_IN_USER_INPUT")
    );
    assert!(blocked.undo_token.is_none());

    let created = engine
        .dispatch_agent_tool(
            base_ctx(Some("午餐 28.5"), false),
            "add_record".to_string(),
            add_args.to_string(),
        )
        .unwrap();
    assert!(created.ok, "{}", created.payload_json);
    let created_payload: Value = serde_json::from_str(&created.payload_json).unwrap();
    let record_id = created_payload["record_id"].as_str().unwrap().to_string();
    assert!(created.undo_token.is_some());

    // Non-amount update must never be blocked.
    let updated = engine
        .dispatch_agent_tool(
            base_ctx(Some("帮我把上一笔的备注改成团队聚餐"), false),
            "update_record".to_string(),
            serde_json::json!({
                "island_id": "daily_ledger",
                "entity": "transaction",
                "record_id": record_id,
                "fields": { "note": "团队聚餐" }
            })
            .to_string(),
        )
        .unwrap();
    assert!(updated.ok, "{}", updated.payload_json);

    // Sandbox preview rendering over FFI: dispatch set_theme preview then render flattened arena.
    let preview = engine
        .dispatch_agent_tool(
            base_ctx(Some("换成和纸手账主题"), false),
            "set_theme".to_string(),
            r#"{"island_id":"daily_ledger","style":"washi_journal"}"#.to_string(),
        )
        .unwrap();
    assert!(preview.ok, "{}", preview.payload_json);
    let preview_id = preview.preview_id.clone().expect("preview_id");
    let arena = engine
        .render_agent_sandbox_preview(preview_id, 1_766_200_000_000, 28_800)
        .expect("render sandbox preview");
    assert!(!arena.nodes.is_empty());
    assert_eq!(
        arena.theme.as_ref().map(|t| t.style),
        Some(holm_ffi::FfiThemeStyle::WashiJournal)
    );
    let missing = engine.render_agent_sandbox_preview(
        "preview_missing".to_string(),
        1_766_200_000_000,
        28_800,
    );
    assert!(missing.is_err());

    // Undo idempotence.
    let token = created.undo_token.clone().unwrap();
    assert!(engine
        .undo_agent_action(token.clone(), 1_766_200_001_000)
        .unwrap());
    assert!(!engine.undo_agent_action(token, 1_766_200_002_000).unwrap());
}
