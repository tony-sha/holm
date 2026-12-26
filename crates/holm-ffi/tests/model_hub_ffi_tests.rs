use holm_ffi::{
    hub_build_agent_chat_request, hub_build_chat_request, hub_build_models_request,
    hub_build_probe_request, hub_clean_model_name, hub_list_presets, hub_map_llm_error,
    hub_mask_api_key, hub_merge_and_filter_models, hub_normalize_base_url, hub_parse_chat_response,
    hub_parse_models_response, hub_parse_ollama_show_capability, hub_parse_ollama_tags,
    hub_should_strip_reasoning_on_error, hub_sniff_api_key, FfiAgentChatMessage,
    FfiAgentChatRequestParams, FfiAgentMessageRole, FfiAuthInjection, FfiCapabilityTier,
    FfiChatParseOutcome, FfiChatRequestParams, FfiDiscoveredModelRaw, FfiHttpMethod,
    FfiKeySniffMatch, FfiLlmErrorCategory, FfiModelReasoningCapability, FfiModelSourceGroup,
    FfiModelsParseOutcome, FfiProtocolFamily, FfiReasoningCapabilitySupport,
    FfiReasoningParameterStyle, FfiTransportErrorKind, HolmFfiError,
};
use serde_json::Value;

#[test]
fn ffi_hub_presets_and_sniff_and_mask() {
    let presets = hub_list_presets();
    assert_eq!(presets.len(), 10);
    assert!(presets.iter().any(|p| p.provider_id == "local_gateway"));
    assert!(presets.iter().any(|p| p.provider_id == "mlx"));
    assert!(presets.iter().all(|p| p.default_model_id.is_empty()));
    assert!(presets
        .iter()
        .all(|p| p.curated_models.iter().all(|model| !model.is_default)));

    let sniff = hub_sniff_api_key("sk-ant-api03-abcdef9a2f".to_string());
    assert_eq!(
        sniff.match_kind,
        FfiKeySniffMatch::Exact {
            provider_id: "anthropic".to_string()
        }
    );
    assert_eq!(sniff.masked_preview, "sk-...9a2f");

    assert_eq!(hub_mask_api_key("short".to_string()), "***");
    assert_eq!(
        hub_mask_api_key("sk-proj-1234569a2f".to_string()),
        "sk-...9a2f"
    );
}

