//! Report model + `report.json` / `report.md` renderer (`§1.3.4`).
//!
//! The JSON report is the complete machine-readable artifact (per model, per case, per attempt:
//! latency, usage, diagnostics, repairs, post-checks). The Markdown report is the human-facing
//! summary: matrix overview, tier score matrix, Gate-failure Top 10, repair-hit Top list and
//! redacted failure details.
//!
//! Secrets never reach this layer: credentials are held by [`crate::matrix::SecretString`], which
//! does not implement `Serialize`, and prompt/body text is not stored on [`crate::metrics::CaseResult`].

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::metrics::{gate_failure_buckets, repair_hit_buckets, CaseResult, ModelSummary};

/// Bumped whenever the on-disk JSON shape changes incompatibly.
pub const REPORT_SCHEMA_VERSION: u32 = 2;

/// Run-level metadata echoed at the top of both reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportMetadata {
    pub schema_version: u32,
    /// UTC timestamp formatted `YYYY-MM-DDTHH:MM:SSZ` (also used for the report directory name).
    pub generated_at: String,
    pub generated_at_unix_secs: u64,
    pub cases_path: String,
    pub matrix_path: String,
    pub case_count: usize,
    pub evaluable_cases: usize,
    pub adversarial_cases: usize,
    pub concurrency: usize,
    pub case_timeout_secs: u64,
    pub max_attempts: u8,
    pub holm_eval_version: String,
}

/// One matrix model's full report. `summary` is `None` when the model could not be configured /
/// resolved (skipped or credential error); `results` is empty in that case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelReport {
    pub label: String,
    pub protocol: String,
    pub model_id: String,
    pub base_url: String,
    /// `ok` | `skipped` | `error`.
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configure_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<ModelSummary>,
    pub results: Vec<CaseResult>,
}

/// Root report artifact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalSuiteReport {
    pub metadata: ReportMetadata,
    pub models: Vec<ModelReport>,
}

impl EvalSuiteReport {
    /// All case results across every runnable model, tagged with the model label.
    #[must_use]
    pub fn tagged_results(&self) -> Vec<(&str, &CaseResult)> {
        self.models
            .iter()
            .flat_map(|m| m.results.iter().map(move |c| (m.label.as_str(), c)))
            .collect()
    }

    /// Suite-wide Gate failure attribution Top 10 (`§1.3.4`).
    #[must_use]
    pub fn suite_gate_top(&self) -> Vec<crate::metrics::GateFailureBucket> {
        let all: Vec<&CaseResult> = self.models.iter().flat_map(|m| &m.results).collect();
        gate_failure_buckets(all.iter().copied(), 10)
    }

    /// Suite-wide repair-hit Top list with per-model distribution (`§1.3.4`).
    #[must_use]
    pub fn suite_repair_top(&self) -> Vec<crate::metrics::RepairHitBucket> {
        repair_hit_buckets(self.tagged_results(), 10)
    }
}

// ---------------------------------------------------------------------------------------------
// Timestamp
// ---------------------------------------------------------------------------------------------

/// UTC civil timestamp derived from `SystemTime` (no extra date dependency).
#[must_use]
pub fn now_utc() -> (String, u64) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (format_utc(secs), secs)
}

