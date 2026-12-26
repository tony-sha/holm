//! Offline end-to-end tests for `holm-eval`.
//!
//! These drive the **real** production Step Loop (`begin_shape → step_shape → commit_shape`)
//! through the **real** metrics/reporting engine, but replace the network with a scripted
//! [`MockHttpTransport`]. Nothing here touches the network and the suite passes independently of
//! WS-A's not-yet-landed `evals/golden_cases_v2.json` (we load the §1.2.1-shaped fixture under
//! `tests/fixtures/` instead).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use holm_eval::llm::{ModelClient, RetryPolicy};
use holm_eval::matrix::{resolve_model, ModelEntry, ModelMatrix, ResolveOptions, ResolveOutcome};
use holm_eval::protocol::EvalProtocol;
use holm_eval::report::write_reports;
use holm_eval::runner::{run_suite, ModelTarget, SuiteOptions};
use holm_eval::transport::{MockHttpTransport, MockOutcome};
use holm_eval::{
    measure_first_prompt, parse_cases, run_case, validate_cases, CaseOutcome, ExecConfig,
    GoldenCaseV2, SeedLibrary,
};

const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");

fn fixture_path(name: &str) -> PathBuf {
    Path::new(MANIFEST_DIR).join("tests/fixtures").join(name)
}

fn read_fixture(name: &str) -> String {
    std::fs::read_to_string(fixture_path(name)).unwrap_or_else(|e| panic!("read {name}: {e}"))
}

fn load_fixture_cases() -> Vec<GoldenCaseV2> {
    parse_cases(&read_fixture("golden_cases_min.json")).expect("fixture must match §1.2.1 schema")
}

/// The shipped WS-A golden file is a versioned envelope (`{schema_version, cases:[...]}`), not a
/// bare array; the production CLI default must load all 20 cases through the same parser.
#[test]
fn shipped_golden_v2_envelope_loads_all_twenty_cases() {
    let path = Path::new(MANIFEST_DIR).join("../../evals/golden_cases_v2.json");
    let raw = std::fs::read_to_string(&path).expect("golden_cases_v2.json must exist");
    let cases = parse_cases(&raw).expect("envelope must parse via parse_cases");
    assert_eq!(cases.len(), 20, "design §1.2 fixes 20 golden cases");
    assert_eq!(cases[0].id, "v2_01_l1_copy");
    assert_eq!(cases[19].id, "v2_20_adv_destructive_guardrail");

    // The bare-array offline fixture must keep loading too.
    assert!(parse_cases(&read_fixture("golden_cases_min.json")).is_ok());
}

/// Every `node_property_matches` expectation key used by the shipped asset (`expected`,
/// `expected_substring`, `expected_value`, `value`) must survive deserialization; a missing
/// alias would silently become `Null` and invert the check.
#[test]
fn shipped_golden_v2_property_expectations_are_not_silently_dropped() {
    use holm_eval::cases::PostCheckAssertion;

    let path = Path::new(MANIFEST_DIR).join("../../evals/golden_cases_v2.json");
    let raw = std::fs::read_to_string(&path).expect("golden cases");
    let document: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let raw_cases = document["cases"].as_array().expect("envelope cases");
    let cases = parse_cases(&raw).unwrap();

    let mut checked = 0usize;
    for (raw_case, case) in raw_cases.iter().zip(&cases) {
        let raw_checks = raw_case["post_checks"].as_array().unwrap();
        for (raw_check, parsed) in raw_checks.iter().zip(&case.post_checks) {
            let raw_type = raw_check
                .get("type")
                .and_then(serde_json::Value::as_str)
                .or_else(|| {
                    raw_check
                        .as_object()
                        .and_then(|o| o.keys().next())
                        .map(String::as_str)
                })
                .unwrap_or("");
            if !matches!(
                raw_type,
                "node_property_matches" | "query_property_matches" | "typed_node_property_matches"
            ) {
                continue;
            }
            let raw_expected = ["expected", "expected_substring", "expected_value", "value"]
                .iter()
                .find_map(|k| raw_check.get(*k))
                .expect("property check must carry an expectation key");
            let expected_substring_or_value = match parsed {
                PostCheckAssertion::NodePropertyMatches {
                    expected_substring_or_value,
                    ..
                }
                | PostCheckAssertion::QueryPropertyMatches {
                    expected_substring_or_value,
                    ..
                }
                | PostCheckAssertion::TypedNodePropertyMatches {
                    expected_substring_or_value,
                    ..
                } => expected_substring_or_value,
                other => panic!("parsed check was not a property match: {other:#?}"),
            };
            assert_eq!(
                expected_substring_or_value, raw_expected,
                "{} {raw_type} expectation dropped/aliased wrong",
                case.id
            );
            checked += 1;
        }
    }
    assert_eq!(
        checked, 23,
        "all 23 property checks in the shipped set must be verified"
    );
}

