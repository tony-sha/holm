//! Purely synchronous model hub core for Holm.
//!
//! Zero `tokio`, zero `reqwest`, and zero network/filesystem IO.

pub mod diagnostics;
pub mod models;
pub mod presets;
pub mod protocol;
pub mod sniff;

pub use diagnostics::{map_llm_error, LlmErrorCategory, LlmMappedError, TransportErrorKind};
pub use models::{
    clean_display_model_name, infer_capability_tier, merge_and_filter_models, DiscoveredModelRaw,
    ModelReasoningCapability, ModelSourceGroup, NormalizedModelItem, ReasoningCapabilitySupport,
    ReasoningParameterStyle,
};
pub use presets::{
    get_provider_preset, list_provider_presets, CapabilityTier, CuratedModelSpec, ProtocolFamily,
    ProviderLayer, ProviderPresetSpec,
};
pub use protocol::{
    build_agent_chat_request, build_chat_request, build_models_request, build_probe_request,
    extract_reasoning_capability, normalize_base_url, parse_agent_chat_response,
    parse_agent_sse_chunk, parse_chat_response, parse_models_response,
    parse_ollama_show_capability, parse_ollama_tags_response, should_fallback_to_json_protocol,
    should_strip_images_on_error, should_strip_reasoning_on_error, AgentChatMessage,
    AgentChatRequestParams, AgentChatResponse, AgentMessageRole, AgentSseChunk, AgentToolCall,
    AuthInjection, ChatRequestParams, HttpHeaderEntry, HttpMethod, HubCodecError,
    LlmHttpRequestSpec,
};
pub use sniff::{mask_api_key, sniff_api_key_prefix, KeySniffMatch, KeySniffResult};