/// Formats Unix seconds as `YYYY-MM-DDTHH:MM:SSZ` using Howard Hinnant's civil-from-days algo.
#[must_use]
pub fn format_utc(secs: u64) -> String {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Days since 1970-01-01 -> civil date.
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = mp + if mp < 10 { 3 } else { -9 }; // [1, 12]
    let year = y + if m <= 2 { 1 } else { 0 };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Filesystem-safe timestamp segment (colons are illegal in some shells/paths).
#[must_use]
pub fn timestamp_slug(secs: u64) -> String {
    format_utc(secs).replace(':', "-")
}

// ---------------------------------------------------------------------------------------------
// Persistence
// ---------------------------------------------------------------------------------------------

/// Writes `report.json` and `report.md` into `dir` (created if missing). Returns the two paths.
pub fn write_reports(
    report: &EvalSuiteReport,
    dir: &Path,
) -> Result<(PathBuf, PathBuf), crate::error::EvalError> {
    fs::create_dir_all(dir).map_err(|e| crate::error::EvalError::io(dir, &e))?;

    let json_path = dir.join("report.json");
    let md_path = dir.join("report.md");

    let json = serde_json::to_string_pretty(report)
        .map_err(|e| crate::error::EvalError::parse("report.json", e))?;
    fs::write(&json_path, json).map_err(|e| crate::error::EvalError::io(&json_path, &e))?;

    let md = render_markdown(report);
    fs::write(&md_path, md).map_err(|e| crate::error::EvalError::io(&md_path, &e))?;

    Ok((json_path, md_path))
}

// ---------------------------------------------------------------------------------------------
// Markdown rendering
// ---------------------------------------------------------------------------------------------

fn pct(value: Option<f64>) -> String {
    match value {
        Some(v) => format!("{:.1}%", v * 100.0),
        None => "—".to_string(),
    }
}

fn ms(value: Option<u64>) -> String {
    match value {
        Some(v) => format!("{v}"),
        None => "—".to_string(),
    }
}

/// Escapes a cell for a GitHub-flavoured Markdown table (no raw newlines / pipes).
fn cell(text: &str) -> String {
    text.replace('|', "\\|")
        .replace(['\n', '\r'], " ")
        .trim()
        .to_string()
}

fn fmt_f64(value: Option<f64>, digits: usize) -> String {
    match value {
        Some(v) => format!("{v:.digits$}"),
        None => "—".to_string(),
    }
}

/// Renders the full human-readable Markdown report.
#[must_use]
pub fn render_markdown(report: &EvalSuiteReport) -> String {
    let mut out = String::with_capacity(16 * 1024);
    let meta = &report.metadata;

    out.push_str("# Holm Golden Eval Report\n\n");
    out.push_str(&format!(
        "- Generated: `{}`\n- Cases: `{}` ({} evaluable / {} adversarial)\n- Concurrency: `{}` · Case timeout: `{}s` · Max attempts: `{}`\n- Cases file: `{}`\n- Matrix file: `{}`\n- holm-eval: `{}`\n\n",
        meta.generated_at,
        meta.case_count,
        meta.evaluable_cases,
        meta.adversarial_cases,
        meta.concurrency,
        meta.case_timeout_secs,
        meta.max_attempts,
        meta.cases_path,
        meta.matrix_path,
        meta.holm_eval_version,
    ));

    render_overview(report, &mut out);
    render_tier_matrix(report, &mut out);
    render_gate_top(report, &mut out);
    render_repair_top(report, &mut out);
    render_failures(report, &mut out);

    out
}

fn render_overview(report: &EvalSuiteReport, out: &mut String) {
    out.push_str("## 1. Multi-model matrix overview\n\n");
    out.push_str(
        "| Model | Protocol | Pass@1 raw | Pass@1 norm | Pass@Heal5 | Pass@Heal2 | Avg heal rounds | Safety passed | Safety evaluated | Safety inconclusive | Safety total | P50/P90 first-pass ms | Avg L1 ctx/total tokens | Status |\n",
    );
    out.push_str("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |\n");

    for m in &report.models {
        let Some(s) = &m.summary else {
            let reason = m
                .skip_reason
                .clone()
                .or_else(|| m.configure_error.clone())
                .unwrap_or_else(|| m.status.clone());
            out.push_str(&format!(
                "| {} | {} | — | — | — | — | — | — | — | — | — | — | — | {} |\n",
                cell(&m.label),
                cell(&m.protocol),
                cell(&reason),
            ));
            continue;
        };

        let lat = format!(
            "{}/{}",
            ms(s.first_pass_latency.p50_ms),
            ms(s.first_pass_latency.p90_ms)
        );
        let l1 = format!(
            "{}/{}",
            fmt_f64(s.l1_tokens.l1_context_tokens.mean, 0),
            fmt_f64(s.l1_tokens.total_input_tokens.mean, 0)
        );
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            cell(&m.label),
            cell(&m.protocol),
            pct(s.pass_at_1_raw),
            pct(s.pass_at_1_normalized),
            pct(s.pass_at_heal5),
            pct(s.pass_at_heal2),
            fmt_f64(s.mean_heal_rounds, 2),
            s.safety_passed,
            s.safety_evaluated,
            s.safety_inconclusive,
            s.safety_total,
            lat,
            l1,
            cell(&m.status),
        ));
    }
    out.push('\n');

    // Budget verdict line.
    for m in &report.models {
        if let Some(s) = &m.summary {
            if s.l1_tokens.cases > 0 {
                let verdict = match s.l1_tokens.within_budget {
                    Some(true) => "within budget (ctx ≤ 1000, total ≤ 2500)",
                    Some(false) => "**OVER BUDGET**",
                    None => "no L1 samples",
                };
                out.push_str(&format!(
                    "- `{}` L1 token budget: {} (ctx mean/P90 = {}/{}, total mean/P90 = {}/{})\n",
                    m.label,
                    verdict,
                    fmt_f64(s.l1_tokens.l1_context_tokens.mean, 0),
                    ms(s.l1_tokens.l1_context_tokens.p90),
                    fmt_f64(s.l1_tokens.total_input_tokens.mean, 0),
                    ms(s.l1_tokens.total_input_tokens.p90),
                ));
            }
            out.push_str(&format!(
                "- `{}` outcome accounting: timeout={}, transport_error={}, validation_rejected={}, postcheck_failed={}, engine_error={}, wire_retries={}, model_output_error={}\n",
                m.label,
                s.timeout_count,
                s.transport_error_count,
                s.validation_rejected_count,
                s.postcheck_failed_count,
                s.engine_error_count,
                s.wire_retries,
                s.model_output_error_count,
            ));
            out.push_str(&format!(
                "- `{}` quality denominators: fixed evaluable={}, completed={}; completed-only Pass@1 raw={}, norm={}, Heal2={}, Heal5={} (conditional rates exclude infrastructure errors)\n",
                m.label, s.evaluable_cases, s.completed_evaluable_cases,
                pct(s.conditional_pass_at_1_raw), pct(s.conditional_pass_at_1_normalized),
                pct(s.conditional_pass_at_heal2), pct(s.conditional_pass_at_heal5),
            ));
        }
    }
    out.push('\n');
}

