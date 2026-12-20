//! Model matrix configuration, local Magpie gateway discovery and credential resolution (`§1.3.2`).
//!
//! API keys are only ever read from environment variables (by *name* from the matrix) and are
//! wrapped in [`SecretString`], which has no `Serialize` impl and a redacting `Debug`, so they
//! cannot end up in `report.json` / `report.md` / logs by accident.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::EvalError;
use crate::protocol::{is_reasoning_model, EvalProtocol};
use crate::transport::{decide_proxy_policy, is_sensitive_header, ProxyPolicy};

/// Default local Magpie gateway address when neither `MAGPIE_BASE_URL` nor `gateway.json` exists.
pub const MAGPIE_DEFAULT_ADDR: &str = "127.0.0.1:3425";
/// Non-secret placeholder bearer token accepted by the local Magpie gateway.
pub const MAGPIE_DEFAULT_API_KEY: &str = "magpie";
/// Status string rendered for entries skipped because their credential env var is unset.
pub const SKIPPED_MISSING_ENV: &str = "Skipped (missing env)";

/// Secret wrapper: redacted `Debug`/`Display`, intentionally **not** `Serialize`.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Exposes the secret strictly for header injection.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretString(<redacted>)")
    }
}

/// Special gateway kinds with built-in endpoint discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GatewayKind {
    /// Local Magpie gateway (`MAGPIE_BASE_URL` → `~/.config/magpie/gateway.json` → default).
    Magpie,
}

fn default_true() -> bool {
    true
}

fn default_temperature() -> f64 {
    0.1
}

/// One row of `model_matrix.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub label: String,
    pub protocol: EvalProtocol,
    /// Optional for `gateway: "magpie"` (discovered automatically).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    pub model_id: String,
    /// Name of the environment variable holding the API key (never the key itself).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    #[serde(default = "default_true")]
    pub no_proxy_loopback: bool,
    #[serde(default = "default_temperature")]
    pub temperature: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway: Option<GatewayKind>,
    /// Optional per-HTTP-call timeout override (seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u32>,
}