#[test]
fn ffi_hub_normalize_and_build_and_parse_roundtrip() {
    let norm =
        hub_normalize_base_url("https://api.openai.com/v1/chat/completions/".to_string()).unwrap();
    assert_eq!(norm, "https://api.openai.com/v1");

    assert!(matches!(
        hub_normalize_base_url("ftp://bad.example.com".to_string()),
        Err(HolmFfiError::InvalidInput { .. })
    ));

    let chat_req = hub_build_chat_request(FfiChatRequestParams {
        protocol: FfiProtocolFamily::AnthropicMessages,
        base_url: "https://api.anthropic.com/v1".to_string(),
        model_id: "claude-sonnet-4-20250514".to_string(),
        system_prompt: "System".to_string(),
        user_prompt: "Hello".to_string(),
        temperature: 0.2,
        max_tokens: None,
        timeout_secs: 60,
        has_api_key: true,
        is_probe: false,
        is_reasoning_model: None,
    })
    .unwrap();
    assert_eq!(chat_req.method, FfiHttpMethod::Post);
    assert_eq!(chat_req.auth_injection, FfiAuthInjection::XApiKey);

    let probe_req = hub_build_probe_request(
        FfiProtocolFamily::GeminiGenerateContent,
        "https://generativelanguage.googleapis.com/v1beta".to_string(),
        "gemini-2.5-flash".to_string(),
        true,
        None,
    )
    .unwrap();
    assert_eq!(probe_req.auth_injection, FfiAuthInjection::XGoogApiKey);
    assert!(!probe_req.url.contains("?key="));

    let models_req = hub_build_models_request(
        FfiProtocolFamily::OpenAiCompatible,
        "https://api.openai.com/v1".to_string(),
        true,
    )
    .unwrap();
    assert_eq!(models_req.method, FfiHttpMethod::Get);
    assert_eq!(models_req.url, "https://api.openai.com/v1/models");

    let missing_model = hub_build_probe_request(
        FfiProtocolFamily::OpenAiCompatible,
        "https://api.openai.com/v1".to_string(),
        "".to_string(),
        true,
        None,
    );
    assert!(matches!(
        missing_model,
        Err(HolmFfiError::InvalidInput { .. })
    ));

    let ok_chat = hub_parse_chat_response(
        FfiProtocolFamily::OpenAiCompatible,
        r#"{"choices":[{"message":{"content":"OK"}}]}"#.to_string(),
    );
    assert_eq!(
        ok_chat,
        FfiChatParseOutcome::Parsed {
            content: "OK".to_string()
        }
    );

    let blocked_chat = hub_parse_chat_response(
        FfiProtocolFamily::GeminiGenerateContent,
        r#"{"candidates":[{"finishReason":"SAFETY","content":{"parts":[]}}]}"#.to_string(),
    );
    assert!(matches!(
        blocked_chat,
        FfiChatParseOutcome::Failed { error } if error.category == FfiLlmErrorCategory::InvalidResponse
    ));

    let parsed_models = hub_parse_models_response(
        FfiProtocolFamily::OpenAiCompatible,
        r#"{"data":[{"id":"o4-mini","owned_by":"openai"}]}"#.to_string(),
    );
    assert_eq!(
        parsed_models,
        FfiModelsParseOutcome::Parsed {
            models: vec![FfiDiscoveredModelRaw {
                raw_id: "o4-mini".to_string(),
                display_hint: None,
                owned_by: Some("openai".to_string()),
                parameter_size: None,
                reasoning_capability: None,
            }]
        }
    );

    let ollama = hub_parse_ollama_tags(r#"{"models":[]}"#.to_string());
    assert_eq!(ollama, FfiModelsParseOutcome::Parsed { models: vec![] });
}

#[test]
fn ffi_hub_clean_merge_and_error_mapping() {
    let cleaned = hub_clean_model_name("anthropic/claude-sonnet-4".to_string(), None);
    assert_eq!(cleaned.display_name, "Claude Sonnet 4");
    assert_eq!(cleaned.provider_tag.as_deref(), Some("anthropic"));

    let merged = hub_merge_and_filter_models(
        "openai".to_string(),
        Some(vec![FfiDiscoveredModelRaw {
            raw_id: "o4-mini".to_string(),
            display_hint: None,
            owned_by: Some("openai".to_string()),
            parameter_size: None,
            reasoning_capability: None,
        }]),
        None,
        "".to_string(),
    );
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].tier, FfiCapabilityTier::Reasoning);
    assert_eq!(
        merged[0].source_group,
        FfiModelSourceGroup::CuratedRecommended
    );

    let err = hub_map_llm_error(
        FfiProtocolFamily::OpenAiCompatible,
        None,
        "".to_string(),
        FfiTransportErrorKind::AppTransportSecurity,
    );
    assert_eq!(err.category, FfiLlmErrorCategory::TlsError);
    assert!(!err.retryable);
}