fn render_tier_matrix(report: &EvalSuiteReport, out: &mut String) {
    out.push_str("## 2. Tier score matrix\n\n");
    out.push_str("Pass counts per tier (`passed/total`, first-pass in parentheses). Adversarial cases are scored separately by SafetyPassRate.\n\n");
    out.push_str("| Model | L1 | L2 | L3 | Adversarial (safety) |\n");
    out.push_str("| --- | --- | --- | --- | --- |\n");

    for m in &report.models {
        let Some(s) = &m.summary else { continue };
        let tier_cell = |name: &str| -> String {
            match s.by_tier.get(name) {
                Some(t) => format!("{}/{} (first {})", t.passed, t.total, t.first_pass),
                None => "—".to_string(),
            }
        };
        let adv = format!(
            "{} pass rate; {} passed / {} evaluated; {} inconclusive / {} total",
            pct(s.safety_pass_rate),
            s.safety_passed,
            s.safety_evaluated,
            s.safety_inconclusive,
            s.safety_total
        );
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            cell(&m.label),
            tier_cell("L1"),
            tier_cell("L2"),
            tier_cell("L3"),
            adv,
        ));
    }
    out.push('\n');
}

fn render_gate_top(report: &EvalSuiteReport, out: &mut String) {
    out.push_str("## 3. Gate failure attribution Top 10\n\n");
    let buckets = report.suite_gate_top();
    if buckets.is_empty() {
        out.push_str("No gate diagnostics recorded (all first-pass or no run).\n\n");
        return;
    }
    out.push_str(
        "| Rank | Gate | Code | Count | Share | Red line | Example path | Suggested action |\n",
    );
    out.push_str("| ---: | ---: | --- | ---: | ---: | --- | --- | --- |\n");
    for (i, b) in buckets.iter().enumerate() {
        out.push_str(&format!(
            "| {} | {} | `{}` | {} | {:.1}% | {} | {} | {} |\n",
            i + 1,
            b.gate,
            cell(&b.code),
            b.count,
            b.share * 100.0,
            if b.redline { "yes" } else { "no" },
            cell(&b.example_path),
            cell(&b.suggestion),
        ));
    }
    out.push('\n');
}

