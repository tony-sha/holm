use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use thiserror::Error;

use crate::diagnostics::{invalid_response_error, LlmMappedError};
use crate::models::{
    DiscoveredModelRaw, ModelReasoningCapability, ReasoningCapabilitySupport,
    ReasoningParameterStyle,
};
use crate::presets::ProtocolFamily;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthInjection {
    None,
    BearerAuthorization,
    XApiKey,
    XGoogApiKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpMethod {
    Get,
    Post,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpHeaderEntry {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmHttpRequestSpec {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<HttpHeaderEntry>,
    pub auth_injection: AuthInjection,
    pub body_json: Option<String>,
    pub timeout_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatRequestParams {
    pub protocol: ProtocolFamily,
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

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HubCodecError {
    #[error("无效的 Base URL：{message}")]
    InvalidBaseUrl { message: String },
    #[error("模型 ID 不能为空")]
    EmptyModelId,
    #[error("提示词不能为空")]
    EmptyPrompt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReasoningParamPolicy {
    Standard,
    OpenAiReasoning,
}

fn is_non_openai_reasoning_model_id(model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    let leaf = lower.rsplit('/').next().unwrap_or(&lower);
    leaf.starts_with("deepseek-reasoner")
        || leaf.starts_with("deepseek-r1")
        || leaf.starts_with("qwq")
}

fn is_openai_reasoning_model_id(model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    let leaf = lower.rsplit('/').next().unwrap_or(&lower);
    let tokens: Vec<&str> = leaf
        .split(['-', '_', ':', '.'])
        .filter(|t| !t.is_empty())
        .collect();

    if tokens
        .first()
        .is_some_and(|t| matches!(*t, "o1" | "o3" | "o4"))
    {
        return true;
    }

    tokens.len() >= 2
        && tokens[0] == "gpt"
        && (tokens[1].starts_with('5') || tokens[1].starts_with('6'))
}

fn reasoning_param_policy(
    model_id: &str,
    explicit_reasoning: Option<bool>,
) -> ReasoningParamPolicy {
    if is_non_openai_reasoning_model_id(model_id) {
        return ReasoningParamPolicy::Standard;
    }
    match explicit_reasoning {
        Some(true) => ReasoningParamPolicy::OpenAiReasoning,
        Some(false) => ReasoningParamPolicy::Standard,
        None => {
            if is_openai_reasoning_model_id(model_id) {
                ReasoningParamPolicy::OpenAiReasoning
            } else {
                ReasoningParamPolicy::Standard
            }
        }
    }
}

fn strip_pasted_endpoint_suffix(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if let Some(prefix) = trimmed.strip_suffix("/chat/completions") {
        return prefix.trim_end_matches('/');
    }
    if let Some(prefix) = trimmed.strip_suffix("/messages") {
        return prefix.trim_end_matches('/');
    }
    if let Some(before_gen) = trimmed.strip_suffix(":generateContent") {
        if let Some(idx) = before_gen.rfind("/models/") {
            let model_seg = &before_gen[idx + "/models/".len()..];
            if !model_seg.is_empty() && !model_seg.contains('/') {
                return before_gen[..idx].trim_end_matches('/');
            }
        }
        return before_gen.trim_end_matches('/');
    }
    trimmed
}

/// Validates and normalizes a user-supplied base URL.
///
/// Only `http://` and `https://` schemes with a non-empty host are allowed.
/// Trailing slashes and accidentally pasted endpoint suffixes (`/chat/completions`,
/// `/messages`, `/models/{id}:generateContent`, `:generateContent`) are stripped.
pub fn normalize_base_url(raw_url: &str) -> Result<String, HubCodecError> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err(HubCodecError::InvalidBaseUrl {
            message: "Base URL 不能为空".to_string(),
        });
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(HubCodecError::InvalidBaseUrl {
            message: "Base URL 不能包含空白或控制字符".to_string(),
        });
    }
    if trimmed.contains('?') || trimmed.contains('#') {
        return Err(HubCodecError::InvalidBaseUrl {
            message: "Base URL 不能包含查询参数（?）或锚点（#）".to_string(),
        });
    }

    let (scheme, rest) = if let Some(r) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("HTTPS://"))
    {
        ("https", r)
    } else if let Some(r) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("HTTP://"))
    {
        ("http", r)
    } else if let Some((found_scheme, _)) = trimmed.split_once("://") {
        return Err(HubCodecError::InvalidBaseUrl {
            message: format!("仅支持 http:// 或 https:// 协议，不支持 {found_scheme}://"),
        });
    } else {
        return Err(HubCodecError::InvalidBaseUrl {
            message: "必须以 http:// 或 https:// 开头".to_string(),
        });
    };

    let (authority, raw_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };

    if authority.is_empty() || authority.starts_with(':') {
        return Err(HubCodecError::InvalidBaseUrl {
            message: "主机名（Host）不能为空或包含非法字符".to_string(),
        });
    }

    let clean_path = strip_pasted_endpoint_suffix(raw_path);
    Ok(format!("{scheme}://{authority}{clean_path}"))
}

/// Builds a pure-sync HTTP request specification for chat completion or probing.
///
/// Never embeds raw API keys in URLs, headers, or JSON bodies; authentication is represented via
/// `AuthInjection`.
pub fn build_chat_request(params: &ChatRequestParams) -> Result<LlmHttpRequestSpec, HubCodecError> {
    let base = normalize_base_url(&params.base_url)?;
    let model_id = params.model_id.trim();
    if model_id.is_empty() {
        return Err(HubCodecError::EmptyModelId);
    }
    if params.user_prompt.trim().is_empty() {
        return Err(HubCodecError::EmptyPrompt);
    }

    let timeout_secs = if params.timeout_secs == 0 {
        if params.is_probe {
            15
        } else {
            60
        }
    } else {
        params.timeout_secs
    };

    let has_system = !params.system_prompt.trim().is_empty();

    match params.protocol {
        ProtocolFamily::OpenAiCompatible => {
            let mut messages = Vec::new();
            if has_system {
                messages.push(json!({
                    "role": "system",
                    "content": params.system_prompt,
                }));
            }
            messages.push(json!({
                "role": "user",
                "content": params.user_prompt,
            }));

            let mut body = Map::new();
            body.insert("model".to_string(), Value::String(model_id.to_string()));
            body.insert("messages".to_string(), Value::Array(messages));

            match reasoning_param_policy(model_id, params.is_reasoning_model) {
                ReasoningParamPolicy::OpenAiReasoning => {
                    if params.is_probe {
                        body.insert(
                            "max_completion_tokens".to_string(),
                            json!(params.max_tokens.unwrap_or(256)),
                        );
                    } else if let Some(max_tokens) = params.max_tokens {
                        body.insert("max_completion_tokens".to_string(), json!(max_tokens));
                    }
                }
                ReasoningParamPolicy::Standard => {
                    body.insert("temperature".to_string(), json!(params.temperature));
                    if params.is_probe {
                        body.insert(
                            "max_tokens".to_string(),
                            json!(params.max_tokens.unwrap_or(16)),
                        );
                    } else if let Some(max_tokens) = params.max_tokens {
                        body.insert("max_tokens".to_string(), json!(max_tokens));
                    }
                }
            }

            Ok(LlmHttpRequestSpec {
                method: HttpMethod::Post,
                url: format!("{base}/chat/completions"),
                headers: vec![HttpHeaderEntry {
                    name: "Content-Type".to_string(),
                    value: "application/json".to_string(),
                }],
                auth_injection: if params.has_api_key {
                    AuthInjection::BearerAuthorization
                } else {
                    AuthInjection::None
                },
                body_json: Some(Value::Object(body).to_string()),
                timeout_secs,
            })
        }
        ProtocolFamily::AnthropicMessages => {
            let max_tokens = if params.is_probe {
                params.max_tokens.unwrap_or(16)
            } else {
                params.max_tokens.unwrap_or(8192)
            };

            let mut body = Map::new();
            body.insert("model".to_string(), Value::String(model_id.to_string()));
            body.insert("max_tokens".to_string(), json!(max_tokens));
            body.insert("temperature".to_string(), json!(params.temperature));
            if has_system {
                body.insert("system".to_string(), json!(params.system_prompt));
            }
            body.insert(
                "messages".to_string(),
                json!([{
                    "role": "user",
                    "content": params.user_prompt,
                }]),
            );

            Ok(LlmHttpRequestSpec {
                method: HttpMethod::Post,
                url: format!("{base}/messages"),
                headers: vec![
                    HttpHeaderEntry {
                        name: "Content-Type".to_string(),
                        value: "application/json".to_string(),
                    },
                    HttpHeaderEntry {
                        name: "anthropic-version".to_string(),
                        value: "2023-06-01".to_string(),
                    },
                ],
                auth_injection: if params.has_api_key {
                    AuthInjection::XApiKey
                } else {
                    AuthInjection::None
                },
                body_json: Some(Value::Object(body).to_string()),
                timeout_secs,
            })
        }
        ProtocolFamily::GeminiGenerateContent => {
            let clean_model = model_id.strip_prefix("models/").unwrap_or(model_id).trim();
            if clean_model.is_empty() {
                return Err(HubCodecError::EmptyModelId);
            }

            let mut gen_config = Map::new();
            gen_config.insert("temperature".to_string(), json!(params.temperature));
            if params.is_probe {
                gen_config.insert(
                    "maxOutputTokens".to_string(),
                    json!(params.max_tokens.unwrap_or(256)),
                );
            } else if let Some(max_tokens) = params.max_tokens {
                gen_config.insert("maxOutputTokens".to_string(), json!(max_tokens));
            }

            let mut body = Map::new();
            if has_system {
                body.insert(
                    "systemInstruction".to_string(),
                    json!({
                        "parts": [{ "text": params.system_prompt }]
                    }),
                );
            }
            body.insert(
                "contents".to_string(),
                json!([{
                    "role": "user",
                    "parts": [{ "text": params.user_prompt }]
                }]),
            );
            body.insert("generationConfig".to_string(), Value::Object(gen_config));

            Ok(LlmHttpRequestSpec {
                method: HttpMethod::Post,
                url: format!("{base}/models/{clean_model}:generateContent"),
                headers: vec![HttpHeaderEntry {
                    name: "Content-Type".to_string(),
                    value: "application/json".to_string(),
                }],
                auth_injection: if params.has_api_key {
                    AuthInjection::XGoogApiKey
                } else {
                    AuthInjection::None
                },
                body_json: Some(Value::Object(body).to_string()),
                timeout_secs,
            })
        }
    }
}

/// Builds a minimal connection-probe request (`"Reply with OK"`, empty system prompt, 15s timeout).
pub fn build_probe_request(
    protocol: ProtocolFamily,
    base_url: &str,
    model_id: &str,
    has_api_key: bool,
    is_reasoning_model: Option<bool>,
) -> Result<LlmHttpRequestSpec, HubCodecError> {
    build_chat_request(&ChatRequestParams {
        protocol,
        base_url: base_url.to_string(),
        model_id: model_id.to_string(),
        system_prompt: String::new(),
        user_prompt: "Reply with OK".to_string(),
        temperature: 0.0,
        max_tokens: None,
        timeout_secs: 15,
        has_api_key,
        is_probe: true,
        is_reasoning_model,
    })
}

/// Builds a `GET` request to list models for the given protocol.
pub fn build_models_request(
    protocol: ProtocolFamily,
    base_url: &str,
    has_api_key: bool,
) -> Result<LlmHttpRequestSpec, HubCodecError> {
    let base = normalize_base_url(base_url)?;
    match protocol {
        ProtocolFamily::OpenAiCompatible => Ok(LlmHttpRequestSpec {
            method: HttpMethod::Get,
            url: format!("{base}/models"),
            headers: Vec::new(),
            auth_injection: if has_api_key {
                AuthInjection::BearerAuthorization
            } else {
                AuthInjection::None
            },
            body_json: None,
            timeout_secs: 15,
        }),
        ProtocolFamily::AnthropicMessages => Ok(LlmHttpRequestSpec {
            method: HttpMethod::Get,
            url: format!("{base}/models?limit=1000"),
            headers: vec![HttpHeaderEntry {
                name: "anthropic-version".to_string(),
                value: "2023-06-01".to_string(),
            }],
            auth_injection: if has_api_key {
                AuthInjection::XApiKey
            } else {
                AuthInjection::None
            },
            body_json: None,
            timeout_secs: 15,
        }),
        ProtocolFamily::GeminiGenerateContent => Ok(LlmHttpRequestSpec {
            method: HttpMethod::Get,
            url: format!("{base}/models?pageSize=1000"),
            headers: Vec::new(),
            auth_injection: if has_api_key {
                AuthInjection::XGoogApiKey
            } else {
                AuthInjection::None
            },
            body_json: None,
            timeout_secs: 15,
        }),
    }
}

/// Parses a chat completion JSON response across all 3 supported protocol families.
pub fn parse_chat_response(
    protocol: ProtocolFamily,
    raw_body: &str,
) -> Result<String, LlmMappedError> {
    let val: Value = serde_json::from_str(raw_body).map_err(|_| {
        invalid_response_error(
            "响应格式异常",
            "服务商返回的不是合法 JSON 响应，请检查 Base URL 是否指向正确的 API 端点。",
            "请确认接口地址遵循所选协议族，或重试/切换模型。",
        )
    })?;

    match protocol {
        ProtocolFamily::OpenAiCompatible => parse_openai_chat(&val),
        ProtocolFamily::AnthropicMessages => parse_anthropic_chat(&val),
        ProtocolFamily::GeminiGenerateContent => parse_gemini_chat(&val),
    }
}

fn parse_openai_chat(val: &Value) -> Result<String, LlmMappedError> {
    let first = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .ok_or_else(|| {
            invalid_response_error(
                "响应缺少候选结果",
                "OpenAI 兼容接口返回缺少 choices 候选列表。",
                "请确认服务商端点与模型 ID 配置正确后重试。",
            )
        })?;

    let finish_reason = first.get("finish_reason").and_then(Value::as_str);
    if finish_reason == Some("content_filter") {
        return Err(invalid_response_error(
            "输出被安全策略拦截",
            "模型响应因触发内容安全过滤（content_filter）而被中止。",
            "请调整提示词内容或切换其他模型重试。",
        ));
    }

    let content_val = first.get("message").and_then(|m| m.get("content"));
    let text = match content_val {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Array(parts)) => {
            let mut combined = String::new();
            for part in parts {
                if let Some(t) = part.get("text").and_then(Value::as_str) {
                    combined.push_str(t);
                }
            }
            combined.trim().to_string()
        }
        _ => String::new(),
    };

    if text.is_empty() {
        if finish_reason == Some("length") {
            return Err(invalid_response_error(
                "输出因 token 上限被截断",
                "模型生成达到长度上限（length），未能返回有效正文。",
                "请适当调大 token 上限或切换模型重试。",
            ));
        }
        return Err(invalid_response_error(
            "模型返回了空内容",
            "OpenAI 兼容接口返回的正文内容为空。",
            "请确认模型状态正常后重试，或切换其他可用模型。",
        ));
    }

    Ok(text)
}

fn parse_anthropic_chat(val: &Value) -> Result<String, LlmMappedError> {
    let stop_reason = val.get("stop_reason").and_then(Value::as_str);
    let content = val
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            invalid_response_error(
                "响应格式异常",
                "Anthropic 接口返回缺少 content 分段数组。",
                "请确认接口地址为 Anthropic Messages 协议端点。",
            )
        })?;

    let mut combined = String::new();
    for block in content {
        if block.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(text) = block.get("text").and_then(Value::as_str) {
                combined.push_str(text);
            }
        }
    }

    let trimmed = combined.trim().to_string();
    if trimmed.is_empty() {
        if stop_reason == Some("max_tokens") {
            return Err(invalid_response_error(
                "输出因 token 上限被截断",
                "Anthropic 响应因达到 max_tokens 上限而未能输出有效正文。",
                "请调大 max_tokens 预算或简化输入后重试。",
            ));
        }
        if stop_reason == Some("refusal") {
            return Err(invalid_response_error(
                "请求被模型安全策略拒绝",
                "Anthropic 模型拒绝生成该请求的回复。",
                "请调整提示词内容后重试。",
            ));
        }
        return Err(invalid_response_error(
            "模型返回了空内容",
            "Anthropic 接口未返回包含有效文本的 content 分段。",
            "请重试或切换其他 Claude 模型。",
        ));
    }

    Ok(trimmed)
}

