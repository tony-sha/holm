//! One-shot LLM completion over a [`SyncHttpTransport`], sharing the App's wire codec
//! (`holm_model_hub::{build_chat_request, parse_chat_response, parse_token_usage, map_llm_error}`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use holm_model_hub::protocol::{parse_token_usage, TokenUsage};
use holm_model_hub::{
    build_chat_request, map_llm_error, parse_chat_response, AuthInjection, ChatRequestParams,
    LlmErrorCategory, LlmMappedError, TransportErrorKind,
};
use serde_json::Value;

use crate::error::EvalError;
use crate::matrix::ResolvedModel;
use crate::transport::{PreparedRequest, SyncHttpTransport};

/// Default per-call HTTP timeout (seconds) for non-reasoning models.
pub const DEFAULT_CALL_TIMEOUT_SECS: u32 = 90;
/// Default per-call HTTP timeout (seconds) for reasoning models (§1.3.5: stretched).
pub const REASONING_CALL_TIMEOUT_SECS: u32 = 240;

#[derive(Debug, Clone, PartialEq)]
pub struct LlmReply {
    pub text: String,
    pub usage: Option<TokenUsage>,
    pub http_status: u16,
    pub latency_ms: u64,
    /// Number of wire attempts made by the client (1 + retries).
    pub wire_attempts: u32,
}

/// Failed LLM call, already classified by `holm_model_hub::map_llm_error`.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmCallError {
    pub mapped: LlmMappedError,
    pub latency_ms: u64,
    /// Number of wire attempts made before returning this error.
    pub wire_attempts: u32,
}

impl std::fmt::Display for LlmCallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.mapped.category, self.mapped.title)
    }
}

/// Anything that can answer one `(system, user)` prompt pair. Implemented by [`ModelClient`]
/// (real HTTP / mock transport) and by scripted fakes in tests.
pub trait LlmCompleter: Send + Sync {
    /// `max_timeout_secs` is the remaining per-case budget (the call must not exceed it).
    fn complete(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        max_timeout_secs: u32,
    ) -> Result<LlmReply, LlmCallError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    pub max_retries: u32,
    pub base_delay_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 2,
            base_delay_ms: 1_000,
        }
    }
}

impl RetryPolicy {
    #[must_use]
    pub fn none() -> Self {
        Self {
            max_retries: 0,
            base_delay_ms: 0,
        }
    }
}

/// HTTP-backed completer for one resolved model.
#[derive(Clone)]
pub struct ModelClient {
    model: Arc<ResolvedModel>,
    transport: Arc<dyn SyncHttpTransport>,
    retry: RetryPolicy,
}

impl std::fmt::Debug for ModelClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelClient")
            .field("label", &self.model.entry.label)
            .field("retry", &self.retry)
            .finish_non_exhaustive()
    }
}

impl ModelClient {
    #[must_use]
    pub fn new(
        model: Arc<ResolvedModel>,
        transport: Arc<dyn SyncHttpTransport>,
        retry: RetryPolicy,
    ) -> Self {
        Self {
            model,
            transport,
            retry,
        }
    }

    #[must_use]
    pub fn model(&self) -> &ResolvedModel {
        &self.model
    }
}

fn strip_temperature(body: &str) -> String {
    let Ok(mut val) = serde_json::from_str::<Value>(body) else {
        return body.to_string();
    };
    if let Some(obj) = val.as_object_mut() {
        obj.remove("temperature");
        if let Some(gen) = obj
            .get_mut("generationConfig")
            .and_then(Value::as_object_mut)
        {
            gen.remove("temperature");
        }
    }
    val.to_string()
}