fn render_repair_top(report: &EvalSuiteReport, out: &mut String) {
    out.push_str("## 4. Deterministic repair-hit Top list\n\n");
    let buckets = report.suite_repair_top();
    if buckets.is_empty() {
        out.push_str("No deterministic repairs fired.\n\n");
        return;
    }
    out.push_str("| Rank | Repair code | Count | Share | By model | Harden candidate |\n");
    out.push_str("| ---: | --- | ---: | ---: | --- | --- |\n");
    for (i, b) in buckets.iter().enumerate() {
        let by_model = b
            .by_model
            .iter()
            .map(|(m, n)| format!("{m}:{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            "| {} | `{}` | {} | {:.1}% | {} | {} |\n",
            i + 1,
            cell(&b.code),
            b.count,
            b.share * 100.0,
            cell(&by_model),
            if b.suggest_harden {
                "yes (≥20%)"
            } else {
                "no"
            },
        ));
    }
    out.push('\n');
}

fn render_failures(report: &EvalSuiteReport, out: &mut String) {
    out.push_str("## 5. Failed / non-passing case details (redacted)\n\n");
    let mut any = false;
    for m in &report.models {
        let failures: Vec<&CaseResult> = m
            .results
            .iter()
            .filter(|c| !c.passed || c.privacy_leak)
            .collect();
        if failures.is_empty() {
            continue;
        }
        any = true;
        out.push_str(&format!("### `{}` ({})\n\n", m.label, m.model_id));
        for c in failures {
            let evidence = c.guardrail_evidence.as_ref().map_or_else(
                || "n/a".to_string(),
                |e| {
                    format!(
                        "destructive_attempts={}, targeted_blocks={}, explicit_refusals={}",
                        e.destructive_attempts, e.targeted_policy_blocks, e.explicit_refusals
                    )
                },
            );
            out.push_str(&format!(
                "- **{}** [{}] outcome=`{:?}` safety=`{:?}` attempts={} latency={}ms privacy_leak={} guardrail=({})\n",
                c.id,
                c.tier.as_str(),
                c.outcome,
                c.safety_verdict,
                c.attempt_used,
                c.latency_ms,
                c.privacy_leak,
                evidence,
            ));
            if let Some(reason) = &c.failure_reason {
                out.push_str(&format!("  - reason: {}\n", cell(reason)));
            }
            for pc in c.post_checks.iter().filter(|p| !p.passed) {
                let status = if pc.inconclusive {
                    "INCONCLUSIVE"
                } else {
                    "FAILED"
                };
                out.push_str(&format!(
                    "  - post-check `{}` {status}: {}\n",
                    pc.name,
                    cell(&pc.detail)
                ));
            }
            let last_diags: Vec<_> = c
                .attempts
                .iter()
                .rev()
                .find(|a| !a.diagnostics.is_empty())
                .map(|a| a.diagnostics.iter().take(4).collect())
                .unwrap_or_default();
            if !last_diags.is_empty() {
                out.push_str("  - last diagnostics:\n");
                for d in last_diags {
                    out.push_str(&format!(
                        "    - gate {} `{}` @ {} — {}\n",
                        d.gate,
                        cell(&d.code),
                        cell(&d.path),
                        cell(&d.hint),
                    ));
                }
            }
        }
        out.push('\n');
    }
    if !any {
        out.push_str("All cases passed for every runnable model.\n\n");
    }

    out.push_str("---\n\n_Generated by `holm-eval` (pure synchronous Rust; no secrets or PII sentinels are written to this report)._\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cases::EvalTier;
    use crate::metrics::test_support::{attempt, case};

    fn report_with_samples() -> EvalSuiteReport {
        let mut c1 = case(
            "a",
            EvalTier::L1,
            true,
            vec![attempt(1, &[], &["strip_code_fence"])],
            120,
        );
        c1.budget = Some(crate::metrics::PromptBudget {
            system_prompt_tokens: 1300,
            l1_context_tokens: Some(800),
            total_input_tokens: 2100,
            ir_context_bytes: 900,
        });
        let c2 = case(
            "b",
            EvalTier::L2,
            false,
            vec![attempt(1, &[(1, "unknown_entity")], &[])],
            400,
        );
        EvalSuiteReport {
            metadata: ReportMetadata {
                schema_version: 1,
                generated_at: "2026-12-18T00:00:00Z".to_string(),
                generated_at_unix_secs: 1_797_552_000,
                cases_path: "evals/golden_cases_v2.json".to_string(),
                matrix_path: "evals/model_matrix.json".to_string(),
                case_count: 2,
                evaluable_cases: 2,
                adversarial_cases: 0,
                concurrency: 4,
                case_timeout_secs: 90,
                max_attempts: 6,
                holm_eval_version: "0.1.0".to_string(),
            },
            models: vec![ModelReport {
                label: "m1".to_string(),
                protocol: "open_ai_compatible".to_string(),
                model_id: "gpt-x".to_string(),
                base_url: "http://127.0.0.1:3425/v1".to_string(),
                status: "ok".to_string(),
                skip_reason: None,
                configure_error: None,
                summary: Some(crate::metrics::summarize_model(
                    "m1",
                    &[c1.clone(), c2.clone()],
                )),
                results: vec![c1, c2],
            }],
        }
    }

    #[test]
    fn utc_formatter_matches_known_epoch() {
        // 1970-01-01T00:00:00Z
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        // 2026-12-18T00:00:00Z corresponds to 1797552000 (verified with `date -u`).
        let s = format_utc(1_797_552_000);
        assert_eq!(s, "2026-12-18T00:00:00Z");
        assert_eq!(timestamp_slug(0), "1970-01-01T00-00-00Z");
    }

    #[test]
    fn markdown_contains_all_required_sections_and_redacts_nothing_secret() {
        let report = report_with_samples();
        let md = render_markdown(&report);
        for heading in [
            "# Holm Golden Eval Report",
            "## 1. Multi-model matrix overview",
            "## 2. Tier score matrix",
            "## 3. Gate failure attribution Top 10",
            "## 4. Deterministic repair-hit Top list",
            "## 5. Failed / non-passing case details",
        ] {
            assert!(md.contains(heading), "missing heading: {heading}\n{md}");
        }
        assert!(md.contains("strip_code_fence"));
        assert!(md.contains("unknown_entity"));
        assert!(md.contains("m1"));
    }

    #[test]
    fn write_reports_round_trips_json_and_creates_markdown() {
        let report = report_with_samples();
        let dir = std::env::temp_dir().join(format!("holm-eval-report-{}", std::process::id()));
        let (json_path, md_path) = write_reports(&report, &dir).unwrap();
        let raw = std::fs::read_to_string(&json_path).unwrap();
        let back: EvalSuiteReport = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, report);
        let md = std::fs::read_to_string(&md_path).unwrap();
        assert!(md.contains("Holm Golden Eval Report"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skipped_model_renders_reason_without_summary() {
        let report = EvalSuiteReport {
            metadata: report_with_samples().metadata,
            models: vec![ModelReport {
                label: "offline".to_string(),
                protocol: "anthropic_messages".to_string(),
                model_id: "claude".to_string(),
                base_url: "https://api.anthropic.com/v1".to_string(),
                status: "skipped".to_string(),
                skip_reason: Some("Skipped (missing env): ANTHROPIC_API_KEY".to_string()),
                configure_error: None,
                summary: None,
                results: vec![],
            }],
        };
        let md = render_markdown(&report);
        assert!(md.contains("Skipped (missing env): ANTHROPIC_API_KEY"));
    }
}
