use holm_model_hub::{
    build_agent_chat_request, build_chat_request, build_models_request, build_probe_request,
    clean_display_model_name, extract_reasoning_capability, get_provider_preset,
    infer_capability_tier, list_provider_presets, map_llm_error, mask_api_key,
    merge_and_filter_models, normalize_base_url, parse_chat_response, parse_models_response,
    parse_ollama_show_capability, parse_ollama_tags_response, should_strip_reasoning_on_error,
    sniff_api_key_prefix, AgentChatMessage, AgentChatRequestParams, AgentMessageRole,
    AuthInjection, CapabilityTier, ChatRequestParams, DiscoveredModelRaw, HttpMethod,
    HubCodecError, KeySniffMatch, LlmErrorCategory, ModelSourceGroup, ProtocolFamily,
    ProviderLayer, ReasoningCapabilitySupport, ReasoningParameterStyle, TransportErrorKind,
};
use serde_json::Value;

#[test]
fn presets_integrity_six_official_and_four_local() {
    let presets = list_provider_presets();
    let official: Vec<_> = presets
        .iter()
        .filter(|p| p.layer == ProviderLayer::OfficialPreset)
        .collect();
    let local: Vec<_> = presets
        .iter()
        .filter(|p| p.layer == ProviderLayer::LocalDiscovered)
        .collect();

    assert_eq!(official.len(), 6);
    assert_eq!(local.len(), 4);

    let local_gw = get_provider_preset("local_gateway").expect("local_gateway preset");
    assert_eq!(local_gw.display_name, "Local Gateway");
    assert_eq!(local_gw.layer, ProviderLayer::LocalDiscovered);
    assert_eq!(local_gw.protocol_family, ProtocolFamily::OpenAiCompatible);
    assert_eq!(local_gw.default_base_url, "http://127.0.0.1:3425/v1");
    assert!(!local_gw.requires_api_key);
    assert_eq!(local_gw.default_model_id, "");
    assert!(local_gw.curated_models.is_empty());

    let mlx = get_provider_preset("mlx").expect("mlx preset");
    assert_eq!(mlx.display_name, "MLX（本机）");
    assert_eq!(mlx.layer, ProviderLayer::LocalDiscovered);
    assert_eq!(mlx.protocol_family, ProtocolFamily::OpenAiCompatible);
    assert_eq!(mlx.default_base_url, "http://127.0.0.1:8080/v1");
    assert!(!mlx.requires_api_key);
    assert_eq!(mlx.default_model_id, "");
    assert!(mlx.curated_models.is_empty());
    assert!(mlx.env_var_name.is_none());
    assert!(mlx.api_key_help_url.is_none());

    for p in &official {
        assert!(
            p.default_base_url.starts_with("https://"),
            "official preset {} should use https://",
            p.provider_id
        );
        assert!(normalize_base_url(&p.default_base_url).is_ok());
        assert!(
            p.default_model_id.is_empty(),
            "official preset {} must not preselect a model",
            p.provider_id
        );
        assert!(
            p.requires_api_key,
            "official preset {} must require API key",
            p.provider_id
        );
        assert!(
            p.curated_models.iter().all(|m| !m.is_default),
            "official preset {} must not mark any curated model as default",
            p.provider_id
        );
        assert!(!p.curated_models.is_empty());
    }

    let gemini = get_provider_preset("gemini").expect("gemini preset");
    assert_eq!(
        gemini.protocol_family,
        ProtocolFamily::GeminiGenerateContent
    );
    assert!(gemini
        .curated_models
        .iter()
        .any(|m| m.raw_id == "gemini-2.5-flash-lite" && m.tier == CapabilityTier::Fast));

    let openai = get_provider_preset("openai").expect("openai preset");
    assert!(openai.curated_models.iter().any(|m| m.raw_id == "gpt-4.1"));
    assert!(openai
        .curated_models
        .iter()
        .any(|m| m.raw_id == "gpt-4.1-mini"));
    assert!(openai.curated_models.iter().any(|m| m.raw_id == "o4-mini"
        && m.tier == CapabilityTier::Reasoning
        && m.is_reasoning_model));

    for p in &local {
        assert!(!p.requires_api_key);
        assert_eq!(p.default_model_id, "");
        assert!(p.curated_models.is_empty());
        assert!(normalize_base_url(&p.default_base_url).is_ok());
    }
}

#[test]
fn empty_model_id_is_rejected_before_request_construction() {
    let chat = build_chat_request(&ChatRequestParams {
        protocol: ProtocolFamily::OpenAiCompatible,
        base_url: "https://api.openai.com/v1".to_string(),
        model_id: "   ".to_string(),
        system_prompt: "System".to_string(),
        user_prompt: "Hello".to_string(),
        temperature: 0.2,
        max_tokens: None,
        timeout_secs: 60,
        has_api_key: true,
        is_probe: false,
        is_reasoning_model: None,
    });
    assert!(matches!(chat, Err(HubCodecError::EmptyModelId)));

    let probe = build_probe_request(
        ProtocolFamily::AnthropicMessages,
        "https://api.anthropic.com/v1",
        "",
        true,
        None,
    );
    assert!(matches!(probe, Err(HubCodecError::EmptyModelId)));
}

#[test]
fn api_key_prefix_sniffing_and_masking() {
    let ant = sniff_api_key_prefix("sk-ant-api03-12345678909a2f");
    assert_eq!(
        ant.match_kind,
        KeySniffMatch::Exact {
            provider_id: "anthropic".to_string()
        }
    );
    assert_eq!(ant.masked_preview, "sk-...9a2f");
    assert!(!ant.masked_preview.contains("api03"));

    let gem = sniff_api_key_prefix("AIzaSyDxxxx12349a2f");
    assert_eq!(
        gem.match_kind,
        KeySniffMatch::Exact {
            provider_id: "gemini".to_string()
        }
    );
    assert_eq!(gem.masked_preview, "AIz...9a2f");

    let or = sniff_api_key_prefix("sk-or-v1-abcdef9a2f");
    assert_eq!(
        or.match_kind,
        KeySniffMatch::Exact {
            provider_id: "openrouter".to_string()
        }
    );

    for sk in ["sk-proj-xxxx9a2f", "sk-1234567890"] {
        let amb = sniff_api_key_prefix(sk);
        assert_eq!(
            amb.match_kind,
            KeySniffMatch::Ambiguous {
                candidate_provider_ids: vec![
                    "openai".to_string(),
                    "deepseek".to_string(),
                    "dashscope".to_string(),
                ]
            }
        );
    }

    let unk = sniff_api_key_prefix("custom-token-secret-xyz");
    assert_eq!(unk.match_kind, KeySniffMatch::Unknown);
    assert_eq!(unk.masked_preview, "cus...-xyz");

    let empty = sniff_api_key_prefix("   ");
    assert_eq!(empty.match_kind, KeySniffMatch::Empty);
    assert_eq!(empty.masked_preview, "");

    assert_eq!(mask_api_key("sk-ant-api03-secret-9a2f"), "sk-...9a2f");
    assert!(!mask_api_key("sk-ant-api03-secret-9a2f").contains("secret"));
    assert_eq!(mask_api_key("1234567"), "***");
    assert_eq!(mask_api_key("ab"), "***");
    assert_eq!(mask_api_key(""), "");
}