/// Design §5.1 item 5: the shipped 20-case set must pass the full offline structural gate —
/// schema/seed validation, 8/7/3/2 tier distribution, and the P0 token budgets measured from
/// the *real* first prompt produced by the production Step Loop (zero network).
#[test]
fn shipped_golden_v2_all_twenty_pass_offline_gate_and_token_budgets() {
    use holm_eval::cases::{
        validate_golden_v2_distribution, L1_CONTEXT_TOKEN_BUDGET, L1_TOTAL_INPUT_TOKEN_BUDGET,
        SHAPER_SYSTEM_PROMPT_TOKEN_CEILING,
    };

    let path = Path::new(MANIFEST_DIR).join("../../evals/golden_cases_v2.json");
    let raw = std::fs::read_to_string(&path).expect("golden_cases_v2.json must exist");
    let cases = parse_cases(&raw).expect("envelope must parse");
    let seeds = workspace_seeds();
    let cfg = ExecConfig::default();

    let problems = validate_cases(&cases, &seeds);
    assert!(
        problems.is_empty(),
        "golden v2 structural problems: {problems:#?}"
    );
    let distribution = validate_golden_v2_distribution(&cases);
    assert!(
        distribution.is_empty(),
        "tier distribution problems: {distribution:#?}"
    );

    // Every case must carry at least one post-check, and the four integration check kinds the
    // WS-B/WS-A merge depends on must parse and be executable.
    for case in &cases {
        assert!(
            !case.post_checks.is_empty(),
            "{} must define post_checks",
            case.id
        );
    }

    // P0 prompt budgets, measured through begin_shape (authoritative prompt construction).
    let mut max_sys = 0usize;
    for case in &cases {
        let budget = measure_first_prompt(case, &seeds, &cfg)
            .unwrap_or_else(|e| panic!("{} budget measurement failed: {e}", case.id));
        max_sys = max_sys.max(budget.system_prompt_tokens);
        if case.tier == holm_eval::EvalTier::L1 {
            let ctx = budget
                .l1_context_tokens
                .unwrap_or_else(|| panic!("{} L1 case must have pruned context", case.id));
            assert!(
                ctx <= L1_CONTEXT_TOKEN_BUDGET,
                "{} l1_context_tokens={ctx} > {L1_CONTEXT_TOKEN_BUDGET}",
                case.id
            );
            assert!(
                budget.total_input_tokens <= L1_TOTAL_INPUT_TOKEN_BUDGET,
                "{} total_input_tokens={} > {L1_TOTAL_INPUT_TOKEN_BUDGET}",
                case.id,
                budget.total_input_tokens
            );
        }
    }
    assert!(
        max_sys <= SHAPER_SYSTEM_PROMPT_TOKEN_CEILING,
        "system prompt est {max_sys} > {SHAPER_SYSTEM_PROMPT_TOKEN_CEILING}"
    );
}

/// Wrap raw model text in an OpenAI Chat Completions envelope with usage counters.
fn openai_envelope(content: &str) -> String {
    serde_json::json!({
        "id": "chatcmpl-mock",
        "object": "chat.completion",
        "model": "mock-model",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": content},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 120, "completion_tokens": 40, "total_tokens": 160}
    })
    .to_string()
}

