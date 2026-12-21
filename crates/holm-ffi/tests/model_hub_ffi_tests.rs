use holm_ffi::{
    hub_build_chat_request, hub_build_models_request, hub_build_probe_request,
    hub_clean_model_name, hub_list_presets, hub_map_llm_error, hub_mask_api_key,
    hub_merge_and_filter_models, hub_normalize_base_url, hub_parse_chat_response,
    hub_parse_models_response, hub_parse_ollama_tags, hub_sniff_api_key, FfiAuthInjection,
    FfiCapabilityTier, FfiChatParseOutcome, FfiChatRequestParams, FfiDiscoveredModelRaw,
    FfiHttpMethod, FfiKeySniffMatch, FfiLlmErrorCategory, FfiModelSourceGroup,
    FfiModelsParseOutcome, FfiProtocolFamily, FfiTransportErrorKind, HolmFfiError,
};

#[test]
fn ffi_hub_presets_and_sniff_and_mask() {
    let presets = hub_list_presets();
    assert_eq!(presets.len(), 10);
    assert!(presets.iter().any(|p| p.provider_id == "magpie"));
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