#[test]
fn normalize_base_url_strips_pasted_suffixes_and_validates() {
    assert_eq!(
        normalize_base_url("  https://api.openai.com/v1/chat/completions/  ").unwrap(),
        "https://api.openai.com/v1"
    );
    assert_eq!(
        normalize_base_url("https://api.anthropic.com/v1/messages").unwrap(),
        "https://api.anthropic.com/v1"
    );
    assert_eq!(
        normalize_base_url(
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
        )
        .unwrap(),
        "https://generativelanguage.googleapis.com/v1beta"
    );
    assert_eq!(
        normalize_base_url("https://example.com/v1beta:generateContent/").unwrap(),
        "https://example.com/v1beta"
    );
    assert_eq!(
        normalize_base_url("http://127.0.0.1:11434/v1/").unwrap(),
        "http://127.0.0.1:11434/v1"
    );

    assert!(matches!(
        normalize_base_url("ftp://example.com/v1"),
        Err(HubCodecError::InvalidBaseUrl { .. })
    ));
    assert!(matches!(
        normalize_base_url("https://"),
        Err(HubCodecError::InvalidBaseUrl { .. })
    ));
    assert!(matches!(
        normalize_base_url(""),
        Err(HubCodecError::InvalidBaseUrl { .. })
    ));
    assert!(matches!(
        normalize_base_url("https://api.example.com/v1?foo=bar"),
        Err(HubCodecError::InvalidBaseUrl { .. })
    ));
    assert!(matches!(
        normalize_base_url("https://api.example.com/v1#section"),
        Err(HubCodecError::InvalidBaseUrl { .. })
    ));
}

#[test]
fn openai_compatible_standard_and_reasoning_requests_and_parsing() {
    // Standard model probe + chat
    let probe = build_probe_request(
        ProtocolFamily::OpenAiCompatible,
        "https://api.openai.com/v1/chat/completions",
        "gpt-4.1-mini",
        true,
        None,
    )
    .unwrap();
    assert_eq!(probe.method, HttpMethod::Post);
    assert_eq!(probe.url, "https://api.openai.com/v1/chat/completions");
    assert_eq!(probe.auth_injection, AuthInjection::BearerAuthorization);
    let probe_body: Value = serde_json::from_str(probe.body_json.as_deref().unwrap()).unwrap();
    assert_eq!(probe_body["max_tokens"], 16);
    assert!(probe_body.get("temperature").is_some());
    assert_eq!(probe_body["messages"].as_array().unwrap().len(), 1);

    // OpenAI reasoning models (o4-mini / o3 / o1 / gpt-5) omit temperature and use max_completion_tokens: 256
    for model in ["o4-mini", "o3", "o1", "gpt-5"] {
        let r_probe = build_probe_request(
            ProtocolFamily::OpenAiCompatible,
            "https://api.openai.com/v1",
            model,
            true,
            None,
        )
        .unwrap();
        let body: Value = serde_json::from_str(r_probe.body_json.as_deref().unwrap()).unwrap();
        assert!(
            body.get("temperature").is_none(),
            "{model} probe must omit temperature"
        );
        assert_eq!(body["max_completion_tokens"], 256);
        assert!(body.get("max_tokens").is_none());
    }

    // DeepSeek reasoner follows Standard param policy even if is_reasoning_model == Some(true)
    let ds_probe = build_probe_request(
        ProtocolFamily::OpenAiCompatible,
        "https://api.deepseek.com/v1",
        "deepseek-reasoner",
        true,
        Some(true),
    )
    .unwrap();
    let ds_body: Value = serde_json::from_str(ds_probe.body_json.as_deref().unwrap()).unwrap();
    assert_eq!(ds_body["max_tokens"], 16);
    assert!(ds_body.get("temperature").is_some());

    // Models request
    let models_req = build_models_request(
        ProtocolFamily::OpenAiCompatible,
        "https://api.openai.com/v1/chat/completions",
        true,
    )
    .unwrap();
    assert_eq!(models_req.method, HttpMethod::Get);
    assert_eq!(models_req.url, "https://api.openai.com/v1/models");
    assert_eq!(
        models_req.auth_injection,
        AuthInjection::BearerAuthorization
    );

    // Chat parse rejects empty content even when reasoning_content exists
    let empty_with_reasoning =
        r#"{"choices":[{"message":{"content":"","reasoning_content":"thinking..."}}]}"#;
    let err =
        parse_chat_response(ProtocolFamily::OpenAiCompatible, empty_with_reasoning).unwrap_err();
    assert_eq!(err.category, LlmErrorCategory::InvalidResponse);

    let ok_chat = r#"{"choices":[{"message":{"content":"  OK  "}}]}"#;
    assert_eq!(
        parse_chat_response(ProtocolFamily::OpenAiCompatible, ok_chat).unwrap(),
        "OK"
    );

    let models_json = r#"{"data":[{"id":"gpt-4.1-mini","owned_by":"openai"},{"id":"o4-mini","owned_by":"openai"}]}"#;
    let parsed = parse_models_response(ProtocolFamily::OpenAiCompatible, models_json).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].raw_id, "gpt-4.1-mini");
    assert_eq!(parsed[0].owned_by.as_deref(), Some("openai"));
}

