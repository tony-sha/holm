use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProtocolFamily {
    OpenAiCompatible,
    AnthropicMessages,
    GeminiGenerateContent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapabilityTier {
    Fast,
    Balanced,
    Reasoning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderLayer {
    LocalDiscovered,
    OfficialPreset,
    CustomGateway,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuratedModelSpec {
    pub raw_id: String,
    pub display_name: String,
    pub tier: CapabilityTier,
    pub summary: String,
    pub is_default: bool,
    pub is_reasoning_model: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderPresetSpec {
    pub provider_id: String,
    pub display_name: String,
    pub layer: ProviderLayer,
    pub protocol_family: ProtocolFamily,
    pub default_base_url: String,
    pub requires_api_key: bool,
    pub env_var_name: Option<String>,
    pub api_key_help_url: Option<String>,
    pub default_model_id: String,
    pub curated_models: Vec<CuratedModelSpec>,
}

fn curated(
    raw_id: &str,
    display_name: &str,
    tier: CapabilityTier,
    summary: &str,
    is_default: bool,
    is_reasoning_model: bool,
) -> CuratedModelSpec {
    CuratedModelSpec {
        raw_id: raw_id.to_string(),
        display_name: display_name.to_string(),
        tier,
        summary: summary.to_string(),
        is_default,
        is_reasoning_model,
    }
}

/// Returns the static registry of 6 official cloud presets and 4 local discovery presets.
pub fn list_provider_presets() -> Vec<ProviderPresetSpec> {
    vec![
        ProviderPresetSpec {
            provider_id: "openai".to_string(),
            display_name: "OpenAI".to_string(),
            layer: ProviderLayer::OfficialPreset,
            protocol_family: ProtocolFamily::OpenAiCompatible,
            default_base_url: "https://api.openai.com/v1".to_string(),
            requires_api_key: true,
            env_var_name: Some("OPENAI_API_KEY".to_string()),
            api_key_help_url: Some("https://platform.openai.com/api-keys".to_string()),
            default_model_id: String::new(),
            curated_models: vec![
                curated(
                    "gpt-4.1-mini",
                    "GPT-4.1 Mini",
                    CapabilityTier::Fast,
                    "响应迅速、性价比高的日常主力模型",
                    false,
                    false,
                ),
                curated(
                    "gpt-4.1",
                    "GPT-4.1",
                    CapabilityTier::Balanced,
                    "综合指令遵循与结构化输出均衡",
                    false,
                    false,
                ),
                curated(
                    "o4-mini",
                    "o4-mini",
                    CapabilityTier::Reasoning,
                    "OpenAI 推理模型，适合复杂逻辑与代码塑形",
                    false,
                    true,
                ),
            ],
        },
        ProviderPresetSpec {
            provider_id: "anthropic".to_string(),
            display_name: "Anthropic (Claude)".to_string(),
            layer: ProviderLayer::OfficialPreset,
            protocol_family: ProtocolFamily::AnthropicMessages,
            default_base_url: "https://api.anthropic.com/v1".to_string(),
            requires_api_key: true,
            env_var_name: Some("ANTHROPIC_API_KEY".to_string()),
            api_key_help_url: Some("https://console.anthropic.com/settings/keys".to_string()),
            default_model_id: String::new(),
            curated_models: vec![
                curated(
                    "claude-3-5-haiku-latest",
                    "Claude 3.5 Haiku",
                    CapabilityTier::Fast,
                    "超低延迟、低成本轻量级 Claude 模型",
                    false,
                    false,
                ),
                curated(
                    "claude-sonnet-4-20250514",
                    "Claude Sonnet 4",
                    CapabilityTier::Balanced,
                    "速度与强架构塑形能力兼备的首选模型",
                    false,
                    false,
                ),
                curated(
                    "claude-opus-4-20250514",
                    "Claude Opus 4",
                    CapabilityTier::Reasoning,
                    "深度推理主力，适合复杂系统生成",
                    false,
                    false,
                ),
            ],
        },
        ProviderPresetSpec {
            provider_id: "gemini".to_string(),
            display_name: "Google (Gemini)".to_string(),
            layer: ProviderLayer::OfficialPreset,
            protocol_family: ProtocolFamily::GeminiGenerateContent,
            default_base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            requires_api_key: true,
            env_var_name: Some("GEMINI_API_KEY".to_string()),
            api_key_help_url: Some("https://aistudio.google.com/apikey".to_string()),
            default_model_id: String::new(),
            curated_models: vec![
                curated(
                    "gemini-2.5-flash",
                    "Gemini 2.5 Flash",
                    CapabilityTier::Fast,
                    "高吞吐低延迟、兼顾思考能力的轻量模型",
                    false,
                    false,
                ),
                curated(
                    "gemini-2.5-pro",
                    "Gemini 2.5 Pro",
                    CapabilityTier::Reasoning,
                    "高精度深度推理与复杂结构生成模型",
                    false,
                    false,
                ),
                curated(
                    "gemini-2.5-flash-lite",
                    "Gemini 2.5 Flash Lite",
                    CapabilityTier::Fast,
                    "极速轻量化模型，适合高频交互",
                    false,
                    false,
                ),
            ],
        },
        ProviderPresetSpec {
            provider_id: "deepseek".to_string(),
            display_name: "DeepSeek".to_string(),
            layer: ProviderLayer::OfficialPreset,
            protocol_family: ProtocolFamily::OpenAiCompatible,
            default_base_url: "https://api.deepseek.com/v1".to_string(),
            requires_api_key: true,
            env_var_name: Some("DEEPSEEK_API_KEY".to_string()),
            api_key_help_url: Some("https://platform.deepseek.com/api_keys".to_string()),
            default_model_id: String::new(),
            curated_models: vec![
                curated(
                    "deepseek-chat",
                    "DeepSeek Chat",
                    CapabilityTier::Balanced,
                    "通用对话与 JSON 生成主力模型",
                    false,
                    false,
                ),
                curated(
                    "deepseek-reasoner",
                    "DeepSeek Reasoner",
                    CapabilityTier::Reasoning,
                    "深度思考推理模型 (R1)",
                    false,
                    true,
                ),
            ],
        },
        ProviderPresetSpec {
            provider_id: "dashscope".to_string(),
            display_name: "阿里云百炼 (Qwen)".to_string(),
            layer: ProviderLayer::OfficialPreset,
            protocol_family: ProtocolFamily::OpenAiCompatible,
            default_base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".to_string(),
            requires_api_key: true,
            env_var_name: Some("DASHSCOPE_API_KEY".to_string()),
            api_key_help_url: Some("https://bailian.console.aliyun.com/".to_string()),
            default_model_id: String::new(),
            curated_models: vec![
                curated(
                    "qwen-turbo",
                    "Qwen Turbo",
                    CapabilityTier::Fast,
                    "极速响应、高性价比通义模型",
                    false,
                    false,
                ),
                curated(
                    "qwen-plus",
                    "Qwen Plus",
                    CapabilityTier::Balanced,
                    "均衡稳健的通义千问主力模型",
                    false,
                    false,
                ),
                curated(
                    "qwen-max",
                    "Qwen Max",
                    CapabilityTier::Reasoning,
                    "高复杂度任务深度推理主力通义模型",
                    false,
                    false,
                ),
                curated(
                    "qwq-plus",
                    "QwQ Plus",
                    CapabilityTier::Reasoning,
                    "通义强化推理模型",
                    false,
                    true,
                ),
            ],
        },
        ProviderPresetSpec {
            provider_id: "openrouter".to_string(),
            display_name: "OpenRouter".to_string(),
            layer: ProviderLayer::OfficialPreset,
            protocol_family: ProtocolFamily::OpenAiCompatible,
            default_base_url: "https://openrouter.ai/api/v1".to_string(),
            requires_api_key: true,
            env_var_name: Some("OPENROUTER_API_KEY".to_string()),
            api_key_help_url: Some("https://openrouter.ai/keys".to_string()),
            default_model_id: String::new(),
            curated_models: vec![
                curated(
                    "google/gemini-2.5-flash",
                    "Gemini 2.5 Flash",
                    CapabilityTier::Fast,
                    "经由 OpenRouter 路由的极速模型",
                    false,
                    false,
                ),
                curated(
                    "anthropic/claude-sonnet-4",
                    "Claude Sonnet 4",
                    CapabilityTier::Balanced,
                    "经由 OpenRouter 路由的均衡主力模型",
                    false,
                    false,
                ),
                curated(
                    "openai/o4-mini",
                    "o4-mini",
                    CapabilityTier::Reasoning,
                    "经由 OpenRouter 路由的 OpenAI 推理模型",
                    false,
                    true,
                ),
            ],
        },
        ProviderPresetSpec {
            provider_id: "local_gateway".to_string(),
            display_name: "Local Gateway".to_string(),
            layer: ProviderLayer::LocalDiscovered,
            protocol_family: ProtocolFamily::OpenAiCompatible,
            default_base_url: "http://127.0.0.1:3425/v1".to_string(),
            requires_api_key: false,
            env_var_name: None,
            api_key_help_url: None,
            default_model_id: String::new(),
            curated_models: Vec::new(),
        },
        ProviderPresetSpec {
            provider_id: "ollama".to_string(),
            display_name: "Ollama（本机）".to_string(),
            layer: ProviderLayer::LocalDiscovered,
            protocol_family: ProtocolFamily::OpenAiCompatible,
            default_base_url: "http://127.0.0.1:11434/v1".to_string(),
            requires_api_key: false,
            env_var_name: None,
            api_key_help_url: None,
            default_model_id: String::new(),
            curated_models: Vec::new(),
        },
        ProviderPresetSpec {
            provider_id: "lm_studio".to_string(),
            display_name: "LM Studio（本机）".to_string(),
            layer: ProviderLayer::LocalDiscovered,
            protocol_family: ProtocolFamily::OpenAiCompatible,
            default_base_url: "http://127.0.0.1:1234/v1".to_string(),
            requires_api_key: false,
            env_var_name: None,
            api_key_help_url: None,
            default_model_id: String::new(),
            curated_models: Vec::new(),
        },
        ProviderPresetSpec {
            provider_id: "mlx".to_string(),
            display_name: "MLX（本机）".to_string(),
            layer: ProviderLayer::LocalDiscovered,
            protocol_family: ProtocolFamily::OpenAiCompatible,
            default_base_url: "http://127.0.0.1:8080/v1".to_string(),
            requires_api_key: false,
            env_var_name: None,
            api_key_help_url: None,
            default_model_id: String::new(),
            curated_models: Vec::new(),
        },
    ]
}

/// Canonical discovery/probe priority order for local inference engines.
pub const LOCAL_ENGINE_PROVIDER_IDS: &[&str] = &["local_gateway", "ollama", "lm_studio", "mlx"];

/// Returns whether `provider_id` refers to a built-in local loopback engine.
pub fn is_local_provider_id(provider_id: &str) -> bool {
    LOCAL_ENGINE_PROVIDER_IDS.contains(&provider_id)
}

/// Looks up a provider preset by exact `provider_id`.
pub fn get_provider_preset(provider_id: &str) -> Option<ProviderPresetSpec> {
    list_provider_presets()
        .into_iter()
        .find(|p| p.provider_id == provider_id)
}