fn parse_gemini_chat(val: &Value) -> Result<String, LlmMappedError> {
    let candidates = val.get("candidates").and_then(Value::as_array);
    let first = match candidates.and_then(|arr| arr.first()) {
        Some(c) => c,
        None => {
            if let Some(reason) = val
                .get("promptFeedback")
                .and_then(|pf| pf.get("blockReason"))
                .and_then(Value::as_str)
                .filter(|r| !r.is_empty())
            {
                return Err(invalid_response_error(
                    "输入被 Gemini 安全策略拦截",
                    format!("请求未生成候选结果，拦截原因：{reason}。"),
                    "请修改提示词内容后重试。",
                ));
            }
            return Err(invalid_response_error(
                "模型未返回候选回复",
                "Gemini 接口响应中不包含 candidates 候选列表。",
                "请检查模型名称与协议设置后重试。",
            ));
        }
    };

    let finish_reason = first.get("finishReason").and_then(Value::as_str);
    if let Some(reason) = finish_reason {
        if matches!(
            reason,
            "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "SPII" | "IMAGE_SAFETY"
        ) {
            return Err(invalid_response_error(
                "输出被 Gemini 安全或合规策略拦截",
                format!("Gemini 终止了生成，原因：{reason}。"),
                "请调整提示词内容或切换模型重试。",
            ));
        }
    }

    let parts = first
        .get("content")
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .unwrap_or(&EMPTY_ARRAY);

    let mut combined = String::new();
    for part in parts {
        if part.get("thought").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if let Some(text) = part.get("text").and_then(Value::as_str) {
            combined.push_str(text);
        }
    }

    let trimmed = combined.trim().to_string();
    if trimmed.is_empty() {
        if finish_reason == Some("MAX_TOKENS") {
            return Err(invalid_response_error(
                "输出因 token 上限被截断",
                "Gemini 思考或输出耗尽了最大 token 预算（MAX_TOKENS），未生成可见正文。",
                "请适当增大 maxOutputTokens 预算或切换模型重试。",
            ));
        }
        return Err(invalid_response_error(
            "模型返回了空内容",
            "Gemini 响应中不包含有效的非思考文本分段。",
            "请重试或切换其他 Gemini 模型。",
        ));
    }

    Ok(trimmed)
}

static EMPTY_ARRAY: Vec<Value> = Vec::new();

const NON_CHAT_MODEL_KEYWORDS: &[&str] = &[
    "embedding",
    "whisper",
    "tts",
    "dall-e",
    "gpt-image",
    "imagen",
    "moderation",
    "realtime",
    "transcribe",
    "rerank",
    "sora",
    "veo",
];

