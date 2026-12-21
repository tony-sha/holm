use holm_ffi::{
    agent_compact_tools_menu, agent_system_prompt, agent_tool_schemas_json,
    hub_build_agent_chat_request, hub_parse_agent_chat_response, hub_parse_agent_sse_chunk,
    hub_should_fallback_to_json_protocol, hub_should_strip_images_on_error,
    validate_path_in_allowed_roots, FfiAgentChatMessage, FfiAgentChatParseOutcome,
    FfiAgentChatRequestParams, FfiAgentMessageRole, FfiAgentToolContext, FfiAgentToolProfile,
    FfiProtocolFamily, HolmEngine,
};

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