#[test]
fn local_gateway_openai_compatible_models_filtering_display_name_and_local_grouping() {
    let raw = r#"{
        "data": [
            {"id": "auto/gpt-6.2-sol", "display_name": "GPT-6.2 Sol", "owned_by": "codex"},
            {"id": "codex/gpt-6.3-astra", "display_name": "GPT-6.3-Astra", "owned_by": "codex"},
            {"id": "text-embedding-3-large", "owned_by": "openai"},
            {"id": "WHISPER-1", "owned_by": "openai"},
            {"id": "tts-1-hd", "owned_by": "openai"},
            {"id": "dall-e-3", "owned_by": "openai"},
            {"id": "gpt-image-1", "owned_by": "openai"},
            {"id": "imagen-3.0-generate", "owned_by": "google"},
            {"id": "omni-moderation-latest", "owned_by": "openai"},
            {"id": "gpt-4o-realtime-preview", "owned_by": "openai"},
            {"id": "gpt-4o-transcribe", "owned_by": "openai"},
            {"id": "bge-reranker-large", "owned_by": "baai"},
            {"id": "sora-2", "owned_by": "openai"},
            {"id": "veo-3", "owned_by": "google"}
        ]
    }"#;
    let parsed = parse_models_response(ProtocolFamily::OpenAiCompatible, raw).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].raw_id, "auto/gpt-6.2-sol");
    assert_eq!(parsed[0].display_hint.as_deref(), Some("GPT-6.2 Sol"));
    assert_eq!(parsed[1].raw_id, "codex/gpt-6.3-astra");
    assert_eq!(parsed[1].display_hint.as_deref(), Some("GPT-6.3-Astra"));

    let cleaned = clean_display_model_name(&parsed[1].raw_id, parsed[1].display_hint.as_deref());
    assert_eq!(
        cleaned,
        ("GPT-6.3-Astra".to_string(), Some("codex".to_string()))
    );

    let merged = merge_and_filter_models("local_gateway", Some(&parsed), None, "codex astra");
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].raw_id, "codex/gpt-6.3-astra");
    assert_eq!(merged[0].source_group, ModelSourceGroup::LocalRunning);
    assert_eq!(merged[0].provider_tag.as_deref(), Some("codex"));

    let mlx_models = vec![DiscoveredModelRaw {
        raw_id: "mlx-community/Qwen2.5-Coder-7B-Instruct-4bit".to_string(),
        display_hint: None,
        owned_by: Some("mlx".to_string()),
        parameter_size: None,
        reasoning_capability: None,
    }];
    let mlx_merged = merge_and_filter_models("mlx", Some(&mlx_models), None, "");
    assert_eq!(mlx_merged.len(), 1);
    assert_eq!(mlx_merged[0].source_group, ModelSourceGroup::LocalRunning);

    // Placeholder Bearer token flows through standard OpenAI-compatible chat/models endpoints
    let chat_req = build_chat_request(&ChatRequestParams {
        protocol: ProtocolFamily::OpenAiCompatible,
        base_url: "http://127.0.0.1:3425/v1".to_string(),
        model_id: "auto/gpt-6.2-sol".to_string(),
        system_prompt: "You are helpful".to_string(),
        user_prompt: "Hi".to_string(),
        temperature: 0.2,
        max_tokens: None,
        timeout_secs: 60,
        has_api_key: true,
        is_probe: false,
        is_reasoning_model: None,
    })
    .unwrap();
    assert_eq!(chat_req.method, HttpMethod::Post);
    assert_eq!(chat_req.url, "http://127.0.0.1:3425/v1/chat/completions");
    assert_eq!(chat_req.auth_injection, AuthInjection::BearerAuthorization);

    let models_req = build_models_request(
        ProtocolFamily::OpenAiCompatible,
        "http://127.0.0.1:3425/v1",
        true,
    )
    .unwrap();
    assert_eq!(models_req.method, HttpMethod::Get);
    assert_eq!(models_req.url, "http://127.0.0.1:3425/v1/models");
    assert_eq!(
        models_req.auth_injection,
        AuthInjection::BearerAuthorization
    );
}

#[test]
fn anthropic_messages_requests_and_parsing() {
    // Non-probe defaults to max_tokens: 8192 and includes system when non-empty
    let chat = build_chat_request(&ChatRequestParams {
        protocol: ProtocolFamily::AnthropicMessages,
        base_url: "https://api.anthropic.com/v1/messages".to_string(),
        model_id: "claude-sonnet-4-20250514".to_string(),
        system_prompt: "You are a designer.".to_string(),
        user_prompt: "Create island".to_string(),
        temperature: 0.2,
        max_tokens: None,
        timeout_secs: 60,
        has_api_key: true,
        is_probe: false,
        is_reasoning_model: None,
    })
    .unwrap();
    assert_eq!(chat.url, "https://api.anthropic.com/v1/messages");
    assert_eq!(chat.auth_injection, AuthInjection::XApiKey);
    assert!(chat
        .headers
        .iter()
        .any(|h| h.name == "anthropic-version" && h.value == "2023-06-01"));
    let body: Value = serde_json::from_str(chat.body_json.as_deref().unwrap()).unwrap();
    assert_eq!(body["max_tokens"], 8192);
    assert_eq!(body["system"], "You are a designer.");

    // Probe uses max_tokens: 16 and omits empty system
    let probe = build_probe_request(
        ProtocolFamily::AnthropicMessages,
        "https://api.anthropic.com/v1",
        "claude-sonnet-4-20250514",
        true,
        None,
    )
    .unwrap();
    let probe_body: Value = serde_json::from_str(probe.body_json.as_deref().unwrap()).unwrap();
    assert_eq!(probe_body["max_tokens"], 16);
    assert!(probe_body.get("system").is_none());

    // Models request
    let models_req = build_models_request(
        ProtocolFamily::AnthropicMessages,
        "https://api.anthropic.com/v1",
        true,
    )
    .unwrap();
    assert_eq!(
        models_req.url,
        "https://api.anthropic.com/v1/models?limit=1000"
    );
    assert_eq!(models_req.auth_injection, AuthInjection::XApiKey);
    assert!(models_req
        .headers
        .iter()
        .any(|h| h.name == "anthropic-version" && h.value == "2023-06-01"));

    // Parse multi-block text response
    let raw = r#"{"content":[{"type":"thinking","thinking":"..."},{"type":"text","text":"Hello "},{"type":"text","text":"World"}],"stop_reason":"end_turn"}"#;
    assert_eq!(
        parse_chat_response(ProtocolFamily::AnthropicMessages, raw).unwrap(),
        "Hello World"
    );

    // Truncated max_tokens empty text
    let trunc = r#"{"content":[],"stop_reason":"max_tokens"}"#;
    let err = parse_chat_response(ProtocolFamily::AnthropicMessages, trunc).unwrap_err();
    assert_eq!(err.category, LlmErrorCategory::InvalidResponse);
    assert!(err.message.contains("max_tokens"));
}

