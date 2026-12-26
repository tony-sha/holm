use holm_model_hub::{
    build_chat_request, build_models_request, build_probe_request, clean_display_model_name,
    list_provider_presets, map_llm_error, mask_api_key, merge_and_filter_models,
    normalize_base_url, parse_chat_response, parse_models_response, parse_ollama_tags_response,
    sniff_api_key_prefix, AuthInjection, CapabilityTier, ChatRequestParams, DiscoveredModelRaw,
    HttpHeaderEntry, HttpMethod, KeySniffMatch, KeySniffResult, LlmErrorCategory,
    LlmHttpRequestSpec, LlmMappedError, ModelReasoningCapability, ModelSourceGroup,
    NormalizedModelItem, ProtocolFamily, ProviderLayer, ProviderPresetSpec,
    ReasoningCapabilitySupport, ReasoningParameterStyle, TransportErrorKind,
};

use crate::HolmFfiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiProtocolFamily {
    OpenAiCompatible,
    AnthropicMessages,
    GeminiGenerateContent,
}

impl From<ProtocolFamily> for FfiProtocolFamily {
    fn from(v: ProtocolFamily) -> Self {
        match v {
            ProtocolFamily::OpenAiCompatible => Self::OpenAiCompatible,
            ProtocolFamily::AnthropicMessages => Self::AnthropicMessages,
            ProtocolFamily::GeminiGenerateContent => Self::GeminiGenerateContent,
        }
    }
}

