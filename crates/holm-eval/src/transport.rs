//! Pure synchronous HTTP transports (`§1.1`, `§1.3.5`): [`MockHttpTransport`] for offline tests
//! and [`UreqHttpTransport`] (ureq 3.x, zero `tokio`) for live runs.
//!
//! Contract locked here:
//! * `http_status_as_error(false)`: 4xx/5xx bodies are returned verbatim so callers can feed them
//!   to `holm_model_hub::map_llm_error` (same classification as the App).
//! * Explicit proxy policy: loopback hosts (`127.0.0.1` / `localhost` / `[::1]`) never go through
//!   an environment proxy; other hosts follow `HTTPS_PROXY`/`HTTP_PROXY`/`ALL_PROXY` unless forced
//!   direct. Both branches are declared explicitly when building the agent config.
//! * System-native TLS (`native-tls`, Security.framework on macOS) with
//!   `RootCerts::PlatformVerifier`, plus an optional PEM `--ca-bundle` fallback.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_model_hub::{HttpMethod, TransportErrorKind};

use crate::error::EvalError;

/// Header names whose values must never be printed or persisted.
const SENSITIVE_HEADERS: &[&str] = &[
    "authorization",
    "x-api-key",
    "x-goog-api-key",
    "proxy-authorization",
    "api-key",
];

#[must_use]
pub fn is_sensitive_header(name: &str) -> bool {
    SENSITIVE_HEADERS
        .iter()
        .any(|h| name.eq_ignore_ascii_case(h))
}

/// Whether a request may use environment proxies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyPolicy {
    /// Explicit direct connection (`proxy(None)`), ignoring `HTTP(S)_PROXY`.
    Direct,
    /// Follow the process environment (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`).
    Environment,
}

/// Fully-resolved request handed to a transport (auth already injected into `headers`).
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub timeout_secs: u32,
    pub proxy: ProxyPolicy,
}

impl std::fmt::Debug for PreparedRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str(),
                    if is_sensitive_header(k) {
                        "<redacted>"
                    } else {
                        v.as_str()
                    },
                )
            })
            .collect();
        f.debug_struct("PreparedRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &redacted)
            .field("body_bytes", &self.body.as_ref().map(String::len))
            .field("timeout_secs", &self.timeout_secs)
            .field("proxy", &self.proxy)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// Transport-level failure (no HTTP response was obtained).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportFailure {
    pub kind: TransportErrorKind,
    /// Non-secret diagnostic (never contains headers or bodies).
    pub detail: String,
}

/// Blocking HTTP transport abstraction (object-safe, shareable across scoped threads).
pub trait SyncHttpTransport: Send + Sync {
    fn send(&self, req: &PreparedRequest) -> Result<HttpResponse, TransportFailure>;
}

/// Returns `true` when the URL authority host is `127.0.0.1`, `localhost` or `[::1]`.
#[must_use]
pub fn is_loopback_url(url: &str) -> bool {
    let Some(rest) = url.split("://").nth(1) else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        // IPv6 literal: `[::1]:8080`
        match stripped.split(']').next() {
            Some(h) => h.to_string(),
            None => return false,
        }
    } else {
        authority.split(':').next().unwrap_or("").to_string()
    };
    let host = host.to_ascii_lowercase();
    host == "127.0.0.1" || host == "localhost" || host == "::1"
}

/// Decides the proxy policy for a model entry.
#[must_use]
pub fn decide_proxy_policy(
    url: &str,
    no_proxy_loopback: bool,
    force_no_proxy: bool,
) -> ProxyPolicy {
    if force_no_proxy || (no_proxy_loopback && is_loopback_url(url)) {
        ProxyPolicy::Direct
    } else {
        ProxyPolicy::Environment
    }
}

// ---------------------------------------------------------------------------------------------
// Mock transport
// ---------------------------------------------------------------------------------------------

/// Scripted outcome for [`MockHttpTransport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockOutcome {
    Response(HttpResponse),
    Failure(TransportFailure),
}

impl MockOutcome {
    #[must_use]
    pub fn ok(body: impl Into<String>) -> Self {
        Self::Response(HttpResponse {
            status: 200,
            body: body.into(),
        })
    }