#[test]
fn gemini_rest_requests_and_parsing() {
    let probe = build_probe_request(
        ProtocolFamily::GeminiGenerateContent,
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent",
        "models/gemini-2.5-flash",
        true,
        None,
    )
    .unwrap();
    assert_eq!(
        probe.url,
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
    );
    assert!(!probe.url.contains("?key="));
    assert_eq!(probe.auth_injection, AuthInjection::XGoogApiKey);

    let probe_body: Value = serde_json::from_str(probe.body_json.as_deref().unwrap()).unwrap();
    assert!(probe_body.get("systemInstruction").is_none());
    assert_eq!(probe_body["generationConfig"]["maxOutputTokens"], 256);

    // Chat with system prompt includes systemInstruction
    let chat = build_chat_request(&ChatRequestParams {
        protocol: ProtocolFamily::GeminiGenerateContent,
        base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
        model_id: "gemini-2.5-pro".to_string(),
        system_prompt: "Be concise".to_string(),
        user_prompt: "Hello".to_string(),
        temperature: 0.2,
        max_tokens: None,
        timeout_secs: 60,
        has_api_key: true,
        is_probe: false,
        is_reasoning_model: None,
    })
    .unwrap();
    let chat_body: Value = serde_json::from_str(chat.body_json.as_deref().unwrap()).unwrap();
    assert_eq!(
        chat_body["systemInstruction"]["parts"][0]["text"],
        "Be concise"
    );

    // Skips thought: true parts
    let thought_resp = r#"{
        "candidates": [{
            "content": {
                "parts": [
                    {"text": "secret internal reasoning", "thought": true},
                    {"text": "OK"}
                ]
            },
            "finishReason": "STOP"
        }]
    }"#;
    assert_eq!(
        parse_chat_response(ProtocolFamily::GeminiGenerateContent, thought_resp).unwrap(),
        "OK"
    );

    // Blocks SAFETY / RECITATION / PROHIBITED_CONTENT
    for reason in ["SAFETY", "RECITATION", "PROHIBITED_CONTENT"] {
        let blocked = format!(
            r#"{{"candidates":[{{"finishReason":"{reason}","content":{{"parts":[{{"text":"partial"}}]}}}}]}}"#
        );
        let err = parse_chat_response(ProtocolFamily::GeminiGenerateContent, &blocked).unwrap_err();
        assert_eq!(err.category, LlmErrorCategory::InvalidResponse);
        assert!(err.message.contains(reason));
        assert!(!err.message.contains('{'));
    }

    // Prompt feedback blockReason
    let pf_blocked = r#"{"candidates":[],"promptFeedback":{"blockReason":"SAFETY"}}"#;
    let pf_err =
        parse_chat_response(ProtocolFamily::GeminiGenerateContent, pf_blocked).unwrap_err();
    assert_eq!(pf_err.category, LlmErrorCategory::InvalidResponse);
    assert!(pf_err.message.contains("SAFETY"));

    // Models request & response filtering
    let models_req = build_models_request(
        ProtocolFamily::GeminiGenerateContent,
        "https://generativelanguage.googleapis.com/v1beta",
        true,
    )
    .unwrap();
    assert_eq!(
        models_req.url,
        "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000"
    );
    assert!(!models_req.url.contains("?key="));
    assert_eq!(models_req.auth_injection, AuthInjection::XGoogApiKey);

    let gemini_models = r#"{
        "models": [
            {
                "name": "models/gemini-2.5-flash",
                "displayName": "Gemini 2.5 Flash",
                "supportedGenerationMethods": ["generateContent", "countTokens"]
            },
            {
                "name": "models/text-embedding-004",
                "displayName": "Text Embedding 004",
                "supportedGenerationMethods": ["embedContent"]
            }
        ]
    }"#;
    let parsed =
        parse_models_response(ProtocolFamily::GeminiGenerateContent, gemini_models).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].raw_id, "gemini-2.5-flash");
    assert_eq!(parsed[0].display_hint.as_deref(), Some("Gemini 2.5 Flash"));
}

#[test]
fn ollama_tags_parsing_handles_models_and_empty_array() {
    let tags = r#"{
        "models": [
            {
                "name": "qwen2.5-coder:7b",
                "details": { "parameter_size": "7.6B", "quantization_level": "Q4_K_M" }
            },
            {
                "name": "llama3.2:latest",
                "details": { "parameter_size": "3.2B" }
            }
        ]
    }"#;
    let parsed = parse_ollama_tags_response(tags).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].raw_id, "qwen2.5-coder:7b");
    assert_eq!(parsed[0].parameter_size.as_deref(), Some("7.6B · Q4_K_M"));
    assert_eq!(parsed[1].parameter_size.as_deref(), Some("3.2B"));

    let empty = parse_ollama_tags_response(r#"{"models":[]}"#).unwrap();
    assert!(empty.is_empty());
}

#[test]
fn model_name_cleaning_tier_inference_and_merging() {
    assert_eq!(
        clean_display_model_name("models/gemini-2.5-flash", None),
        ("Gemini 2.5 Flash".to_string(), None)
    );
    assert_eq!(
        clean_display_model_name("claude-sonnet-4-20250514", None),
        ("Claude Sonnet 4".to_string(), None)
    );
    assert_eq!(
        clean_display_model_name("anthropic/claude-sonnet-4", None),
        ("Claude Sonnet 4".to_string(), Some("anthropic".to_string()))
    );
    assert_eq!(
        clean_display_model_name("gpt-4.1-mini", None),
        ("GPT-4.1 Mini".to_string(), None)
    );

    assert_eq!(infer_capability_tier("gpt-4o"), CapabilityTier::Balanced);
    assert_eq!(
        infer_capability_tier("gemini-2.5-pro-lite"),
        CapabilityTier::Fast
    );
    assert_eq!(infer_capability_tier("o4"), CapabilityTier::Reasoning);
    assert_eq!(
        infer_capability_tier("claude-opus-4"),
        CapabilityTier::Reasoning
    );
    assert_eq!(
        infer_capability_tier("gemini-2.5-pro"),
        CapabilityTier::Reasoning
    );

    // Preset explicit Reasoning annotation wins in merge_and_filter_models for o4-mini
    let remote = vec![
        DiscoveredModelRaw {
            raw_id: "gpt-4.1-mini".to_string(),
            display_hint: None,
            owned_by: Some("openai".to_string()),
            parameter_size: None,
            reasoning_capability: None,
        },
        DiscoveredModelRaw {
            raw_id: "o4-mini".to_string(),
            display_hint: None,
            owned_by: Some("openai".to_string()),
            parameter_size: None,
            reasoning_capability: None,
        },
        DiscoveredModelRaw {
            raw_id: "gpt-4o".to_string(),
            display_hint: None,
            owned_by: Some("openai".to_string()),
            parameter_size: None,
            reasoning_capability: None,
        },
    ];
    let merged = merge_and_filter_models("openai", Some(&remote), Some("custom-ft-model"), "");
    let o4_item = merged.iter().find(|m| m.raw_id == "o4-mini").unwrap();
    assert_eq!(o4_item.tier, CapabilityTier::Reasoning);
    assert!(o4_item.is_recommended);
    assert_eq!(o4_item.source_group, ModelSourceGroup::CuratedRecommended);

    let custom_item = merged
        .iter()
        .find(|m| m.raw_id == "custom-ft-model")
        .unwrap();
    assert_eq!(custom_item.source_group, ModelSourceGroup::CustomManual);

    // A previously selected model stays selected even when temporarily absent from discovery.
    let preserved = merge_and_filter_models("openai", Some(&remote), Some("gpt-4.1"), "");
    let preserved_item = preserved.iter().find(|m| m.raw_id == "gpt-4.1").unwrap();
    assert_eq!(preserved_item.source_group, ModelSourceGroup::CustomManual);
    assert!(preserved.iter().any(|m| m.raw_id == "gpt-4.1-mini"));

    // Case-insensitive AND search filtering
    let filtered = merge_and_filter_models("openai", Some(&remote), None, "OPENAI 4.1 mini");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].raw_id, "gpt-4.1-mini");

    // Fallback to curated when remote_models is None
    let fallback = merge_and_filter_models("anthropic", None, None, "");
    assert_eq!(fallback.len(), 3);
    assert!(fallback.iter().all(|m| m.is_recommended));
}