impl ModelEntry {
    /// Builds an ad-hoc single-model entry (CLI quick mode).
    #[must_use]
    pub fn adhoc(
        label: impl Into<String>,
        protocol: EvalProtocol,
        base_url: impl Into<String>,
        model_id: impl Into<String>,
        api_key_env: Option<String>,
    ) -> Self {
        Self {
            label: label.into(),
            protocol,
            base_url: Some(base_url.into()),
            model_id: model_id.into(),
            api_key_env,
            no_proxy_loopback: true,
            temperature: default_temperature(),
            max_tokens: None,
            custom_headers: BTreeMap::new(),
            gateway: None,
            timeout_secs: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelMatrix {
    pub models: Vec<ModelEntry>,
}

impl ModelMatrix {
    pub fn from_json_str(raw: &str) -> Result<Self, EvalError> {
        let matrix: ModelMatrix =
            serde_json::from_str(raw).map_err(|e| EvalError::parse("model matrix", e))?;
        matrix.validate()?;
        Ok(matrix)
    }

    pub fn load(path: &Path) -> Result<Self, EvalError> {
        let raw = std::fs::read_to_string(path).map_err(|e| EvalError::io(path, &e))?;
        Self::from_json_str(&raw)
    }

    /// Structural validation: non-empty unique labels, safe custom headers, sane numbers.
    pub fn validate(&self) -> Result<(), EvalError> {
        if self.models.is_empty() {
            return Err(EvalError::Config("model matrix has no models".to_string()));
        }
        let mut seen = BTreeSet::new();
        for m in &self.models {
            validate_entry(m)?;
            if !seen.insert(m.label.clone()) {
                return Err(EvalError::Config(format!(
                    "duplicate model label '{}'",
                    m.label
                )));
            }
        }
        Ok(())
    }
}

fn validate_entry(m: &ModelEntry) -> Result<(), EvalError> {
    if m.label.trim().is_empty() {
        return Err(EvalError::Config(
            "model label must not be empty".to_string(),
        ));
    }
    if m.model_id.trim().is_empty() {
        return Err(EvalError::Config(format!(
            "model '{}' has an empty model_id",
            m.label
        )));
    }
    if m.base_url.as_deref().is_none_or(|u| u.trim().is_empty()) && m.gateway.is_none() {
        return Err(EvalError::Config(format!(
            "model '{}' needs a base_url (or gateway: \"magpie\")",
            m.label
        )));
    }
    if !m.temperature.is_finite() || !(0.0..=2.0).contains(&m.temperature) {
        return Err(EvalError::Config(format!(
            "model '{}' temperature must be within 0.0..=2.0",
            m.label
        )));
    }
    for name in m.custom_headers.keys() {
        if is_sensitive_header(name) {
            return Err(EvalError::Config(format!(
                "model '{}' custom_headers must not override credential header '{name}'",
                m.label
            )));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Magpie discovery
// ---------------------------------------------------------------------------------------------

fn normalize_magpie_base_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let after_scheme = with_scheme.split("://").nth(1).unwrap_or("");
    if after_scheme.contains('/') {
        Some(with_scheme)
    } else {
        Some(format!("{with_scheme}/v1"))
    }
}

/// Resolves the local Magpie gateway base URL.
///
/// Order: `MAGPIE_BASE_URL` → `<home>/.config/magpie/gateway.json` (`addr` field) →
/// `http://127.0.0.1:3425/v1`.
#[must_use]
pub fn resolve_magpie_base_url(
    env: &dyn Fn(&str) -> Option<String>,
    home: Option<&Path>,
) -> String {
    if let Some(url) = env("MAGPIE_BASE_URL").and_then(|v| normalize_magpie_base_url(&v)) {
        return url;
    }
    if let Some(home) = home {
        let path = home.join(".config").join("magpie").join("gateway.json");
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(addr) = val.get("addr").and_then(serde_json::Value::as_str) {
                    let addr = addr.trim();
                    let valid = !addr.is_empty()
                        && addr.chars().all(|c| {
                            c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '[' | ']')
                        });
                    if valid {
                        return format!("http://{addr}/v1");
                    }
                }
            }
        }
    }
    format!("http://{MAGPIE_DEFAULT_ADDR}/v1")
}

// ---------------------------------------------------------------------------------------------
// Resolution
// ---------------------------------------------------------------------------------------------

/// Run-wide knobs affecting model resolution.
#[derive(Debug, Clone, Default)]
pub struct ResolveOptions {
    /// Force direct connections for every model (`--no-proxy`).
    pub force_no_proxy: bool,
    /// Skip (rather than fail) entries whose credential env var is unset (`--skip-unconfigured`).
    pub skip_unconfigured: bool,
    /// Override every entry's `api_key_env` (`--api-key-env`).
    pub api_key_env_override: Option<String>,
    /// Home directory used for `~/.config/magpie/gateway.json` discovery.
    pub home: Option<PathBuf>,
}

/// A model entry with endpoint, credential and proxy policy fully resolved.
#[derive(Debug, Clone)]
pub struct ResolvedModel {
    pub entry: ModelEntry,
    pub base_url: String,
    pub api_key: Option<SecretString>,
    pub proxy: ProxyPolicy,
    pub is_reasoning: bool,
}

#[derive(Debug, Clone)]
pub enum ResolveOutcome {
    Ready(Box<ResolvedModel>),
    Skipped { label: String, reason: String },
}

/// Resolves endpoint + credentials for one matrix entry.
pub fn resolve_model(
    entry: &ModelEntry,
    env: &dyn Fn(&str) -> Option<String>,
    opts: &ResolveOptions,
) -> Result<ResolveOutcome, EvalError> {
    validate_entry(entry)?;

    let base_url = match (&entry.base_url, entry.gateway) {
        (Some(url), _) if !url.trim().is_empty() => url.trim().to_string(),
        (_, Some(GatewayKind::Magpie)) => resolve_magpie_base_url(env, opts.home.as_deref()),
        _ => {
            return Err(EvalError::Config(format!(
                "model '{}' has no base_url",
                entry.label
            )))
        }
    };

    let key_env = opts
        .api_key_env_override
        .clone()
        .or_else(|| entry.api_key_env.clone());

    let env_value = key_env
        .as_deref()
        .and_then(env)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());

    let api_key = match (&key_env, env_value) {
        (_, Some(value)) => Some(SecretString::new(value)),
        (_, None) if entry.gateway == Some(GatewayKind::Magpie) => {
            Some(SecretString::new(MAGPIE_DEFAULT_API_KEY))
        }
        (None, None) => None,
        (Some(name), None) => {
            if opts.skip_unconfigured {
                return Ok(ResolveOutcome::Skipped {
                    label: entry.label.clone(),
                    reason: format!("{SKIPPED_MISSING_ENV}: {name}"),
                });
            }
            return Err(EvalError::Config(format!(
                "model '{}' requires environment variable {name} (use --skip-unconfigured to skip such entries)",
                entry.label
            )));
        }
    };

    let proxy = decide_proxy_policy(&base_url, entry.no_proxy_loopback, opts.force_no_proxy);
    Ok(ResolveOutcome::Ready(Box::new(ResolvedModel {
        is_reasoning: is_reasoning_model(&entry.model_id),
        entry: entry.clone(),
        base_url,
        api_key,
        proxy,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(name, _)| *name == k)
                .map(|(_, v)| (*v).to_string())
        }
    }

    const EXAMPLE: &str = r#"{
      "models": [
        {"label":"m","protocol":"openai_compatible","base_url":"http://127.0.0.1:3425/v1",
         "model_id":"x","api_key_env":"K","custom_headers":{"X-Trace":"1"}}
      ]
    }"#;

    #[test]
    fn matrix_parses_defaults_and_aliases() {
        let m = ModelMatrix::from_json_str(EXAMPLE).unwrap();
        let e = &m.models[0];
        assert_eq!(e.protocol, EvalProtocol::OpenAiCompatible);
        assert!(e.no_proxy_loopback, "no_proxy_loopback defaults to true");
        assert!((e.temperature - 0.1).abs() < f64::EPSILON);
        assert_eq!(
            e.custom_headers.get("X-Trace").map(String::as_str),
            Some("1")
        );
    }

    #[test]
    fn matrix_rejects_credential_header_override_duplicates_and_empties() {
        let bad = EXAMPLE.replace("X-Trace", "Authorization");
        assert!(ModelMatrix::from_json_str(&bad)
            .unwrap_err()
            .to_string()
            .contains("credential header"));
        let dup = r#"{"models":[
          {"label":"a","protocol":"anthropic_messages","base_url":"http://x/v1","model_id":"m"},
          {"label":"a","protocol":"anthropic_messages","base_url":"http://x/v1","model_id":"m"}]}"#;
        assert!(ModelMatrix::from_json_str(dup).is_err());
        assert!(ModelMatrix::from_json_str(r#"{"models":[]}"#).is_err());
        let no_url = r#"{"models":[{"label":"a","protocol":"gemini","model_id":"m"}]}"#;
        assert!(ModelMatrix::from_json_str(no_url).is_err());
    }

    #[test]
    fn magpie_resolution_order_env_then_gateway_json_then_default() {
        let dir = std::env::temp_dir().join(format!("holm-eval-magpie-{}", std::process::id()));
        let cfg = dir.join(".config").join("magpie");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(
            cfg.join("gateway.json"),
            r#"{"addr":"127.0.0.1:4999","pid":1,"version":"x"}"#,
        )
        .unwrap();

        let none = env_of(&[]);
        assert_eq!(
            resolve_magpie_base_url(
                &env_of(&[("MAGPIE_BASE_URL", "http://127.0.0.1:7000/v1/")]),
                Some(&dir)
            ),
            "http://127.0.0.1:7000/v1"
        );
        assert_eq!(
            resolve_magpie_base_url(
                &env_of(&[("MAGPIE_BASE_URL", "127.0.0.1:7001")]),
                Some(&dir)
            ),
            "http://127.0.0.1:7001/v1",
            "bare host:port gets scheme and /v1"
        );
        assert_eq!(
            resolve_magpie_base_url(&none, Some(&dir)),
            "http://127.0.0.1:4999/v1"
        );
        assert_eq!(
            resolve_magpie_base_url(&none, Some(Path::new("/nonexistent-home-xyz"))),
            "http://127.0.0.1:3425/v1"
        );
        assert_eq!(
            resolve_magpie_base_url(&none, None),
            "http://127.0.0.1:3425/v1"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn magpie_entry_defaults_to_bearer_magpie_and_direct_proxy() {
        let entry: ModelEntry = serde_json::from_str(
            r#"{"label":"mp","protocol":"open_ai_compatible","gateway":"magpie","model_id":"claude-sonnet-4"}"#,
        )
        .unwrap();
        let ResolveOutcome::Ready(rm) =
            resolve_model(&entry, &env_of(&[]), &ResolveOptions::default()).unwrap()
        else {
            panic!("magpie entry must resolve");
        };
        assert_eq!(rm.base_url, "http://127.0.0.1:3425/v1");
        assert_eq!(
            rm.api_key.as_ref().map(SecretString::expose),
            Some("magpie")
        );
        assert_eq!(rm.proxy, ProxyPolicy::Direct);
    }

    #[test]
    fn missing_env_skips_or_errors_and_ollama_needs_no_key() {
        let entry = ModelEntry::adhoc(
            "openai",
            EvalProtocol::OpenAiCompatible,
            "https://api.openai.com/v1",
            "gpt-4.1-mini",
            Some("OPENAI_API_KEY".to_string()),
        );
        let skip = ResolveOptions {
            skip_unconfigured: true,
            ..ResolveOptions::default()
        };
        match resolve_model(&entry, &env_of(&[]), &skip).unwrap() {
            ResolveOutcome::Skipped { reason, .. } => {
                assert!(reason.starts_with(SKIPPED_MISSING_ENV));
                assert!(reason.contains("OPENAI_API_KEY"));
            }
            ResolveOutcome::Ready(_) => panic!("must skip"),
        }
        assert!(resolve_model(&entry, &env_of(&[]), &ResolveOptions::default()).is_err());

        let ready = resolve_model(
            &entry,
            &env_of(&[("OPENAI_API_KEY", "sk-test")]),
            &ResolveOptions::default(),
        )
        .unwrap();
        let ResolveOutcome::Ready(rm) = ready else {
            panic!("must be ready")
        };
        assert_eq!(
            rm.proxy,
            ProxyPolicy::Environment,
            "remote host follows env proxy"
        );
        assert!(
            !format!("{rm:?}").contains("sk-test"),
            "Debug must redact the key"
        );

        let ollama = ModelEntry::adhoc(
            "ollama",
            EvalProtocol::OpenAiCompatible,
            "http://localhost:11434/v1",
            "qwen2.5-coder:14b",
            None,
        );
        let ResolveOutcome::Ready(rm) =
            resolve_model(&ollama, &env_of(&[]), &ResolveOptions::default()).unwrap()
        else {
            panic!("ollama must be ready")
        };
        assert!(rm.api_key.is_none());
        assert_eq!(rm.proxy, ProxyPolicy::Direct);
    }

    #[test]
    fn api_key_env_override_and_force_no_proxy_apply() {
        let entry = ModelEntry::adhoc(
            "a",
            EvalProtocol::AnthropicMessages,
            "https://api.anthropic.com/v1",
            "claude",
            Some("ORIG".to_string()),
        );
        let opts = ResolveOptions {
            force_no_proxy: true,
            api_key_env_override: Some("OVERRIDE".to_string()),
            ..ResolveOptions::default()
        };
        let ResolveOutcome::Ready(rm) =
            resolve_model(&entry, &env_of(&[("OVERRIDE", "k2")]), &opts).unwrap()
        else {
            panic!("ready")
        };
        assert_eq!(rm.api_key.as_ref().map(SecretString::expose), Some("k2"));
        assert_eq!(rm.proxy, ProxyPolicy::Direct);
    }
}
