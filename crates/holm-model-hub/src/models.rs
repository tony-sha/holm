use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::presets::{get_provider_preset, CapabilityTier};

/// Vendor-declared reasoning/thinking metadata support state (100% metadata-driven, zero model-name guessing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningCapabilitySupport {
    /// Provider metadata explicitly returned an array of allowed reasoning effort/thinking levels (State 1).
    ExplicitLevels,
    /// Provider metadata explicitly declared support for reasoning/thinking parameters without an enum list (State 2).
    BooleanToggle,
    /// Provider `/models` omitted any reasoning capability fields (State 3).
    UnsupportedOrOmitted,
}

/// Wire parameter format declared by the provider metadata for sending reasoning effort/thinking settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningParameterStyle {
    None,
    /// OpenAI `/chat/completions` top-level `reasoning_effort: "<level>"`.
    OpenAiReasoningEffort,
    /// OpenAI-compatible aggregator nested `reasoning: { "effort": "<level>" }`.
    OpenAiNestedReasoning,
    /// Anthropic `/v1/messages` `output_config: { "effort": "<level>" }`.
    AnthropicOutputConfigEffort,
    /// Anthropic `/v1/messages` `thinking: { "type": "enabled" | "disabled", ... }`.
    AnthropicThinking,
    /// Gemini `generationConfig.thinkingConfig.thinkingLevel`.
    GeminiThinkingLevel,
    /// Gemini `generationConfig.thinkingConfig.thinkingBudget`.
    GeminiThinkingBudget,
    /// Ollama OpenAI-compatible `think: true | false` or explicit `reasoning_effort`.
    OllamaThink,
}

/// Vendor-discovered reasoning capability metadata attached to a model item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelReasoningCapability {
    pub support: ReasoningCapabilitySupport,
    /// Deduplicated vendor-original wire tokens preserving vendor order.
    #[serde(default)]
    pub available_levels: Vec<String>,
    /// Vendor-declared default level, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_level: Option<String>,
    pub parameter_style: ReasoningParameterStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_max: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModelRaw {
    pub raw_id: String,
    pub display_hint: Option<String>,
    pub owned_by: Option<String>,
    pub parameter_size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_capability: Option<ModelReasoningCapability>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelSourceGroup {
    LocalRunning,
    CuratedRecommended,
    RemoteAvailable,
    CustomManual,
}

impl ModelSourceGroup {
    fn sort_rank(self) -> u8 {
        match self {
            Self::LocalRunning => 0,
            Self::CuratedRecommended => 1,
            Self::RemoteAvailable => 2,
            Self::CustomManual => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedModelItem {
    pub raw_id: String,
    pub display_name: String,
    pub provider_tag: Option<String>,
    pub tier: CapabilityTier,
    pub source_group: ModelSourceGroup,
    pub is_recommended: bool,
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_capability: Option<ModelReasoningCapability>,
}

fn strip_known_path_prefixes(input: &str) -> (&str, Option<String>) {
    let mut s = input.trim();

    if let Some(rest) = s.strip_prefix("models/") {
        s = rest;
    } else if s.starts_with("accounts/") || s.starts_with("publishers/") {
        if let Some(idx) = s.find("/models/") {
            s = &s[idx + "/models/".len()..];
        }
    }

    if let Some((tag, rest)) = s.split_once('/') {
        let tag = tag.trim();
        let rest = rest.trim();
        if !tag.is_empty() && !rest.is_empty() {
            let rest = rest.strip_prefix("models/").unwrap_or(rest);
            return (rest, Some(tag.to_string()));
        }
    }

    (s, None)
}

fn is_n_digits(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit())
}

fn strip_snapshot_suffixes(mut s: &str) -> &str {
    loop {
        let prev = s;
        if let Some(stem) = s.strip_suffix("-latest") {
            if !stem.is_empty() {
                s = stem;
                continue;
            }
        }
        if let Some(stem) = s.strip_suffix(":latest") {
            if !stem.is_empty() {
                s = stem;
                continue;
            }
        }
        // @YYYYMMDD
        if s.len() > 9 {
            let split_at = s.len() - 9;
            if s.is_char_boundary(split_at) {
                let (stem, tail) = s.split_at(split_at);
                if let Some(digits) = tail.strip_prefix('@') {
                    if is_n_digits(digits, 8) && !stem.is_empty() {
                        s = stem;
                        continue;
                    }
                }
            }
        }
        // -YYYY-MM-DD
        if s.len() > 11 {
            let split_at = s.len() - 11;
            if s.is_char_boundary(split_at) {
                let (stem, tail) = s.split_at(split_at);
                if let Some(date) = tail.strip_prefix('-') {
                    let bytes = date.as_bytes();
                    if bytes.len() == 10
                        && bytes[4] == b'-'
                        && bytes[7] == b'-'
                        && is_n_digits(&date[0..4], 4)
                        && is_n_digits(&date[5..7], 2)
                        && is_n_digits(&date[8..10], 2)
                        && !stem.is_empty()
                    {
                        s = stem;
                        continue;
                    }
                }
            }
        }
        // -YYYYMMDD
        if s.len() > 9 {
            let split_at = s.len() - 9;
            if s.is_char_boundary(split_at) {
                let (stem, tail) = s.split_at(split_at);
                if let Some(digits) = tail.strip_prefix('-') {
                    if is_n_digits(digits, 8) && !stem.is_empty() {
                        s = stem;
                        continue;
                    }
                }
            }
        }
        if s == prev {
            break;
        }
    }
    s
}

fn format_model_token(token: &str) -> String {
    let lower = token.to_ascii_lowercase();
    match lower.as_str() {
        "gpt" => "GPT".to_string(),
        "deepseek" => "DeepSeek".to_string(),
        "openai" => "OpenAI".to_string(),
        "qwq" => "QwQ".to_string(),
        "qwen" => "Qwen".to_string(),
        "llm" => "LLM".to_string(),
        "vl" => "VL".to_string(),
        "r1" => "R1".to_string(),
        _ => {
            let mut chars = token.chars();
            let Some(first) = chars.next() else {
                return String::new();
            };
            if first.is_ascii_digit() {
                token.to_string()
            } else {
                let mut out = String::new();
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
                out
            }
        }
    }
}

fn format_slug_display_name(slug: &str) -> String {
    let tokens: Vec<&str> = slug.split(['-', '_']).filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return slug.to_string();
    }

    let mut out = String::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let formatted = format_model_token(tok);
        if idx == 0 {
            out.push_str(&formatted);
        } else if idx == 1
            && tokens[0].eq_ignore_ascii_case("gpt")
            && tok.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            out.push('-');
            out.push_str(&formatted);
        } else {
            out.push(' ');
            out.push_str(&formatted);
        }
    }
    out
}