#[test]
fn diagnostics_maps_all_errors_without_leaking_json() {
    let assert_no_braces = |err: &holm_model_hub::LlmMappedError| {
        assert!(!err.title.is_empty());
        assert!(!err.message.is_empty());
        assert!(!err.actionable_hint.is_empty());
        assert!(!err.title.contains('{') && !err.title.contains('}'));
        assert!(!err.message.contains('{') && !err.message.contains('}'));
        assert!(!err.actionable_hint.contains('{') && !err.actionable_hint.contains('}'));
    };

    // OpenAI 401
    let e401 = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        Some(401),
        r#"{"error":{"message":"Incorrect API key","code":"invalid_api_key"}}"#,
        TransportErrorKind::None,
    );
    assert_eq!(e401.category, LlmErrorCategory::InvalidApiKey);
    assert!(!e401.retryable);
    assert_no_braces(&e401);

    // OpenAI 429 insufficient_quota vs rate_limit_exceeded
    let e_quota = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        Some(429),
        r#"{"error":{"type":"insufficient_quota","code":"insufficient_quota"}}"#,
        TransportErrorKind::None,
    );
    assert_eq!(e_quota.category, LlmErrorCategory::InsufficientQuota);
    assert!(!e_quota.retryable);
    assert_no_braces(&e_quota);

    let e_rate = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        Some(429),
        r#"{"error":{"type":"requests","code":"rate_limit_exceeded"}}"#,
        TransportErrorKind::None,
    );
    assert_eq!(e_rate.category, LlmErrorCategory::RateLimited);
    assert!(e_rate.retryable);
    assert_no_braces(&e_rate);

    // OpenAI 404 & 400
    let e404 = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        Some(404),
        r#"{"error":{"code":"model_not_found"}}"#,
        TransportErrorKind::None,
    );
    assert_eq!(e404.category, LlmErrorCategory::ModelOrEndpointNotFound);
    assert!(e404.actionable_hint.contains("重新选择"));
    assert!(e404.actionable_hint.contains("不会自动切换"));
    assert_no_braces(&e404);

    let e400 = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        Some(400),
        r#"{"error":{"message":"Unsupported parameter: 'temperature'"}}"#,
        TransportErrorKind::None,
    );
    assert_eq!(
        e400.category,
        LlmErrorCategory::BadRequestOrUnsupportedModel
    );
    assert_no_braces(&e400);

    // Anthropic 401 & 529
    let a401 = map_llm_error(
        ProtocolFamily::AnthropicMessages,
        Some(401),
        r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
        TransportErrorKind::None,
    );
    assert_eq!(a401.category, LlmErrorCategory::InvalidApiKey);
    assert_no_braces(&a401);

    let a529 = map_llm_error(
        ProtocolFamily::AnthropicMessages,
        Some(529),
        r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
        TransportErrorKind::None,
    );
    assert_eq!(a529.category, LlmErrorCategory::ServerOverloaded);
    assert!(a529.retryable);
    assert_no_braces(&a529);

    // Gemini 400 & 403
    let g400 = map_llm_error(
        ProtocolFamily::GeminiGenerateContent,
        Some(400),
        r#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT"}}"#,
        TransportErrorKind::None,
    );
    assert_eq!(g400.category, LlmErrorCategory::InvalidApiKey);
    assert_no_braces(&g400);

    let g403 = map_llm_error(
        ProtocolFamily::GeminiGenerateContent,
        Some(403),
        r#"{"error":{"code":403,"message":"Permission denied","status":"PERMISSION_DENIED"}}"#,
        TransportErrorKind::None,
    );
    assert_eq!(g403.category, LlmErrorCategory::PermissionDenied);
    assert_no_braces(&g403);

    // Transport errors
    let t_out = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        None,
        "",
        TransportErrorKind::TimedOut,
    );
    assert_eq!(t_out.category, LlmErrorCategory::Timeout);
    assert!(t_out.retryable);

    let t_conn = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        None,
        "",
        TransportErrorKind::CannotConnect,
    );
    assert_eq!(t_conn.category, LlmErrorCategory::NetworkUnreachable);
    assert!(t_conn.retryable);

    let t_tls = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        None,
        "",
        TransportErrorKind::TlsFailure,
    );
    assert_eq!(t_tls.category, LlmErrorCategory::TlsError);
    assert!(!t_tls.retryable);

    let t_ats = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        None,
        "",
        TransportErrorKind::AppTransportSecurity,
    );
    assert_eq!(t_ats.category, LlmErrorCategory::TlsError);
    assert!(!t_ats.retryable);
    assert!(t_ats.actionable_hint.contains("https://"));

    // Missing credentials
    let missing = map_llm_error(
        ProtocolFamily::OpenAiCompatible,
        None,
        "",
        TransportErrorKind::None,
    );
    assert_eq!(missing.category, LlmErrorCategory::MissingCredentials);
}

