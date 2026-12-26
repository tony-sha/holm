//! Pillar B reproducible probe for vendor-declared reasoning metadata and wire serialization.
//!
//! Modes:
//!   discover --url <url> --protocol <openai|anthropic|gemini|ollama-tags> [--out <file>]
//!   fixture  --base-url <http://127.0.0.1:18084> [--out <file>]
//!
//! The `fixture` mode speaks real HTTP to a local mock fixture server (passed via `--base-url`)
//! and drives the real Rust `parse_models_response`, `parse_ollama_show_capability`,
//! `build_agent_chat_request`, `parse_agent_chat_response`, and
//! `should_strip_reasoning_on_error` functions. It uses no external dependencies and
//! never prints or persists credentials.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use holm_model_hub::{
    build_agent_chat_request, parse_agent_chat_response, parse_models_response,
    parse_ollama_show_capability, parse_ollama_tags_response, should_strip_reasoning_on_error,
    AgentChatMessage, AgentChatRequestParams, AgentMessageRole, DiscoveredModelRaw, HttpMethod,
    LlmHttpRequestSpec, ModelReasoningCapability, ProtocolFamily, ReasoningCapabilitySupport,
    ReasoningParameterStyle,
};
use serde_json::{json, Value};

struct HttpResponse {
    status: u16,
    body: String,
}

fn http_request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> Result<HttpResponse, String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("invalid URL: {url}"))?;
    if scheme != "http" {
        return Err(format!("only http fixture URLs are supported: {url}"));
    }
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (
            h,
            p.parse::<u16>()
                .map_err(|_| format!("invalid port in URL: {url}"))?,
        ),
        None => (host_port, 80),
    };
    let mut stream = TcpStream::connect((host, port))
        .map_err(|e| format!("connect {host}:{port} failed: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(15)))
        .map_err(|e| e.to_string())?;

    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = body {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    if let Some(body) = body {
        request.push_str(body);
    }
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("write failed: {e}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("read failed: {e}"))?;

    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response: missing header terminator".to_string())?;
    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = header_text.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "missing status line".to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| format!("invalid status line: {status_line}"))?
        .parse::<u16>()
        .map_err(|_| format!("invalid status code: {status_line}"))?;
    let mut response_headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            response_headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let body_bytes = &raw[header_end + 4..];
    let decoded = if response_headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        decode_chunked(body_bytes)?
    } else if let Some(len) = response_headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
    {
        body_bytes[..len.min(body_bytes.len())].to_vec()
    } else {
        body_bytes.to_vec()
    };
    Ok(HttpResponse {
        status,
        body: String::from_utf8_lossy(&decoded).into_owned(),
    })
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line_end = data
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| "malformed chunked body".to_string())?;
        let size_text = String::from_utf8_lossy(&data[..line_end]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| format!("invalid chunk size: {size_text}"))?;
        data = &data[line_end + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size + 2 {
            return Err("truncated chunked body".to_string());
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
    Ok(out)
}

fn parse_protocol(name: &str) -> Result<ProtocolFamily, String> {
    match name {
        "openai" | "openai-compatible" => Ok(ProtocolFamily::OpenAiCompatible),
        "anthropic" => Ok(ProtocolFamily::AnthropicMessages),
        "gemini" => Ok(ProtocolFamily::GeminiGenerateContent),
        other => Err(format!("unsupported protocol: {other}")),
    }
}

fn protocol_name(protocol: ProtocolFamily) -> &'static str {
    match protocol {
        ProtocolFamily::OpenAiCompatible => "openai",
        ProtocolFamily::AnthropicMessages => "anthropic",
        ProtocolFamily::GeminiGenerateContent => "gemini",
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|idx| args.get(idx + 1).cloned())
}

fn ensure(cond: bool, message: impl Into<String>) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(message.into())
    }
}