/// Cleans a raw model identifier into `(display_name, provider_tag)`.
///
/// Strips redundant registry prefixes (`models/`, `accounts/*/models/`, `publishers/*/models/`),
/// preserves short vendor prefixes (e.g. `anthropic/claude-sonnet-4` -> `provider_tag: Some("anthropic")`),
/// strips snapshot date/latest suffixes from `display_name` while leaving `raw_id` intact for API calls.
pub fn clean_display_model_name(
    raw_id: &str,
    display_hint: Option<&str>,
) -> (String, Option<String>) {
    let (stripped, provider_tag) = strip_known_path_prefixes(raw_id);

    if let Some(hint) = display_hint.map(str::trim).filter(|h| !h.is_empty()) {
        let has_uppercase = hint.bytes().any(|b| b.is_ascii_uppercase());
        let looks_like_slug = hint.contains('/')
            || hint.eq_ignore_ascii_case(raw_id.trim())
            || (hint.contains('-') && !hint.contains(' ') && !has_uppercase);
        if !looks_like_slug {
            let cleaned_hint = strip_snapshot_suffixes(hint);
            return (cleaned_hint.to_string(), provider_tag);
        }
    }

    let without_snapshot = strip_snapshot_suffixes(stripped);
    let display_name = if without_snapshot.is_empty() {
        raw_id.trim().to_string()
    } else {
        format_slug_display_name(without_snapshot)
    };
    (display_name, provider_tag)
}

/// Infers a `CapabilityTier` using word-boundary tokens with `Fast` taking precedence over `Reasoning`.
pub fn infer_capability_tier(raw_id: &str) -> CapabilityTier {
    let lower = raw_id.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(['-', '_', '/', ':', '.'])
        .filter(|t| !t.is_empty())
        .collect();

    const FAST_TOKENS: &[&str] = &[
        "mini", "flash", "haiku", "turbo", "lite", "nano", "7b", "8b", "3b", "4b",
    ];
    if tokens.iter().any(|t| FAST_TOKENS.contains(t)) {
        return CapabilityTier::Fast;
    }

    const REASONING_TOKENS: &[&str] = &[
        "o1", "o3", "o4", "r1", "reasoner", "thinking", "opus", "qwq", "pro",
    ];
    if tokens.iter().any(|t| REASONING_TOKENS.contains(t)) {
        return CapabilityTier::Reasoning;
    }

    CapabilityTier::Balanced
}

