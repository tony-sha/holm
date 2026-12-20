//! Eval-side protocol naming and model-family heuristics (`§1.3.5`).
//!
//! `holm_model_hub::ProtocolFamily` serializes as PascalCase and must not be changed, so the
//! model matrix uses this crate-local, `snake_case` [`EvalProtocol`] that maps onto it.

use holm_model_hub::ProtocolFamily;
use serde::{Deserialize, Serialize};

/// Wire protocol selector used in `model_matrix.json` (`snake_case`, with common aliases).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvalProtocol {
    #[serde(alias = "openai_compatible", alias = "openai", alias = "open_ai")]
    OpenAiCompatible,
    #[serde(alias = "anthropic", alias = "anthropic_message")]
    AnthropicMessages,
    #[serde(alias = "gemini", alias = "gemini_generate", alias = "google_gemini")]
    GeminiGenerateContent,
}

impl EvalProtocol {
    /// Canonical `snake_case` name (as written back into reports).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiCompatible => "open_ai_compatible",
            Self::AnthropicMessages => "anthropic_messages",
            Self::GeminiGenerateContent => "gemini_generate_content",
        }
    }

    /// Parses a CLI / config string (accepts the same aliases as the JSON form).
    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        serde_json::from_value(serde_json::Value::String(normalized)).ok()
    }
}

impl From<EvalProtocol> for ProtocolFamily {
    fn from(value: EvalProtocol) -> Self {
        match value {
            EvalProtocol::OpenAiCompatible => ProtocolFamily::OpenAiCompatible,
            EvalProtocol::AnthropicMessages => ProtocolFamily::AnthropicMessages,
            EvalProtocol::GeminiGenerateContent => ProtocolFamily::GeminiGenerateContent,
        }
    }
}

impl From<ProtocolFamily> for EvalProtocol {
    fn from(value: ProtocolFamily) -> Self {
        match value {
            ProtocolFamily::OpenAiCompatible => Self::OpenAiCompatible,
            ProtocolFamily::AnthropicMessages => Self::AnthropicMessages,
            ProtocolFamily::GeminiGenerateContent => Self::GeminiGenerateContent,
        }
    }
}

/// Returns `true` for model ids that behave as "reasoning" models: no `temperature`, long
/// latency (`o1/o3/o4/gpt-5*`, `deepseek-r1/reasoner`, `qwq`, `*thinking*`, `*reasoner*`).
#[must_use]
pub fn is_reasoning_model(model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    let leaf = lower.rsplit('/').next().unwrap_or(&lower);

    if leaf.contains("thinking") || leaf.contains("reasoner") || leaf.contains("reasoning") {
        return true;
    }
    if leaf.starts_with("deepseek-r1") || leaf.starts_with("qwq") {
        return true;
    }
    let tokens: Vec<&str> = leaf
        .split(['-', '_', ':', '.'])
        .filter(|t| !t.is_empty())
        .collect();
    // Doubao Seed 2.x chat models are hybrid reasoning models: the gateway returns
    // `reasoning_content` and complex shaping prompts can spend minutes reasoning, so they
    // need the stretched call timeout (design §1.3.5). `doubao-seedream` is image generation
    // and is excluded by requiring the `seed` token to be followed by a version token.
    if tokens.len() >= 3 && tokens[0] == "doubao" && tokens[1] == "seed" {
        let is_version = tokens[2].chars().next().is_some_and(|c| c.is_ascii_digit());
        if is_version {
            return true;
        }
    }
    if tokens
        .first()
        .is_some_and(|t| matches!(*t, "o1" | "o3" | "o4"))
    {
        return true;
    }
    tokens.len() >= 2 && tokens[0] == "gpt" && tokens[1].starts_with('5')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_serde_is_snake_case_with_aliases() {
        let p: EvalProtocol = serde_json::from_str("\"open_ai_compatible\"").unwrap();
        assert_eq!(p, EvalProtocol::OpenAiCompatible);
        let p: EvalProtocol = serde_json::from_str("\"openai_compatible\"").unwrap();
        assert_eq!(p, EvalProtocol::OpenAiCompatible);
        let p: EvalProtocol = serde_json::from_str("\"anthropic_messages\"").unwrap();
        assert_eq!(p, EvalProtocol::AnthropicMessages);
        let p: EvalProtocol = serde_json::from_str("\"gemini_generate_content\"").unwrap();
        assert_eq!(p, EvalProtocol::GeminiGenerateContent);
        assert!(serde_json::from_str::<EvalProtocol>("\"OpenAiCompatible\"").is_err());
        assert_eq!(
            serde_json::to_string(&EvalProtocol::GeminiGenerateContent).unwrap(),
            "\"gemini_generate_content\""
        );
    }

    #[test]
    fn protocol_maps_onto_model_hub_family_both_ways() {
        for (eval, family) in [
            (
                EvalProtocol::OpenAiCompatible,
                ProtocolFamily::OpenAiCompatible,
            ),
            (
                EvalProtocol::AnthropicMessages,
                ProtocolFamily::AnthropicMessages,
            ),
            (
                EvalProtocol::GeminiGenerateContent,
                ProtocolFamily::GeminiGenerateContent,
            ),
        ] {
            assert_eq!(ProtocolFamily::from(eval), family);
            assert_eq!(EvalProtocol::from(family), eval);
            assert_eq!(EvalProtocol::parse(eval.as_str()), Some(eval));
        }
        assert_eq!(
            EvalProtocol::parse("OpenAI-Compatible"),
            Some(EvalProtocol::OpenAiCompatible)
        );
        assert_eq!(EvalProtocol::parse("grpc"), None);
    }

    #[test]
    fn reasoning_model_rules() {
        for id in [
            "o1",
            "o3-mini",
            "o4-mini-2025",
            "gpt-5",
            "gpt-5.1-codex",
            "openai/gpt-5-mini",
            "deepseek-r1",
            "deepseek-reasoner",
            "qwq-32b",
            "gemini-2.0-flash-thinking-exp",
            "claude-3-7-sonnet-thinking",
            "ark-connector/doubao-seed-2.2-turbo",
            "doubao-seed-2.1-lite",
        ] {
            assert!(is_reasoning_model(id), "{id} should be reasoning");
        }
        for id in [
            "gpt-4.1-mini",
            "gpt-4o",
            "claude-sonnet-4-20250514",
            "gemini-2.5-flash",
            "qwen2.5-coder:14b",
            "gpt-4.5-preview",
            "ark-connector/doubao-seedream-5.5",
        ] {
            assert!(!is_reasoning_model(id), "{id} should not be reasoning");
        }
    }
}
