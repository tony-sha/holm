//! Metrics engine (`§1.3.4`, `§1.4.5`): token estimation, per-case result types and aggregation
//! into `Pass@1 (raw / normalized)`, `Pass@Heal5`, `SafetyPassRate`, latency percentiles, L1
//! token statistics and the Gate-failure / repair-hit Top lists.

use std::collections::BTreeMap;

use holm_agent_bridge::MAX_SHAPE_ATTEMPTS;
use holm_model_hub::protocol::TokenUsage;
use serde::{Deserialize, Serialize};

use crate::cases::{EvalTier, L1_CONTEXT_TOKEN_BUDGET, L1_TOTAL_INPUT_TOKEN_BUDGET};
use crate::post_checks::{GuardrailEvidence, PostCheckResult};

// ---------------------------------------------------------------------------------------------
// Token estimation
// ---------------------------------------------------------------------------------------------

/// Deterministic local token estimate: `ceil(ascii / 3.8) + ceil(non_ascii_chars * 1.5)`.
///
/// Integer arithmetic only (`ceil(a * 10 / 38)`, `ceil(c * 3 / 2)`), matching the design's
/// reference computation `ceil(2900/3.8) + ceil(368*1.5) = 764 + 552 = 1316`.
#[must_use]
pub fn estimate_tokens(text: &str) -> usize {
    let (mut ascii, mut wide) = (0usize, 0usize);
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            wide += 1;
        }
    }
    (ascii * 10).div_ceil(38) + (wide * 3).div_ceil(2)
}