    #[must_use]
    pub fn status(status: u16, body: impl Into<String>) -> Self {
        Self::Response(HttpResponse {
            status,
            body: body.into(),
        })
    }
}

/// In-memory deterministic replay transport: outcomes are consumed FIFO (shared across threads),
/// every request is recorded for assertions. Zero network.
#[derive(Debug, Clone, Default)]
pub struct MockHttpTransport {
    script: Arc<Mutex<VecDeque<MockOutcome>>>,
    requests: Arc<Mutex<Vec<PreparedRequest>>>,
}

impl MockHttpTransport {
    #[must_use]
    pub fn new(outcomes: impl IntoIterator<Item = MockOutcome>) -> Self {
        Self {
            script: Arc::new(Mutex::new(outcomes.into_iter().collect())),
            requests: Arc::default(),
        }
    }

    pub fn push(&self, outcome: MockOutcome) {
        if let Ok(mut q) = self.script.lock() {
            q.push_back(outcome);
        }
    }

    /// All requests seen so far (cloned; contains injected auth headers — tests only).
    #[must_use]
    pub fn requests(&self) -> Vec<PreparedRequest> {
        self.requests.lock().map(|r| r.clone()).unwrap_or_default()
    }

    #[must_use]
    pub fn remaining(&self) -> usize {
        self.script.lock().map(|q| q.len()).unwrap_or(0)
    }
}

impl SyncHttpTransport for MockHttpTransport {
    fn send(&self, req: &PreparedRequest) -> Result<HttpResponse, TransportFailure> {
        if let Ok(mut r) = self.requests.lock() {
            r.push(req.clone());
        }
        let next = self.script.lock().ok().and_then(|mut q| q.pop_front());
        match next {
            Some(MockOutcome::Response(resp)) => Ok(resp),
            Some(MockOutcome::Failure(failure)) => Err(failure),
            None => Err(TransportFailure {
                kind: TransportErrorKind::Other,
                detail: "mock transport script exhausted".to_string(),
            }),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// ureq transport
// ---------------------------------------------------------------------------------------------

/// Construction options for [`UreqHttpTransport`].
#[derive(Debug, Clone, Default)]
pub struct UreqTransportOptions {
    /// Optional PEM bundle of extra trusted roots (`--ca-bundle`), used instead of the platform
    /// verifier when set (fallback for enterprise / self-signed local HTTPS gateways).
    pub ca_bundle: Option<PathBuf>,
}

/// Builds the explicit `ureq` agent configuration for one proxy policy.
///
/// Exposed separately so unit tests assert the *configuration* instead of relying on library
/// defaults (ureq 2 and 3 disagree on proxy-from-env defaults).
pub fn build_agent_config(
    policy: ProxyPolicy,
    opts: &UreqTransportOptions,
) -> Result<ureq::config::Config, EvalError> {
    use ureq::tls::{Certificate, RootCerts, TlsConfig, TlsProvider};

    let root_certs = match &opts.ca_bundle {
        Some(path) => {
            let pem = std::fs::read(path).map_err(|e| EvalError::io(path, &e))?;
            let certs: Vec<Certificate<'static>> = parse_pem_certificates(&pem, path)?;
            RootCerts::Specific(Arc::new(certs))
        }
        None => RootCerts::PlatformVerifier,
    };

    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(root_certs)
        .build();

    let proxy = match policy {
        ProxyPolicy::Direct => None,
        ProxyPolicy::Environment => ureq::Proxy::try_from_env(),
    };

    Ok(ureq::Agent::config_builder()
        .http_status_as_error(false)
        .proxy(proxy)
        .tls_config(tls)
        .max_redirects(0)
        .build())
}

fn parse_pem_certificates(
    pem: &[u8],
    path: &Path,
) -> Result<Vec<ureq::tls::Certificate<'static>>, EvalError> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let text = String::from_utf8_lossy(pem);
    let mut certs = Vec::new();
    let mut rest: &str = &text;
    while let Some(start) = rest.find(BEGIN) {
        let after = &rest[start..];
        let Some(end_rel) = after.find(END) else {
            break;
        };
        let block = &after[..end_rel + END.len()];
        let cert = ureq::tls::Certificate::from_pem(block.as_bytes())
            .map_err(|e| EvalError::parse(format!("CA bundle {}", path.display()), e))?;
        certs.push(cert);
        rest = &after[end_rel + END.len()..];
    }
    if certs.is_empty() {
        return Err(EvalError::Config(format!(
            "CA bundle {} contains no PEM certificates",
            path.display()
        )));
    }
    Ok(certs)
}

/// Blocking `ureq` 3.x transport. One agent per proxy policy; the request's [`ProxyPolicy`]
/// picks it.
pub struct UreqHttpTransport {
    direct: ureq::Agent,
    environment: ureq::Agent,
}

impl std::fmt::Debug for UreqHttpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UreqHttpTransport").finish_non_exhaustive()
    }
}