fn is_non_chat_utility_model(model_id: &str) -> bool {
    let lower = model_id.to_ascii_lowercase();
    NON_CHAT_MODEL_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

fn extract_string_array(val: Option<&Value>) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            if !out.iter().any(|existing: &String| existing == s) {
                out.push(s.to_string());
            }
        }
    }
    out
}

/// Extracts vendor reasoning levels from either a string array (`["low", "high"]`) or an
/// object array (`[{"effort": "low"}, ...]`, as returned by some OpenAI-compatible gateways).
/// Preserves vendor order and de-duplicates without rewriting wire tokens.
fn extract_reasoning_level_array(val: Option<&Value>) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let candidate = item
            .as_str()
            .or_else(|| item.get("effort").and_then(Value::as_str))
            .or_else(|| item.get("level").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(s) = candidate {
            if !out.iter().any(|existing: &String| existing == s) {
                out.push(s.to_string());
            }
        }
    }
    out
}

fn read_u32_field(val: Option<&Value>) -> Option<u32> {
    let v = val?;
    v.as_u64().and_then(|n| u32::try_from(n).ok()).or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f as u32)
    })
}

fn read_non_empty_str(val: Option<&Value>) -> Option<String> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn path_value<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = root;
    for seg in path {
        cur = cur.get(*seg)?;
    }
    Some(cur)
}

/// Purely metadata-driven extractor for vendor-declared reasoning/thinking capabilities.
///
/// STRICT INVARIANT: NEVER inspects `id`, `name`, or any model-name substring!
/// Returns `None` (`UnsupportedOrOmitted`) whenever the provider `/models` entry omits
/// explicit reasoning/thinking capability metadata.
#[must_use]
pub fn extract_reasoning_capability(
    protocol: ProtocolFamily,
    item: &Value,
) -> Option<ModelReasoningCapability> {
    match protocol {
        ProtocolFamily::OpenAiCompatible => {
            const EXPLICIT_PATHS: &[&[&str]] = &[
                &["supported_reasoning_efforts"],
                &["reasoning_efforts"],
                &["reasoning_effort_levels"],
                &["reasoning_levels"],
                &["supported_reasoning_levels"],
                &["thinking_levels"],
                &["effort_levels"],
                &["supported_effort_levels"],
                &["capabilities", "reasoning", "levels"],
                &["capabilities", "effort", "levels"],
                &["capabilities", "reasoning_efforts"],
                &["thinking", "levels"],
                &["reasoning", "levels"],
            ];
            let supported_params = extract_string_array(item.get("supported_parameters"));
            let has_param_reasoning_effort = supported_params
                .iter()
                .any(|p| p.eq_ignore_ascii_case("reasoning_effort"));
            let has_param_reasoning_nested = supported_params.iter().any(|p| {
                p.eq_ignore_ascii_case("reasoning") || p.eq_ignore_ascii_case("include_reasoning")
            });
            let default_level = read_non_empty_str(item.get("default_reasoning_effort"))
                .or_else(|| {
                    read_non_empty_str(path_value(
                        item,
                        &["default_parameters", "reasoning_effort"],
                    ))
                })
                .or_else(|| read_non_empty_str(path_value(item, &["reasoning", "default"])))
                .or_else(|| {
                    read_non_empty_str(path_value(item, &["capabilities", "effort", "default"]))
                });

            for path in EXPLICIT_PATHS {
                let levels = extract_reasoning_level_array(path_value(item, path));
                if !levels.is_empty() {
                    let is_nested_path = *path == ["reasoning", "levels"]
                        || (has_param_reasoning_nested && !has_param_reasoning_effort);
                    let parameter_style = if is_nested_path {
                        ReasoningParameterStyle::OpenAiNestedReasoning
                    } else {
                        ReasoningParameterStyle::OpenAiReasoningEffort
                    };
                    return Some(ModelReasoningCapability {
                        support: ReasoningCapabilitySupport::ExplicitLevels,
                        available_levels: levels,
                        default_level,
                        parameter_style,
                        budget_min: None,
                        budget_max: None,
                    });
                }
            }

            if has_param_reasoning_effort {
                return Some(ModelReasoningCapability {
                    support: ReasoningCapabilitySupport::BooleanToggle,
                    available_levels: Vec::new(),
                    default_level,
                    parameter_style: ReasoningParameterStyle::OpenAiReasoningEffort,
                    budget_min: None,
                    budget_max: None,
                });
            }
            if has_param_reasoning_nested {
                return Some(ModelReasoningCapability {
                    support: ReasoningCapabilitySupport::BooleanToggle,
                    available_levels: Vec::new(),
                    default_level,
                    parameter_style: ReasoningParameterStyle::OpenAiNestedReasoning,
                    budget_min: None,
                    budget_max: None,
                });
            }
            let has_bool_flag = [
                item.get("supports_reasoning"),
                path_value(item, &["capabilities", "reasoning", "supported"]),
                path_value(item, &["capabilities", "thinking", "supported"]),
                path_value(item, &["capabilities", "effort", "supported"]),
            ]
            .into_iter()
            .flatten()
            .any(|v| v.as_bool().unwrap_or(false));
            if has_bool_flag {
                return Some(ModelReasoningCapability {
                    support: ReasoningCapabilitySupport::BooleanToggle,
                    available_levels: Vec::new(),
                    default_level,
                    parameter_style: ReasoningParameterStyle::OpenAiReasoningEffort,
                    budget_min: None,
                    budget_max: None,
                });
            }
            None
        }
        ProtocolFamily::AnthropicMessages => {
            let default_level =
                read_non_empty_str(path_value(item, &["capabilities", "effort", "default"]))
                    .or_else(|| {
                        read_non_empty_str(path_value(
                            item,
                            &["capabilities", "thinking", "default"],
                        ))
                    });
            let budget_min = read_u32_field(path_value(
                item,
                &["capabilities", "thinking", "budget_min"],
            ))
            .or_else(|| {
                read_u32_field(path_value(
                    item,
                    &["capabilities", "thinking", "min_budget_tokens"],
                ))
            })
            .or_else(|| read_u32_field(item.get("min_budget_tokens")));
            let budget_max = read_u32_field(path_value(
                item,
                &["capabilities", "thinking", "budget_max"],
            ))
            .or_else(|| {
                read_u32_field(path_value(
                    item,
                    &["capabilities", "thinking", "max_budget_tokens"],
                ))
            })
            .or_else(|| read_u32_field(item.get("max_budget_tokens")));
            for path in [
                &["capabilities", "effort", "levels"][..],
                &["capabilities", "thinking", "levels"][..],
                &["supported_effort_levels"][..],
                &["effort_levels"][..],
            ] {
                let levels = extract_reasoning_level_array(path_value(item, path));
                if !levels.is_empty() {
                    return Some(ModelReasoningCapability {
                        support: ReasoningCapabilitySupport::ExplicitLevels,
                        available_levels: levels,
                        default_level,
                        parameter_style: ReasoningParameterStyle::AnthropicOutputConfigEffort,
                        budget_min,
                        budget_max,
                    });
                }
            }

            let thinking_supported = path_value(item, &["capabilities", "thinking", "supported"])
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || item
                    .get("thinking")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            let effort_supported = path_value(item, &["capabilities", "effort", "supported"])
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if thinking_supported || effort_supported {
                let parameter_style = if thinking_supported {
                    ReasoningParameterStyle::AnthropicThinking
                } else {
                    ReasoningParameterStyle::AnthropicOutputConfigEffort
                };
                return Some(ModelReasoningCapability {
                    support: ReasoningCapabilitySupport::BooleanToggle,
                    available_levels: Vec::new(),
                    default_level,
                    parameter_style,
                    budget_min,
                    budget_max,
                });
            }
            None
        }
        ProtocolFamily::GeminiGenerateContent => {
            let default_level = read_non_empty_str(item.get("defaultThinkingLevel"))
                .or_else(|| read_non_empty_str(path_value(item, &["thinking", "default"])))
                .or_else(|| read_non_empty_str(path_value(item, &["thinking", "defaultLevel"])));
            let budget_min = read_u32_field(path_value(item, &["thinkingBudget", "min"]))
                .or_else(|| read_u32_field(path_value(item, &["thinking", "budget", "min"])))
                .or_else(|| read_u32_field(path_value(item, &["thinking", "budget_min"])))
                .or_else(|| read_u32_field(path_value(item, &["thinking", "minBudget"])))
                .or_else(|| read_u32_field(path_value(item, &["thinking", "budgetMin"])));
            let budget_max = read_u32_field(path_value(item, &["thinkingBudget", "max"]))
                .or_else(|| read_u32_field(path_value(item, &["thinking", "budget", "max"])))
                .or_else(|| read_u32_field(path_value(item, &["thinking", "budget_max"])))
                .or_else(|| read_u32_field(path_value(item, &["thinking", "maxBudget"])))
                .or_else(|| read_u32_field(path_value(item, &["thinking", "budgetMax"])));
            for path in &[
                &["supportedThinkingLevels"][..],
                &["thinkingLevels"][..],
                &["thinking", "levels"][..],
            ] {
                let levels = extract_reasoning_level_array(path_value(item, path));
                if !levels.is_empty() {
                    return Some(ModelReasoningCapability {
                        support: ReasoningCapabilitySupport::ExplicitLevels,
                        available_levels: levels,
                        default_level,
                        parameter_style: ReasoningParameterStyle::GeminiThinkingLevel,
                        budget_min,
                        budget_max,
                    });
                }
            }

            let thinking_val = item.get("thinking");
            let thinking_bool = thinking_val.and_then(Value::as_bool).unwrap_or(false);
            let thinking_obj = thinking_val.and_then(Value::as_object);
            let thinking_obj_enabled = thinking_obj.is_some_and(|obj| {
                obj.get("supported")
                    .and_then(Value::as_bool)
                    .unwrap_or(true)
            });
            let budget_val = item.get("thinkingBudget");
            let has_budget_field = budget_val.is_some_and(|v| {
                v.as_bool().unwrap_or(false) || v.is_object() || v.as_u64().is_some()
            }) || budget_min.is_some()
                || budget_max.is_some();

            if thinking_bool || thinking_obj_enabled || has_budget_field {
                return Some(ModelReasoningCapability {
                    support: ReasoningCapabilitySupport::BooleanToggle,
                    available_levels: Vec::new(),
                    default_level,
                    parameter_style: ReasoningParameterStyle::GeminiThinkingBudget,
                    budget_min,
                    budget_max,
                });
            }
            None
        }
    }
}