fn discover_summary(
    protocol_label: &str,
    source_url: &str,
    status: u16,
    raw_len: usize,
    models: &[DiscoveredModelRaw],
) -> Value {
    let mut explicit = 0usize;
    let mut toggle = 0usize;
    let mut omitted = 0usize;
    let mut with_default = 0usize;
    let mut empty_levels_with_capability = 0usize;
    let mut styles: BTreeMap<String, usize> = BTreeMap::new();
    let mut model_rows = Vec::new();
    for model in models {
        match &model.reasoning_capability {
            Some(cap) => {
                if cap.support == ReasoningCapabilitySupport::ExplicitLevels {
                    explicit += 1;
                } else if cap.support == ReasoningCapabilitySupport::BooleanToggle {
                    toggle += 1;
                } else {
                    omitted += 1;
                }
                if cap.default_level.is_some() {
                    with_default += 1;
                }
                if cap.available_levels.is_empty()
                    && cap.support != ReasoningCapabilitySupport::UnsupportedOrOmitted
                {
                    empty_levels_with_capability += 1;
                }
                let style = serde_json::to_string(&cap.parameter_style)
                    .unwrap_or_else(|_| "\"unknown\"".to_string())
                    .trim_matches('"')
                    .to_string();
                *styles.entry(style).or_insert(0) += 1;
            }
            None => omitted += 1,
        }
        model_rows.push(json!({
            "id": model.raw_id,
            "display_name": model.display_hint,
            "owned_by": model.owned_by,
            "reasoning_capability": model.reasoning_capability,
        }));
    }
    json!({
        "protocol": protocol_label,
        "source_url": source_url,
        "http_status": status,
        "raw_response_bytes": raw_len,
        "model_count": models.len(),
        "stats": {
            "explicit_levels": explicit,
            "boolean_toggle": toggle,
            "unsupported_or_omitted": omitted,
            "with_default_level": with_default,
            "empty_levels_with_capability": empty_levels_with_capability,
            "styles": styles,
        },
        "models": model_rows,
    })
}

fn run_discover(args: &[String]) -> Result<(), String> {
    let url = flag(args, "--url").ok_or_else(|| "discover requires --url".to_string())?;
    let protocol_arg =
        flag(args, "--protocol").ok_or_else(|| "discover requires --protocol".to_string())?;
    let out_path = flag(args, "--out");
    let evidence_class =
        flag(args, "--evidence-class").unwrap_or_else(|| "local_http_fixture".to_string());
    let bearer_token = flag(args, "--bearer-token");

    let mut headers = Vec::new();
    if let Some(token) = bearer_token {
        headers.push(("Authorization".to_string(), format!("Bearer {token}")));
    }
    let response = http_request("GET", &url, &headers, None)?;
    if response.status != 200 {
        return Err(format!("GET {url} returned HTTP {}", response.status));
    }
    let models = if protocol_arg == "ollama-tags" {
        parse_ollama_tags_response(&response.body)
            .map_err(|e| format!("parse_ollama_tags_response failed: {e:?}"))?
    } else {
        let protocol = parse_protocol(&protocol_arg)?;
        parse_models_response(protocol, &response.body)
            .map_err(|e| format!("parse_models_response failed: {e:?}"))?
    };
    let summary = discover_summary(
        &protocol_arg,
        &url,
        response.status,
        response.body.len(),
        &models,
    );
    let output = json!({
        "evidence_class": evidence_class,
        "tool": "holm-model-hub pillar_b_fixture_probe (Rust)",
        "discovery": summary,
        "all_passed": true,
    });
    let text = serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?;
    if let Some(path) = out_path {
        std::fs::write(&path, format!("{text}\n")).map_err(|e| format!("write {path}: {e}"))?;
    }
    println!("{text}");
    Ok(())
}

fn find_model<'a>(
    models: &'a [DiscoveredModelRaw],
    id: &str,
) -> Result<&'a DiscoveredModelRaw, String> {
    models
        .iter()
        .find(|m| m.raw_id == id)
        .ok_or_else(|| format!("model {id} not found in discovery response"))
}

fn capability_for<'a>(
    models: &'a [DiscoveredModelRaw],
    id: &str,
) -> Result<&'a ModelReasoningCapability, String> {
    find_model(models, id)?
        .reasoning_capability
        .as_ref()
        .ok_or_else(|| format!("model {id} has no reasoning capability"))
}

fn agent_params(
    protocol: ProtocolFamily,
    base_url: &str,
    model_id: &str,
    question: &str,
    effort: Option<&str>,
    style: Option<ReasoningParameterStyle>,
) -> AgentChatRequestParams {
    AgentChatRequestParams {
        protocol,
        base_url: base_url.to_string(),
        model_id: model_id.to_string(),
        system_prompt: "You are a fixture verification assistant.".to_string(),
        messages: vec![AgentChatMessage {
            role: AgentMessageRole::User,
            content_text: question.to_string(),
            tool_calls: vec![],
            tool_call_id: None,
            tool_name: None,
            image_data_url: None,
        }],
        tools_json: None,
        stream: false,
        temperature: 0.2,
        max_tokens: Some(1024),
        timeout_secs: 15,
        has_api_key: false,
        is_reasoning_model: None,
        reasoning_effort: effort.map(ToString::to_string),
        reasoning_style: style,
    }
}