fn chat_params(
    protocol: ProtocolFamily,
    model_id: &str,
    effort: Option<&str>,
    style: Option<ReasoningParameterStyle>,
) -> AgentChatRequestParams {
    AgentChatRequestParams {
        protocol,
        base_url: match protocol {
            ProtocolFamily::OpenAiCompatible => "https://api.example.invalid/v1",
            ProtocolFamily::AnthropicMessages => "https://api.example.invalid/v1",
            ProtocolFamily::GeminiGenerateContent => "https://api.example.invalid/v1beta",
        }
        .to_string(),
        model_id: model_id.to_string(),
        system_prompt: "You are Holm.".to_string(),
        messages: vec![AgentChatMessage {
            role: AgentMessageRole::User,
            content_text: "记录午餐 28.5".to_string(),
            tool_calls: Vec::new(),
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
    }
}

fn parse_request_body(params: &AgentChatRequestParams) -> Value {
    let spec = build_agent_chat_request(params).expect("request spec");
    serde_json::from_str(&spec.body_json.expect("body_json")).expect("valid JSON body")
}

#[test]
fn reasoning_capability_is_metadata_driven_across_five_ecosystems_without_name_heuristics() {
    // Raw model-name heuristics are strictly forbidden: the same famous names without metadata
    // must yield None across every protocol.
    for (protocol, id) in [
        (ProtocolFamily::OpenAiCompatible, "o3-mini"),
        (ProtocolFamily::OpenAiCompatible, "deepseek-r1"),
        (ProtocolFamily::OpenAiCompatible, "claude-3-7-sonnet"),
        (ProtocolFamily::OpenAiCompatible, "gemini-2.5-pro"),
        (ProtocolFamily::AnthropicMessages, "claude-3-7-sonnet"),
        (ProtocolFamily::GeminiGenerateContent, "gemini-2.5-pro"),
    ] {
        let item = serde_json::json!({ "id": id, "name": id, "display_name": id });
        assert_eq!(
            extract_reasoning_capability(protocol, &item),
            None,
            "{protocol:?} {id} must not infer reasoning from model name"
        );
    }

    // OpenAI-compatible explicit effort levels + default + dedupe/order preservation.
    let openai_explicit = serde_json::json!({
        "id": "vendor-model-a",
        "supported_reasoning_efforts": ["low", "medium", "high", "high"],
        "default_reasoning_effort": "medium"
    });
    let cap = extract_reasoning_capability(ProtocolFamily::OpenAiCompatible, &openai_explicit)
        .expect("explicit levels");
    assert_eq!(cap.support, ReasoningCapabilitySupport::ExplicitLevels);
    assert_eq!(cap.available_levels, vec!["low", "medium", "high"]);
    assert_eq!(cap.default_level.as_deref(), Some("medium"));
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::OpenAiReasoningEffort
    );

    // OpenAI-compatible supported_parameters -> boolean toggle (no guessed level list).
    let openai_toggle = serde_json::json!({
        "id": "vendor-model-b",
        "supported_parameters": ["temperature", "reasoning_effort"]
    });
    let cap = extract_reasoning_capability(ProtocolFamily::OpenAiCompatible, &openai_toggle)
        .expect("boolean toggle");
    assert_eq!(cap.support, ReasoningCapabilitySupport::BooleanToggle);
    assert!(cap.available_levels.is_empty());
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::OpenAiReasoningEffort
    );

    // OpenAI-compatible aggregator nested `reasoning` shape.
    let openai_nested = serde_json::json!({
        "id": "vendor-model-c",
        "supported_parameters": ["reasoning"],
        "reasoning": { "levels": ["low", "high"] }
    });
    let cap = extract_reasoning_capability(ProtocolFamily::OpenAiCompatible, &openai_nested)
        .expect("nested levels");
    assert_eq!(cap.support, ReasoningCapabilitySupport::ExplicitLevels);
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::OpenAiNestedReasoning
    );

    // Anthropic effort levels -> output_config.effort.
    let anthropic_effort = serde_json::json!({
        "id": "vendor-claude",
        "capabilities": { "effort": { "levels": ["low", "medium", "high"], "default": "high" } }
    });
    let cap = extract_reasoning_capability(ProtocolFamily::AnthropicMessages, &anthropic_effort)
        .expect("anthropic effort");
    assert_eq!(cap.support, ReasoningCapabilitySupport::ExplicitLevels);
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::AnthropicOutputConfigEffort
    );
    assert_eq!(cap.default_level.as_deref(), Some("high"));

    // Anthropic thinking toggle with budget bounds.
    let anthropic_thinking = serde_json::json!({
        "id": "vendor-claude-2",
        "capabilities": { "thinking": { "supported": true, "budget_min": 1024, "budget_max": 8192 } }
    });
    let cap = extract_reasoning_capability(ProtocolFamily::AnthropicMessages, &anthropic_thinking)
        .expect("anthropic thinking");
    assert_eq!(cap.support, ReasoningCapabilitySupport::BooleanToggle);
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::AnthropicThinking
    );
    assert_eq!(cap.budget_min, Some(1024));
    assert_eq!(cap.budget_max, Some(8192));

    // Gemini explicit thinking levels.
    let gemini_levels = serde_json::json!({
        "name": "models/vendor-gemini",
        "supportedThinkingLevels": ["low", "high"],
        "defaultThinkingLevel": "low"
    });
    let cap = extract_reasoning_capability(ProtocolFamily::GeminiGenerateContent, &gemini_levels)
        .expect("gemini levels");
    assert_eq!(cap.support, ReasoningCapabilitySupport::ExplicitLevels);
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::GeminiThinkingLevel
    );
    assert_eq!(cap.default_level.as_deref(), Some("low"));

    // Gemini thinking budget toggle with bounds.
    let gemini_budget = serde_json::json!({
        "name": "models/vendor-gemini-2",
        "thinkingBudget": { "min": 0, "max": 24576 }
    });
    let cap = extract_reasoning_capability(ProtocolFamily::GeminiGenerateContent, &gemini_budget)
        .expect("gemini budget");
    assert_eq!(cap.support, ReasoningCapabilitySupport::BooleanToggle);
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::GeminiThinkingBudget
    );
    assert_eq!(cap.budget_min, Some(0));
    assert_eq!(cap.budget_max, Some(24576));

    // Ollama `/api/show` local capability (explicit levels and boolean toggle).
    let ollama_levels = parse_ollama_show_capability(
        r#"{"thinking_levels":["low","medium","high"],"default_thinking_level":"low"}"#,
    )
    .expect("ollama levels");
    assert_eq!(
        ollama_levels.support,
        ReasoningCapabilitySupport::ExplicitLevels
    );
    assert_eq!(
        ollama_levels.parameter_style,
        ReasoningParameterStyle::OllamaThink
    );
    assert_eq!(ollama_levels.default_level.as_deref(), Some("low"));
    let ollama_toggle =
        parse_ollama_show_capability(r#"{"capabilities":["completion","thinking"]}"#)
            .expect("ollama toggle");
    assert_eq!(
        ollama_toggle.support,
        ReasoningCapabilitySupport::BooleanToggle
    );
    assert_eq!(
        ollama_toggle.parameter_style,
        ReasoningParameterStyle::OllamaThink
    );
    assert_eq!(
        parse_ollama_show_capability(r#"{"capabilities":["completion"]}"#),
        None
    );
}

#[test]
fn reasoning_capability_parity_handles_object_level_arrays_defaults_and_bool_flags() {
    // Local gateway-style metadata: `reasoning_levels` strings plus object-form
    // `supported_reasoning_levels: [{"effort": ...}]` and nested `reasoning` param.
    let gateway_like = serde_json::json!({
        "id": "gateway/thinker",
        "reasoning": true,
        "reasoning_levels": ["low", "high"],
        "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}],
        "supported_parameters": ["tools", "tool_choice", "reasoning"]
    });
    let cap = extract_reasoning_capability(ProtocolFamily::OpenAiCompatible, &gateway_like)
        .expect("gateway-like explicit levels");
    assert_eq!(cap.support, ReasoningCapabilitySupport::ExplicitLevels);
    assert_eq!(cap.available_levels, vec!["low", "high"]);
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::OpenAiNestedReasoning
    );

    // Object-form levels are accepted even when no string array is present, and
    // `reasoning.default` supplies the provider-declared default.
    let object_levels = serde_json::json!({
        "id": "vendor-object-levels",
        "supported_reasoning_levels": [{"effort": "minimal"}, {"level": "max"}],
        "reasoning": {"default": "max"}
    });
    let cap = extract_reasoning_capability(ProtocolFamily::OpenAiCompatible, &object_levels)
        .expect("object levels");
    assert_eq!(cap.available_levels, vec!["minimal", "max"]);
    assert_eq!(cap.default_level.as_deref(), Some("max"));
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::OpenAiReasoningEffort
    );

    // Boolean capability flags (without supported_parameters) map to a toggle.
    for flag_item in [
        serde_json::json!({"id": "vendor-flag-1", "supports_reasoning": true}),
        serde_json::json!({
            "id": "vendor-flag-2",
            "capabilities": {"thinking": {"supported": true}}
        }),
    ] {
        let cap = extract_reasoning_capability(ProtocolFamily::OpenAiCompatible, &flag_item)
            .expect("bool flag toggle");
        assert_eq!(cap.support, ReasoningCapabilitySupport::BooleanToggle);
        assert_eq!(
            cap.parameter_style,
            ReasoningParameterStyle::OpenAiReasoningEffort
        );
    }
    assert_eq!(
        extract_reasoning_capability(
            ProtocolFamily::OpenAiCompatible,
            &serde_json::json!({"id": "o3-mini", "supports_reasoning": false})
        ),
        None
    );

    // Anthropic top-level `thinking: true` + top-level budgets, plus object-form levels.
    let anthropic_top = serde_json::json!({
        "id": "vendor-claude-top",
        "thinking": true,
        "min_budget_tokens": 2048,
        "max_budget_tokens": 16384
    });
    let cap = extract_reasoning_capability(ProtocolFamily::AnthropicMessages, &anthropic_top)
        .expect("anthropic top thinking");
    assert_eq!(cap.support, ReasoningCapabilitySupport::BooleanToggle);
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::AnthropicThinking
    );
    assert_eq!(cap.budget_min, Some(2048));
    assert_eq!(cap.budget_max, Some(16384));

    let anthropic_levels = serde_json::json!({
        "id": "vendor-claude-levels",
        "capabilities": {
            "thinking": {
                "levels": [{"effort": "low"}, {"effort": "high"}],
                "default": "high",
                "supported": true
            }
        }
    });
    let cap = extract_reasoning_capability(ProtocolFamily::AnthropicMessages, &anthropic_levels)
        .expect("anthropic object levels");
    assert_eq!(cap.support, ReasoningCapabilitySupport::ExplicitLevels);
    assert_eq!(cap.available_levels, vec!["low", "high"]);
    assert_eq!(cap.default_level.as_deref(), Some("high"));
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::AnthropicOutputConfigEffort
    );

    // Gemini object-form levels and thinking-object defaults/budgets.
    let gemini_obj = serde_json::json!({
        "name": "models/vendor-gemini-obj",
        "supportedThinkingLevels": [{"effort": "LOW"}, {"effort": "HIGH"}],
        "thinking": {"default": "MEDIUM", "defaultLevel": "HIGH"}
    });
    let cap = extract_reasoning_capability(ProtocolFamily::GeminiGenerateContent, &gemini_obj)
        .expect("gemini object levels");
    assert_eq!(cap.available_levels, vec!["LOW", "HIGH"]);
    assert_eq!(cap.default_level.as_deref(), Some("MEDIUM"));
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::GeminiThinkingLevel
    );

    let gemini_thinking_obj = serde_json::json!({
        "name": "models/vendor-gemini-toggle",
        "thinking": {"defaultLevel": "HIGH", "minBudget": 1024, "maxBudget": 8192}
    });
    let cap =
        extract_reasoning_capability(ProtocolFamily::GeminiGenerateContent, &gemini_thinking_obj)
            .expect("gemini thinking object toggle");
    assert_eq!(cap.support, ReasoningCapabilitySupport::BooleanToggle);
    assert_eq!(cap.default_level.as_deref(), Some("HIGH"));
    assert_eq!(cap.budget_min, Some(1024));
    assert_eq!(cap.budget_max, Some(8192));
    assert_eq!(
        cap.parameter_style,
        ReasoningParameterStyle::GeminiThinkingBudget
    );

    // Ollama also accepts `supported_thinking_levels` and object-form levels.
    let ollama = parse_ollama_show_capability(
        r#"{"supported_thinking_levels":[{"effort":"low"},{"effort":"high"}]}"#,
    )
    .expect("ollama supported_thinking_levels");
    assert_eq!(ollama.support, ReasoningCapabilitySupport::ExplicitLevels);
    assert_eq!(ollama.available_levels, vec!["low", "high"]);
    assert_eq!(ollama.parameter_style, ReasoningParameterStyle::OllamaThink);
}