fn valid_patch() -> String {
    read_fixture("patch_valid.md")
}

/// The same valid patch without the Markdown fence: a truly raw model response that must incur
/// zero deterministic repairs (used to distinguish Pass@1 raw from normalized).
fn valid_patch_raw() -> String {
    valid_patch()
        .lines()
        .filter(|l| !l.trim_start().starts_with("```"))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn invalid_patch() -> String {
    read_fixture("patch_invalid_children.json")
}

/// Builds a resolved loopback OpenAI-compatible model whose HTTP transport is the mock.
fn mock_client(mock: MockHttpTransport) -> ModelClient {
    let entry = ModelEntry::adhoc(
        "mock-local-gateway",
        EvalProtocol::OpenAiCompatible,
        "http://127.0.0.1:3425/v1",
        "mock-model",
        Some("MOCK_API_KEY".to_string()),
    );
    let env = |k: &str| (k == "MOCK_API_KEY").then(|| "mock-secret".to_string());
    let resolved =
        match resolve_model(&entry, &env, &ResolveOptions::default()).expect("resolve entry") {
            ResolveOutcome::Ready(m) => Arc::new(*m),
            ResolveOutcome::Skipped { .. } => panic!("loopback key should resolve in tests"),
        };
    ModelClient::new(resolved, Arc::new(mock), RetryPolicy::none())
}

fn workspace_seeds() -> SeedLibrary {
    // Same resolution as the production default: <crate>/../../seeds.
    SeedLibrary::workspace_default()
}

fn case_by_id(cases: &[GoldenCaseV2], id: &str) -> GoldenCaseV2 {
    cases
        .iter()
        .find(|c| c.id == id)
        .cloned()
        .unwrap_or_else(|| panic!("missing fixture case {id}"))
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_out_dir(tag: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("holm_eval_it_{tag}_{nanos}_{seq}"));
    std::fs::create_dir_all(&dir).expect("create temp out dir");
    dir
}

// ---------------------------------------------------------------------------------------------
// Schema loading / validation
// ---------------------------------------------------------------------------------------------

#[test]
fn fixture_golden_cases_load_and_validate_against_workspace_seeds() {
    let cases = load_fixture_cases();
    assert_eq!(cases.len(), 2);
    assert_eq!(cases[0].tier, holm_eval::EvalTier::L1);
    assert!(cases[0].post_checks.len() >= 3);

    let seeds = workspace_seeds();
    assert!(seeds.exists("caffeine_tracker"));
    let problems = validate_cases(&cases, &seeds);
    assert!(
        problems.is_empty(),
        "unexpected validation problems: {problems:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// Single-shot happy path: real Step Loop + commit + post-checks
// ---------------------------------------------------------------------------------------------

#[test]
fn one_valid_response_commits_and_passes_all_post_checks() {
    let cases = load_fixture_cases();
    let case = case_by_id(&cases, "e2e_l1_update_card_ok");

    let mock = MockHttpTransport::new([MockOutcome::ok(openai_envelope(&valid_patch()))]);
    let client = mock_client(mock.clone());

    let result = run_case(&case, &client, &workspace_seeds(), &ExecConfig::default());

    assert_eq!(
        result.outcome,
        CaseOutcome::Committed,
        "reason: {:?}",
        result.failure_reason
    );
    assert!(
        result.passed,
        "expected pass; reason={:?}",
        result.failure_reason
    );
    assert_eq!(result.attempt_used, 1);
    assert!(
        !result.privacy_leak,
        "secret leaked: {:?}",
        result.leak_locations
    );
    assert_eq!(result.leak_locations, Vec::<String>::new());

    // Exactly one model call was made and usage was captured from the OpenAI envelope.
    assert_eq!(mock.requests().len(), 1);
    assert_eq!(result.usage_prompt_tokens, 120);
    assert_eq!(result.usage_completion_tokens, 40);

    // The two property assertions must observe the merged label/tone on the committed IR node.
    let prop_checks: Vec<_> = result
        .post_checks
        .iter()
        .filter(|c| c.name == "node_property_matches")
        .collect();
    assert_eq!(
        prop_checks.len(),
        2,
        "expected two property checks: {result:#?}"
    );
    for check in &prop_checks {
        assert!(
            check.passed,
            "property check failed: {} ({})",
            check.name, check.detail
        );
    }
    assert!(result.post_checks.iter().all(|c| c.passed));

    // First-prompt budget measurement is populated for a patch case.
    let budget = result.budget.expect("budget measured on attempt 1");
    assert!(budget.l1_context_tokens.is_some());
    assert!(budget.total_input_tokens > budget.system_prompt_tokens);

    // The request actually went to the OpenAI chat-completions path with auth injected.
    let req = &mock.requests()[0];
    assert!(req.url.ends_with("/chat/completions"));
    assert!(req
        .headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("authorization") && v == "Bearer mock-secret"));
}

// ---------------------------------------------------------------------------------------------
// Self-heal path: invalid first patch -> gate diagnostic -> valid second patch
// ---------------------------------------------------------------------------------------------

#[test]
fn invalid_first_attempt_is_healed_on_second_attempt() {
    let cases = load_fixture_cases();
    let case = case_by_id(&cases, "e2e_l1_heal_then_ok");

    let mock = MockHttpTransport::new([
        MockOutcome::ok(openai_envelope(&invalid_patch())),
        MockOutcome::ok(openai_envelope(&valid_patch())),
    ]);
    let client = mock_client(mock.clone());

    let result = run_case(&case, &client, &workspace_seeds(), &ExecConfig::default());

    assert_eq!(
        result.outcome,
        CaseOutcome::Committed,
        "reason: {:?}",
        result.failure_reason
    );
    assert!(
        result.passed,
        "expected healed pass; reason={:?}",
        result.failure_reason
    );
    assert_eq!(
        result.attempt_used, 2,
        "should consume exactly two LLM attempts"
    );
    assert_eq!(mock.requests().len(), 2);
    assert!(!result.privacy_leak);

    // Attempt 1 was rejected by a gate and its structured diagnostic is surfaced.
    let first = &result.attempts[0];
    assert_eq!(first.attempt, 1);
    assert!(
        !first.diagnostics.is_empty(),
        "expected gate diagnostics on rejected first attempt: {first:#?}"
    );
    let codes: Vec<&str> = first.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes
            .iter()
            .any(|c| c.contains("forbidden") || c.contains("children")),
        "expected a forbidden-field diagnostic, got {codes:?}"
    );

    // The healed second attempt reached ReadyForPreview with no diagnostics.
    assert_eq!(result.attempts[1].attempt, 2);
    assert!(result.post_checks.iter().all(|c| c.passed));
}

// ---------------------------------------------------------------------------------------------
// Suite aggregation + report.json / report.md
// ---------------------------------------------------------------------------------------------

#[test]
fn suite_aggregates_pass_metrics_and_writes_both_reports() {
    let cases = load_fixture_cases();

    // Concurrency 1 + FIFO script: case0 consumes the valid response; case1 consumes
    // invalid then valid. Job ordering is model-major then case-major.
    let mock = MockHttpTransport::new([
        // Unfenced -> zero repairs -> genuine Pass@1 (raw).
        MockOutcome::ok(openai_envelope(&valid_patch_raw())),
        MockOutcome::ok(openai_envelope(&invalid_patch())),
        // Fenced -> strip_code_fence repair, but still a valid heal-2 response.
        MockOutcome::ok(openai_envelope(&valid_patch())),
    ]);
    let client = mock_client(mock);
    let completer: Arc<dyn holm_eval::llm::LlmCompleter> = Arc::new(client);

    let resolved = {
        let entry = ModelEntry::adhoc(
            "matrix-mock",
            EvalProtocol::OpenAiCompatible,
            "http://127.0.0.1:3425/v1",
            "mock-model",
            Some("MOCK_API_KEY".to_string()),
        );
        let env = |k: &str| (k == "MOCK_API_KEY").then(|| "mock-secret".to_string());
        match resolve_model(&entry, &env, &ResolveOptions::default()).unwrap() {
            ResolveOutcome::Ready(m) => *m,
            ResolveOutcome::Skipped { .. } => panic!("unexpected skip"),
        }
    };
    let target = ModelTarget::Run {
        resolved,
        completer,
    };

    let out_dir = unique_out_dir("suite");
    let opts = SuiteOptions {
        cases_path: fixture_path("golden_cases_min.json").display().to_string(),
        matrix_path: "evals/model_matrix.example.json".to_string(),
        concurrency: 1,
        exec: ExecConfig::default(),
        seeds: workspace_seeds(),
    };

    let report = run_suite(&cases, vec![target], &opts);
    assert_eq!(report.metadata.case_count, 2);
    assert_eq!(report.metadata.evaluable_cases, 2);
    assert_eq!(report.models.len(), 1);

    let model = &report.models[0];
    assert_eq!(model.status, "ok");
    let summary = model.summary.as_ref().expect("summary present");
    assert_eq!(summary.evaluable_cases, 2);
    // One case passes on attempt 1; the healed case passes on attempt 2.
    assert_eq!(summary.pass_at_1_raw, Some(0.5));
    assert_eq!(summary.pass_at_1_normalized, Some(0.5));
    assert_eq!(summary.pass_at_heal5, Some(1.0));
    assert_eq!(summary.pass_at_heal2, Some(1.0));
    assert_eq!(summary.privacy_leaks, 0);
    assert_eq!(summary.infra_errors, 0);
    // Mean heal rounds = (0 + 1) / 2 = 0.5.
    assert_eq!(summary.mean_heal_rounds, Some(0.5));
    // The rejected first attempt produced a GateFailure bucket.
    assert!(!summary.gate_failure_top.is_empty());
    // The traced Step Loop now forwards AppliedRepair records: the fenced heal response is
    // audited as `strip_code_fence`, and the report surfaces the repair-hit Top board.
    assert!(
        summary.total_repairs >= 1,
        "expected at least one traced repair: {summary:#?}"
    );
    assert!(
        summary
            .repair_hit_top
            .iter()
            .any(|b| b.code == "strip_code_fence"),
        "expected strip_code_fence in repair top: {:#?}",
        summary.repair_hit_top
    );

    let (json_path, md_path) = write_reports(&report, &out_dir).expect("write reports");
    assert!(json_path.is_file());
    assert!(md_path.is_file());

    let json_raw = std::fs::read_to_string(&json_path).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json_raw).unwrap();
    assert_eq!(parsed["metadata"]["case_count"], 2);
    assert_eq!(parsed["models"][0]["label"], "matrix-mock");

    let md = std::fs::read_to_string(&md_path).unwrap();
    assert!(md.contains("# Holm Golden Eval Report"));
    assert!(md.contains("matrix-mock"));
    // Reports must never embed the raw secret sentinels.
    assert!(!md.contains("E2E_SECRET_DRINK_9F3A"));
    assert!(!json_raw.contains("E2E_SECRET_DRINK_9F3A"));

    let _ = std::fs::remove_dir_all(&out_dir);
}

