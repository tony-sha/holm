use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use thiserror::Error;

use crate::diagnostics::{invalid_response_error, LlmMappedError};
use crate::models::DiscoveredModelRaw;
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
