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
    ModelSourceGroup, NormalizedModelItem,
};
pub use presets::{
    get_provider_preset, list_provider_presets, CapabilityTier, CuratedModelSpec, ProtocolFamily,
    ProviderLayer, ProviderPresetSpec,
};
pub use protocol::{
    build_chat_request, build_models_request, build_probe_request, normalize_base_url,
    parse_chat_response, parse_models_response, parse_ollama_tags_response, AuthInjection,
    ChatRequestParams, HttpHeaderEntry, HttpMethod, HubCodecError, LlmHttpRequestSpec,
};
pub use sniff::{mask_api_key, sniff_api_key_prefix, KeySniffMatch, KeySniffResult};