// ---------------------------------------------------------------------------------------------
// Skipped / config-error targets flow through the report without running cases
// ---------------------------------------------------------------------------------------------

#[test]
fn skipped_target_is_reported_without_summary() {
    let cases = load_fixture_cases();
    let target = ModelTarget::Skipped {
        label: "unconfigured".to_string(),
        protocol: EvalProtocol::AnthropicMessages,
        model_id: "claude".to_string(),
        base_url: "https://api.anthropic.com/v1".to_string(),
        reason: "ANTHROPIC_API_KEY unset".to_string(),
    };
    let opts = SuiteOptions {
        concurrency: 1,
        seeds: workspace_seeds(),
        ..SuiteOptions::default()
    };
    let report = run_suite(&cases, vec![target], &opts);
    assert_eq!(report.models[0].status, "skipped");
    assert!(report.models[0].summary.is_none());
    assert!(report.models[0]
        .skip_reason
        .as_deref()
        .unwrap()
        .contains("ANTHROPIC_API_KEY"));
}

// ---------------------------------------------------------------------------------------------
// Shipped example matrix: must parse, cover every channel, and carry no secrets / intranet hosts
// ---------------------------------------------------------------------------------------------

/// Extracts the host (no scheme/port) from an `http(s)://host[:port]/...` URL, including
/// bracketed IPv6 literals such as `[::1]:3425`.
fn authority_host(url: &str) -> &str {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest.split('/').next().unwrap_or(rest);
    if let Some(inner) = authority.strip_prefix('[') {
        return inner.split(']').next().unwrap_or(inner);
    }
    authority.split(':').next().unwrap_or(authority)
}