/// Builds the final wire request (codec + auth injection + custom headers + reasoning tweaks).
pub fn prepare_chat_request(
    model: &ResolvedModel,
    system_prompt: &str,
    user_prompt: &str,
    max_timeout_secs: u32,
) -> Result<PreparedRequest, EvalError> {
    let default_timeout = model.entry.timeout_secs.unwrap_or(if model.is_reasoning {
        REASONING_CALL_TIMEOUT_SECS
    } else {
        DEFAULT_CALL_TIMEOUT_SECS
    });
    let timeout_secs = default_timeout.min(max_timeout_secs.max(1));

    let params = ChatRequestParams {
        protocol: model.entry.protocol.into(),
        base_url: model.base_url.clone(),
        model_id: model.entry.model_id.clone(),
        system_prompt: system_prompt.to_string(),
        user_prompt: user_prompt.to_string(),
        temperature: model.entry.temperature,
        max_tokens: model.entry.max_tokens,
        timeout_secs,
        has_api_key: model.api_key.is_some(),
        is_probe: false,
        is_reasoning_model: Some(model.is_reasoning),
    };
    let spec = build_chat_request(&params).map_err(|e| EvalError::Config(e.to_string()))?;

    let mut headers: Vec<(String, String)> = spec
        .headers
        .iter()
        .map(|h| (h.name.clone(), h.value.clone()))
        .collect();

    if let Some(key) = &model.api_key {
        match spec.auth_injection {
            AuthInjection::BearerAuthorization => headers.push((
                "Authorization".to_string(),
                format!("Bearer {}", key.expose()),
            )),
            AuthInjection::XApiKey => {
                headers.push(("x-api-key".to_string(), key.expose().to_string()))
            }
            AuthInjection::XGoogApiKey => {
                headers.push(("x-goog-api-key".to_string(), key.expose().to_string()));
            }
            AuthInjection::None => {}
        }
    }

    // Custom headers: appended; same-name (non-credential) headers are replaced explicitly.
    for (name, value) in &model.entry.custom_headers {
        if let Some(existing) = headers
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
        {
            existing.1.clone_from(value);
        } else {
            headers.push((name.clone(), value.clone()));
        }
    }

    let body = spec.body_json.map(|b| {
        if model.is_reasoning {
            strip_temperature(&b)
        } else {
            b
        }
    });

    Ok(PreparedRequest {
        method: spec.method,
        url: spec.url,
        headers,
        body,
        timeout_secs: spec.timeout_secs,
        proxy: model.proxy,
    })
}