#[test]
fn parse_models_response_and_normalization_carry_reasoning_metadata() {
    let openai_body = r#"{
        "data": [
            { "id": "o3-mini" },
            { "id": "vendor-explicit", "supported_reasoning_efforts": ["low", "high"], "default_reasoning_effort": "low" }
        ]
    }"#;
    let parsed = parse_models_response(ProtocolFamily::OpenAiCompatible, openai_body).unwrap();
    let heuristic = parsed.iter().find(|m| m.raw_id == "o3-mini").unwrap();
    assert!(heuristic.reasoning_capability.is_none());
    let explicit = parsed
        .iter()
        .find(|m| m.raw_id == "vendor-explicit")
        .unwrap();
    let cap = explicit.reasoning_capability.as_ref().unwrap();
    assert_eq!(cap.support, ReasoningCapabilitySupport::ExplicitLevels);
    assert_eq!(cap.available_levels, vec!["low", "high"]);

    let normalized = merge_and_filter_models("local_gateway", Some(&parsed), None, "");
    let item = normalized
        .iter()
        .find(|m| m.raw_id == "vendor-explicit")
        .expect("normalized item");
    assert_eq!(
        item.reasoning_capability.as_ref().map(|c| c.support),
        Some(ReasoningCapabilitySupport::ExplicitLevels)
    );
    assert!(normalized
        .iter()
        .find(|m| m.raw_id == "o3-mini")
        .unwrap()
        .reasoning_capability
        .is_none());

    let anthropic_body =
        r#"{"data":[{"id":"vendor-a","capabilities":{"thinking":{"supported":true}}}]}"#;
    let parsed = parse_models_response(ProtocolFamily::AnthropicMessages, anthropic_body).unwrap();
    assert_eq!(
        parsed[0]
            .reasoning_capability
            .as_ref()
            .map(|c| c.parameter_style),
        Some(ReasoningParameterStyle::AnthropicThinking)
    );

    let gemini_body = r#"{"models":[{"name":"models/vendor-g","supportedGenerationMethods":["generateContent"],"supportedThinkingLevels":["low","high"]}]}"#;
    let parsed = parse_models_response(ProtocolFamily::GeminiGenerateContent, gemini_body).unwrap();
    assert_eq!(
        parsed[0]
            .reasoning_capability
            .as_ref()
            .map(|c| c.parameter_style),
        Some(ReasoningParameterStyle::GeminiThinkingLevel)
    );
}