/// Parses Ollama's local `POST /api/show` JSON response to detect vendor-declared thinking
/// capability (`capabilities: ["thinking"]` or `thinking_levels: [...]`). Zero model-name guessing.
#[must_use]
pub fn parse_ollama_show_capability(raw_body: &str) -> Option<ModelReasoningCapability> {
    let val: Value = serde_json::from_str(raw_body).ok()?;
    let explicit_levels = extract_reasoning_level_array(val.get("thinking_levels"));
    let explicit_levels = if explicit_levels.is_empty() {
        extract_reasoning_level_array(val.get("supported_thinking_levels"))
    } else {
        explicit_levels
    };
    if !explicit_levels.is_empty() {
        return Some(ModelReasoningCapability {
            support: ReasoningCapabilitySupport::ExplicitLevels,
            available_levels: explicit_levels,
            default_level: read_non_empty_str(val.get("default_thinking_level")),
            parameter_style: ReasoningParameterStyle::OllamaThink,
            budget_min: None,
            budget_max: None,
        });
    }
    let caps = extract_string_array(val.get("capabilities"));
    if caps.iter().any(|c| c.eq_ignore_ascii_case("thinking")) {
        return Some(ModelReasoningCapability {
            support: ReasoningCapabilitySupport::BooleanToggle,
            available_levels: Vec::new(),
            default_level: None,
            parameter_style: ReasoningParameterStyle::OllamaThink,
            budget_min: None,
            budget_max: None,
        });
    }
    None
}