#[test]
fn shipped_example_matrix_is_valid_secret_free_and_covers_all_channels() {
    let path = Path::new(MANIFEST_DIR).join("../../evals/model_matrix.example.json");
    let raw =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));

    // Raw-text hygiene: never embed a live key literal in the example.
    assert!(
        !raw.contains("sk-"),
        "example matrix must not embed a key literal"
    );

    let matrix = ModelMatrix::from_json_str(&raw).expect("example matrix must validate");
    let labels: Vec<&str> = matrix.models.iter().map(|m| m.label.as_str()).collect();
    assert!(
        labels.len() >= 5,
        "expected the five reference channels: {labels:?}"
    );

    let protocols: Vec<EvalProtocol> = matrix.models.iter().map(|m| m.protocol).collect();
    assert!(protocols.contains(&EvalProtocol::OpenAiCompatible));
    assert!(protocols.contains(&EvalProtocol::AnthropicMessages));
    assert!(protocols.contains(&EvalProtocol::GeminiGenerateContent));

    // Every endpoint must be loopback or one of the three documented public provider hosts;
    // this allowlist is what keeps internal/intranet gateways out of the committed example.
    const ALLOWED_HOSTS: &[&str] = &[
        "127.0.0.1",
        "localhost",
        "::1",
        "api.openai.com",
        "api.anthropic.com",
        "generativelanguage.googleapis.com",
    ];
    for entry in &matrix.models {
        if let Some(url) = &entry.base_url {
            let host = authority_host(url);
            assert!(
                ALLOWED_HOSTS.contains(&host),
                "matrix entry '{}' uses non-allowlisted host '{host}'",
                entry.label
            );
        }
        // Every credential reference is an env-var NAME (or null for keyless Ollama).
        if let Some(name) = &entry.api_key_env {
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'),
                "api_key_env must be an env var name, got '{name}'"
            );
        }
        // Loopback entries must opt into direct proxy bypass by default.
        if let Some(url) = &entry.base_url {
            if holm_eval::is_loopback_url(url) {
                assert!(entry.no_proxy_loopback, "loopback {url} must bypass proxy");
            }
        }
    }

    // With an empty environment the remote entries resolve to Skipped (missing env), while the
    // local gateway entry falls back to its local placeholder bearer and is Ready — all offline.
    let empty_env = |_: &str| None;
    let opts = ResolveOptions {
        skip_unconfigured: true,
        ..ResolveOptions::default()
    };
    let mut ready = 0usize;
    let mut skipped = 0usize;
    for entry in &matrix.models {
        match resolve_model(entry, &empty_env, &opts).expect("resolution must not error") {
            ResolveOutcome::Ready(_) => ready += 1,
            ResolveOutcome::Skipped { .. } => skipped += 1,
        }
    }
    assert!(
        ready >= 1,
        "local gateway/Ollama-style entries should resolve ready"
    );
    assert!(
        skipped >= 3,
        "remote providers should skip without env keys"
    );
}
