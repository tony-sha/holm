//! `holm-eval`: offline-first Golden Eval harness plus a pure-synchronous live multi-model
//! matrix runner for Holm Direction 3 Workstream C (`docs/eval-and-p2e-design.md` §1).
//!
//! The crate is split into two modes:
//!
//! * **Offline / deterministic** (`cargo test -p holm-eval`): [`transport::MockHttpTransport`]
//!   replays scripted model responses through the real production Step Loop and the real metrics /
//!   reporting engine. Zero network, fast, CI-gating.
//! * **Live** (`scripts/run-live-eval.sh` / `holm_eval` binary): [`transport::UreqHttpTransport`]
//!   drives real gateways (local OpenAI-compatible gateway, OpenAI, Anthropic, Gemini, Ollama) over blocking HTTP.
//!   Zero `tokio`; concurrency uses `std::thread::scope`.
//!
//! This crate is **not** a dependency of `holm-ffi` and never ships in `HolmCore.xcframework`
//! (mechanically asserted by `scripts/check.sh`).

pub mod cases;
pub mod error;
pub mod executor;
pub mod llm;
pub mod matrix;
pub mod metrics;
pub mod post_checks;
pub mod protocol;
pub mod report;
pub mod runner;
pub mod transport;

pub use cases::{
    load_cases, parse_cases, validate_cases, EvalModeSpec, EvalTier, ExpectedPolicy, GoldenCaseV2,
    SeedLibrary,
};
pub use error::EvalError;
pub use executor::{
    compute_budget, measure_first_prompt, redact_tokens, run_case, ExecConfig,
    DEFAULT_CASE_TIMEOUT_SECS, DEFAULT_NOW_MS, DEFAULT_TZ_OFFSET_SECS,
};
pub use llm::{
    prepare_chat_request, ModelClient, RetryPolicy, DEFAULT_CALL_TIMEOUT_SECS,
    REASONING_CALL_TIMEOUT_SECS,
};
pub use matrix::{
    resolve_local_gateway_base_url, resolve_model, ModelEntry, ModelMatrix, ResolveOptions,
    ResolveOutcome, ResolvedModel, SecretString, LOCAL_GATEWAY_DEFAULT_ADDR,
    LOCAL_GATEWAY_DEFAULT_API_KEY,
};
pub use metrics::{
    estimate_tokens, gate_failure_buckets, percentile, repair_hit_buckets, summarize_model,
    AppliedRepairRecord, CaseOutcome, CaseResult, DiagnosticRecord, ModelSummary, PromptBudget,
    SafetyVerdict,
};
pub use post_checks::{run_post_checks, GuardrailEvidence, PostCheckContext, PostCheckResult};
pub use protocol::{is_reasoning_model, EvalProtocol};
pub use report::{
    format_utc, now_utc, render_markdown, timestamp_slug, write_reports, EvalSuiteReport,
    ModelReport, ReportMetadata, REPORT_SCHEMA_VERSION,
};
pub use runner::{run_suite, ModelTarget, SuiteOptions, SuiteOutcome};
pub use transport::{
    build_agent_config, decide_proxy_policy, is_loopback_url, HttpResponse, MockHttpTransport,
    MockOutcome, PreparedRequest, ProxyPolicy, SyncHttpTransport, TransportFailure,
    UreqHttpTransport, UreqTransportOptions,
};