impl LlmCompleter for ModelClient {
    fn complete(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        max_timeout_secs: u32,
    ) -> Result<LlmReply, LlmCallError> {
        let started = Instant::now();
        let protocol = self.model.entry.protocol.into();

        let elapsed_ms = |s: &Instant| u64::try_from(s.elapsed().as_millis()).unwrap_or(u64::MAX);
        let budget_ms = u64::from(max_timeout_secs).saturating_mul(1_000);

        let mut request =
            match prepare_chat_request(&self.model, system_prompt, user_prompt, max_timeout_secs) {
                Ok(r) => r,
                Err(err) => {
                    return Err(LlmCallError {
                        mapped: LlmMappedError {
                            category: LlmErrorCategory::BadRequestOrUnsupportedModel,
                            http_status: None,
                            title: "评测请求构造失败".to_string(),
                            message: err.to_string(),
                            actionable_hint: "请检查模型矩阵中的 base_url / model_id。".to_string(),
                            retryable: false,
                        },
                        latency_ms: 0,
                        wire_attempts: 0,
                    })
                }
            };

        let mut attempt: u32 = 0;
        let mut wire_attempts: u32 = 0;
        loop {
            // Re-clamp the wire timeout to the remaining case budget on every attempt. Require at
            // least one whole second of budget; never manufacture a 1s request after exhaustion.
            let remaining_ms = budget_ms.saturating_sub(elapsed_ms(&started));
            if remaining_ms < 1_000 {
                let mapped = map_llm_error(protocol, None, "", TransportErrorKind::TimedOut);
                return Err(LlmCallError {
                    mapped,
                    latency_ms: elapsed_ms(&started),
                    wire_attempts,
                });
            }
            let remaining_secs = u32::try_from(remaining_ms / 1_000)
                .unwrap_or(u32::MAX)
                .max(1);
            request.timeout_secs = request.timeout_secs.min(remaining_secs).max(1);
            wire_attempts = wire_attempts.saturating_add(1);
            let outcome = self.transport.send(&request);
            let (mapped, retryable) = match outcome {
                Ok(resp) if (200..300).contains(&resp.status) => {
                    return match parse_chat_response(protocol, &resp.body) {
                        Ok(text) => Ok(LlmReply {
                            text,
                            usage: parse_token_usage(protocol, &resp.body),
                            http_status: resp.status,
                            latency_ms: elapsed_ms(&started),
                            wire_attempts,
                        }),
                        Err(mapped) => Err(LlmCallError {
                            mapped,
                            latency_ms: elapsed_ms(&started),
                            wire_attempts,
                        }),
                    };
                }
                Ok(resp) => {
                    let mapped = map_llm_error(
                        protocol,
                        Some(resp.status),
                        &resp.body,
                        TransportErrorKind::None,
                    );
                    let retryable = mapped.retryable;
                    (mapped, retryable)
                }
                Err(failure) => {
                    let mapped = map_llm_error(protocol, None, "", failure.kind);
                    let retryable = mapped.retryable;
                    (mapped, retryable)
                }
            };

            if retryable && attempt < self.retry.max_retries {
                let delay = self
                    .retry
                    .base_delay_ms
                    .saturating_mul(1u64 << attempt.min(6));
                let before_sleep = budget_ms.saturating_sub(elapsed_ms(&started));
                if before_sleep <= delay.saturating_add(1_000) {
                    return Err(LlmCallError {
                        mapped,
                        latency_ms: elapsed_ms(&started),
                        wire_attempts,
                    });
                }
                if delay > 0 {
                    std::thread::sleep(Duration::from_millis(delay));
                }
                if budget_ms.saturating_sub(elapsed_ms(&started)) < 1_000 {
                    return Err(LlmCallError {
                        mapped,
                        latency_ms: elapsed_ms(&started),
                        wire_attempts,
                    });
                }
                attempt += 1;
                continue;
            }
            return Err(LlmCallError {
                mapped,
                latency_ms: elapsed_ms(&started),
                wire_attempts,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matrix::{resolve_model, ModelEntry, ResolveOptions, ResolveOutcome};
    use crate::protocol::EvalProtocol;
    use crate::transport::{MockHttpTransport, MockOutcome, ProxyPolicy};
    use holm_model_hub::TransportErrorKind;

    fn model(
        protocol: EvalProtocol,
        base: &str,
        model_id: &str,
        key: Option<&str>,
    ) -> Arc<ResolvedModel> {
        let entry = ModelEntry::adhoc(
            "t",
            protocol,
            base,
            model_id,
            key.map(|_| "TEST_KEY".to_string()),
        );
        let env = |k: &str| (k == "TEST_KEY").then(|| key.unwrap_or_default().to_string());
        match resolve_model(&entry, &env, &ResolveOptions::default()).unwrap() {
            ResolveOutcome::Ready(m) => Arc::new(*m),
            ResolveOutcome::Skipped { .. } => panic!("unexpected skip"),
        }
    }

    fn client(m: &Arc<ResolvedModel>, mock: &MockHttpTransport) -> ModelClient {
        ModelClient::new(m.clone(), Arc::new(mock.clone()), RetryPolicy::none())
    }

    #[test]
    fn auth_injection_follows_protocol_and_custom_headers_are_applied() {
        let cases = [
            (
                EvalProtocol::OpenAiCompatible,
                "http://127.0.0.1:3425/v1",
                "Authorization",
                "Bearer sekret",
            ),
            (
                EvalProtocol::AnthropicMessages,
                "https://api.anthropic.com/v1",
                "x-api-key",
                "sekret",
            ),
            (
                EvalProtocol::GeminiGenerateContent,
                "https://generativelanguage.googleapis.com/v1beta",
                "x-goog-api-key",
                "sekret",
            ),
        ];
        for (protocol, base, header, expected) in cases {
            let mut m = (*model(protocol, base, "m", Some("sekret"))).clone();
            m.entry
                .custom_headers
                .insert("X-Eval-Run".to_string(), "42".to_string());
            let req = prepare_chat_request(&m, "sys", "user", 30).unwrap();
            let found = req
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(header))
                .unwrap_or_else(|| panic!("{header} missing for {protocol:?}"));
            assert_eq!(found.1, expected);
            assert!(req
                .headers
                .iter()
                .any(|(k, v)| k == "X-Eval-Run" && v == "42"));
            assert!(!format!("{req:?}").contains("sekret"));
        }
    }

    #[test]
    fn loopback_gateway_is_direct_and_no_key_means_no_auth_header() {
        let m = model(
            EvalProtocol::OpenAiCompatible,
            "http://localhost:11434/v1",
            "qwen",
            None,
        );
        let req = prepare_chat_request(&m, "", "hi", 30).unwrap();
        assert_eq!(req.proxy, ProxyPolicy::Direct);
        assert!(req
            .headers
            .iter()
            .all(|(k, _)| !k.eq_ignore_ascii_case("authorization")));
        assert!(req.url.ends_with("/chat/completions"));
    }

    #[test]
    fn reasoning_models_drop_temperature_and_stretch_timeout() {
        for (protocol, base, id) in [
            (
                EvalProtocol::OpenAiCompatible,
                "http://127.0.0.1:1/v1",
                "o3-mini",
            ),
            (
                EvalProtocol::OpenAiCompatible,
                "http://127.0.0.1:1/v1",
                "deepseek-r1",
            ),
            (
                EvalProtocol::AnthropicMessages,
                "http://127.0.0.1:1/v1",
                "claude-x-thinking",
            ),
            (
                EvalProtocol::GeminiGenerateContent,
                "http://127.0.0.1:1/v1beta",
                "gemini-2.0-flash-thinking-exp",
            ),
        ] {
            let m = model(protocol, base, id, Some("k"));
            assert!(m.is_reasoning, "{id}");
            let req = prepare_chat_request(&m, "s", "u", 1_000).unwrap();
            let body = req.body.unwrap();
            assert!(!body.contains("temperature"), "{id}: {body}");
            assert_eq!(req.timeout_secs, REASONING_CALL_TIMEOUT_SECS);
        }
        let normal = model(
            EvalProtocol::OpenAiCompatible,
            "http://127.0.0.1:1/v1",
            "gpt-4.1-mini",
            Some("k"),
        );
        let req = prepare_chat_request(&normal, "s", "u", 1_000).unwrap();
        assert!(req.body.unwrap().contains("temperature"));
        assert_eq!(req.timeout_secs, DEFAULT_CALL_TIMEOUT_SECS);
        // Remaining case budget caps the per-call timeout.
        assert_eq!(
            prepare_chat_request(&normal, "s", "u", 7)
                .unwrap()
                .timeout_secs,
            7
        );
    }

    #[test]
    fn success_returns_text_and_usage_for_all_three_protocols() {
        let bodies = [
            (
                EvalProtocol::OpenAiCompatible,
                r#"{"choices":[{"message":{"content":"{\"ok\":1}"}}],"usage":{"prompt_tokens":11,"completion_tokens":2,"total_tokens":13}}"#,
                11,
            ),
            (
                EvalProtocol::AnthropicMessages,
                r#"{"content":[{"type":"text","text":"{\"ok\":1}"}],"usage":{"input_tokens":12,"output_tokens":2}}"#,
                12,
            ),
            (
                EvalProtocol::GeminiGenerateContent,
                r#"{"candidates":[{"content":{"parts":[{"text":"{\"ok\":1}"}]}}],"usageMetadata":{"promptTokenCount":13,"candidatesTokenCount":2}}"#,
                13,
            ),
        ];
        for (protocol, body, prompt_tokens) in bodies {
            let m = model(protocol, "http://127.0.0.1:1/v1", "m", Some("k"));
            let mock = MockHttpTransport::new([MockOutcome::ok(body)]);
            let reply = client(&m, &mock).complete("s", "u", 30).unwrap();
            assert_eq!(reply.text, "{\"ok\":1}");
            assert_eq!(reply.usage.unwrap().prompt_tokens, prompt_tokens);
            assert_eq!(reply.http_status, 200);
        }
    }

    #[test]
    fn non_2xx_bodies_are_mapped_not_leaked() {
        let m = model(
            EvalProtocol::OpenAiCompatible,
            "http://127.0.0.1:1/v1",
            "m",
            Some("k"),
        );
        let mock = MockHttpTransport::new([MockOutcome::status(
            429,
            r#"{"error":{"message":"Rate limit reached","type":"rate_limit_exceeded"}}"#,
        )]);
        let err = client(&m, &mock).complete("s", "u", 30).unwrap_err();
        assert_eq!(err.mapped.category, LlmErrorCategory::RateLimited);
        assert!(!err.mapped.message.contains('{'));
        assert_eq!(err.mapped.http_status, Some(429));

        let mock = MockHttpTransport::new([MockOutcome::status(
            401,
            r#"{"error":{"code":"invalid_api_key"}}"#,
        )]);
        let err = client(&m, &mock).complete("s", "u", 30).unwrap_err();
        assert_eq!(err.mapped.category, LlmErrorCategory::InvalidApiKey);
    }

    #[test]
    fn transport_failures_map_and_retryable_errors_retry_with_budget() {
        let m = model(
            EvalProtocol::OpenAiCompatible,
            "http://127.0.0.1:1/v1",
            "m",
            Some("k"),
        );
        let ok = r#"{"choices":[{"message":{"content":"done"}}]}"#;
        let mock = MockHttpTransport::new([
            MockOutcome::Failure(crate::transport::TransportFailure {
                kind: TransportErrorKind::TimedOut,
                detail: "t".to_string(),
            }),
            MockOutcome::status(503, "{}"),
            MockOutcome::ok(ok),
        ]);
        let retrying = ModelClient::new(
            m.clone(),
            Arc::new(mock.clone()),
            RetryPolicy {
                max_retries: 2,
                base_delay_ms: 0,
            },
        );
        assert_eq!(retrying.complete("s", "u", 30).unwrap().text, "done");
        assert_eq!(mock.requests().len(), 3);

        let mock =
            MockHttpTransport::new([MockOutcome::Failure(crate::transport::TransportFailure {
                kind: TransportErrorKind::TimedOut,
                detail: "t".to_string(),
            })]);
        let err = client(&m, &mock).complete("s", "u", 30).unwrap_err();
        assert_eq!(err.mapped.category, LlmErrorCategory::Timeout);
    }
}