#[test]
fn chat_request_serializes_reasoning_params_per_protocol_and_style() {
    // 1. OpenAI-compatible top-level reasoning_effort.
    let body = parse_request_body(&chat_params(
        ProtocolFamily::OpenAiCompatible,
        "vendor-model",
        Some("high"),
        Some(ReasoningParameterStyle::OpenAiReasoningEffort),
    ));
    assert_eq!(body["reasoning_effort"], "high");
    assert!(body.get("think").is_none());
    assert!(body.get("reasoning").is_none());

    let body = parse_request_body(&chat_params(
        ProtocolFamily::OpenAiCompatible,
        "vendor-model",
        Some("__off__"),
        None,
    ));
    assert_eq!(body["reasoning_effort"], "none");

    // "__on__" without explicit style must NOT invent a level.
    let body = parse_request_body(&chat_params(
        ProtocolFamily::OpenAiCompatible,
        "vendor-model",
        Some("__on__"),
        None,
    ));
    assert!(body.get("reasoning_effort").is_none());

    // 2. Ollama think toggle.
    let body = parse_request_body(&chat_params(
        ProtocolFamily::OpenAiCompatible,
        "vendor-model",
        Some("__on__"),
        Some(ReasoningParameterStyle::OllamaThink),
    ));
    assert_eq!(body["think"], true);
    assert!(body.get("reasoning_effort").is_none());
    let body = parse_request_body(&chat_params(
        ProtocolFamily::OpenAiCompatible,
        "vendor-model",
        Some("__off__"),
        Some(ReasoningParameterStyle::OllamaThink),
    ));
    assert_eq!(body["think"], false);
    let body = parse_request_body(&chat_params(
        ProtocolFamily::OpenAiCompatible,
        "vendor-model",
        Some("high"),
        Some(ReasoningParameterStyle::OllamaThink),
    ));
    assert_eq!(body["reasoning_effort"], "high");

    // 3. OpenAI-compatible aggregator nested reasoning object.
    let body = parse_request_body(&chat_params(
        ProtocolFamily::OpenAiCompatible,
        "vendor-model",
        Some("high"),
        Some(ReasoningParameterStyle::OpenAiNestedReasoning),
    ));
    assert_eq!(body["reasoning"], serde_json::json!({ "effort": "high" }));
    assert!(body.get("reasoning_effort").is_none());
    let body = parse_request_body(&chat_params(
        ProtocolFamily::OpenAiCompatible,
        "vendor-model",
        Some("__off__"),
        Some(ReasoningParameterStyle::OpenAiNestedReasoning),
    ));
    assert_eq!(body["reasoning"], serde_json::json!({ "enabled": false }));

    // 4. Anthropic output_config.effort style.
    let body = parse_request_body(&chat_params(
        ProtocolFamily::AnthropicMessages,
        "vendor-claude",
        Some("high"),
        Some(ReasoningParameterStyle::AnthropicOutputConfigEffort),
    ));
    assert_eq!(body["output_config"]["effort"], "high");
    assert!(body.get("thinking").is_none());

    // 5. Anthropic thinking style: enabled with budget, temperature removed, max_tokens uplift.
    let body = parse_request_body(&chat_params(
        ProtocolFamily::AnthropicMessages,
        "vendor-claude",
        Some("__on__"),
        Some(ReasoningParameterStyle::AnthropicThinking),
    ));
    assert_eq!(
        body["thinking"],
        serde_json::json!({ "type": "enabled", "budget_tokens": 2048 })
    );
    assert!(
        body.get("temperature").is_none(),
        "temperature must be removed"
    );
    assert_eq!(body["max_tokens"], 4096);

    // Explicit numeric budget raises max_tokens above budget.
    let body = parse_request_body(&chat_params(
        ProtocolFamily::AnthropicMessages,
        "vendor-claude",
        Some("1500"),
        Some(ReasoningParameterStyle::AnthropicThinking),
    ));
    assert_eq!(
        body["thinking"],
        serde_json::json!({ "type": "enabled", "budget_tokens": 1500 })
    );
    assert_eq!(body["max_tokens"], 3548);

    let body = parse_request_body(&chat_params(
        ProtocolFamily::AnthropicMessages,
        "vendor-claude",
        Some("__off__"),
        Some(ReasoningParameterStyle::AnthropicThinking),
    ));
    assert_eq!(body["thinking"], serde_json::json!({ "type": "disabled" }));
    assert!(
        body.get("temperature").is_none(),
        "Anthropic agent requests omit temperature (hard constraint)"
    );

    // Large existing max_tokens is not reduced.
    let mut params = chat_params(
        ProtocolFamily::AnthropicMessages,
        "vendor-claude",
        Some("2048"),
        Some(ReasoningParameterStyle::AnthropicThinking),
    );
    params.max_tokens = Some(8000);
    let body = parse_request_body(&params);
    assert_eq!(body["max_tokens"], 8000);

    // 6. Gemini thinkingLevel vs thinkingBudget mutual exclusion.
    let body = parse_request_body(&chat_params(
        ProtocolFamily::GeminiGenerateContent,
        "models/vendor-gemini",
        Some("high"),
        Some(ReasoningParameterStyle::GeminiThinkingLevel),
    ));
    let tc = &body["generationConfig"]["thinkingConfig"];
    assert_eq!(tc["thinkingLevel"], "high");
    assert!(
        tc.get("thinkingBudget").is_none(),
        "thinkingLevel must not mix thinkingBudget"
    );

    let body = parse_request_body(&chat_params(
        ProtocolFamily::GeminiGenerateContent,
        "models/vendor-gemini",
        Some("1024"),
        Some(ReasoningParameterStyle::GeminiThinkingBudget),
    ));
    let tc = &body["generationConfig"]["thinkingConfig"];
    assert_eq!(tc["thinkingBudget"], 1024);
    assert!(tc.get("thinkingLevel").is_none());

    let body = parse_request_body(&chat_params(
        ProtocolFamily::GeminiGenerateContent,
        "models/vendor-gemini",
        Some("__off__"),
        Some(ReasoningParameterStyle::GeminiThinkingBudget),
    ));
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        0
    );

    for effort in ["__on__", "__off__"] {
        let body = parse_request_body(&chat_params(
            ProtocolFamily::GeminiGenerateContent,
            "models/vendor-gemini",
            Some(effort),
            Some(ReasoningParameterStyle::GeminiThinkingLevel),
        ));
        assert!(
            body.get("generationConfig").is_none(),
            "Gemini thinkingLevel must omit config for {effort}"
        );
    }
}

#[test]
fn reasoning_parameter_error_detection_is_strict_and_degradable() {
    for (status, body) in [
        (
            Some(400),
            r#"{"error":{"message":"Unsupported parameter: reasoning_effort"}}"#,
        ),
        (
            Some(422),
            r#"{"error":{"message":"thinkingConfig invalid"}}"#,
        ),
        (
            Some(400),
            r#"{"error":{"type":"invalid_request_error","param":"output_config"}}"#,
        ),
        (
            Some(400),
            r#"{"error":{"message":"Extra inputs are not permitted: extra_forbidden"}}"#,
        ),
        (
            Some(400),
            r#"{"error":{"message":"unknown field budget_tokens"}}"#,
        ),
        (
            Some(400),
            r#"{"error":{"type":"invalid_request_error","message":"effort unsupported"}}"#,
        ),
    ] {
        assert!(
            should_strip_reasoning_on_error(status, body),
            "expected strip for {status:?} {body}"
        );
    }
    for (status, body) in [
        (Some(400), r#"{"error":{"message":"model not found"}}"#),
        (
            Some(401),
            r#"{"error":{"message":"invalid api key reasoning"}}"#,
        ),
        (
            Some(500),
            r#"{"error":{"message":"unsupported_parameter reasoning_effort"}}"#,
        ),
        (
            None,
            r#"{"error":{"message":"reasoning_effort unsupported"}}"#,
        ),
    ] {
        assert!(
            !should_strip_reasoning_on_error(status, body),
            "did not expect strip for {status:?} {body}"
        );
    }
}
