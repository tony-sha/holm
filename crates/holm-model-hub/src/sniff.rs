use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeySniffMatch {
    Empty,
    Exact { provider_id: String },
    Ambiguous { candidate_provider_ids: Vec<String> },
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySniffResult {
    pub match_kind: KeySniffMatch,
    pub masked_preview: String,
}

/// Masks an API key so the middle segment is never exposed.
///
/// Keys shorter than 8 characters (after trimming) return `"***"` (or `""` if empty).
/// Keys of 8 or more characters preserve the first 3 and last 4 characters as `xxx...yyyy`.
pub fn mask_api_key(raw_key: &str) -> String {
    let trimmed = raw_key.trim();
    let count = trimmed.chars().count();
    if count == 0 {
        return String::new();
    }
    if count < 8 {
        return "***".to_string();
    }
    let prefix: String = trimmed.chars().take(3).collect();
    let suffix: String = trimmed.chars().skip(count - 4).collect();
    format!("{prefix}...{suffix}")
}

/// Infers likely provider preset(s) from the prefix of a pasted API key and returns a masked preview.
pub fn sniff_api_key_prefix(raw_key: &str) -> KeySniffResult {
    let trimmed = raw_key.trim();
    let masked_preview = mask_api_key(trimmed);
    if trimmed.is_empty() {
        return KeySniffResult {
            match_kind: KeySniffMatch::Empty,
            masked_preview,
        };
    }

    let match_kind = if trimmed.starts_with("sk-ant-") {
        KeySniffMatch::Exact {
            provider_id: "anthropic".to_string(),
        }
    } else if trimmed.starts_with("AIza") {
        KeySniffMatch::Exact {
            provider_id: "gemini".to_string(),
        }
    } else if trimmed.starts_with("sk-or-") {
        KeySniffMatch::Exact {
            provider_id: "openrouter".to_string(),
        }
    } else if trimmed.starts_with("sk-") {
        KeySniffMatch::Ambiguous {
            candidate_provider_ids: vec![
                "openai".to_string(),
                "deepseek".to_string(),
                "dashscope".to_string(),
            ],
        }
    } else {
        KeySniffMatch::Unknown
    };

    KeySniffResult {
        match_kind,
        masked_preview,
    }
}