fn send_spec(spec: &LlmHttpRequestSpec) -> Result<HttpResponse, String> {
    let method = match spec.method {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
    };
    let headers: Vec<(String, String)> = spec
        .headers
        .iter()
        .map(|h| (h.name.clone(), h.value.clone()))
        .collect();
    http_request(method, &spec.url, &headers, spec.body_json.as_deref())
}

fn body_json(spec: &LlmHttpRequestSpec) -> Result<Value, String> {
    serde_json::from_str(
        spec.body_json
            .as_deref()
            .ok_or_else(|| "request spec has no body".to_string())?,
    )
    .map_err(|e| format!("request body is not valid JSON: {e}"))
}

fn chat_scenario(
    name: &str,
    protocol: ProtocolFamily,
    base_url: &str,
    model_id: &str,
    cap: &ModelReasoningCapability,
    effort: Option<&str>,
    expected_checks: impl Fn(&Value) -> Result<(), String>,
) -> Result<Value, String> {
    let question = format!(
        "PILLAR_B_QUESTION_{} explain reasoning levels",
        name.to_uppercase()
    );
    let style = effort.map(|_| cap.parameter_style);
    let params = agent_params(protocol, base_url, model_id, &question, effort, style);
    let spec = build_agent_chat_request(&params)
        .map_err(|e| format!("{name}: build_agent_chat_request failed: {e:?}"))?;
    let body = body_json(&spec)?;
    expected_checks(&body).map_err(|e| format!("{name}: body check failed: {e:?}"))?;
    ensure(
        body.to_string().contains(&question),
        format!("{name}: outgoing request body lost user question"),
    )?;
    let response = send_spec(&spec).map_err(|e| format!("{name}: send failed: {e:?}"))?;
    ensure(
        response.status == 200,
        format!("{name}: expected HTTP 200, got {}", response.status),
    )?;
    let parsed = parse_agent_chat_response(protocol, &response.body)
        .map_err(|e| format!("{name}: parse_agent_chat_response failed: {e:?}"))?;
    ensure(
        parsed.text.contains(&question),
        format!("{name}: response did not echo preserved user question"),
    )?;
    Ok(json!({
        "name": name,
        "protocol": protocol_name(protocol),
        "model_id": model_id,
        "capability": cap,
        "selected_effort": effort,
        "parameter_style": cap.parameter_style,
        "request_url": spec.url,
        "request_body": body,
        "http_status": response.status,
        "response_text": parsed.text,
        "user_question_preserved": true,
        "passed": true,
    }))
}