impl UreqHttpTransport {
    pub fn new(opts: &UreqTransportOptions) -> Result<Self, EvalError> {
        Ok(Self {
            direct: build_agent_config(ProxyPolicy::Direct, opts)?.new_agent(),
            environment: build_agent_config(ProxyPolicy::Environment, opts)?.new_agent(),
        })
    }

    fn agent_for(&self, policy: ProxyPolicy) -> &ureq::Agent {
        match policy {
            ProxyPolicy::Direct => &self.direct,
            ProxyPolicy::Environment => &self.environment,
        }
    }
}

fn map_ureq_error(err: &ureq::Error) -> TransportFailure {
    let kind = match err {
        ureq::Error::Timeout(_) => TransportErrorKind::TimedOut,
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => {
            TransportErrorKind::CannotConnect
        }
        ureq::Error::Io(io) => match io.kind() {
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
                TransportErrorKind::TimedOut
            }
            _ => TransportErrorKind::CannotConnect,
        },
        ureq::Error::Tls(_) | ureq::Error::NativeTls(_) => TransportErrorKind::TlsFailure,
        _ => TransportErrorKind::Other,
    };
    TransportFailure {
        kind,
        // ureq error Display never includes request headers or bodies.
        detail: err.to_string(),
    }
}

impl SyncHttpTransport for UreqHttpTransport {
    fn send(&self, req: &PreparedRequest) -> Result<HttpResponse, TransportFailure> {
        let agent = self.agent_for(req.proxy);
        let timeout = Duration::from_secs(u64::from(req.timeout_secs.max(1)));

        let result = match req.method {
            HttpMethod::Get => {
                let mut builder = agent
                    .get(&req.url)
                    .config()
                    .timeout_global(Some(timeout))
                    .build();
                for (k, v) in &req.headers {
                    builder = builder.header(k, v);
                }
                builder.call()
            }
            HttpMethod::Post => {
                let mut builder = agent
                    .post(&req.url)
                    .config()
                    .timeout_global(Some(timeout))
                    .build();
                for (k, v) in &req.headers {
                    builder = builder.header(k, v);
                }
                builder.send(req.body.as_deref().unwrap_or(""))
            }
        };

        let mut response = result.map_err(|e| map_ureq_error(&e))?;
        let status = response.status().as_u16();
        let mut body = String::new();
        response
            .body_mut()
            .as_reader()
            .take(16 * 1024 * 1024)
            .read_to_string(&mut body)
            .map_err(|e| TransportFailure {
                kind: if e.kind() == std::io::ErrorKind::TimedOut {
                    TransportErrorKind::TimedOut
                } else {
                    TransportErrorKind::Other
                },
                detail: format!("failed reading response body: {e}"),
            })?;
        Ok(HttpResponse { status, body })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_detection_covers_ipv4_localhost_ipv6_and_rejects_lookalikes() {
        for url in [
            "http://127.0.0.1:3425/v1",
            "http://localhost:11434/v1",
            "http://LOCALHOST/v1",
            "http://[::1]:8080/v1",
            "http://user:pw@127.0.0.1:1/x",
        ] {
            assert!(is_loopback_url(url), "{url}");
        }
        for url in [
            "https://api.openai.com/v1",
            "http://127.0.0.1.evil.example/v1",
            "http://localhost.example.com/v1",
            "https://example.com/127.0.0.1",
            "not a url",
        ] {
            assert!(!is_loopback_url(url), "{url}");
        }
    }

    #[test]
    fn proxy_policy_decision_matrix() {
        let lo = "http://127.0.0.1:3425/v1";
        let remote = "https://api.openai.com/v1";
        assert_eq!(decide_proxy_policy(lo, true, false), ProxyPolicy::Direct);
        assert_eq!(
            decide_proxy_policy(lo, false, false),
            ProxyPolicy::Environment
        );
        assert_eq!(decide_proxy_policy(lo, false, true), ProxyPolicy::Direct);
        assert_eq!(
            decide_proxy_policy(remote, true, false),
            ProxyPolicy::Environment
        );
        assert_eq!(decide_proxy_policy(remote, true, true), ProxyPolicy::Direct);
    }

    #[test]
    fn agent_config_is_explicit_about_status_proxy_and_tls() {
        let opts = UreqTransportOptions::default();
        let direct = build_agent_config(ProxyPolicy::Direct, &opts).unwrap();
        assert!(!direct.http_status_as_error());
        assert!(
            direct.proxy().is_none(),
            "direct policy must not use any proxy"
        );
        assert_eq!(
            direct.tls_config().provider(),
            ureq::tls::TlsProvider::NativeTls
        );
        assert!(matches!(
            direct.tls_config().root_certs(),
            ureq::tls::RootCerts::PlatformVerifier
        ));
        assert_eq!(direct.max_redirects(), 0);

        let env = build_agent_config(ProxyPolicy::Environment, &opts).unwrap();
        assert!(!env.http_status_as_error());
        // Environment policy must resolve the same proxy as `Proxy::try_from_env` at build time.
        assert_eq!(env.proxy(), ureq::Proxy::try_from_env().as_ref());
    }

    #[test]
    fn missing_or_empty_ca_bundle_is_a_config_error() {
        let opts = UreqTransportOptions {
            ca_bundle: Some(PathBuf::from("/definitely/not/here.pem")),
        };
        assert!(build_agent_config(ProxyPolicy::Direct, &opts).is_err());

        let dir = std::env::temp_dir().join(format!("holm-eval-ca-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let empty = dir.join("empty.pem");
        std::fs::write(&empty, "no certs here").unwrap();
        let opts = UreqTransportOptions {
            ca_bundle: Some(empty),
        };
        let err = build_agent_config(ProxyPolicy::Direct, &opts).unwrap_err();
        assert!(err.to_string().contains("no PEM certificates"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepared_request_debug_redacts_credentials() {
        let req = PreparedRequest {
            method: HttpMethod::Post,
            url: "http://127.0.0.1:1/v1/chat/completions".to_string(),
            headers: vec![
                (
                    "Authorization".to_string(),
                    "Bearer sk-TOPSECRET".to_string(),
                ),
                ("x-api-key".to_string(), "sk-ant-TOPSECRET".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ],
            body: Some("{}".to_string()),
            timeout_secs: 5,
            proxy: ProxyPolicy::Direct,
        };
        let dbg = format!("{req:?}");
        assert!(!dbg.contains("TOPSECRET"));
        assert!(dbg.contains("<redacted>"));
        assert!(dbg.contains("application/json"));
    }

    #[test]
    fn mock_transport_replays_fifo_and_records_requests() {
        let mock = MockHttpTransport::new([MockOutcome::ok("a"), MockOutcome::status(429, "b")]);
        let req = PreparedRequest {
            method: HttpMethod::Post,
            url: "http://x/".to_string(),
            headers: vec![],
            body: None,
            timeout_secs: 1,
            proxy: ProxyPolicy::Direct,
        };
        assert_eq!(mock.send(&req).unwrap().body, "a");
        assert_eq!(mock.send(&req).unwrap().status, 429);
        assert!(mock.send(&req).is_err());
        assert_eq!(mock.requests().len(), 3);
        assert_eq!(mock.remaining(), 0);
    }
}