/// Merges curated preset metadata with discovered remote/local models, preserves an out-of-list
/// selected model as `CustomManual`, sorts groups, and filters by whitespace-separated AND terms.
pub fn merge_and_filter_models(
    provider_id: &str,
    remote_models: Option<&[DiscoveredModelRaw]>,
    selected_model_id: Option<&str>,
    search_query: &str,
) -> Vec<NormalizedModelItem> {
    let preset = get_provider_preset(provider_id);
    let is_local = crate::presets::is_local_provider_id(provider_id);
    let curated_map: HashMap<&str, _> = preset
        .as_ref()
        .map(|p| {
            p.curated_models
                .iter()
                .map(|c| (c.raw_id.as_str(), c))
                .collect()
        })
        .unwrap_or_default();

    let mut items = Vec::new();
    let mut seen_ids = HashSet::new();

    match remote_models {
        Some(remote) => {
            for raw in remote {
                let raw_id = raw.raw_id.trim();
                if raw_id.is_empty() || !seen_ids.insert(raw_id.to_string()) {
                    continue;
                }

                let (cleaned_name, provider_tag) =
                    clean_display_model_name(raw_id, raw.display_hint.as_deref());

                if let Some(curated) = curated_map.get(raw_id) {
                    items.push(NormalizedModelItem {
                        raw_id: raw_id.to_string(),
                        display_name: curated.display_name.clone(),
                        provider_tag,
                        tier: curated.tier,
                        source_group: if is_local {
                            ModelSourceGroup::LocalRunning
                        } else {
                            ModelSourceGroup::CuratedRecommended
                        },
                        is_recommended: true,
                        subtitle: Some(curated.summary.clone()),
                        reasoning_capability: raw.reasoning_capability.clone(),
                    });
                } else {
                    items.push(NormalizedModelItem {
                        raw_id: raw_id.to_string(),
                        display_name: cleaned_name,
                        provider_tag,
                        tier: infer_capability_tier(raw_id),
                        source_group: if is_local {
                            ModelSourceGroup::LocalRunning
                        } else {
                            ModelSourceGroup::RemoteAvailable
                        },
                        is_recommended: false,
                        subtitle: raw.parameter_size.clone().or_else(|| raw.owned_by.clone()),
                        reasoning_capability: raw.reasoning_capability.clone(),
                    });
                }
            }
        }
        None => {
            if let Some(p) = &preset {
                for curated in &p.curated_models {
                    if seen_ids.insert(curated.raw_id.clone()) {
                        let (_, provider_tag) = clean_display_model_name(&curated.raw_id, None);
                        items.push(NormalizedModelItem {
                            raw_id: curated.raw_id.clone(),
                            display_name: curated.display_name.clone(),
                            provider_tag,
                            tier: curated.tier,
                            source_group: ModelSourceGroup::CuratedRecommended,
                            is_recommended: true,
                            subtitle: Some(curated.summary.clone()),
                            reasoning_capability: None,
                        });
                    }
                }
            }
        }
    }

    if let Some(selected) = selected_model_id.map(str::trim).filter(|s| !s.is_empty()) {
        if !seen_ids.contains(selected) {
            let (cleaned_name, provider_tag) = clean_display_model_name(selected, None);
            let tier = curated_map
                .get(selected)
                .map(|c| c.tier)
                .unwrap_or_else(|| infer_capability_tier(selected));
            items.push(NormalizedModelItem {
                raw_id: selected.to_string(),
                display_name: cleaned_name,
                provider_tag,
                tier,
                source_group: ModelSourceGroup::CustomManual,
                is_recommended: false,
                subtitle: Some("当前已选自定义模型".to_string()),
                reasoning_capability: None,
            });
        }
    }

    items.sort_by_key(|item| item.source_group.sort_rank());

    let terms: Vec<String> = search_query
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    if terms.is_empty() {
        return items;
    }

    let provider_lower = provider_id.to_ascii_lowercase();
    items
        .into_iter()
        .filter(|item| {
            let raw_lower = item.raw_id.to_ascii_lowercase();
            let display_lower = item.display_name.to_ascii_lowercase();
            let tag_lower = item
                .provider_tag
                .as_deref()
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();

            let subtitle_lower = item
                .subtitle
                .as_deref()
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();

            terms.iter().all(|term| {
                raw_lower.contains(term)
                    || display_lower.contains(term)
                    || provider_lower.contains(term)
                    || tag_lower.contains(term)
                    || subtitle_lower.contains(term)
            })
        })
        .collect()
}