fn fallback_scenario(
    name: &str,
    protocol: ProtocolFamily,
    base_url: &str,
    model_id: &str,
    cap: &ModelReasoningCapability,
    effort: &str,
    expected_first_checks: impl Fn(&Value) -> Result<(), String>,
) -> Result<Value, String> {
    let question = format!(
        "PILLAR_B_FALLBACK_QUESTION_{} preserve this question",
        name.to_uppercase()
    );
    let first_params = agent_params(
        protocol,
        base_url,
        model_id,
        &question,
        Some(effort),
        Some(cap.parameter_style),
    );
    let first_spec = build_agent_chat_request(&first_params)
        .map_err(|e| format!("{name}: first build failed: {e:?}"))?;
    let first_body = body_json(&first_spec)?;
    expected_first_checks(&first_body).map_err(|e| format!("{name}: first body check: {e}"))?;
    ensure(
        first_body.to_string().contains(&question),
        format!("{name}: first attempt lost user question"),
    )?;
    let first_resp = send_spec(&first_spec).map_err(|e| format!("{name}: first send: {e}"))?;
    ensure(
        first_resp.status == 400,
        format!(
            "{name}: expected fixture HTTP 400 on first attempt, got {}",
            first_resp.status
        ),
    )?;
    ensure(
        should_strip_reasoning_on_error(Some(first_resp.status), &first_resp.body),
        format!("{name}: should_strip_reasoning_on_error returned false for fixture 400 body"),
    )?;

    // Retry exactly once without reasoning parameters, preserving the exact same messages/question.
    let retry_params = agent_params(protocol, base_url, model_id, &question, None, None);
    let retry_spec = build_agent_chat_request(&retry_params)
        .map_err(|e| format!("{name}: retry build failed: {e:?}"))?;
    let retry_body = body_json(&retry_spec)?;
    ensure(
        retry_body.get("reasoning_effort").is_none()
            && retry_body.get("reasoning").is_none()
            && retry_body.get("think").is_none()
            && retry_body.get("thinking").is_none()
            && retry_body.get("output_config").is_none()
            && retry_body
                .get("generationConfig")
                .and_then(|v| v.get("thinkingConfig"))
                .is_none(),
        format!("{name}: retry request still carried a reasoning parameter: {retry_body}"),
    )?;
    ensure(
        retry_body.to_string().contains(&question),
        format!("{name}: retry request lost user question"),
    )?;
    let retry_resp = send_spec(&retry_spec).map_err(|e| format!("{name}: retry send: {e}"))?;
    ensure(
        retry_resp.status == 200,
        format!(
            "{name}: expected HTTP 200 on retry, got {}",
            retry_resp.status
        ),
    )?;
    let parsed = parse_agent_chat_response(protocol, &retry_resp.body)
        .map_err(|e| format!("{name}: retry response parse failed: {e:?}"))?;
    ensure(
        parsed.text.contains(&question),
        format!("{name}: retry response did not preserve user question"),
    )?;

    Ok(json!({
        "name": name,
        "protocol": protocol_name(protocol),
        "model_id": model_id,
        "capability": cap,
        "selected_effort": effort,
        "parameter_style": cap.parameter_style,
        "user_question": question,
        "attempts": [
            {
                "attempt": 1,
                "request_url": first_spec.url,
                "request_body": first_body,
                "http_status": first_resp.status,
                "error_body": first_resp.body,
                "should_strip_reasoning_on_error": true,
            },
            {
                "attempt": 2,
                "request_url": retry_spec.url,
                "request_body": retry_body,
                "http_status": retry_resp.status,
                "response_text": parsed.text,
                "reasoning_parameters_removed": true,
            }
        ],
        "retried_once": true,
        "user_question_preserved": true,
        "passed": true,
    }))
}

