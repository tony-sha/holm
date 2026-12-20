use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::presets::ProtocolFamily;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransportErrorKind {
    None,
    TimedOut,
    CannotConnect,
    NetworkOffline,
    TlsFailure,
    AppTransportSecurity,
    Cancelled,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LlmErrorCategory {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmMappedError {
    pub category: LlmErrorCategory,
    pub http_status: Option<u16>,
    pub title: String,
    pub message: String,
    pub actionable_hint: String,
    pub retryable: bool,
}

#[derive(Default)]
struct ParsedErrorSignals {
    code: String,
    error_type: String,
    status: String,
    message: String,
}

fn extract_error_signals(raw_body: &str) -> ParsedErrorSignals {
    let Ok(val) = serde_json::from_str::<Value>(raw_body) else {
        return ParsedErrorSignals::default();
    };
    let err_obj = val.get("error").unwrap_or(&val);
    let get_lower = |obj: &Value, key: &str| -> String {
        obj.get(key)
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .unwrap_or_default()
    };
    ParsedErrorSignals {
        code: get_lower(err_obj, "code"),
        error_type: get_lower(err_obj, "type"),
        status: get_lower(err_obj, "status"),
        message: get_lower(err_obj, "message"),
    }
}

fn protocol_label(protocol: ProtocolFamily) -> &'static str {
    match protocol {
        ProtocolFamily::OpenAiCompatible => "OpenAI 兼容接口",
        ProtocolFamily::AnthropicMessages => "Anthropic 接口",
        ProtocolFamily::GeminiGenerateContent => "Gemini 接口",
    }
}

pub(crate) fn invalid_response_error(
    title: impl Into<String>,
    message: impl Into<String>,
    actionable_hint: impl Into<String>,
) -> LlmMappedError {
    LlmMappedError {
        category: LlmErrorCategory::InvalidResponse,
        http_status: Some(200),
        title: title.into(),
        message: message.into(),
        actionable_hint: actionable_hint.into(),
        retryable: false,
    }
}

/// Maps HTTP status codes, heterogeneous JSON error bodies, and transport errors into user-friendly diagnostics.
///
/// Guarantees that raw JSON payloads (`{` / `}`) are never leaked into user-facing fields.
pub fn map_llm_error(
    protocol: ProtocolFamily,
    http_status: Option<u16>,
    raw_body: &str,
    transport_error: TransportErrorKind,
) -> LlmMappedError {
    let proto = protocol_label(protocol);

    match transport_error {
        TransportErrorKind::None => {}
        TransportErrorKind::Cancelled => {
            return LlmMappedError {
                category: LlmErrorCategory::Cancelled,
                http_status,
                title: "请求已取消".to_string(),
                message: format!("{proto}请求在完成前被取消。"),
                actionable_hint: "如需继续，请重新发起测试或生成操作。".to_string(),
                retryable: false,
            };
        }
        TransportErrorKind::TimedOut => {
            return LlmMappedError {
                category: LlmErrorCategory::Timeout,
                http_status,
                title: "连接模型服务超时".to_string(),
                message: format!("等待 {proto}响应超时，未能按时收到结果。"),
                actionable_hint: "请检查网络连接、系统代理设置，或确认目标服务响应是否过慢。"
                    .to_string(),
                retryable: true,
            };
        }
        TransportErrorKind::CannotConnect | TransportErrorKind::NetworkOffline => {
            return LlmMappedError {
                category: LlmErrorCategory::NetworkUnreachable,
                http_status,
                title: "无法连接到服务器".to_string(),
                message: format!("无法建立到 {proto}端点的网络连接。"),
                actionable_hint:
                    "若是本机模型（Ollama/LM Studio），请确认本地应用已启动；若是云端模型，请检查网络与代理。"
                        .to_string(),
                retryable: true,
            };
        }
        TransportErrorKind::AppTransportSecurity => {
            return LlmMappedError {
                category: LlmErrorCategory::TlsError,
                http_status,
                title: "明文 HTTP 被系统安全策略拦截".to_string(),
                message: "Apple 应用传输安全策略（ATS）阻止了明文 HTTP 公网连接。".to_string(),
                actionable_hint:
                    "公网端点请改用 https://；本地或局域网服务请确认在局域网地址范围。".to_string(),
                retryable: false,
            };
        }
        TransportErrorKind::TlsFailure => {
            return LlmMappedError {
                category: LlmErrorCategory::TlsError,
                http_status,
                title: "HTTPS 安全握手失败".to_string(),
                message: format!("连接 {proto}时 TLS/SSL 证书校验或握手失败。"),
                actionable_hint: "请检查 Base URL 证书配置或系统代理的 HTTPS 拦截设置。"
                    .to_string(),
                retryable: false,
            };
        }
        TransportErrorKind::Other => {
            if http_status.is_none() {
                return LlmMappedError {
                    category: LlmErrorCategory::NetworkUnreachable,
                    http_status: None,
                    title: "网络传输异常".to_string(),
                    message: format!("请求 {proto}时发生底层网络传输错误。"),
                    actionable_hint: "请检查网络连接、DNS 或代理设置后重试。".to_string(),
                    retryable: true,
                };
            }
        }
    }

    let Some(status) = http_status else {
        return LlmMappedError {
            category: LlmErrorCategory::MissingCredentials,
            http_status: None,
            title: "尚未配置 API Key".to_string(),
            message: "当前模型渠道需要提供有效的访问密钥后才能发起请求。".to_string(),
            actionable_hint: "请填入对应服务商密钥或选择在线的本机 Ollama/LM Studio 服务。"
                .to_string(),
            retryable: false,
        };
    };

    let signals = extract_error_signals(raw_body);
    let body_lower = raw_body.to_ascii_lowercase();
    let has_signal = |needle: &str| {
        signals.code.contains(needle)
            || signals.error_type.contains(needle)
            || signals.status.contains(needle)
            || signals.message.contains(needle)
            || body_lower.contains(needle)
    };

    match status {
        401 => LlmMappedError {
            category: LlmErrorCategory::InvalidApiKey,
            http_status: Some(401),
            title: "API Key 无效或已过期".to_string(),
            message: format!("{proto}拒绝了当前身份凭据（HTTP 401）。"),
            actionable_hint: "请检查密钥是否复制完整（含前缀），或前往服务商控制台重新生成。"
                .to_string(),
            retryable: false,
        },
        403 => LlmMappedError {
            category: LlmErrorCategory::PermissionDenied,
            http_status: Some(403),
            title: "当前密钥无权限访问该模型或地区受限".to_string(),
            message: format!("{proto}返回访问被拒绝（HTTP 403）。"),
            actionable_hint: "请核对账号权限、项目白名单或网络出口地区。".to_string(),
            retryable: false,
        },
        429 => {
            if has_signal("insufficient_quota")
                || has_signal("billing")
                || has_signal("credit")
                || has_signal("balance")
            {
                LlmMappedError {
                    category: LlmErrorCategory::InsufficientQuota,
                    http_status: Some(429),
                    title: "账户余额或额度已耗尽".to_string(),
                    message: format!("{proto}报告当前账户配额不足或已欠费（HTTP 429）。"),
                    actionable_hint: "请前往对应服务商账单控制台充值或更换其他可用模型。"
                        .to_string(),
                    retryable: false,
                }
            } else {
                LlmMappedError {
                    category: LlmErrorCategory::RateLimited,
                    http_status: Some(429),
                    title: "请求过于频繁（触发限流）".to_string(),
                    message: format!("{proto}当前触发速率或并发限制（HTTP 429）。"),
                    actionable_hint: "服务商临时限制了请求速率，请稍后重试或切换低并发模型。"
                        .to_string(),
                    retryable: true,
                }
            }
        }
        404 => LlmMappedError {
            category: LlmErrorCategory::ModelOrEndpointNotFound,
            http_status: Some(404),
            title: "未找到指定模型或接口路径错误".to_string(),
            message: format!("{proto}返回资源不存在（HTTP 404）。"),
            actionable_hint:
                "请重新选择可用模型，或检查 Model ID 与 Base URL；Holm 不会自动切换模型。"
                    .to_string(),
            retryable: false,
        },
        400 | 422 => {
            if has_signal("api_key_invalid")
                || has_signal("api key not valid")
                || has_signal("invalid_api_key")
            {
                LlmMappedError {
                    category: LlmErrorCategory::InvalidApiKey,
                    http_status: Some(status),
                    title: "API Key 无效或已过期".to_string(),
                    message: format!("{proto}拒绝了当前 API Key（HTTP {status}）。"),
                    actionable_hint:
                        "请检查密钥是否复制完整（含前缀），或前往服务商控制台重新生成。".to_string(),
                    retryable: false,
                }
            } else if has_signal("model")
                || has_signal("context_length")
                || has_signal("max_tokens")
                || has_signal("max_completion_tokens")
                || has_signal("temperature")
                || has_signal("unsupported")
                || has_signal("invalid_argument")
            {
                LlmMappedError {
                    category: LlmErrorCategory::BadRequestOrUnsupportedModel,
                    http_status: Some(status),
                    title: "当前模型不支持该请求参数".to_string(),
                    message: format!("{proto}拒绝了请求参数或模型配置（HTTP {status}）。"),
                    actionable_hint:
                        "请重新选择可用模型，或确认所选协议族与服务商匹配；Holm 不会自动切换模型。"
                            .to_string(),
                    retryable: false,
                }
            } else {
                LlmMappedError {
                    category: LlmErrorCategory::BadRequestOrUnsupportedModel,
                    http_status: Some(status),
                    title: "请求参数不被服务商接受".to_string(),
                    message: format!("{proto}返回请求无效（HTTP {status}）。"),
                    actionable_hint: "请确认 Model ID、Base URL 及所选协议族配置正确。".to_string(),
                    retryable: false,
                }
            }
        }
        408 | 504 => LlmMappedError {
            category: LlmErrorCategory::Timeout,
            http_status: Some(status),
            title: "连接模型服务超时".to_string(),
            message: format!("{proto}处理超时（HTTP {status}）。"),
            actionable_hint: "请检查网络连接、系统代理设置，或确认目标服务响应是否过慢。"
                .to_string(),
            retryable: true,
        },
        500 | 502 | 503 | 529 => LlmMappedError {
            category: LlmErrorCategory::ServerOverloaded,
            http_status: Some(status),
            title: "服务商暂时过载或维护中".to_string(),
            message: format!("{proto}返回服务端临时故障（HTTP {status}）。"),
            actionable_hint: "请稍后重试，或手动重新选择模型；Holm 不会自动切换模型。".to_string(),
            retryable: true,
        },
        200..=299 => invalid_response_error(
            "模型返回了空内容、被安全策略拦截或格式异常",
            format!("{proto}返回了成功状态码，但响应内容不可用或格式异常。"),
            "请确认接口地址遵循所选协议族，或重试/切换模型。",
        ),
        _ => LlmMappedError {
            category: if status >= 500 {
                LlmErrorCategory::ServerOverloaded
            } else {
                LlmErrorCategory::InvalidResponse
            },
            http_status: Some(status),
            title: "模型服务返回异常状态".to_string(),
            message: format!("{proto}返回未预期的状态码（HTTP {status}）。"),
            actionable_hint: "请核对服务商状态、Base URL 与协议族配置后重试。".to_string(),
            retryable: status >= 500,
        },
    }
}