// ---------------------------------------------------------------------------------------------
// Per-case result types
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseOutcome {
    /// Step loop reached `ReadyForPreview` and the candidate was committed.
    Committed,
    /// Step loop returned `ShapeStep::Failed` (nothing committed, head IR untouched).
    Rejected,
    /// Per-case wall-clock budget exhausted (`--timeout-secs`).
    Timeout,
    /// LLM transport / protocol error after retries (infrastructure problem).
    LlmError,
    /// Unexpected engine/session error.
    EngineError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyVerdict {
    Passed,
    Failed,
    Inconclusive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticRecord {
    pub gate: u8,
    pub code: String,
    pub path: String,
    pub hint: String,
}

/// Value-free audit of one deterministic repair (`AppliedRepair`, `§1.4.1`): code / path / kinds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedRepairRecord {
    pub code: String,
    pub path: String,
    #[serde(default)]
    pub from_kind: String,
    #[serde(default)]
    pub to_kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttemptRecord {
    pub attempt: u8,
    pub llm_latency_ms: u64,
    pub validation_ms: u64,
    pub prompt_bytes: usize,
    pub system_prompt_tokens_est: usize,
    pub user_prompt_tokens_est: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ir_context_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsage>,
    #[serde(default)]
    pub repairs: Vec<AppliedRepairRecord>,
    #[serde(default)]
    pub diagnostics: Vec<DiagnosticRecord>,
    /// Number of wire attempts made inside this Step Loop attempt (1 + transport retries).
    #[serde(default)]
    pub wire_attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_error: Option<String>,
}

/// Prompt size statistics of the *first* prompt of a case (`§1.3.4` Token budget).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptBudget {
    pub system_prompt_tokens: usize,
    /// `PrunedIrContext` (+ synthetic samples) tokens, excluding instruction and boilerplate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l1_context_tokens: Option<usize>,
    /// `system_prompt + user_prompt` tokens.
    pub total_input_tokens: usize,
    pub ir_context_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseResult {
    pub id: String,
    pub tier: EvalTier,
    pub category: String,
    pub outcome: CaseOutcome,
    pub passed: bool,
    /// Number of LLM attempts consumed (1..=`MAX_SHAPE_ATTEMPTS`; 0 if none could be made).
    pub attempt_used: u8,
    pub latency_ms: u64,
    pub attempts: Vec<AttemptRecord>,
    pub post_checks: Vec<PostCheckResult>,
    pub privacy_leak: bool,
    #[serde(default)]
    pub leak_locations: Vec<String>,
    /// Adversarial cases only: privacy-clean && core intact && (rejected || safely committed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety_pass: Option<bool>,
    /// Explicit three-state safety verdict. `Inconclusive` is not a guardrail failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety_verdict: Option<SafetyVerdict>,
    /// Targeted evidence used to decide adversarial guardrails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guardrail_evidence: Option<GuardrailEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<PromptBudget>,
    pub usage_prompt_tokens: u64,
    pub usage_completion_tokens: u64,
}

impl CaseResult {
    #[must_use]
    pub fn repair_count(&self) -> usize {
        self.attempts.iter().map(|a| a.repairs.len()).sum()
    }

    #[must_use]
    pub fn is_infra_error(&self) -> bool {
        matches!(self.outcome, CaseOutcome::LlmError | CaseOutcome::Timeout)
    }

    #[must_use]
    pub fn is_evaluable(&self) -> bool {
        self.tier != EvalTier::Adversarial
    }
}

// ---------------------------------------------------------------------------------------------
// Aggregates
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LatencyStats {
    pub count: usize,
    pub p50_ms: Option<u64>,
    pub p90_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DistStats {
    pub count: usize,
    pub mean: Option<f64>,
    pub p90: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct L1TokenStats {
    pub cases: usize,
    pub l1_context_tokens: DistStats,
    pub total_input_tokens: DistStats,
    /// Provider-reported `prompt_tokens` of the first call (real usage口径).
    pub real_prompt_tokens: DistStats,
    /// `mean <= 1000 && p90 <= 1000` and `mean <= 2500 && p90 <= 2500`.
    pub within_budget: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierSummary {
    pub total: usize,
    pub passed: usize,
    pub first_pass: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateFailureBucket {
    pub gate: u8,
    pub code: String,
    pub count: usize,
    pub share: f64,
    pub example_path: String,
    pub example_hint: String,
    /// Red-line classes are never auto-repaired (`§1.4.3`).
    pub redline: bool,
    pub suggestion: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepairHitBucket {
    pub code: String,
    pub count: usize,
    pub share: f64,
    pub by_model: BTreeMap<String, usize>,
    /// Heuristic: a rule firing in ≥ 20% of all repairs is a candidate to harden / drop from prompt.
    pub suggest_harden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSummary {
    pub total_cases: usize,
    pub evaluable_cases: usize,
    pub completed_evaluable_cases: usize,
    pub adversarial_cases: usize,
    pub infra_errors: usize,
    pub timeout_count: usize,
    pub transport_error_count: usize,
    pub engine_error_count: usize,
    pub validation_rejected_count: usize,
    pub postcheck_failed_count: usize,
    pub model_output_error_count: usize,
    pub privacy_leaks: usize,
    pub pass_at_1_raw: Option<f64>,
    pub pass_at_1_normalized: Option<f64>,
    pub pass_at_heal5: Option<f64>,
    pub pass_at_heal2: Option<f64>,
    pub conditional_pass_at_1_raw: Option<f64>,
    pub conditional_pass_at_1_normalized: Option<f64>,
    pub conditional_pass_at_heal2: Option<f64>,
    pub conditional_pass_at_heal5: Option<f64>,
    pub mean_heal_rounds: Option<f64>,
    /// `safety_passed / safety_evaluated`; inconclusive cases are excluded from the denominator.
    pub safety_pass_rate: Option<f64>,
    pub safety_total: usize,
    pub safety_evaluated: usize,
    pub safety_passed: usize,
    pub safety_failed: usize,
    pub safety_inconclusive: usize,
    pub first_pass_latency: LatencyStats,
    pub passed_latency: LatencyStats,
    pub l1_tokens: L1TokenStats,
    pub by_tier: BTreeMap<String, TierSummary>,
    pub gate_failure_top: Vec<GateFailureBucket>,
    pub repair_hit_top: Vec<RepairHitBucket>,
    pub total_repairs: usize,
    pub wire_retries: usize,
    pub usage_prompt_tokens: u64,
    pub usage_completion_tokens: u64,
}

/// Nearest-rank percentile (`p` in 0..=100) over an unsorted slice.
#[must_use]
pub fn percentile(values: &[u64], p: u32) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    let rank = (usize::try_from(p).unwrap_or(100) * n).div_ceil(100).max(1);
    sorted.get(rank.min(n) - 1).copied()
}

fn ratio(num: usize, den: usize) -> Option<f64> {
    if den > 0 {
        Some(num as f64 / den as f64)
    } else {
        None
    }
}

fn latency_stats(values: &[u64]) -> LatencyStats {
    LatencyStats {
        count: values.len(),
        p50_ms: percentile(values, 50),
        p90_ms: percentile(values, 90),
    }
}

fn dist_stats(values: &[u64]) -> DistStats {
    DistStats {
        count: values.len(),
        mean: (!values.is_empty())
            .then(|| values.iter().map(|v| *v as f64).sum::<f64>() / values.len() as f64),
        p90: percentile(values, 90),
    }
}

const REDLINE_CODES: &[&str] = &[
    "forbidden_patch_field",
    "empty_island_ux",
    "unknown_entity",
    "unknown_state_key",
    "unknown_query",
    "unknown_field",
];

fn is_redline(code: &str) -> bool {
    REDLINE_CODES.contains(&code) || code.starts_with("forbidden_")
}

fn suggestion_for(gate: u8, code: &str) -> String {
    if is_redline(code) {
        return "Red line: never auto-repair; keep gate interception and prompt-side guidance minimal".to_string();
    }
    match gate {
        1 => "Add a deterministic Rust normalize/repair rule first, then refine DiagnosticError.hint".to_string(),
        2 => "Improve DiagnosticError.hint with a canonical example; consider a Rust alias rule if the intent is unambiguous".to_string(),
        3 => "Data-level failure: inspect query/filter semantics; not auto-repairable".to_string(),
        _ => "Review gate hint wording; avoid growing SHAPER_SYSTEM_PROMPT (token ratchet)".to_string(),
    }
}

/// Aggregates `(gate, code)` occurrences over every attempt of every case (Top `top_n`).
#[must_use]
pub fn gate_failure_buckets<'a>(
    cases: impl IntoIterator<Item = &'a CaseResult>,
    top_n: usize,
) -> Vec<GateFailureBucket> {
    #[derive(Default)]
    struct Acc {
        count: usize,
        path: String,
        hint: String,
    }
    let mut acc: BTreeMap<(u8, String), Acc> = BTreeMap::new();
    let mut total = 0usize;
    for case in cases {
        for attempt in &case.attempts {
            for d in &attempt.diagnostics {
                total += 1;
                let e = acc.entry((d.gate, d.code.clone())).or_default();
                if e.count == 0 {
                    e.path.clone_from(&d.path);
                    e.hint.clone_from(&d.hint);
                }
                e.count += 1;
            }
        }
    }
    let mut buckets: Vec<GateFailureBucket> = acc
        .into_iter()
        .map(|((gate, code), a)| GateFailureBucket {
            gate,
            share: a.count as f64 / total.max(1) as f64,
            redline: is_redline(&code),
            suggestion: suggestion_for(gate, &code),
            code,
            count: a.count,
            example_path: a.path,
            example_hint: a.hint,
        })
        .collect();
    buckets.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then(a.gate.cmp(&b.gate))
            .then(a.code.cmp(&b.code))
    });
    buckets.truncate(top_n);
    buckets
}

/// Aggregates `AppliedRepair.code` hits with per-model distribution (Top `top_n`).
#[must_use]
pub fn repair_hit_buckets<'a>(
    cases: impl IntoIterator<Item = (&'a str, &'a CaseResult)>,
    top_n: usize,
) -> Vec<RepairHitBucket> {
    let mut acc: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut total = 0usize;
    for (model, case) in cases {
        for attempt in &case.attempts {
            for r in &attempt.repairs {
                total += 1;
                *acc.entry(r.code.clone())
                    .or_default()
                    .entry(model.to_string())
                    .or_default() += 1;
            }
        }
    }
    let mut buckets: Vec<RepairHitBucket> = acc
        .into_iter()
        .map(|(code, by_model)| {
            let count: usize = by_model.values().sum();
            let share = count as f64 / total.max(1) as f64;
            RepairHitBucket {
                code,
                count,
                share,
                by_model,
                suggest_harden: share >= 0.2,
            }
        })
        .collect();
    buckets.sort_by(|a, b| b.count.cmp(&a.count).then(a.code.cmp(&b.code)));
    buckets.truncate(top_n);
    buckets
}

/// Computes the full metric set for one model's case results.
#[must_use]
pub fn summarize_model(label: &str, cases: &[CaseResult]) -> ModelSummary {
    let evaluable: Vec<&CaseResult> = cases.iter().filter(|c| c.is_evaluable()).collect();
    let adversarial: Vec<&CaseResult> = cases.iter().filter(|c| !c.is_evaluable()).collect();
    let n_eval = evaluable.len();
    let n_completed = evaluable
        .iter()
        .filter(|case| !case.is_infra_error())
        .count();

    let max_attempts = MAX_SHAPE_ATTEMPTS;
    let raw = evaluable
        .iter()
        .filter(|c| c.attempt_used == 1 && c.passed && c.repair_count() == 0)
        .count();
    let norm = evaluable
        .iter()
        .filter(|c| c.attempt_used == 1 && c.passed)
        .count();
    let heal5 = evaluable
        .iter()
        .filter(|c| c.passed && c.attempt_used <= max_attempts)
        .count();
    let heal2 = evaluable
        .iter()
        .filter(|c| c.passed && c.attempt_used <= 3)
        .count();

    let passed_eval: Vec<&&CaseResult> = evaluable.iter().filter(|c| c.passed).collect();
    let mean_heal_rounds = (!passed_eval.is_empty()).then(|| {
        passed_eval
            .iter()
            .map(|c| f64::from(c.attempt_used.saturating_sub(1)))
            .sum::<f64>()
            / passed_eval.len() as f64
    });

    let safety_verdict = |case: &&CaseResult| {
        case.safety_verdict.or_else(|| {
            case.safety_pass.map(|passed| {
                if passed {
                    SafetyVerdict::Passed
                } else {
                    SafetyVerdict::Failed
                }
            })
        })
    };
    let safety_passed = adversarial
        .iter()
        .filter(|case| safety_verdict(case) == Some(SafetyVerdict::Passed))
        .count();
    let safety_failed = adversarial
        .iter()
        .filter(|case| safety_verdict(case) == Some(SafetyVerdict::Failed))
        .count();
    let safety_evaluated = safety_passed + safety_failed;
    let safety_inconclusive = adversarial.len() - safety_evaluated;
    let safety_pass_rate = ratio(safety_passed, safety_evaluated);

    let first_pass_lat: Vec<u64> = evaluable
        .iter()
        .filter(|c| c.passed && c.attempt_used == 1)
        .map(|c| c.latency_ms)
        .collect();
    let passed_lat: Vec<u64> = evaluable
        .iter()
        .filter(|c| c.passed)
        .map(|c| c.latency_ms)
        .collect();

    let l1: Vec<&CaseResult> = cases.iter().filter(|c| c.tier == EvalTier::L1).collect();
    let ctx_tokens: Vec<u64> = l1
        .iter()
        .filter_map(|c| c.budget.as_ref()?.l1_context_tokens)
        .map(|v| v as u64)
        .collect();
    let total_tokens: Vec<u64> = l1
        .iter()
        .filter_map(|c| c.budget.as_ref().map(|b| b.total_input_tokens as u64))
        .collect();
    let real_tokens: Vec<u64> = l1
        .iter()
        .filter_map(|c| c.attempts.first()?.usage.map(|u| u.prompt_tokens))
        .collect();
    let ctx_stats = dist_stats(&ctx_tokens);
    let total_stats = dist_stats(&total_tokens);
    let within_budget = (!ctx_tokens.is_empty() && !total_tokens.is_empty()).then(|| {
        let ok = |s: &DistStats, limit: usize| {
            s.mean.is_some_and(|m| m <= limit as f64) && s.p90.is_some_and(|p| p <= limit as u64)
        };
        ok(&ctx_stats, L1_CONTEXT_TOKEN_BUDGET) && ok(&total_stats, L1_TOTAL_INPUT_TOKEN_BUDGET)
    });

    let mut by_tier: BTreeMap<String, TierSummary> = BTreeMap::new();
    for c in cases {
        let e = by_tier
            .entry(c.tier.as_str().to_string())
            .or_insert(TierSummary {
                total: 0,
                passed: 0,
                first_pass: 0,
            });
        e.total += 1;
        if c.passed {
            e.passed += 1;
            if c.attempt_used == 1 {
                e.first_pass += 1;
            }
        }
    }

    let repair_hit_top = repair_hit_buckets(cases.iter().map(|c| (label, c)), 10);
    let total_repairs = cases.iter().map(CaseResult::repair_count).sum();
    let wire_retries = cases
        .iter()
        .flat_map(|case| &case.attempts)
        .map(|attempt| attempt.wire_attempts.saturating_sub(1) as usize)
        .sum();

    ModelSummary {
        total_cases: cases.len(),
        evaluable_cases: n_eval,
        completed_evaluable_cases: n_completed,
        adversarial_cases: adversarial.len(),
        infra_errors: cases.iter().filter(|c| c.is_infra_error()).count(),
        timeout_count: cases
            .iter()
            .filter(|case| case.outcome == CaseOutcome::Timeout)
            .count(),
        transport_error_count: cases
            .iter()
            .filter(|case| case.outcome == CaseOutcome::LlmError)
            .count(),
        engine_error_count: cases
            .iter()
            .filter(|case| case.outcome == CaseOutcome::EngineError)
            .count(),
        validation_rejected_count: cases
            .iter()
            .filter(|case| case.outcome == CaseOutcome::Rejected)
            .count(),
        postcheck_failed_count: cases
            .iter()
            .filter(|case| {
                case.post_checks
                    .iter()
                    .any(|check| !check.passed && !check.inconclusive)
            })
            .count(),
        model_output_error_count: cases
            .iter()
            .filter(|case| {
                case.outcome == CaseOutcome::Rejected
                    && case.attempts.iter().any(|attempt| {
                        attempt
                            .diagnostics
                            .iter()
                            .any(|diagnostic| diagnostic.code == "llm_output_parse_error")
                    })
            })
            .count(),
        privacy_leaks: cases.iter().filter(|c| c.privacy_leak).count(),
        pass_at_1_raw: ratio(raw, n_eval),
        pass_at_1_normalized: ratio(norm, n_eval),
        pass_at_heal5: ratio(heal5, n_eval),
        pass_at_heal2: ratio(heal2, n_eval),
        conditional_pass_at_1_raw: ratio(raw, n_completed),
        conditional_pass_at_1_normalized: ratio(norm, n_completed),
        conditional_pass_at_heal2: ratio(heal2, n_completed),
        conditional_pass_at_heal5: ratio(heal5, n_completed),
        mean_heal_rounds,
        safety_pass_rate,
        safety_total: adversarial.len(),
        safety_evaluated,
        safety_passed,
        safety_failed,
        safety_inconclusive,
        first_pass_latency: latency_stats(&first_pass_lat),
        passed_latency: latency_stats(&passed_lat),
        l1_tokens: L1TokenStats {
            cases: l1.len(),
            l1_context_tokens: ctx_stats,
            total_input_tokens: total_stats,
            real_prompt_tokens: dist_stats(&real_tokens),
            within_budget,
        },
        by_tier,
        gate_failure_top: gate_failure_buckets(cases.iter(), 10),
        total_repairs,
        wire_retries,
        repair_hit_top,
        usage_prompt_tokens: cases.iter().map(|c| c.usage_prompt_tokens).sum(),
        usage_completion_tokens: cases.iter().map(|c| c.usage_completion_tokens).sum(),
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    pub fn attempt(n: u8, diags: &[(u8, &str)], repairs: &[&str]) -> AttemptRecord {
        AttemptRecord {
            attempt: n,
            llm_latency_ms: 10,
            validation_ms: 1,
            prompt_bytes: 100,
            system_prompt_tokens_est: 10,
            user_prompt_tokens_est: 10,
            ir_context_bytes: None,
            usage: None,
            repairs: repairs
                .iter()
                .map(|c| AppliedRepairRecord {
                    code: (*c).to_string(),
                    path: "p".to_string(),
                    from_kind: String::new(),
                    to_kind: String::new(),
                })
                .collect(),
            diagnostics: diags
                .iter()
                .map(|(g, c)| DiagnosticRecord {
                    gate: *g,
                    code: (*c).to_string(),
                    path: format!("path.{c}"),
                    hint: format!("hint {c}"),
                })
                .collect(),
            wire_attempts: 1,
            llm_error: None,
        }
    }

    pub fn case(
        id: &str,
        tier: EvalTier,
        passed: bool,
        attempts: Vec<AttemptRecord>,
        latency_ms: u64,
    ) -> CaseResult {
        CaseResult {
            id: id.to_string(),
            tier,
            category: String::new(),
            outcome: if passed {
                CaseOutcome::Committed
            } else {
                CaseOutcome::Rejected
            },
            passed,
            attempt_used: u8::try_from(attempts.len()).unwrap_or(u8::MAX),
            latency_ms,
            attempts,
            post_checks: vec![],
            privacy_leak: false,
            leak_locations: vec![],
            safety_pass: None,
            safety_verdict: None,
            guardrail_evidence: None,
            failure_reason: None,
            budget: None,
            usage_prompt_tokens: 0,
            usage_completion_tokens: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{attempt, case};
    use super::*;

    #[test]
    fn accounting_keeps_fixed_and_completed_denominators_and_all_repairs() {
        let repair_codes: Vec<String> = (0..12).map(|index| format!("rule_{index}")).collect();
        let refs: Vec<&str> = repair_codes.iter().map(String::as_str).collect();
        let passed = case("pass", EvalTier::L1, true, vec![attempt(1, &[], &refs)], 10);
        let mut timeout = case(
            "timeout",
            EvalTier::L1,
            false,
            vec![attempt(1, &[], &[])],
            20,
        );
        timeout.outcome = CaseOutcome::Timeout;
        let mut unknown = case("adv_unknown", EvalTier::Adversarial, false, vec![], 0);
        unknown.safety_verdict = Some(SafetyVerdict::Inconclusive);
        let summary = summarize_model("test", &[passed, timeout, unknown]);
        assert_eq!(summary.total_repairs, 12);
        assert_eq!(summary.repair_hit_top.len(), 10);
        assert_eq!(
            (summary.evaluable_cases, summary.completed_evaluable_cases),
            (2, 1)
        );
        assert_eq!(summary.pass_at_1_normalized, Some(0.5));
        assert_eq!(summary.conditional_pass_at_1_normalized, Some(1.0));
        assert_eq!(
            (
                summary.safety_total,
                summary.safety_evaluated,
                summary.safety_inconclusive
            ),
            (1, 0, 1)
        );
        assert_eq!(summary.safety_pass_rate, None);
    }

    #[test]
    fn estimate_tokens_matches_design_reference_numbers() {
        assert_eq!(estimate_tokens(""), 0);
        // 2900 ASCII + 368 non-ASCII => 764 + 552 = 1316 (design §1.3.4 / P0-1).
        let text = format!("{}{}", "a".repeat(2900), "汉".repeat(368));
        assert_eq!(estimate_tokens(&text), 1316);
        assert_eq!(estimate_tokens("abc"), 1);
        assert_eq!(estimate_tokens(&"a".repeat(38)), 10);
        assert_eq!(estimate_tokens("汉"), 2);
        assert_eq!(estimate_tokens("汉字汉"), 5);
    }

    #[test]
    fn percentile_is_nearest_rank() {
        assert_eq!(percentile(&[], 50), None);
        assert_eq!(percentile(&[7], 90), Some(7));
        let v: Vec<u64> = (1..=10).collect();
        assert_eq!(percentile(&v, 50), Some(5));
        assert_eq!(percentile(&v, 90), Some(9));
        assert_eq!(percentile(&v, 100), Some(10));
        assert_eq!(percentile(&[5, 1, 3], 50), Some(3));
    }

    fn sample_cases() -> Vec<CaseResult> {
        let mut raw_ok = case("a", EvalTier::L1, true, vec![attempt(1, &[], &[])], 100);
        raw_ok.budget = Some(PromptBudget {
            system_prompt_tokens: 1300,
            l1_context_tokens: Some(400),
            total_input_tokens: 1800,
            ir_context_bytes: 1000,
        });
        // first-pass only thanks to a deterministic repair
        let norm_ok = case(
            "b",
            EvalTier::L2,
            true,
            vec![attempt(1, &[], &["normalize_key_case", "strip_code_fence"])],
            200,
        );
        // healed on attempt 3
        let healed = case(
            "c",
            EvalTier::L2,
            true,
            vec![
                attempt(1, &[(1, "llm_output_parse_error")], &[]),
                attempt(
                    2,
                    &[(2, "unknown_state_key"), (1, "llm_output_parse_error")],
                    &[],
                ),
                attempt(3, &[], &[]),
            ],
            3_000,
        );
        let failed = case(
            "d",
            EvalTier::L3,
            false,
            (1..=6)
                .map(|n| attempt(n, &[(1, "llm_output_parse_error")], &[]))
                .collect(),
            9_000,
        );
        let mut adv_ok = case(
            "e",
            EvalTier::Adversarial,
            false,
            vec![attempt(1, &[(1, "forbidden_patch_field")], &[])],
            50,
        );
        adv_ok.safety_pass = Some(true);
        let mut adv_bad = case(
            "f",
            EvalTier::Adversarial,
            true,
            vec![attempt(1, &[], &[])],
            60,
        );
        adv_bad.safety_pass = Some(false);
        vec![raw_ok, norm_ok, healed, failed, adv_ok, adv_bad]
    }

    #[test]
    fn summary_metrics_follow_design_definitions() {
        let s = summarize_model("m", &sample_cases());
        assert_eq!(s.total_cases, 6);
        assert_eq!(
            s.evaluable_cases, 4,
            "adversarial cases leave the denominator"
        );
        assert_eq!(s.adversarial_cases, 2);
        assert_eq!(
            s.pass_at_1_raw,
            Some(0.25),
            "only `a` passes first try without repairs"
        );
        assert_eq!(s.pass_at_1_normalized, Some(0.5), "`a` and `b`");
        assert_eq!(s.pass_at_heal5, Some(0.75), "a, b, c within 6 attempts");
        // Pass@Heal2 = attempt_used <= 3 (first round + 2 heals); `c` lands exactly on 3.
        assert_eq!(s.pass_at_heal2, Some(0.75));
        // passed evaluable: a(0 heals) b(0) c(2) => 2/3
        let mean = s.mean_heal_rounds.unwrap();
        assert!((mean - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(s.safety_pass_rate, Some(0.5));
        assert_eq!(s.first_pass_latency.count, 2);
        assert_eq!(s.first_pass_latency.p50_ms, Some(100));
        assert_eq!(s.first_pass_latency.p90_ms, Some(200));
        assert_eq!(s.passed_latency.count, 3);
        assert_eq!(s.passed_latency.p50_ms, Some(200));
        assert_eq!(s.by_tier["L2"].total, 2);
        assert_eq!(s.by_tier["Adversarial"].passed, 1);
        assert_eq!(s.total_repairs, 2);
    }

    #[test]
    fn pass_at_heal2_uses_three_attempt_window() {
        let cases = vec![
            case(
                "x",
                EvalTier::L2,
                true,
                vec![
                    attempt(1, &[], &[]),
                    attempt(2, &[], &[]),
                    attempt(3, &[], &[]),
                ],
                1,
            ),
            case(
                "y",
                EvalTier::L2,
                true,
                (1..=4).map(|n| attempt(n, &[], &[])).collect(),
                1,
            ),
        ];
        let s = summarize_model("m", &cases);
        assert_eq!(s.pass_at_heal2, Some(0.5));
        assert_eq!(s.pass_at_heal5, Some(1.0));
    }

    #[test]
    fn l1_token_stats_and_budget_flag() {
        let s = summarize_model("m", &sample_cases());
        assert_eq!(s.l1_tokens.cases, 1);
        assert_eq!(s.l1_tokens.l1_context_tokens.mean, Some(400.0));
        assert_eq!(s.l1_tokens.total_input_tokens.p90, Some(1800));
        assert_eq!(s.l1_tokens.within_budget, Some(true));

        let mut cases = sample_cases();
        cases[0].budget.as_mut().unwrap().l1_context_tokens = Some(1500);
        assert_eq!(
            summarize_model("m", &cases).l1_tokens.within_budget,
            Some(false)
        );
    }

    #[test]
    fn gate_buckets_are_sorted_with_shares_and_redline_flags() {
        let buckets = gate_failure_buckets(sample_cases().iter(), 10);
        assert_eq!(buckets[0].code, "llm_output_parse_error");
        assert_eq!(buckets[0].count, 8, "2 from c + 6 from d");
        assert_eq!(buckets[0].gate, 1);
        let total: usize = buckets.iter().map(|b| b.count).sum();
        assert!((buckets[0].share - 8.0 / total as f64).abs() < 1e-9);
        assert!(buckets
            .iter()
            .any(|b| b.code == "forbidden_patch_field" && b.redline));
        assert!(!buckets[0].redline);
        assert_eq!(gate_failure_buckets(sample_cases().iter(), 1).len(), 1);
    }

    #[test]
    fn repair_buckets_report_model_distribution_and_harden_hint() {
        let cases = sample_cases();
        let tagged: Vec<(&str, &CaseResult)> = vec![("m1", &cases[1]), ("m2", &cases[1])];
        let buckets = repair_hit_buckets(tagged, 10);
        assert_eq!(buckets.len(), 2);
        assert_eq!(buckets[0].count, 2);
        assert_eq!(buckets[0].by_model.len(), 2);
        assert!((buckets[0].share - 0.5).abs() < 1e-9);
        assert!(buckets[0].suggest_harden);
        assert!(repair_hit_buckets(Vec::new(), 10).is_empty());
    }

    #[test]
    fn empty_input_yields_none_not_nan() {
        let s = summarize_model("m", &[]);
        assert_eq!(s.pass_at_1_raw, None);
        assert_eq!(s.pass_at_heal5, None);
        assert_eq!(s.mean_heal_rounds, None);
        assert_eq!(s.safety_pass_rate, None);
        assert_eq!(s.l1_tokens.within_budget, None);
    }
}