fn run_fixture(args: &[String]) -> Result<(), String> {
    let base = flag(args, "--base-url").unwrap_or_else(|| "http://127.0.0.1:18084".to_string());
    let out_path = flag(args, "--out");
    let base = base.trim_end_matches('/').to_string();

    // Reset fixture attempt state so repeated runs are deterministic.
    let reset = http_request(
        "POST",
        &format!("{base}/__reset"),
        &[("Content-Type".to_string(), "application/json".to_string())],
        Some("{}"),
    )?;
    ensure(
        reset.status == 200,
        format!("reset failed: HTTP {}", reset.status),
    )?;

    let openai_resp = http_request("GET", &format!("{base}/openai/v1/models"), &[], None)?;
    ensure(openai_resp.status == 200, "fixture OpenAI /models failed")?;
    let openai_models = parse_models_response(ProtocolFamily::OpenAiCompatible, &openai_resp.body)
        .map_err(|e| format!("OpenAI fixture parse failed: {e:?}"))?;

    let anthropic_resp = http_request(
        "GET",
        &format!("{base}/anthropic/v1/models?limit=1000"),
        &[],
        None,
    )?;
    ensure(
        anthropic_resp.status == 200,
        "fixture Anthropic /models failed",
    )?;
    let anthropic_models =
        parse_models_response(ProtocolFamily::AnthropicMessages, &anthropic_resp.body)
            .map_err(|e| format!("Anthropic fixture parse failed: {e:?}"))?;

    let gemini_resp = http_request(
        "GET",
        &format!("{base}/gemini/v1beta/models?pageSize=1000"),
        &[],
        None,
    )?;
    ensure(gemini_resp.status == 200, "fixture Gemini /models failed")?;
    let gemini_models =
        parse_models_response(ProtocolFamily::GeminiGenerateContent, &gemini_resp.body)
            .map_err(|e| format!("Gemini fixture parse failed: {e:?}"))?;

    let ollama_tags_resp = http_request("GET", &format!("{base}/ollama/api/tags"), &[], None)?;
    ensure(
        ollama_tags_resp.status == 200,
        "fixture Ollama /api/tags failed",
    )?;
    let mut ollama_models = parse_ollama_tags_response(&ollama_tags_resp.body)
        .map_err(|e| format!("Ollama tags fixture parse failed: {e:?}"))?;
    let mut ollama_show_evidence = Vec::new();
    for model in &mut ollama_models {
        let body = json!({ "model": model.raw_id }).to_string();
        let resp = http_request(
            "POST",
            &format!("{base}/ollama/api/show"),
            &[("Content-Type".to_string(), "application/json".to_string())],
            Some(&body),
        )?;
        ensure(
            resp.status == 200,
            format!("Ollama /api/show failed for {}", model.raw_id),
        )?;
        let cap = parse_ollama_show_capability(&resp.body);
        model.reasoning_capability = cap.clone();
        ollama_show_evidence.push(json!({
            "model_id": model.raw_id,
            "show_response": serde_json::from_str::<Value>(&resp.body).unwrap_or(Value::Null),
            "reasoning_capability": cap,
        }));
    }

    // Discovery assertions (including zero model-name heuristics for bare entries).
    ensure(
        find_model(&openai_models, "vendor-bare")?
            .reasoning_capability
            .is_none(),
        "bare OpenAI model must not infer reasoning from model name",
    )?;
    ensure(
        find_model(&anthropic_models, "claude-bare")?
            .reasoning_capability
            .is_none(),
        "bare Anthropic model must not infer reasoning from model name",
    )?;
    ensure(
        find_model(&gemini_models, "gemini-bare")?
            .reasoning_capability
            .is_none(),
        "bare Gemini model must not infer reasoning from model name",
    )?;

    let mut serialization_checks = Vec::new();
    let openai_base = format!("{base}/openai/v1");
    let anthropic_base = format!("{base}/anthropic/v1");
    let gemini_base = format!("{base}/gemini/v1beta");
    let ollama_base = format!("{base}/ollama/v1");

    // OpenAI explicit levels + default level selection (default sends no reasoning field).
    let cap = capability_for(&openai_models, "vendor-explicit")?;
    ensure(
        cap.support == ReasoningCapabilitySupport::ExplicitLevels,
        "vendor-explicit must be ExplicitLevels",
    )?;
    ensure(
        cap.available_levels == vec!["low", "medium", "high"],
        "vendor-explicit levels mismatch",
    )?;
    ensure(
        cap.default_level.as_deref() == Some("medium"),
        "vendor-explicit default mismatch",
    )?;
    ensure(
        cap.parameter_style == ReasoningParameterStyle::OpenAiReasoningEffort,
        "vendor-explicit style mismatch",
    )?;
    serialization_checks.push(chat_scenario(
        "openai_explicit",
        ProtocolFamily::OpenAiCompatible,
        &openai_base,
        "vendor-explicit",
        cap,
        Some("high"),
        |body| {
            ensure(
                body.get("reasoning_effort").and_then(Value::as_str) == Some("high"),
                "expected top-level reasoning_effort=high",
            )?;
            ensure(
                body.get("reasoning").is_none(),
                "must not emit nested reasoning for OpenAiReasoningEffort",
            )
        },
    )?);
    serialization_checks.push(chat_scenario(
        "openai_default_follows_vendor",
        ProtocolFamily::OpenAiCompatible,
        &openai_base,
        "vendor-explicit",
        cap,
        None,
        |body| {
            ensure(
                body.get("reasoning_effort").is_none(),
                "default selection must not send reasoning_effort",
            )?;
            ensure(
                body.get("reasoning").is_none(),
                "default selection must not send nested reasoning",
            )?;
            ensure(
                body.get("think").is_none(),
                "default selection must not send think",
            )
        },
    )?);

    let cap = capability_for(&openai_models, "vendor-nested")?;
    ensure(
        cap.available_levels == vec!["low", "high"],
        "vendor-nested levels mismatch",
    )?;
    ensure(
        cap.default_level.as_deref() == Some("high"),
        "vendor-nested default mismatch",
    )?;
    ensure(
        cap.parameter_style == ReasoningParameterStyle::OpenAiNestedReasoning,
        "vendor-nested style mismatch",
    )?;
    serialization_checks.push(chat_scenario(
        "openai_nested_reasoning",
        ProtocolFamily::OpenAiCompatible,
        &openai_base,
        "vendor-nested",
        cap,
        Some("high"),
        |body| {
            ensure(
                body.pointer("/reasoning/effort").and_then(Value::as_str) == Some("high"),
                "expected reasoning.effort=high",
            )?;
            ensure(
                body.get("reasoning_effort").is_none(),
                "nested style must not emit top-level reasoning_effort",
            )
        },
    )?);

    let cap = capability_for(&openai_models, "vendor-toggle")?;
    ensure(
        cap.support == ReasoningCapabilitySupport::BooleanToggle,
        "vendor-toggle must be BooleanToggle",
    )?;
    serialization_checks.push(chat_scenario(
        "openai_boolean_toggle_on",
        ProtocolFamily::OpenAiCompatible,
        &openai_base,
        "vendor-toggle",
        cap,
        Some("__on__"),
        |body| {
            ensure(
                body.get("reasoning_effort").and_then(Value::as_str) == Some("medium"),
                "expected toggle-on reasoning_effort=medium",
            )
        },
    )?);

    // Anthropic explicit output_config effort and thinking budget.
    let cap = capability_for(&anthropic_models, "claude-explicit")?;
    ensure(
        cap.support == ReasoningCapabilitySupport::ExplicitLevels,
        "claude-explicit must be ExplicitLevels",
    )?;
    ensure(
        cap.available_levels == vec!["low", "medium", "high"],
        "claude-explicit levels mismatch",
    )?;
    ensure(
        cap.default_level.as_deref() == Some("high"),
        "claude-explicit default mismatch",
    )?;
    ensure(
        cap.parameter_style == ReasoningParameterStyle::AnthropicOutputConfigEffort,
        "claude-explicit style mismatch",
    )?;
    serialization_checks.push(chat_scenario(
        "anthropic_output_config_effort",
        ProtocolFamily::AnthropicMessages,
        &anthropic_base,
        "claude-explicit",
        cap,
        Some("high"),
        |body| {
            ensure(
                body.pointer("/output_config/effort")
                    .and_then(Value::as_str)
                    == Some("high"),
                "expected output_config.effort=high",
            )?;
            ensure(
                body.get("thinking").is_none(),
                "output_config style must not emit thinking",
            )
        },
    )?);

    let cap = capability_for(&anthropic_models, "claude-thinking")?;
    ensure(
        cap.support == ReasoningCapabilitySupport::BooleanToggle,
        "claude-thinking must be BooleanToggle",
    )?;
    ensure(
        cap.parameter_style == ReasoningParameterStyle::AnthropicThinking,
        "claude-thinking style mismatch",
    )?;
    ensure(
        cap.budget_min == Some(1024) && cap.budget_max == Some(8192),
        "claude-thinking budget bounds mismatch",
    )?;
    serialization_checks.push(chat_scenario(
        "anthropic_thinking_budget",
        ProtocolFamily::AnthropicMessages,
        &anthropic_base,
        "claude-thinking",
        cap,
        Some("4096"),
        |body| {
            ensure(
                body.pointer("/thinking/type").and_then(Value::as_str) == Some("enabled"),
                "expected thinking.type=enabled",
            )?;
            ensure(
                body.pointer("/thinking/budget_tokens")
                    .and_then(Value::as_u64)
                    == Some(4096),
                "expected budget_tokens=4096",
            )?;
            ensure(
                body.get("max_tokens").and_then(Value::as_u64).unwrap_or(0) > 4096,
                "expected max_tokens > budget_tokens",
            )
        },
    )?);

    // Gemini thinkingLevel and thinkingBudget are mutually exclusive.
    let cap = capability_for(&gemini_models, "gemini-level")?;
    ensure(
        cap.support == ReasoningCapabilitySupport::ExplicitLevels,
        "gemini-level must be ExplicitLevels",
    )?;
    ensure(
        cap.available_levels == vec!["low", "high"],
        "gemini-level levels mismatch",
    )?;
    ensure(
        cap.default_level.as_deref() == Some("high"),
        "gemini-level default mismatch",
    )?;
    ensure(
        cap.parameter_style == ReasoningParameterStyle::GeminiThinkingLevel,
        "gemini-level style mismatch",
    )?;
    serialization_checks.push(chat_scenario(
        "gemini_thinking_level",
        ProtocolFamily::GeminiGenerateContent,
        &gemini_base,
        "gemini-level",
        cap,
        Some("high"),
        |body| {
            ensure(
                body.pointer("/generationConfig/thinkingConfig/thinkingLevel")
                    .and_then(Value::as_str)
                    == Some("high"),
                "expected thinkingLevel=high",
            )?;
            ensure(
                body.pointer("/generationConfig/thinkingConfig/thinkingBudget")
                    .is_none(),
                "thinkingLevel must not emit thinkingBudget",
            )
        },
    )?);

    let cap = capability_for(&gemini_models, "gemini-budget")?;
    ensure(
        cap.support == ReasoningCapabilitySupport::BooleanToggle,
        "gemini-budget must be BooleanToggle",
    )?;
    ensure(
        cap.parameter_style == ReasoningParameterStyle::GeminiThinkingBudget,
        "gemini-budget style mismatch",
    )?;
    ensure(
        cap.budget_min == Some(1024) && cap.budget_max == Some(8192),
        "gemini-budget bounds mismatch",
    )?;
    serialization_checks.push(chat_scenario(
        "gemini_thinking_budget",
        ProtocolFamily::GeminiGenerateContent,
        &gemini_base,
        "gemini-budget",
        cap,
        Some("2048"),
        |body| {
            ensure(
                body.pointer("/generationConfig/thinkingConfig/thinkingBudget")
                    .and_then(Value::as_u64)
                    == Some(2048),
                "expected thinkingBudget=2048",
            )?;
            ensure(
                body.pointer("/generationConfig/thinkingConfig/thinkingLevel")
                    .is_none(),
                "thinkingBudget must not emit thinkingLevel",
            )
        },
    )?);

    // Ollama /api/show discovery + think / explicit reasoning_effort serialization.
    let cap = capability_for(&ollama_models, "ollama-explicit")?;
    ensure(
        cap.support == ReasoningCapabilitySupport::ExplicitLevels,
        "ollama-explicit must be ExplicitLevels",
    )?;
    ensure(
        cap.available_levels == vec!["low", "high"],
        "ollama-explicit levels mismatch",
    )?;
    ensure(
        cap.default_level.as_deref() == Some("high"),
        "ollama-explicit default mismatch",
    )?;
    ensure(
        cap.parameter_style == ReasoningParameterStyle::OllamaThink,
        "ollama-explicit style mismatch",
    )?;
    serialization_checks.push(chat_scenario(
        "ollama_explicit_reasoning_effort",
        ProtocolFamily::OpenAiCompatible,
        &ollama_base,
        "ollama-explicit",
        cap,
        Some("high"),
        |body| {
            ensure(
                body.get("reasoning_effort").and_then(Value::as_str) == Some("high"),
                "expected reasoning_effort=high",
            )?;
            ensure(
                body.get("think").is_none(),
                "explicit Ollama level must not emit think bool",
            )
        },
    )?);

    let cap = capability_for(&ollama_models, "ollama-think")?;
    ensure(
        cap.support == ReasoningCapabilitySupport::BooleanToggle,
        "ollama-think must be BooleanToggle",
    )?;
    serialization_checks.push(chat_scenario(
        "ollama_think_toggle",
        ProtocolFamily::OpenAiCompatible,
        &ollama_base,
        "ollama-think",
        cap,
        Some("__on__"),
        |body| {
            ensure(
                body.get("think").and_then(Value::as_bool) == Some(true),
                "expected think=true",
            )?;
            ensure(
                body.get("reasoning_effort").is_none(),
                "toggle style must not emit reasoning_effort",
            )
        },
    )?);

    let cap = capability_for(&ollama_models, "ollama-object")?;
    ensure(
        cap.support == ReasoningCapabilitySupport::ExplicitLevels,
        "ollama-object must parse object-form levels",
    )?;
    ensure(
        cap.available_levels == vec!["low", "high"],
        "ollama-object levels mismatch",
    )?;

    // HTTP 400 unsupported-parameter fallback: retry once, strip reasoning, preserve user question.
    let mut fallback_checks = Vec::new();
    let cap = capability_for(&openai_models, "vendor-fallback")?;
    fallback_checks.push(fallback_scenario(
        "openai_400_fallback",
        ProtocolFamily::OpenAiCompatible,
        &openai_base,
        "vendor-fallback",
        cap,
        "high",
        |body| {
            ensure(
                body.get("reasoning_effort").and_then(Value::as_str) == Some("high"),
                "expected first attempt reasoning_effort=high",
            )
        },
    )?);

    let cap = capability_for(&anthropic_models, "claude-fallback")?;
    fallback_checks.push(fallback_scenario(
        "anthropic_400_fallback",
        ProtocolFamily::AnthropicMessages,
        &anthropic_base,
        "claude-fallback",
        cap,
        "high",
        |body| {
            ensure(
                body.pointer("/output_config/effort")
                    .and_then(Value::as_str)
                    == Some("high"),
                "expected first attempt output_config.effort=high",
            )
        },
    )?);

    let cap = capability_for(&gemini_models, "gemini-fallback")?;
    fallback_checks.push(fallback_scenario(
        "gemini_400_fallback",
        ProtocolFamily::GeminiGenerateContent,
        &gemini_base,
        "gemini-fallback",
        cap,
        "high",
        |body| {
            ensure(
                body.pointer("/generationConfig/thinkingConfig/thinkingLevel")
                    .and_then(Value::as_str)
                    == Some("high"),
                "expected first attempt thinkingLevel=high",
            )
        },
    )?);

    let cap = capability_for(&ollama_models, "ollama-fallback")?;
    fallback_checks.push(fallback_scenario(
        "ollama_400_fallback",
        ProtocolFamily::OpenAiCompatible,
        &ollama_base,
        "ollama-fallback",
        cap,
        "__on__",
        |body| {
            ensure(
                body.get("think").and_then(Value::as_bool) == Some(true),
                "expected first attempt think=true",
            )
        },
    )?);

    // Negative detection boundaries (non-reasoning 400 and non-400 status must not trigger fallback).
    let negative_checks = json!([
        {
            "name": "non_reasoning_400_not_stripped",
            "input": {"status": 400, "body": "{\"error\":{\"message\":\"context length exceeded\"}}"},
            "result": should_strip_reasoning_on_error(Some(400), "{\"error\":{\"message\":\"context length exceeded\"}}"),
            "expected": false,
        },
        {
            "name": "reasoning_marker_on_500_not_stripped",
            "input": {"status": 500, "body": "reasoning_effort"},
            "result": should_strip_reasoning_on_error(Some(500), "reasoning_effort"),
            "expected": false,
        },
        {
            "name": "invalid_request_error_effort_400_stripped",
            "input": {"status": 400, "body": "{\"error\":{\"type\":\"invalid_request_error\",\"message\":\"bad effort\"}}"},
            "result": should_strip_reasoning_on_error(Some(400), "{\"error\":{\"type\":\"invalid_request_error\",\"message\":\"bad effort\"}}"),
            "expected": true,
        }
    ]);
    ensure(
        negative_checks[0]["result"].as_bool() == Some(false)
            && negative_checks[1]["result"].as_bool() == Some(false)
            && negative_checks[2]["result"].as_bool() == Some(true),
        "should_strip_reasoning_on_error boundary checks failed",
    )?;

    let output = json!({
        "evidence_class": "local_http_fixture",
        "tool": "holm-model-hub pillar_b_fixture_probe (Rust)",
        "fixture_base_url": base,
        "discovery": {
            "openai": discover_summary("openai", &format!("{base}/openai/v1/models"), openai_resp.status, openai_resp.body.len(), &openai_models),
            "anthropic": discover_summary("anthropic", &format!("{base}/anthropic/v1/models?limit=1000"), anthropic_resp.status, anthropic_resp.body.len(), &anthropic_models),
            "gemini": discover_summary("gemini", &format!("{base}/gemini/v1beta/models?pageSize=1000"), gemini_resp.status, gemini_resp.body.len(), &gemini_models),
            "ollama_tags": discover_summary("ollama-tags", &format!("{base}/ollama/api/tags"), ollama_tags_resp.status, ollama_tags_resp.body.len(), &ollama_models),
            "ollama_show": ollama_show_evidence,
        },
        "serialization_checks": serialization_checks,
        "fallback_checks": fallback_checks,
        "fallback_detection_boundary_checks": negative_checks,
        "summary": {
            "serialization_scenarios": serialization_checks.len(),
            "fallback_scenarios": fallback_checks.len(),
            "all_passed": true,
        },
        "all_passed": true,
    });
    let text = serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?;
    if let Some(path) = out_path {
        std::fs::write(&path, format!("{text}\n")).map_err(|e| format!("write {path}: {e}"))?;
    }
    println!(
        "pillar_b_fixture_probe OK: {} serialization scenarios, {} fallback scenarios",
        serialization_checks.len(),
        fallback_checks.len()
    );
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("");
    let result = match mode {
        "discover" => run_discover(&args[2..]),
        "fixture" => run_fixture(&args[2..]),
        _ => Err("usage: pillar_b_fixture_probe <discover|fixture> [options]".to_string()),
    };
    if let Err(err) = result {
        eprintln!("pillar_b_fixture_probe FAILED: {err}");
        std::process::exit(1);
    }
}