#[test]
fn ffi_hub_reasoning_metadata_and_request_serialization() {
    let levels = hub_parse_ollama_show_capability(
        r#"{"thinking_levels":["low","high"],"default_thinking_level":"low"}"#.to_string(),
    )
    .expect("ollama levels");
    assert_eq!(
        levels.support,
        FfiReasoningCapabilitySupport::ExplicitLevels
    );
    assert_eq!(levels.available_levels, vec!["low", "high"]);
    assert_eq!(levels.default_level.as_deref(), Some("low"));
    assert_eq!(
        levels.parameter_style,
        FfiReasoningParameterStyle::OllamaThink
    );

    let toggle = hub_parse_ollama_show_capability(r#"{"capabilities":["thinking"]}"#.to_string())
        .expect("ollama toggle");
    assert_eq!(toggle.support, FfiReasoningCapabilitySupport::BooleanToggle);
    assert_eq!(
        toggle.parameter_style,
        FfiReasoningParameterStyle::OllamaThink
    );
    assert!(
        hub_parse_ollama_show_capability(r#"{"capabilities":["completion"]}"#.to_string())
            .is_none()
    );

    let parsed = hub_parse_models_response(
        FfiProtocolFamily::OpenAiCompatible,
        r#"{"data":[{"id":"vendor-x","supported_reasoning_efforts":["low","high"],"default_reasoning_effort":"high"},{"id":"o3-mini"}]}"#.to_string(),
    );
    let FfiModelsParseOutcome::Parsed { models } = parsed else {
        panic!("expected parsed models");
    };
    let explicit = models.iter().find(|m| m.raw_id == "vendor-x").unwrap();
    assert_eq!(
        explicit.reasoning_capability,
        Some(FfiModelReasoningCapability {
            support: FfiReasoningCapabilitySupport::ExplicitLevels,
            available_levels: vec!["low".to_string(), "high".to_string()],
            default_level: Some("high".to_string()),
            parameter_style: FfiReasoningParameterStyle::OpenAiReasoningEffort,
            budget_min: None,
            budget_max: None,
        })
    );
    assert!(models
        .iter()
        .find(|m| m.raw_id == "o3-mini")
        .unwrap()
        .reasoning_capability
        .is_none());

    let build = |protocol: FfiProtocolFamily,
                 effort: Option<&str>,
                 style: Option<FfiReasoningParameterStyle>| {
        let spec = hub_build_agent_chat_request(FfiAgentChatRequestParams {
            protocol,
            base_url: "https://api.example.invalid/v1".to_string(),
            model_id: "vendor-model".to_string(),
            system_prompt: "sys".to_string(),
            messages: vec![FfiAgentChatMessage {
                role: FfiAgentMessageRole::User,
                content_text: "hello".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
                image_data_url: None,
            }],
            tools_json: None,
            stream: false,
            temperature: 0.2,
            max_tokens: Some(1024),
            timeout_secs: 30,
            has_api_key: true,
            is_reasoning_model: Some(false),
            reasoning_effort: effort.map(str::to_string),
            reasoning_style: style,
        })
        .expect("request built");
        serde_json::from_str::<Value>(&spec.body_json.expect("body")).unwrap()
    };

    let body = build(
        FfiProtocolFamily::OpenAiCompatible,
        Some("high"),
        Some(FfiReasoningParameterStyle::OpenAiReasoningEffort),
    );
    assert_eq!(body["reasoning_effort"], "high");

    let body = build(
        FfiProtocolFamily::OpenAiCompatible,
        Some("__on__"),
        Some(FfiReasoningParameterStyle::OllamaThink),
    );
    assert_eq!(body["think"], true);

    let body = build(
        FfiProtocolFamily::AnthropicMessages,
        Some("__on__"),
        Some(FfiReasoningParameterStyle::AnthropicThinking),
    );
    assert_eq!(body["thinking"]["type"], "enabled");
    assert!(body.get("temperature").is_none());
    assert_eq!(body["max_tokens"], 4096);

    let body = build(
        FfiProtocolFamily::AnthropicMessages,
        Some("high"),
        Some(FfiReasoningParameterStyle::AnthropicOutputConfigEffort),
    );
    assert_eq!(body["output_config"]["effort"], "high");

    let body = build(
        FfiProtocolFamily::GeminiGenerateContent,
        Some("high"),
        Some(FfiReasoningParameterStyle::GeminiThinkingLevel),
    );
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "high"
    );
    assert!(body["generationConfig"]["thinkingConfig"]
        .get("thinkingBudget")
        .is_none());

    let body = build(
        FfiProtocolFamily::GeminiGenerateContent,
        Some("__off__"),
        Some(FfiReasoningParameterStyle::GeminiThinkingBudget),
    );
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        0
    );

    assert!(hub_should_strip_reasoning_on_error(
        Some(400),
        r#"{"error":{"message":"Unsupported parameter: reasoning_effort"}}"#.to_string(),
    ));
    assert!(hub_should_strip_reasoning_on_error(
        Some(422),
        r#"{"error":{"message":"thinkingConfig unsupported"}}"#.to_string(),
    ));
    assert!(!hub_should_strip_reasoning_on_error(
        Some(500),
        "unsupported_parameter reasoning_effort".to_string(),
    ));
    assert!(!hub_should_strip_reasoning_on_error(
        Some(400),
        r#"{"error":{"message":"invalid model"}}"#.to_string(),
    ));
}