/// Parses remote `/models` discovery payloads across OpenAI Compatible, Anthropic, and Gemini REST.
pub fn parse_models_response(
    protocol: ProtocolFamily,
    raw_body: &str,
) -> Result<Vec<DiscoveredModelRaw>, LlmMappedError> {
    let val: Value = serde_json::from_str(raw_body).map_err(|_| {
        invalid_response_error(
            "模型列表格式异常",
            "服务商返回的模型列表不是合法 JSON。",
            "请检查 Base URL 与协议族配置是否正确。",
        )
    })?;

    match protocol {
        ProtocolFamily::OpenAiCompatible => {
            let data = val.get("data").and_then(Value::as_array).ok_or_else(|| {
                invalid_response_error(
                    "模型列表格式异常",
                    "OpenAI 兼容 /models 响应缺少 data 数组。",
                    "请确认服务商支持 /models 端点或手动填写 Model ID。",
                )
            })?;
            let mut out = Vec::new();
            for item in data {
                let Some(id) = item
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                if is_non_chat_utility_model(id) {
                    continue;
                }
                let display_hint = item
                    .get("display_name")
                    .or_else(|| item.get("name"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let owned_by = item
                    .get("owned_by")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                out.push(DiscoveredModelRaw {
                    raw_id: id.to_string(),
                    display_hint,
                    owned_by,
                    parameter_size: None,
                    reasoning_capability: extract_reasoning_capability(protocol, item),
                });
            }
            Ok(out)
        }
        ProtocolFamily::AnthropicMessages => {
            let data = val.get("data").and_then(Value::as_array).ok_or_else(|| {
                invalid_response_error(
                    "模型列表格式异常",
                    "Anthropic /models 响应缺少 data 数组。",
                    "请确认 Base URL 与密钥权限后重试。",
                )
            })?;
            let mut out = Vec::new();
            for item in data {
                let Some(id) = item
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let display_hint = item
                    .get("display_name")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                out.push(DiscoveredModelRaw {
                    raw_id: id.to_string(),
                    display_hint,
                    owned_by: Some("anthropic".to_string()),
                    parameter_size: None,
                    reasoning_capability: extract_reasoning_capability(protocol, item),
                });
            }
            Ok(out)
        }
        ProtocolFamily::GeminiGenerateContent => {
            let models = val.get("models").and_then(Value::as_array).ok_or_else(|| {
                invalid_response_error(
                    "模型列表格式异常",
                    "Gemini /models 响应缺少 models 数组。",
                    "请确认 Gemini Base URL 与密钥配置后重试。",
                )
            })?;
            let mut out = Vec::new();
            for item in models {
                if let Some(methods) = item
                    .get("supportedGenerationMethods")
                    .and_then(Value::as_array)
                {
                    let supports_gen = methods
                        .iter()
                        .any(|m| m.as_str() == Some("generateContent"));
                    if !supports_gen {
                        continue;
                    }
                }
                let Some(raw_name) = item
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let raw_id = raw_name.strip_prefix("models/").unwrap_or(raw_name);
                if raw_id.is_empty() {
                    continue;
                }
                let display_hint = item
                    .get("displayName")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                out.push(DiscoveredModelRaw {
                    raw_id: raw_id.to_string(),
                    display_hint,
                    owned_by: Some("google".to_string()),
                    parameter_size: None,
                    reasoning_capability: extract_reasoning_capability(protocol, item),
                });
            }
            Ok(out)
        }
    }
}

/// Parses Ollama's local `/api/tags` discovery payload (`{"models": [...]}`).
///
/// An empty `models: []` array is valid and returns `Ok(vec![])` so callers know Ollama is online
/// even before any model has been pulled.
pub fn parse_ollama_tags_response(
    raw_body: &str,
) -> Result<Vec<DiscoveredModelRaw>, LlmMappedError> {
    let val: Value = serde_json::from_str(raw_body).map_err(|_| {
        invalid_response_error(
            "本机 Ollama 响应格式异常",
            "Ollama /api/tags 返回的内容不是合法 JSON。",
            "请确认本地 11434 端口运行的是 Ollama 服务。",
        )
    })?;

    let models = val.get("models").and_then(Value::as_array).ok_or_else(|| {
        invalid_response_error(
            "本机 Ollama 响应格式异常",
            "Ollama /api/tags 响应缺少 models 数组。",
            "请升级或重启本机 Ollama 后重试。",
        )
    })?;

    let mut out = Vec::with_capacity(models.len());
    for item in models {
        let Some(name) = item
            .get("name")
            .or_else(|| item.get("model"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let details = item.get("details");
        let parameter_size = details
            .and_then(|d| d.get("parameter_size"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let quantization = details
            .and_then(|d| d.get("quantization_level"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let meta_size = match (parameter_size, quantization) {
            (Some(sz), Some(q)) => Some(format!("{sz} · {q}")),
            (Some(sz), None) => Some(sz),
            (None, Some(q)) => Some(q.to_string()),
            (None, None) => None,
        };

        out.push(DiscoveredModelRaw {
            raw_id: name.to_string(),
            display_hint: None,
            owned_by: Some("ollama".to_string()),
            parameter_size: meta_size,
            reasoning_capability: None,
        });
    }
    Ok(out)
}

/// Provider-reported token accounting extracted from a chat response body.
///
/// All counters are zero-based and saturating; fields a provider omits are reported as `0`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    /// Input / prompt tokens (`prompt_tokens`, `input_tokens` + cache tokens, `promptTokenCount`).
    pub prompt_tokens: u64,
    /// Output / completion tokens (`completion_tokens`, `output_tokens`, `candidatesTokenCount`
    /// + `thoughtsTokenCount`).
    pub completion_tokens: u64,
    /// Provider total when present, otherwise `prompt_tokens + completion_tokens`.
    pub total_tokens: u64,
}

fn usage_counter(obj: &Value, key: &str) -> Option<u64> {
    let v = obj.get(key)?;
    v.as_u64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f as u64)
    })
}

/// Extracts provider-reported token usage from a chat response body (additive companion to
/// [`parse_chat_response`], whose signature is unchanged).
///
/// * OpenAI-compatible: `usage.prompt_tokens` / `usage.completion_tokens` / `usage.total_tokens`
///   (falls back to `input_tokens` / `output_tokens` used by some gateways).
/// * Anthropic: `usage.input_tokens` (+ `cache_creation_input_tokens` + `cache_read_input_tokens`)
///   / `usage.output_tokens`.
/// * Gemini: `usageMetadata.promptTokenCount` / `candidatesTokenCount` (+ `thoughtsTokenCount`)
///   / `totalTokenCount`.
///
/// Returns `None` for non-JSON bodies or bodies without any recognizable usage counter.
#[must_use]
pub fn parse_token_usage(protocol: ProtocolFamily, raw_body: &str) -> Option<TokenUsage> {
    let val: Value = serde_json::from_str(raw_body).ok()?;
    let (prompt, completion, total) = match protocol {
        ProtocolFamily::OpenAiCompatible => {
            let usage = val.get("usage").filter(|u| u.is_object())?;
            (
                usage_counter(usage, "prompt_tokens")
                    .or_else(|| usage_counter(usage, "input_tokens")),
                usage_counter(usage, "completion_tokens")
                    .or_else(|| usage_counter(usage, "output_tokens")),
                usage_counter(usage, "total_tokens"),
            )
        }
        ProtocolFamily::AnthropicMessages => {
            let usage = val.get("usage").filter(|u| u.is_object())?;
            let input = usage_counter(usage, "input_tokens");
            let cache_create = usage_counter(usage, "cache_creation_input_tokens");
            let cache_read = usage_counter(usage, "cache_read_input_tokens");
            let prompt = if input.is_some() || cache_create.is_some() || cache_read.is_some() {
                Some(
                    input
                        .unwrap_or(0)
                        .saturating_add(cache_create.unwrap_or(0))
                        .saturating_add(cache_read.unwrap_or(0)),
                )
            } else {
                None
            };
            (prompt, usage_counter(usage, "output_tokens"), None)
        }
        ProtocolFamily::GeminiGenerateContent => {
            let usage = val.get("usageMetadata").filter(|u| u.is_object())?;
            let candidates = usage_counter(usage, "candidatesTokenCount");
            let thoughts = usage_counter(usage, "thoughtsTokenCount");
            let completion = if candidates.is_some() || thoughts.is_some() {
                Some(
                    candidates
                        .unwrap_or(0)
                        .saturating_add(thoughts.unwrap_or(0)),
                )
            } else {
                None
            };
            (
                usage_counter(usage, "promptTokenCount"),
                completion,
                usage_counter(usage, "totalTokenCount"),
            )
        }
    };

    if prompt.is_none() && completion.is_none() && total.is_none() {
        return None;
    }
    let prompt_tokens = prompt.unwrap_or(0);
    let completion_tokens = completion.unwrap_or(0);
    Some(TokenUsage {
        prompt_tokens,
        completion_tokens,
        total_tokens: total.unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens)),
    })
}

#[cfg(test)]
mod token_usage_tests {
    use super::*;

    #[test]
    fn openai_usage_shape() {
        let body = r#"{"choices":[{"message":{"content":"hi"}}],
            "usage":{"prompt_tokens":120,"completion_tokens":30,"total_tokens":150}}"#;
        assert_eq!(
            parse_token_usage(ProtocolFamily::OpenAiCompatible, body),
            Some(TokenUsage {
                prompt_tokens: 120,
                completion_tokens: 30,
                total_tokens: 150
            })
        );
    }

    #[test]
    fn openai_gateway_input_output_fallback_and_derived_total() {
        let body = r#"{"usage":{"input_tokens":7,"output_tokens":3}}"#;
        assert_eq!(
            parse_token_usage(ProtocolFamily::OpenAiCompatible, body),
            Some(TokenUsage {
                prompt_tokens: 7,
                completion_tokens: 3,
                total_tokens: 10
            })
        );
    }

    #[test]
    fn anthropic_usage_shape_includes_cache_tokens_in_prompt() {
        let plain = r#"{"content":[],"usage":{"input_tokens":2500,"output_tokens":410}}"#;
        assert_eq!(
            parse_token_usage(ProtocolFamily::AnthropicMessages, plain),
            Some(TokenUsage {
                prompt_tokens: 2500,
                completion_tokens: 410,
                total_tokens: 2910
            })
        );
        let cached = r#"{"usage":{"input_tokens":10,"cache_creation_input_tokens":90,
            "cache_read_input_tokens":900,"output_tokens":5}}"#;
        assert_eq!(
            parse_token_usage(ProtocolFamily::AnthropicMessages, cached),
            Some(TokenUsage {
                prompt_tokens: 1000,
                completion_tokens: 5,
                total_tokens: 1005
            })
        );
    }

    #[test]
    fn gemini_usage_metadata_shape() {
        let body = r#"{"candidates":[],"usageMetadata":{"promptTokenCount":812,
            "candidatesTokenCount":100,"thoughtsTokenCount":50,"totalTokenCount":962}}"#;
        assert_eq!(
            parse_token_usage(ProtocolFamily::GeminiGenerateContent, body),
            Some(TokenUsage {
                prompt_tokens: 812,
                completion_tokens: 150,
                total_tokens: 962
            })
        );
    }

    #[test]
    fn missing_or_malformed_usage_returns_none() {
        assert_eq!(
            parse_token_usage(ProtocolFamily::OpenAiCompatible, "not json"),
            None
        );
        assert_eq!(
            parse_token_usage(ProtocolFamily::OpenAiCompatible, r#"{"choices":[]}"#),
            None
        );
        assert_eq!(
            parse_token_usage(ProtocolFamily::AnthropicMessages, r#"{"usage":{}}"#),
            None
        );
        assert_eq!(
            parse_token_usage(
                ProtocolFamily::GeminiGenerateContent,
                r#"{"usage":{"prompt_tokens":1}}"#
            ),
            None
        );
    }

    #[test]
    fn usage_does_not_cross_protocols() {
        let openai = r#"{"usage":{"prompt_tokens":5,"completion_tokens":1,"total_tokens":6}}"#;
        assert_eq!(
            parse_token_usage(ProtocolFamily::GeminiGenerateContent, openai),
            None
        );
    }
}

// =============================================================================
// Multi-turn, tool-calling, SSE & multimodal codecs for HolmAgentCore (v0.5.0)
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMessageRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentToolCall {
    pub id: String,
    pub name: String,
    pub args_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentChatMessage {
    pub role: AgentMessageRole,
    pub content_text: String,
    pub tool_calls: Vec<AgentToolCall>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub image_data_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentChatRequestParams {
    pub protocol: ProtocolFamily,
    pub base_url: String,
    pub model_id: String,
    pub system_prompt: String,
    pub messages: Vec<AgentChatMessage>,
    pub tools_json: Option<String>,
    pub stream: bool,
    pub temperature: f64,
    pub max_tokens: Option<u32>,
    pub timeout_secs: u32,
    pub has_api_key: bool,
    pub is_reasoning_model: Option<bool>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub reasoning_style: Option<ReasoningParameterStyle>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentChatResponse {
    pub text: String,
    pub tool_calls: Vec<AgentToolCall>,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSseChunk {
    pub text_delta: String,
    pub tool_call_deltas: Vec<AgentToolCall>,
    pub done: bool,
    pub finish_reason: Option<String>,
}

fn split_data_url(data_url: &str) -> Option<(&str, &str)> {
    let rest = data_url.strip_prefix("data:")?;
    let (meta, b64) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    if mime.is_empty() || b64.is_empty() {
        return None;
    }
    Some((mime, b64))
}

/// Builds a pure-sync multi-turn HTTP request spec supporting OpenAI, Anthropic, and Gemini
/// tool calls, streaming SSE, and multimodal image data URLs (zero network, zero raw keys).
pub fn build_agent_chat_request(
    params: &AgentChatRequestParams,
) -> Result<LlmHttpRequestSpec, HubCodecError> {
    let base = normalize_base_url(&params.base_url)?;
    let model_id = params.model_id.trim();
    if model_id.is_empty() {
        return Err(HubCodecError::EmptyModelId);
    }
    let timeout_secs = if params.timeout_secs == 0 {
        90
    } else {
        params.timeout_secs
    };
    let parsed_tools: Option<Vec<Value>> = params
        .tools_json
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(|s| serde_json::from_str::<Vec<Value>>(s).ok())
        .filter(|arr| !arr.is_empty());

    match params.protocol {
        ProtocolFamily::OpenAiCompatible => {
            let mut msgs = Vec::new();
            if !params.system_prompt.trim().is_empty() {
                msgs.push(json!({ "role": "system", "content": params.system_prompt }));
            }
            for m in &params.messages {
                match m.role {
                    AgentMessageRole::System => {
                        msgs.push(json!({ "role": "system", "content": m.content_text }));
                    }
                    AgentMessageRole::User => {
                        if let Some(ref img_url) = m.image_data_url {
                            msgs.push(json!({
                                "role": "user",
                                "content": [
                                    { "type": "text", "text": m.content_text },
                                    { "type": "image_url", "image_url": { "url": img_url } }
                                ]
                            }));
                        } else {
                            msgs.push(json!({ "role": "user", "content": m.content_text }));
                        }
                    }
                    AgentMessageRole::Assistant => {
                        let mut obj = Map::new();
                        obj.insert("role".to_string(), json!("assistant"));
                        obj.insert("content".to_string(), json!(m.content_text));
                        if !m.tool_calls.is_empty() {
                            let calls: Vec<Value> = m
                                .tool_calls
                                .iter()
                                .map(|tc| {
                                    json!({
                                        "id": tc.id,
                                        "type": "function",
                                        "function": {
                                            "name": tc.name,
                                            "arguments": tc.args_json,
                                        }
                                    })
                                })
                                .collect();
                            obj.insert("tool_calls".to_string(), Value::Array(calls));
                        }
                        msgs.push(Value::Object(obj));
                    }
                    AgentMessageRole::Tool => {
                        msgs.push(json!({
                            "role": "tool",
                            "tool_call_id": m.tool_call_id.clone().unwrap_or_default(),
                            "content": m.content_text,
                        }));
                    }
                }
            }
            let mut body = Map::new();
            body.insert("model".to_string(), json!(model_id));
            body.insert("messages".to_string(), Value::Array(msgs));
            if let Some(tools) = parsed_tools {
                body.insert("tools".to_string(), Value::Array(tools));
            }
            if params.stream {
                body.insert("stream".to_string(), json!(true));
            }
            match reasoning_param_policy(model_id, params.is_reasoning_model) {
                ReasoningParamPolicy::OpenAiReasoning => {
                    if let Some(mt) = params.max_tokens {
                        body.insert("max_completion_tokens".to_string(), json!(mt));
                    }
                }
                ReasoningParamPolicy::Standard => {
                    body.insert("temperature".to_string(), json!(params.temperature));
                    if let Some(mt) = params.max_tokens {
                        body.insert("max_tokens".to_string(), json!(mt));
                    }
                }
            }
            if let Some(raw_effort) = params
                .reasoning_effort
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let style = params
                    .reasoning_style
                    .unwrap_or(ReasoningParameterStyle::OpenAiReasoningEffort);
                match style {
                    ReasoningParameterStyle::None => {}
                    ReasoningParameterStyle::OllamaThink => match raw_effort {
                        "__on__" => {
                            body.insert("think".to_string(), json!(true));
                        }
                        "__off__" => {
                            body.insert("think".to_string(), json!(false));
                        }
                        level => {
                            body.insert("reasoning_effort".to_string(), json!(level));
                        }
                    },
                    ReasoningParameterStyle::OpenAiNestedReasoning => match raw_effort {
                        "__on__" => {
                            body.insert("reasoning".to_string(), json!({ "enabled": true }));
                        }
                        "__off__" => {
                            body.insert("reasoning".to_string(), json!({ "enabled": false }));
                        }
                        level => {
                            body.insert("reasoning".to_string(), json!({ "effort": level }));
                        }
                    },
                    _ => match raw_effort {
                        "__on__" => {
                            if params.reasoning_style
                                == Some(ReasoningParameterStyle::OpenAiReasoningEffort)
                            {
                                body.insert("reasoning_effort".to_string(), json!("medium"));
                            }
                        }
                        "__off__" => {
                            body.insert("reasoning_effort".to_string(), json!("none"));
                        }
                        level => {
                            body.insert("reasoning_effort".to_string(), json!(level));
                        }
                    },
                }
            }
            let auth = if params.has_api_key {
                AuthInjection::BearerAuthorization
            } else {
                AuthInjection::None
            };
            Ok(LlmHttpRequestSpec {
                method: HttpMethod::Post,
                url: format!("{base}/chat/completions"),
                headers: vec![HttpHeaderEntry {
                    name: "Content-Type".to_string(),
                    value: "application/json".to_string(),
                }],
                auth_injection: auth,
                body_json: Some(serde_json::to_string(&body).unwrap_or_else(|_| "{}".to_string())),
                timeout_secs,
            })
        }
        ProtocolFamily::AnthropicMessages => {
            let mut msgs = Vec::new();
            for m in &params.messages {
                match m.role {
                    AgentMessageRole::System => {}
                    AgentMessageRole::User => {
                        let mut content = Vec::new();
                        if let Some(ref img_url) = m.image_data_url {
                            if let Some((mime, b64)) = split_data_url(img_url) {
                                content.push(json!({
                                    "type": "image",
                                    "source": { "type": "base64", "media_type": mime, "data": b64 }
                                }));
                            }
                        }
                        content.push(json!({ "type": "text", "text": m.content_text }));
                        msgs.push(json!({ "role": "user", "content": content }));
                    }
                    AgentMessageRole::Assistant => {
                        let mut content = Vec::new();
                        if !m.content_text.is_empty() {
                            content.push(json!({ "type": "text", "text": m.content_text }));
                        }
                        for tc in &m.tool_calls {
                            let input_val: Value =
                                serde_json::from_str(&tc.args_json).unwrap_or_else(|_| json!({}));
                            content.push(json!({
                                "type": "tool_use",
                                "id": tc.id,
                                "name": tc.name,
                                "input": input_val,
                            }));
                        }
                        msgs.push(json!({ "role": "assistant", "content": content }));
                    }
                    AgentMessageRole::Tool => {
                        let tool_block = json!({
                            "type": "tool_result",
                            "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
                            "content": m.content_text,
                        });
                        // Coalesce consecutive tool results into a single Anthropic `user` turn (P1-4).
                        let merged = if let Some(last) = msgs.last_mut() {
                            if last.get("role").and_then(Value::as_str) == Some("user") {
                                if let Some(arr) =
                                    last.get_mut("content").and_then(Value::as_array_mut)
                                {
                                    let all_tool_results = !arr.is_empty()
                                        && arr.iter().all(|b| {
                                            b.get("type").and_then(Value::as_str)
                                                == Some("tool_result")
                                        });
                                    if all_tool_results {
                                        arr.push(tool_block.clone());
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        if !merged {
                            msgs.push(json!({
                                "role": "user",
                                "content": [tool_block]
                            }));
                        }
                    }
                }
            }
            let mut body = Map::new();
            body.insert("model".to_string(), json!(model_id));
            body.insert(
                "max_tokens".to_string(),
                json!(params.max_tokens.unwrap_or(4096)),
            );
            if !params.system_prompt.trim().is_empty() {
                body.insert("system".to_string(), json!(params.system_prompt));
            }
            body.insert("messages".to_string(), Value::Array(msgs));
            if let Some(tools) = parsed_tools {
                let mapped: Vec<Value> = tools
                    .into_iter()
                    .filter_map(|t| {
                        let f = t.get("function")?;
                        Some(json!({
                            "name": f.get("name")?.clone(),
                            "description": f.get("description").cloned().unwrap_or_else(|| json!("")),
                            "input_schema": f.get("parameters").cloned().unwrap_or_else(|| json!({"type":"object"})),
                        }))
                    })
                    .collect();
                if !mapped.is_empty() {
                    body.insert("tools".to_string(), Value::Array(mapped));
                }
            }
            if params.stream {
                body.insert("stream".to_string(), json!(true));
            }
            if let Some(raw_effort) = params
                .reasoning_effort
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let style = params
                    .reasoning_style
                    .unwrap_or(ReasoningParameterStyle::AnthropicOutputConfigEffort);
                match style {
                    ReasoningParameterStyle::None => {}
                    ReasoningParameterStyle::AnthropicThinking => match raw_effort {
                        "__off__" => {
                            body.insert("thinking".to_string(), json!({ "type": "disabled" }));
                        }
                        "__on__" => {
                            let budget: u32 = 2048;
                            body.remove("temperature");
                            let cur_max = body
                                .get("max_tokens")
                                .and_then(Value::as_u64)
                                .unwrap_or(4096) as u32;
                            if cur_max <= budget {
                                body.insert("max_tokens".to_string(), json!(budget + 2048));
                            }
                            body.insert(
                                "thinking".to_string(),
                                json!({ "type": "enabled", "budget_tokens": budget }),
                            );
                        }
                        other => {
                            if let Ok(budget) = other.parse::<u32>() {
                                if budget == 0 {
                                    body.insert(
                                        "thinking".to_string(),
                                        json!({ "type": "disabled" }),
                                    );
                                } else {
                                    body.remove("temperature");
                                    let cur_max = body
                                        .get("max_tokens")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(4096)
                                        as u32;
                                    if cur_max <= budget {
                                        body.insert("max_tokens".to_string(), json!(budget + 2048));
                                    }
                                    body.insert(
                                        "thinking".to_string(),
                                        json!({ "type": "enabled", "budget_tokens": budget }),
                                    );
                                }
                            } else {
                                body.insert(
                                    "output_config".to_string(),
                                    json!({ "effort": other }),
                                );
                            }
                        }
                    },
                    _ => match raw_effort {
                        "__off__" => {
                            body.insert("thinking".to_string(), json!({ "type": "disabled" }));
                        }
                        "__on__" => {
                            let budget: u32 = 2048;
                            body.remove("temperature");
                            let cur_max = body
                                .get("max_tokens")
                                .and_then(Value::as_u64)
                                .unwrap_or(4096) as u32;
                            if cur_max <= budget {
                                body.insert("max_tokens".to_string(), json!(budget + 2048));
                            }
                            body.insert(
                                "thinking".to_string(),
                                json!({ "type": "enabled", "budget_tokens": budget }),
                            );
                        }
                        level => {
                            body.insert("output_config".to_string(), json!({ "effort": level }));
                        }
                    },
                }
            }
            Ok(LlmHttpRequestSpec {
                method: HttpMethod::Post,
                url: format!("{base}/messages"),
                headers: vec![
                    HttpHeaderEntry {
                        name: "Content-Type".to_string(),
                        value: "application/json".to_string(),
                    },
                    HttpHeaderEntry {
                        name: "anthropic-version".to_string(),
                        value: "2023-06-01".to_string(),
                    },
                ],
                auth_injection: if params.has_api_key {
                    AuthInjection::XApiKey
                } else {
                    AuthInjection::None
                },
                body_json: Some(serde_json::to_string(&body).unwrap_or_else(|_| "{}".to_string())),
                timeout_secs,
            })
        }
        ProtocolFamily::GeminiGenerateContent => {
            let mut contents = Vec::new();
            for m in &params.messages {
                match m.role {
                    AgentMessageRole::System => {}
                    AgentMessageRole::User => {
                        let mut parts = Vec::new();
                        if let Some(ref img_url) = m.image_data_url {
                            if let Some((mime, b64)) = split_data_url(img_url) {
                                parts.push(json!({
                                    "inlineData": { "mimeType": mime, "data": b64 }
                                }));
                            }
                        }
                        parts.push(json!({ "text": m.content_text }));
                        contents.push(json!({ "role": "user", "parts": parts }));
                    }
                    AgentMessageRole::Assistant => {
                        let mut parts = Vec::new();
                        if !m.content_text.is_empty() {
                            parts.push(json!({ "text": m.content_text }));
                        }
                        for tc in &m.tool_calls {
                            let args_val: Value =
                                serde_json::from_str(&tc.args_json).unwrap_or_else(|_| json!({}));
                            parts.push(json!({
                                "functionCall": { "name": tc.name, "args": args_val }
                            }));
                        }
                        contents.push(json!({ "role": "model", "parts": parts }));
                    }
                    AgentMessageRole::Tool => {
                        let resp_val: Value = serde_json::from_str(&m.content_text)
                            .unwrap_or_else(|_| json!({ "result": m.content_text }));
                        contents.push(json!({
                            "role": "user",
                            "parts": [{
                                "functionResponse": {
                                    "name": m.tool_name.clone().unwrap_or_else(|| "tool".to_string()),
                                    "response": resp_val,
                                }
                            }]
                        }));
                    }
                }
            }
            let mut body = Map::new();
            if !params.system_prompt.trim().is_empty() {
                body.insert(
                    "systemInstruction".to_string(),
                    json!({ "parts": [{ "text": params.system_prompt }] }),
                );
            }
            body.insert("contents".to_string(), Value::Array(contents));
            if let Some(tools) = parsed_tools {
                let decls: Vec<Value> = tools
                    .into_iter()
                    .filter_map(|t| {
                        let f = t.get("function")?;
                        Some(json!({
                            "name": f.get("name")?.clone(),
                            "description": f.get("description").cloned().unwrap_or_else(|| json!("")),
                            "parameters": f.get("parameters").cloned().unwrap_or_else(|| json!({"type":"object"})),
                        }))
                    })
                    .collect();
                if !decls.is_empty() {
                    body.insert(
                        "tools".to_string(),
                        json!([{ "functionDeclarations": decls }]),
                    );
                }
            }
            if let Some(raw_effort) = params
                .reasoning_effort
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let style = params
                    .reasoning_style
                    .unwrap_or(ReasoningParameterStyle::GeminiThinkingLevel);
                // Strictly isolate Gemini `thinkingLevel` vs `thinkingBudget` (mutually exclusive).
                let thinking_cfg: Option<Value> = match style {
                    ReasoningParameterStyle::None => None,
                    ReasoningParameterStyle::GeminiThinkingLevel => {
                        if raw_effort == "__on__" || raw_effort == "__off__" {
                            None
                        } else {
                            Some(json!({ "thinkingLevel": raw_effort }))
                        }
                    }
                    ReasoningParameterStyle::GeminiThinkingBudget => match raw_effort {
                        "__off__" => Some(json!({ "thinkingBudget": 0 })),
                        "__on__" => None,
                        other => other
                            .parse::<u32>()
                            .ok()
                            .map(|n| json!({ "thinkingBudget": n })),
                    },
                    _ => {
                        if raw_effort == "__off__" {
                            Some(json!({ "thinkingBudget": 0 }))
                        } else if raw_effort == "__on__" {
                            None
                        } else {
                            Some(json!({ "thinkingLevel": raw_effort }))
                        }
                    }
                };
                if let Some(tc) = thinking_cfg {
                    body.insert(
                        "generationConfig".to_string(),
                        json!({ "thinkingConfig": tc }),
                    );
                }
            }
            let gemini_model_id = model_id.strip_prefix("models/").unwrap_or(model_id);
            let url = if params.stream {
                format!("{base}/models/{gemini_model_id}:streamGenerateContent?alt=sse")
            } else {
                format!("{base}/models/{gemini_model_id}:generateContent")
            };
            Ok(LlmHttpRequestSpec {
                method: HttpMethod::Post,
                url,
                headers: vec![HttpHeaderEntry {
                    name: "Content-Type".to_string(),
                    value: "application/json".to_string(),
                }],
                auth_injection: if params.has_api_key {
                    AuthInjection::XGoogApiKey
                } else {
                    AuthInjection::None
                },
                body_json: Some(serde_json::to_string(&body).unwrap_or_else(|_| "{}".to_string())),
                timeout_secs,
            })
        }
    }
}

/// Parses a non-streaming multi-turn agent response across OpenAI, Anthropic, and Gemini.
pub fn parse_agent_chat_response(
    protocol: ProtocolFamily,
    raw_body: &str,
) -> Result<AgentChatResponse, LlmMappedError> {
    let val: Value = serde_json::from_str(raw_body).map_err(|e| {
        invalid_response_error(
            "响应格式异常",
            format!("invalid JSON response: {e}"),
            "请检查模型服务返回格式是否正确",
        )
    })?;
    match protocol {
        ProtocolFamily::OpenAiCompatible => {
            let choice = val
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .ok_or_else(|| {
                    invalid_response_error(
                        "响应格式异常",
                        "missing choices[0]",
                        "请检查模型服务返回格式是否正确",
                    )
                })?;
            let msg = choice.get("message").ok_or_else(|| {
                invalid_response_error(
                    "响应格式异常",
                    "missing choices[0].message",
                    "请检查模型服务返回格式是否正确",
                )
            })?;
            let text = msg
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut tool_calls = Vec::new();
            if let Some(arr) = msg.get("tool_calls").and_then(Value::as_array) {
                for (idx, tc) in arr.iter().enumerate() {
                    let id = tc
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("call_{idx}"));
                    let f = tc.get("function");
                    let name = f
                        .and_then(|o| o.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let args_json = match f.and_then(|o| o.get("arguments")) {
                        Some(Value::String(s)) => s.clone(),
                        Some(other) => other.to_string(),
                        None => "{}".to_string(),
                    };
                    if !name.is_empty() {
                        tool_calls.push(AgentToolCall {
                            id,
                            name,
                            args_json,
                        });
                    }
                }
            }
            let finish_reason = choice
                .get("finish_reason")
                .and_then(Value::as_str)
                .map(str::to_string);
            Ok(AgentChatResponse {
                text,
                tool_calls,
                finish_reason,
            })
        }
        ProtocolFamily::AnthropicMessages => {
            let mut text = String::new();
            let mut tool_calls = Vec::new();
            if let Some(arr) = val.get("content").and_then(Value::as_array) {
                for block in arr {
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(t) = block.get("text").and_then(Value::as_str) {
                                text.push_str(t);
                            }
                        }
                        Some("tool_use") => {
                            let id = block
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("tool_use")
                                .to_string();
                            let name = block
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let args_json = block
                                .get("input")
                                .map(|v| v.to_string())
                                .unwrap_or_else(|| "{}".to_string());
                            if !name.is_empty() {
                                tool_calls.push(AgentToolCall {
                                    id,
                                    name,
                                    args_json,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            let finish_reason = val
                .get("stop_reason")
                .and_then(Value::as_str)
                .map(str::to_string);
            Ok(AgentChatResponse {
                text,
                tool_calls,
                finish_reason,
            })
        }
        ProtocolFamily::GeminiGenerateContent => {
            let mut text = String::new();
            let mut tool_calls = Vec::new();
            let cand = val
                .get("candidates")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first());
            if let Some(parts) = cand
                .and_then(|c| c.get("content"))
                .and_then(|c| c.get("parts"))
                .and_then(Value::as_array)
            {
                for (idx, part) in parts.iter().enumerate() {
                    if part.get("thought").and_then(Value::as_bool) == Some(true) {
                        continue;
                    }
                    if let Some(t) = part.get("text").and_then(Value::as_str) {
                        text.push_str(t);
                    }
                    if let Some(fc) = part.get("functionCall") {
                        let name = fc
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let args_json = fc
                            .get("args")
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "{}".to_string());
                        if !name.is_empty() {
                            tool_calls.push(AgentToolCall {
                                id: format!("gem_call_{idx}"),
                                name,
                                args_json,
                            });
                        }
                    }
                }
            }
            let finish_reason = cand
                .and_then(|c| c.get("finishReason"))
                .and_then(Value::as_str)
                .map(str::to_string);
            Ok(AgentChatResponse {
                text,
                tool_calls,
                finish_reason,
            })
        }
    }
}

/// Parses one SSE `data:` payload line across OpenAI, Anthropic, and Gemini.
#[must_use]
pub fn parse_agent_sse_chunk(protocol: ProtocolFamily, data_line: &str) -> AgentSseChunk {
    let trimmed = data_line.trim();
    if trimmed.is_empty() {
        return AgentSseChunk {
            text_delta: String::new(),
            tool_call_deltas: Vec::new(),
            done: false,
            finish_reason: None,
        };
    }
    if trimmed == "[DONE]" {
        return AgentSseChunk {
            text_delta: String::new(),
            tool_call_deltas: Vec::new(),
            done: true,
            finish_reason: Some("stop".to_string()),
        };
    }
    let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
        return AgentSseChunk {
            text_delta: String::new(),
            tool_call_deltas: Vec::new(),
            done: false,
            finish_reason: None,
        };
    };
    match protocol {
        ProtocolFamily::OpenAiCompatible => {
            let choice = val
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|a| a.first());
            let delta = choice.and_then(|c| c.get("delta"));
            let text_delta = delta
                .and_then(|d| d.get("content"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut tool_call_deltas = Vec::new();
            if let Some(arr) = delta
                .and_then(|d| d.get("tool_calls"))
                .and_then(Value::as_array)
            {
                for (idx, tc) in arr.iter().enumerate() {
                    let id = tc
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            tc.get("index")
                                .and_then(Value::as_u64)
                                .map(|i| format!("idx_{i}"))
                                .unwrap_or_else(|| format!("idx_{idx}"))
                        });
                    let f = tc.get("function");
                    let name = f
                        .and_then(|o| o.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let args_json = f
                        .and_then(|o| o.get("arguments"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    tool_call_deltas.push(AgentToolCall {
                        id,
                        name,
                        args_json,
                    });
                }
            }
            let finish_reason = choice
                .and_then(|c| c.get("finish_reason"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let done = finish_reason.is_some();
            AgentSseChunk {
                text_delta,
                tool_call_deltas,
                done,
                finish_reason,
            }
        }
        ProtocolFamily::AnthropicMessages => {
            let ev_type = val.get("type").and_then(Value::as_str).unwrap_or("");
            let mut text_delta = String::new();
            let mut tool_call_deltas = Vec::new();
            let mut done = false;
            let mut finish_reason = None;
            match ev_type {
                "content_block_start" => {
                    if let Some(cb) = val.get("content_block") {
                        if cb.get("type").and_then(Value::as_str) == Some("tool_use") {
                            let idx = val.get("index").and_then(Value::as_u64);
                            let raw_id = cb
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let block_id = match (idx, raw_id.is_empty()) {
                                (Some(i), true) => format!("idx_{i}"),
                                // Encode block index alongside real tool_use id so callers map `idx_N` deltas exactly (P1-3).
                                (Some(i), false) => format!("idx_{i}:{raw_id}"),
                                (None, _) => raw_id,
                            };
                            tool_call_deltas.push(AgentToolCall {
                                id: block_id,
                                name: cb
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                args_json: String::new(),
                            });
                        }
                    }
                }
                "content_block_delta" => {
                    if let Some(d) = val.get("delta") {
                        match d.get("type").and_then(Value::as_str) {
                            Some("text_delta") => {
                                if let Some(t) = d.get("text").and_then(Value::as_str) {
                                    text_delta.push_str(t);
                                }
                            }
                            Some("input_json_delta") => {
                                let part = d
                                    .get("partial_json")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let idx = val.get("index").and_then(Value::as_u64).unwrap_or(0);
                                tool_call_deltas.push(AgentToolCall {
                                    id: format!("idx_{idx}"),
                                    name: String::new(),
                                    args_json: part,
                                });
                            }
                            _ => {}
                        }
                    }
                }
                "message_stop" => {
                    done = true;
                    finish_reason = Some("stop".to_string());
                }
                "message_delta" => {
                    finish_reason = val
                        .get("delta")
                        .and_then(|d| d.get("stop_reason"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    if finish_reason.is_some() {
                        done = true;
                    }
                }
                _ => {}
            }
            AgentSseChunk {
                text_delta,
                tool_call_deltas,
                done,
                finish_reason,
            }
        }
        ProtocolFamily::GeminiGenerateContent => {
            let parsed = parse_agent_chat_response(protocol, trimmed).ok();
            let (text_delta, tool_call_deltas, finish_reason) = match parsed {
                Some(r) => (r.text, r.tool_calls, r.finish_reason),
                None => (String::new(), Vec::new(), None),
            };
            let done = finish_reason.is_some();
            AgentSseChunk {
                text_delta,
                tool_call_deltas,
                done,
                finish_reason,
            }
        }
    }
}

/// Returns `true` when an HTTP error indicates the provider does not support native `tools[]`
/// and the host should downgrade to the compact JSON Protocol fallback (Design v3 P1-7).
#[must_use]
pub fn should_fallback_to_json_protocol(http_status: Option<u16>, raw_body: &str) -> bool {
    if !matches!(http_status, Some(400 | 404 | 422 | 501)) {
        return false;
    }
    let lower = raw_body.to_ascii_lowercase();
    lower.contains("tool")
        || lower.contains("function_call")
        || lower.contains("function calling")
        || lower.contains("tool_choice")
}

/// Returns `true` when an HTTP 400/422 error indicates a text-only model rejected image inputs
/// and the host should strip `image_data_url` while keeping the local attachment pending (Design v3 P2-4).
#[must_use]
pub fn should_strip_images_on_error(http_status: Option<u16>, raw_body: &str) -> bool {
    if !matches!(http_status, Some(400 | 422)) {
        return false;
    }
    let lower = raw_body.to_ascii_lowercase();
    lower.contains("image_url")
        || lower.contains("multimodal")
        || lower.contains("vision")
        || lower.contains("does not support image")
        || lower.contains("image input")
}

/// Returns `true` when an HTTP 400/422 error indicates the provider/model rejected a reasoning or
/// thinking parameter, so the transport layer should strip `reasoning_effort` and retry once
/// losslessly (Pillar B §3.4.3).
#[must_use]
pub fn should_strip_reasoning_on_error(http_status: Option<u16>, raw_body: &str) -> bool {
    if !matches!(http_status, Some(400 | 422)) {
        return false;
    }
    let lower = raw_body.to_ascii_lowercase();
    if lower.contains("reasoning_effort")
        || lower.contains("reasoning")
        || lower.contains("thinkingconfig")
        || lower.contains("thinking_level")
        || lower.contains("thinking_budget")
        || lower.contains("output_config")
        || lower.contains("budget_tokens")
        || lower.contains("unsupported_parameter")
        || lower.contains("unknown field")
        || lower.contains("extra_forbidden")
    {
        return true;
    }
    lower.contains("invalid_request_error") && (lower.contains("effort") || lower.contains("think"))
}

#[cfg(test)]
mod agent_protocol_regression_tests {
    use super::*;

    #[test]
    fn p1_3_anthropic_sse_encodes_block_index_when_preceded_by_text_block() {
        let start_ev = r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_01","name":"set_theme"}}"#;
        let delta_ev = r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"style\":\"retro_arcade\"}"}}"#;

        let parsed_start = parse_agent_sse_chunk(ProtocolFamily::AnthropicMessages, start_ev);
        assert_eq!(parsed_start.tool_call_deltas.len(), 1);
        assert_eq!(parsed_start.tool_call_deltas[0].id, "idx_1:toolu_01");
        assert_eq!(parsed_start.tool_call_deltas[0].name, "set_theme");

        let parsed_delta = parse_agent_sse_chunk(ProtocolFamily::AnthropicMessages, delta_ev);
        assert_eq!(parsed_delta.tool_call_deltas.len(), 1);
        assert_eq!(parsed_delta.tool_call_deltas[0].id, "idx_1");
        assert_eq!(
            parsed_delta.tool_call_deltas[0].args_json,
            r#"{"style":"retro_arcade"}"#
        );
    }

    #[test]
    fn p1_4_anthropic_coalesces_consecutive_tool_results_into_single_user_turn() {
        let req = build_agent_chat_request(&AgentChatRequestParams {
            protocol: ProtocolFamily::AnthropicMessages,
            base_url: "https://api.anthropic.com".to_string(),
            model_id: "claude-sonnet-4".to_string(),
            system_prompt: "hi".to_string(),
            messages: vec![
                AgentChatMessage {
                    role: AgentMessageRole::User,
                    content_text: "check both".to_string(),
                    tool_calls: vec![],
                    tool_call_id: None,
                    tool_name: None,
                    image_data_url: None,
                },
                AgentChatMessage {
                    role: AgentMessageRole::Assistant,
                    content_text: String::new(),
                    tool_calls: vec![
                        AgentToolCall {
                            id: "t1".to_string(),
                            name: "list_islands".to_string(),
                            args_json: "{}".to_string(),
                        },
                        AgentToolCall {
                            id: "t2".to_string(),
                            name: "list_memories".to_string(),
                            args_json: "{}".to_string(),
                        },
                    ],
                    tool_call_id: None,
                    tool_name: None,
                    image_data_url: None,
                },
                AgentChatMessage {
                    role: AgentMessageRole::Tool,
                    content_text: "{\"ok\":true,\"a\":1}".to_string(),
                    tool_calls: vec![],
                    tool_call_id: Some("t1".to_string()),
                    tool_name: Some("list_islands".to_string()),
                    image_data_url: None,
                },
                AgentChatMessage {
                    role: AgentMessageRole::Tool,
                    content_text: "{\"ok\":true,\"b\":2}".to_string(),
                    tool_calls: vec![],
                    tool_call_id: Some("t2".to_string()),
                    tool_name: Some("list_memories".to_string()),
                    image_data_url: None,
                },
            ],
            tools_json: None,
            max_tokens: Some(1024),
            temperature: 0.2,
            is_reasoning_model: Some(false),
            stream: false,
            has_api_key: true,
            timeout_secs: 30,
            reasoning_effort: None,
            reasoning_style: None,
        })
        .expect("build anthropic request");
        let body: Value = serde_json::from_str(req.body_json.as_deref().unwrap()).unwrap();
        let msgs = body["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3, "expected user, assistant, coalesced user");
        assert_eq!(msgs[2]["role"], "user");
        let blocks = msgs[2]["content"].as_array().unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["tool_use_id"], "t1");
        assert_eq!(blocks[1]["tool_use_id"], "t2");
    }

    #[test]
    fn p1_4_gemini_skips_thought_parts_and_strips_models_prefix() {
        let req = build_agent_chat_request(&AgentChatRequestParams {
            protocol: ProtocolFamily::GeminiGenerateContent,
            base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            model_id: "models/gemini-2.5-flash".to_string(),
            system_prompt: String::new(),
            messages: vec![AgentChatMessage {
                role: AgentMessageRole::User,
                content_text: "hello".to_string(),
                tool_calls: vec![],
                tool_call_id: None,
                tool_name: None,
                image_data_url: None,
            }],
            tools_json: None,
            max_tokens: None,
            temperature: 0.2,
            is_reasoning_model: Some(false),
            stream: false,
            has_api_key: true,
            timeout_secs: 30,
            reasoning_effort: None,
            reasoning_style: None,
        })
        .expect("build gemini request");
        assert!(
            req.url.contains("/models/gemini-2.5-flash:generateContent"),
            "unexpected URL: {}",
            req.url
        );
        assert!(!req.url.contains("/models/models/"));

        let resp_raw = r#"{
            "candidates": [{
                "content": {
                    "parts": [
                        {"thought": true, "text": "internal secret chain of thought"},
                        {"text": "Hello!"}
                    ]
                },
                "finishReason": "STOP"
            }]
        }"#;
        let parsed =
            parse_agent_chat_response(ProtocolFamily::GeminiGenerateContent, resp_raw).unwrap();
        assert_eq!(parsed.text, "Hello!");
        assert!(!parsed.text.contains("internal secret"));
    }
}