impl From<FfiProtocolFamily> for ProtocolFamily {
    fn from(v: FfiProtocolFamily) -> Self {
        match v {
            FfiProtocolFamily::OpenAiCompatible => Self::OpenAiCompatible,
            FfiProtocolFamily::AnthropicMessages => Self::AnthropicMessages,
            FfiProtocolFamily::GeminiGenerateContent => Self::GeminiGenerateContent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCapabilityTier {
    Fast,
    Balanced,
    Reasoning,
}

impl From<CapabilityTier> for FfiCapabilityTier {
    fn from(v: CapabilityTier) -> Self {
        match v {
            CapabilityTier::Fast => Self::Fast,
            CapabilityTier::Balanced => Self::Balanced,
            CapabilityTier::Reasoning => Self::Reasoning,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiProviderLayer {
    LocalDiscovered,
    OfficialPreset,
    CustomGateway,
}

impl From<ProviderLayer> for FfiProviderLayer {
    fn from(v: ProviderLayer) -> Self {
        match v {
            ProviderLayer::LocalDiscovered => Self::LocalDiscovered,
            ProviderLayer::OfficialPreset => Self::OfficialPreset,
            ProviderLayer::CustomGateway => Self::CustomGateway,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCuratedModelSpec {
    pub raw_id: String,
    pub display_name: String,
    pub tier: FfiCapabilityTier,
    pub summary: String,
    pub is_default: bool,
    pub is_reasoning_model: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiProviderPreset {
    pub provider_id: String,
    pub display_name: String,
    pub layer: FfiProviderLayer,
    pub protocol_family: FfiProtocolFamily,
    pub default_base_url: String,
    pub requires_api_key: bool,
    pub env_var_name: Option<String>,
    pub api_key_help_url: Option<String>,
    pub default_model_id: String,
    pub curated_models: Vec<FfiCuratedModelSpec>,
}

impl From<ProviderPresetSpec> for FfiProviderPreset {
    fn from(v: ProviderPresetSpec) -> Self {
        Self {
            provider_id: v.provider_id,
            display_name: v.display_name,
            layer: v.layer.into(),
            protocol_family: v.protocol_family.into(),
            default_base_url: v.default_base_url,
            requires_api_key: v.requires_api_key,
            env_var_name: v.env_var_name,
            api_key_help_url: v.api_key_help_url,
            default_model_id: v.default_model_id,
            curated_models: v
                .curated_models
                .into_iter()
                .map(|m| FfiCuratedModelSpec {
                    raw_id: m.raw_id,
                    display_name: m.display_name,
                    tier: m.tier.into(),
                    summary: m.summary,
                    is_default: m.is_default,
                    is_reasoning_model: m.is_reasoning_model,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiKeySniffMatch {
    Empty,
    Exact { provider_id: String },
    Ambiguous { candidate_provider_ids: Vec<String> },
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiKeySniffResult {
    pub match_kind: FfiKeySniffMatch,
    pub masked_preview: String,
}

impl From<KeySniffResult> for FfiKeySniffResult {
    fn from(v: KeySniffResult) -> Self {
        Self {
            match_kind: match v.match_kind {
                KeySniffMatch::Empty => FfiKeySniffMatch::Empty,
                KeySniffMatch::Exact { provider_id } => FfiKeySniffMatch::Exact { provider_id },
                KeySniffMatch::Ambiguous {
                    candidate_provider_ids,
                } => FfiKeySniffMatch::Ambiguous {
                    candidate_provider_ids,
                },
                KeySniffMatch::Unknown => FfiKeySniffMatch::Unknown,
            },
            masked_preview: v.masked_preview,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAuthInjection {
    None,
    BearerAuthorization,
    XApiKey,
    XGoogApiKey,
}

impl From<AuthInjection> for FfiAuthInjection {
    fn from(v: AuthInjection) -> Self {
        match v {
            AuthInjection::None => Self::None,
            AuthInjection::BearerAuthorization => Self::BearerAuthorization,
            AuthInjection::XApiKey => Self::XApiKey,
            AuthInjection::XGoogApiKey => Self::XGoogApiKey,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHttpMethod {
    Get,
    Post,
}

impl From<HttpMethod> for FfiHttpMethod {
    fn from(v: HttpMethod) -> Self {
        match v {
            HttpMethod::Get => Self::Get,
            HttpMethod::Post => Self::Post,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHttpHeaderEntry {
    pub name: String,
    pub value: String,
}

impl From<HttpHeaderEntry> for FfiHttpHeaderEntry {
    fn from(v: HttpHeaderEntry) -> Self {
        Self {
            name: v.name,
            value: v.value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLlmHttpRequestSpec {
    pub method: FfiHttpMethod,
    pub url: String,
    pub headers: Vec<FfiHttpHeaderEntry>,
    pub auth_injection: FfiAuthInjection,
    pub body_json: Option<String>,
    pub timeout_secs: u32,
}

impl From<LlmHttpRequestSpec> for FfiLlmHttpRequestSpec {
    fn from(v: LlmHttpRequestSpec) -> Self {
        Self {
            method: v.method.into(),
            url: v.url,
            headers: v.headers.into_iter().map(Into::into).collect(),
            auth_injection: v.auth_injection.into(),
            body_json: v.body_json,
            timeout_secs: v.timeout_secs,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiChatRequestParams {
    pub protocol: FfiProtocolFamily,
    pub base_url: String,
    pub model_id: String,
    pub system_prompt: String,
    pub user_prompt: String,
    pub temperature: f64,
    pub max_tokens: Option<u32>,
    pub timeout_secs: u32,
    pub has_api_key: bool,
    pub is_probe: bool,
    pub is_reasoning_model: Option<bool>,
}

impl From<FfiChatRequestParams> for ChatRequestParams {
    fn from(v: FfiChatRequestParams) -> Self {
        Self {
            protocol: v.protocol.into(),
            base_url: v.base_url,
            model_id: v.model_id,
            system_prompt: v.system_prompt,
            user_prompt: v.user_prompt,
            temperature: v.temperature,
            max_tokens: v.max_tokens,
            timeout_secs: v.timeout_secs,
            has_api_key: v.has_api_key,
            is_probe: v.is_probe,
            is_reasoning_model: v.is_reasoning_model,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiReasoningCapabilitySupport {
    ExplicitLevels,
    BooleanToggle,
    UnsupportedOrOmitted,
}

impl From<ReasoningCapabilitySupport> for FfiReasoningCapabilitySupport {
    fn from(v: ReasoningCapabilitySupport) -> Self {
        match v {
            ReasoningCapabilitySupport::ExplicitLevels => Self::ExplicitLevels,
            ReasoningCapabilitySupport::BooleanToggle => Self::BooleanToggle,
            ReasoningCapabilitySupport::UnsupportedOrOmitted => Self::UnsupportedOrOmitted,
        }
    }
}

impl From<FfiReasoningCapabilitySupport> for ReasoningCapabilitySupport {
    fn from(v: FfiReasoningCapabilitySupport) -> Self {
        match v {
            FfiReasoningCapabilitySupport::ExplicitLevels => Self::ExplicitLevels,
            FfiReasoningCapabilitySupport::BooleanToggle => Self::BooleanToggle,
            FfiReasoningCapabilitySupport::UnsupportedOrOmitted => Self::UnsupportedOrOmitted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiReasoningParameterStyle {
    None,
    OpenAiReasoningEffort,
    OpenAiNestedReasoning,
    AnthropicOutputConfigEffort,
    AnthropicThinking,
    GeminiThinkingLevel,
    GeminiThinkingBudget,
    OllamaThink,
}

impl From<ReasoningParameterStyle> for FfiReasoningParameterStyle {
    fn from(v: ReasoningParameterStyle) -> Self {
        match v {
            ReasoningParameterStyle::None => Self::None,
            ReasoningParameterStyle::OpenAiReasoningEffort => Self::OpenAiReasoningEffort,
            ReasoningParameterStyle::OpenAiNestedReasoning => Self::OpenAiNestedReasoning,
            ReasoningParameterStyle::AnthropicOutputConfigEffort => {
                Self::AnthropicOutputConfigEffort
            }
            ReasoningParameterStyle::AnthropicThinking => Self::AnthropicThinking,
            ReasoningParameterStyle::GeminiThinkingLevel => Self::GeminiThinkingLevel,
            ReasoningParameterStyle::GeminiThinkingBudget => Self::GeminiThinkingBudget,
            ReasoningParameterStyle::OllamaThink => Self::OllamaThink,
        }
    }
}

impl From<FfiReasoningParameterStyle> for ReasoningParameterStyle {
    fn from(v: FfiReasoningParameterStyle) -> Self {
        match v {
            FfiReasoningParameterStyle::None => Self::None,
            FfiReasoningParameterStyle::OpenAiReasoningEffort => Self::OpenAiReasoningEffort,
            FfiReasoningParameterStyle::OpenAiNestedReasoning => Self::OpenAiNestedReasoning,
            FfiReasoningParameterStyle::AnthropicOutputConfigEffort => {
                Self::AnthropicOutputConfigEffort
            }
            FfiReasoningParameterStyle::AnthropicThinking => Self::AnthropicThinking,
            FfiReasoningParameterStyle::GeminiThinkingLevel => Self::GeminiThinkingLevel,
            FfiReasoningParameterStyle::GeminiThinkingBudget => Self::GeminiThinkingBudget,
            FfiReasoningParameterStyle::OllamaThink => Self::OllamaThink,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiModelReasoningCapability {
    pub support: FfiReasoningCapabilitySupport,
    pub available_levels: Vec<String>,
    pub default_level: Option<String>,
    pub parameter_style: FfiReasoningParameterStyle,
    pub budget_min: Option<u32>,
    pub budget_max: Option<u32>,
}

impl From<ModelReasoningCapability> for FfiModelReasoningCapability {
    fn from(v: ModelReasoningCapability) -> Self {
        Self {
            support: v.support.into(),
            available_levels: v.available_levels,
            default_level: v.default_level,
            parameter_style: v.parameter_style.into(),
            budget_min: v.budget_min,
            budget_max: v.budget_max,
        }
    }
}

impl From<FfiModelReasoningCapability> for ModelReasoningCapability {
    fn from(v: FfiModelReasoningCapability) -> Self {
        Self {
            support: v.support.into(),
            available_levels: v.available_levels,
            default_level: v.default_level,
            parameter_style: v.parameter_style.into(),
            budget_min: v.budget_min,
            budget_max: v.budget_max,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiscoveredModelRaw {
    pub raw_id: String,
    pub display_hint: Option<String>,
    pub owned_by: Option<String>,
    pub parameter_size: Option<String>,
    pub reasoning_capability: Option<FfiModelReasoningCapability>,
}

impl From<DiscoveredModelRaw> for FfiDiscoveredModelRaw {
    fn from(v: DiscoveredModelRaw) -> Self {
        Self {
            raw_id: v.raw_id,
            display_hint: v.display_hint,
            owned_by: v.owned_by,
            parameter_size: v.parameter_size,
            reasoning_capability: v.reasoning_capability.map(Into::into),
        }
    }
}

impl From<FfiDiscoveredModelRaw> for DiscoveredModelRaw {
    fn from(v: FfiDiscoveredModelRaw) -> Self {
        Self {
            raw_id: v.raw_id,
            display_hint: v.display_hint,
            owned_by: v.owned_by,
            parameter_size: v.parameter_size,
            reasoning_capability: v.reasoning_capability.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiModelSourceGroup {
    LocalRunning,
    CuratedRecommended,
    RemoteAvailable,
    CustomManual,
}

impl From<ModelSourceGroup> for FfiModelSourceGroup {
    fn from(v: ModelSourceGroup) -> Self {
        match v {
            ModelSourceGroup::LocalRunning => Self::LocalRunning,
            ModelSourceGroup::CuratedRecommended => Self::CuratedRecommended,
            ModelSourceGroup::RemoteAvailable => Self::RemoteAvailable,
            ModelSourceGroup::CustomManual => Self::CustomManual,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiNormalizedModelItem {
    pub raw_id: String,
    pub display_name: String,
    pub provider_tag: Option<String>,
    pub tier: FfiCapabilityTier,
    pub source_group: FfiModelSourceGroup,
    pub is_recommended: bool,
    pub subtitle: Option<String>,
    pub reasoning_capability: Option<FfiModelReasoningCapability>,
}

impl From<NormalizedModelItem> for FfiNormalizedModelItem {
    fn from(v: NormalizedModelItem) -> Self {
        Self {
            raw_id: v.raw_id,
            display_name: v.display_name,
            provider_tag: v.provider_tag,
            tier: v.tier.into(),
            source_group: v.source_group.into(),
            is_recommended: v.is_recommended,
            subtitle: v.subtitle,
            reasoning_capability: v.reasoning_capability.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCleanedModelName {
    pub display_name: String,
    pub provider_tag: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTransportErrorKind {
    None,
    TimedOut,
    CannotConnect,
    NetworkOffline,
    TlsFailure,
    AppTransportSecurity,
    Cancelled,
    Other,
}

impl From<FfiTransportErrorKind> for TransportErrorKind {
    fn from(v: FfiTransportErrorKind) -> Self {
        match v {
            FfiTransportErrorKind::None => Self::None,
            FfiTransportErrorKind::TimedOut => Self::TimedOut,
            FfiTransportErrorKind::CannotConnect => Self::CannotConnect,
            FfiTransportErrorKind::NetworkOffline => Self::NetworkOffline,
            FfiTransportErrorKind::TlsFailure => Self::TlsFailure,
            FfiTransportErrorKind::AppTransportSecurity => Self::AppTransportSecurity,
            FfiTransportErrorKind::Cancelled => Self::Cancelled,
            FfiTransportErrorKind::Other => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiLlmErrorCategory {
    MissingCredentials,
    InvalidApiKey,
    PermissionDenied,
    InsufficientQuota,
    RateLimited,
    ModelOrEndpointNotFound,
    BadRequestOrUnsupportedModel,
    Timeout,
    NetworkUnreachable,
    TlsError,
    ServerOverloaded,
    InvalidResponse,
    Cancelled,
}

impl From<LlmErrorCategory> for FfiLlmErrorCategory {
    fn from(v: LlmErrorCategory) -> Self {
        match v {
            LlmErrorCategory::MissingCredentials => Self::MissingCredentials,
            LlmErrorCategory::InvalidApiKey => Self::InvalidApiKey,
            LlmErrorCategory::PermissionDenied => Self::PermissionDenied,
            LlmErrorCategory::InsufficientQuota => Self::InsufficientQuota,
            LlmErrorCategory::RateLimited => Self::RateLimited,
            LlmErrorCategory::ModelOrEndpointNotFound => Self::ModelOrEndpointNotFound,
            LlmErrorCategory::BadRequestOrUnsupportedModel => Self::BadRequestOrUnsupportedModel,
            LlmErrorCategory::Timeout => Self::Timeout,
            LlmErrorCategory::NetworkUnreachable => Self::NetworkUnreachable,
            LlmErrorCategory::TlsError => Self::TlsError,
            LlmErrorCategory::ServerOverloaded => Self::ServerOverloaded,
            LlmErrorCategory::InvalidResponse => Self::InvalidResponse,
            LlmErrorCategory::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLlmMappedError {
    pub category: FfiLlmErrorCategory,
    pub http_status: Option<u16>,
    pub title: String,
    pub message: String,
    pub actionable_hint: String,
    pub retryable: bool,
}

impl From<LlmMappedError> for FfiLlmMappedError {
    fn from(v: LlmMappedError) -> Self {
        Self {
            category: v.category.into(),
            http_status: v.http_status,
            title: v.title,
            message: v.message,
            actionable_hint: v.actionable_hint,
            retryable: v.retryable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiChatParseOutcome {
    Parsed { content: String },
    Failed { error: FfiLlmMappedError },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiModelsParseOutcome {
    Parsed { models: Vec<FfiDiscoveredModelRaw> },
    Failed { error: FfiLlmMappedError },
}

#[uniffi::export]
pub fn hub_list_presets() -> Vec<FfiProviderPreset> {
    list_provider_presets()
        .into_iter()
        .map(Into::into)
        .collect()
}

#[uniffi::export]
pub fn hub_sniff_api_key(raw_key: String) -> FfiKeySniffResult {
    sniff_api_key_prefix(&raw_key).into()
}

#[uniffi::export]
pub fn hub_mask_api_key(raw_key: String) -> String {
    mask_api_key(&raw_key)
}

#[uniffi::export]
pub fn hub_normalize_base_url(raw_url: String) -> Result<String, HolmFfiError> {
    Ok(normalize_base_url(&raw_url)?)
}

#[uniffi::export]
pub fn hub_build_chat_request(
    params: FfiChatRequestParams,
) -> Result<FfiLlmHttpRequestSpec, HolmFfiError> {
    let core_params: ChatRequestParams = params.into();
    Ok(build_chat_request(&core_params)?.into())
}

#[uniffi::export]
pub fn hub_build_probe_request(
    protocol: FfiProtocolFamily,
    base_url: String,
    model_id: String,
    has_api_key: bool,
    is_reasoning_model: Option<bool>,
) -> Result<FfiLlmHttpRequestSpec, HolmFfiError> {
    Ok(build_probe_request(
        protocol.into(),
        &base_url,
        &model_id,
        has_api_key,
        is_reasoning_model,
    )?
    .into())
}

#[uniffi::export]
pub fn hub_build_models_request(
    protocol: FfiProtocolFamily,
    base_url: String,
    has_api_key: bool,
) -> Result<FfiLlmHttpRequestSpec, HolmFfiError> {
    Ok(build_models_request(protocol.into(), &base_url, has_api_key)?.into())
}

#[uniffi::export]
pub fn hub_parse_chat_response(
    protocol: FfiProtocolFamily,
    raw_body: String,
) -> FfiChatParseOutcome {
    match parse_chat_response(protocol.into(), &raw_body) {
        Ok(content) => FfiChatParseOutcome::Parsed { content },
        Err(err) => FfiChatParseOutcome::Failed { error: err.into() },
    }
}

#[uniffi::export]
pub fn hub_parse_models_response(
    protocol: FfiProtocolFamily,
    raw_body: String,
) -> FfiModelsParseOutcome {
    match parse_models_response(protocol.into(), &raw_body) {
        Ok(models) => FfiModelsParseOutcome::Parsed {
            models: models.into_iter().map(Into::into).collect(),
        },
        Err(err) => FfiModelsParseOutcome::Failed { error: err.into() },
    }
}

#[uniffi::export]
pub fn hub_parse_ollama_tags(raw_body: String) -> FfiModelsParseOutcome {
    match parse_ollama_tags_response(&raw_body) {
        Ok(models) => FfiModelsParseOutcome::Parsed {
            models: models.into_iter().map(Into::into).collect(),
        },
        Err(err) => FfiModelsParseOutcome::Failed { error: err.into() },
    }
}

#[uniffi::export]
pub fn hub_clean_model_name(raw_id: String, display_hint: Option<String>) -> FfiCleanedModelName {
    let (display_name, provider_tag) = clean_display_model_name(&raw_id, display_hint.as_deref());
    FfiCleanedModelName {
        display_name,
        provider_tag,
    }
}

#[uniffi::export]
pub fn hub_merge_and_filter_models(
    provider_id: String,
    remote_models: Option<Vec<FfiDiscoveredModelRaw>>,
    selected_model_id: Option<String>,
    search_query: String,
) -> Vec<FfiNormalizedModelItem> {
    let converted_remote: Option<Vec<DiscoveredModelRaw>> =
        remote_models.map(|list| list.into_iter().map(Into::into).collect());
    merge_and_filter_models(
        &provider_id,
        converted_remote.as_deref(),
        selected_model_id.as_deref(),
        &search_query,
    )
    .into_iter()
    .map(Into::into)
    .collect()
}

#[uniffi::export]
pub fn hub_map_llm_error(
    protocol: FfiProtocolFamily,
    http_status: Option<u16>,
    raw_body: String,
    transport_kind: FfiTransportErrorKind,
) -> FfiLlmMappedError {
    map_llm_error(
        protocol.into(),
        http_status,
        &raw_body,
        transport_kind.into(),
    )
    .into()
}

// =============================================================================
// v0.5.0 HolmAgentCore multi-turn, tool-calling, SSE & multimodal codecs
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAgentMessageRole {
    System,
    User,
    Assistant,
    Tool,
}

impl From<FfiAgentMessageRole> for holm_model_hub::AgentMessageRole {
    fn from(v: FfiAgentMessageRole) -> Self {
        match v {
            FfiAgentMessageRole::System => Self::System,
            FfiAgentMessageRole::User => Self::User,
            FfiAgentMessageRole::Assistant => Self::Assistant,
            FfiAgentMessageRole::Tool => Self::Tool,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentToolCall {
    pub id: String,
    pub name: String,
    pub args_json: String,
}

impl From<FfiAgentToolCall> for holm_model_hub::AgentToolCall {
    fn from(v: FfiAgentToolCall) -> Self {
        Self {
            id: v.id,
            name: v.name,
            args_json: v.args_json,
        }
    }
}

impl From<holm_model_hub::AgentToolCall> for FfiAgentToolCall {
    fn from(v: holm_model_hub::AgentToolCall) -> Self {
        Self {
            id: v.id,
            name: v.name,
            args_json: v.args_json,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentChatMessage {
    pub role: FfiAgentMessageRole,
    pub content_text: String,
    pub tool_calls: Vec<FfiAgentToolCall>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub image_data_url: Option<String>,
}

impl From<FfiAgentChatMessage> for holm_model_hub::AgentChatMessage {
    fn from(v: FfiAgentChatMessage) -> Self {
        Self {
            role: v.role.into(),
            content_text: v.content_text,
            tool_calls: v.tool_calls.into_iter().map(Into::into).collect(),
            tool_call_id: v.tool_call_id,
            tool_name: v.tool_name,
            image_data_url: v.image_data_url,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiAgentChatRequestParams {
    pub protocol: FfiProtocolFamily,
    pub base_url: String,
    pub model_id: String,
    pub system_prompt: String,
    pub messages: Vec<FfiAgentChatMessage>,
    pub tools_json: Option<String>,
    pub stream: bool,
    pub temperature: f64,
    pub max_tokens: Option<u32>,
    pub timeout_secs: u32,
    pub has_api_key: bool,
    pub is_reasoning_model: Option<bool>,
    pub reasoning_effort: Option<String>,
    pub reasoning_style: Option<FfiReasoningParameterStyle>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentChatResponse {
    pub text: String,
    pub tool_calls: Vec<FfiAgentToolCall>,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentSseChunk {
    pub text_delta: String,
    pub tool_call_deltas: Vec<FfiAgentToolCall>,
    pub done: bool,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAgentChatParseOutcome {
    Parsed { response: FfiAgentChatResponse },
    Failed { error: FfiLlmMappedError },
}

#[uniffi::export]
pub fn hub_build_agent_chat_request(
    params: FfiAgentChatRequestParams,
) -> Result<FfiLlmHttpRequestSpec, HolmFfiError> {
    let inner = holm_model_hub::AgentChatRequestParams {
        protocol: params.protocol.into(),
        base_url: params.base_url,
        model_id: params.model_id,
        system_prompt: params.system_prompt,
        messages: params.messages.into_iter().map(Into::into).collect(),
        tools_json: params.tools_json,
        stream: params.stream,
        temperature: params.temperature,
        max_tokens: params.max_tokens,
        timeout_secs: params.timeout_secs,
        has_api_key: params.has_api_key,
        is_reasoning_model: params.is_reasoning_model,
        reasoning_effort: params.reasoning_effort,
        reasoning_style: params.reasoning_style.map(Into::into),
    };
    holm_model_hub::build_agent_chat_request(&inner)
        .map(Into::into)
        .map_err(|e| HolmFfiError::InvalidInput {
            message: e.to_string(),
        })
}

#[uniffi::export]
pub fn hub_parse_agent_chat_response(
    protocol: FfiProtocolFamily,
    raw_body: String,
) -> FfiAgentChatParseOutcome {
    match holm_model_hub::parse_agent_chat_response(protocol.into(), &raw_body) {
        Ok(resp) => FfiAgentChatParseOutcome::Parsed {
            response: FfiAgentChatResponse {
                text: resp.text,
                tool_calls: resp.tool_calls.into_iter().map(Into::into).collect(),
                finish_reason: resp.finish_reason,
            },
        },
        Err(err) => FfiAgentChatParseOutcome::Failed { error: err.into() },
    }
}

#[uniffi::export]
pub fn hub_parse_agent_sse_chunk(
    protocol: FfiProtocolFamily,
    data_line: String,
) -> FfiAgentSseChunk {
    let chunk = holm_model_hub::parse_agent_sse_chunk(protocol.into(), &data_line);
    FfiAgentSseChunk {
        text_delta: chunk.text_delta,
        tool_call_deltas: chunk.tool_call_deltas.into_iter().map(Into::into).collect(),
        done: chunk.done,
        finish_reason: chunk.finish_reason,
    }
}

#[uniffi::export]
pub fn hub_should_fallback_to_json_protocol(http_status: Option<u16>, raw_body: String) -> bool {
    holm_model_hub::should_fallback_to_json_protocol(http_status, &raw_body)
}

#[uniffi::export]
pub fn hub_should_strip_images_on_error(http_status: Option<u16>, raw_body: String) -> bool {
    holm_model_hub::should_strip_images_on_error(http_status, &raw_body)
}

#[uniffi::export]
pub fn hub_parse_ollama_show_capability(raw_body: String) -> Option<FfiModelReasoningCapability> {
    holm_model_hub::parse_ollama_show_capability(&raw_body).map(Into::into)
}

#[uniffi::export]
pub fn hub_should_strip_reasoning_on_error(http_status: Option<u16>, raw_body: String) -> bool {
    holm_model_hub::should_strip_reasoning_on_error(http_status, &raw_body)
}
