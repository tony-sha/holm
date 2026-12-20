//! Suite orchestration: runs every case against every resolved model with bounded synchronous
//! concurrency (`std::thread::scope` — zero `tokio`), aggregates [`EvalSuiteReport`].
//!
//! Each [`crate::executor::run_case`] builds its own in-memory storage and step-loop store, so
//! jobs share only read-only configuration and the (already `Send + Sync`) LLM completer. The
//! shared [`crate::transport::MockHttpTransport`] is FIFO + mutex-guarded, which makes concurrency-1
//! scripted E2E tests deterministic while the real `ureq` agent is safe under the worker pool.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread;

use holm_agent_bridge::MAX_SHAPE_ATTEMPTS;

use crate::cases::{GoldenCaseV2, SeedLibrary};
use crate::executor::{run_case, ExecConfig};
use crate::llm::LlmCompleter;
use crate::matrix::ResolvedModel;
use crate::metrics::summarize_model;
use crate::protocol::EvalProtocol;
use crate::report::{now_utc, EvalSuiteReport, ModelReport, ReportMetadata};

/// A model row ready to execute, or a pre-resolved non-run outcome (skip / config error).
pub enum ModelTarget {
    /// Resolved endpoint + credentials with a concrete completer (real HTTP or mock).
    Run {
        resolved: ResolvedModel,
        completer: Arc<dyn LlmCompleter>,
    },
    /// Credential env var unset under `--skip-unconfigured`.
    Skipped {
        label: String,
        protocol: EvalProtocol,
        model_id: String,
        base_url: String,
        reason: String,
    },
    /// Matrix entry could not be resolved / configured (hard error recorded per model).
    ConfigError {
        label: String,
        protocol: EvalProtocol,
        model_id: String,
        base_url: String,
        error: String,
    },
}

impl ModelTarget {
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Run { resolved, .. } => &resolved.entry.label,
            Self::Skipped { label, .. } | Self::ConfigError { label, .. } => label,
        }
    }
}

/// Knobs for one suite run.
#[derive(Debug, Clone)]
pub struct SuiteOptions {
    pub cases_path: String,
    pub matrix_path: String,
    /// Worker threads for the model × case job pool (clamped to ≥ 1).
    pub concurrency: usize,
    pub exec: ExecConfig,
    /// Seed library used to hydrate patch cases (defaults to the workspace `seeds/`).
    pub seeds: SeedLibrary,
}

impl Default for SuiteOptions {
    fn default() -> Self {
        Self {
            cases_path: String::new(),
            matrix_path: String::new(),
            concurrency: 4,
            exec: ExecConfig::default(),
            seeds: SeedLibrary::workspace_default(),
        }
    }
}

struct Job {
    model: usize,
    case: usize,
}

/// Runs the full matrix and returns the structured report (not yet written to disk).
#[must_use]
pub fn run_suite(
    cases: &[GoldenCaseV2],
    targets: Vec<ModelTarget>,
    opts: &SuiteOptions,
) -> EvalSuiteReport {
    let concurrency = opts.concurrency.max(1);

    // Pre-allocate per-model, per-case result slots in case order.
    let slots: Vec<Mutex<Vec<Option<crate::metrics::CaseResult>>>> = targets
        .iter()
        .map(|_| Mutex::new((0..cases.len()).map(|_| None).collect()))
        .collect();

    let queue = Mutex::new(
        targets
            .iter()
            .enumerate()
            .filter(|(_, t)| matches!(t, ModelTarget::Run { .. }))
            .flat_map(|(m, _)| (0..cases.len()).map(move |c| Job { model: m, case: c }))
            .collect::<VecDeque<_>>(),
    );
    let run_jobs = targets
        .iter()
        .filter(|t| matches!(t, ModelTarget::Run { .. }))
        .count()
        * cases.len();

    thread::scope(|scope| {
        for _ in 0..concurrency.min(run_jobs.max(1)) {
            let queue = &queue;
            let slots = &slots;
            let targets = &targets;
            let seeds = &opts.seeds;
            let exec = &opts.exec;
            scope.spawn(move || {
                loop {
                    let job = {
                        let mut q = queue.lock().expect("job queue lock");
                        q.pop_front()
                    };
                    let Some(job) = job else { return };

                    let result = match &targets[job.model] {
                        ModelTarget::Run { completer, .. } => {
                            run_case(&cases[job.case], completer.as_ref(), seeds, exec)
                        }
                        // Queue only contains `Run` targets; this arm keeps the match total.
                        ModelTarget::Skipped { .. } | ModelTarget::ConfigError { .. } => {
                            unreachable!("non-run targets are never enqueued")
                        }
                    };

                    let mut guard = slots[job.model].lock().expect("result slot lock");
                    guard[job.case] = Some(result);
                }
            });
        }
    });

    let (generated_at, generated_at_unix_secs) = now_utc();
    let evaluable = cases.iter().filter(|c| c.is_evaluable()).count();
    let adversarial = cases.len() - evaluable;

    let model_reports: Vec<ModelReport> = targets
        .iter()
        .enumerate()
        .map(|(mi, target)| {
            let (label, protocol, model_id, base_url) = match target {
                ModelTarget::Run { resolved, .. } => (
                    resolved.entry.label.clone(),
                    resolved.entry.protocol,
                    resolved.entry.model_id.clone(),
                    resolved.base_url.clone(),
                ),
                ModelTarget::Skipped {
                    label,
                    protocol,
                    model_id,
                    base_url,
                    ..
                } => (label.clone(), *protocol, model_id.clone(), base_url.clone()),
                ModelTarget::ConfigError {
                    label,
                    protocol,
                    model_id,
                    base_url,
                    ..
                } => (label.clone(), *protocol, model_id.clone(), base_url.clone()),
            };

            match target {
                ModelTarget::Skipped { reason, .. } => ModelReport {
                    label,
                    protocol: protocol.as_str().to_string(),
                    model_id,
                    base_url,
                    status: "skipped".to_string(),
                    skip_reason: Some(reason.clone()),
                    configure_error: None,
                    summary: None,
                    results: Vec::new(),
                },
                ModelTarget::ConfigError { error, .. } => ModelReport {
                    label,
                    protocol: protocol.as_str().to_string(),
                    model_id,
                    base_url,
                    status: "error".to_string(),
                    skip_reason: None,
                    configure_error: Some(error.clone()),
                    summary: None,
                    results: Vec::new(),
                },
                ModelTarget::Run { .. } => {
                    let results: Vec<crate::metrics::CaseResult> = slots[mi]
                        .lock()
                        .expect("slot lock")
                        .iter()
                        .map(|r| {
                            r.clone().unwrap_or_else(|| {
                                // Defensive: a worker always fills every slot; this only triggers
                                // if a panic escaped, which the scoped join would surface anyway.
                                panic!("missing result for {label}")
                            })
                        })
                        .collect();
                    let summary = summarize_model(&label, &results);
                    ModelReport {
                        label,
                        protocol: protocol.as_str().to_string(),
                        model_id,
                        base_url,
                        status: "ok".to_string(),
                        skip_reason: None,
                        configure_error: None,
                        summary: Some(summary),
                        results,
                    }
                }
            }
        })
        .collect();

    EvalSuiteReport {
        metadata: ReportMetadata {
            schema_version: crate::report::REPORT_SCHEMA_VERSION,
            generated_at,
            generated_at_unix_secs,
            cases_path: opts.cases_path.clone(),
            matrix_path: opts.matrix_path.clone(),
            case_count: cases.len(),
            evaluable_cases: evaluable,
            adversarial_cases: adversarial,
            concurrency: opts.concurrency.max(1),
            case_timeout_secs: opts.exec.case_timeout.as_secs(),
            max_attempts: MAX_SHAPE_ATTEMPTS,
            holm_eval_version: env!("CARGO_PKG_VERSION").to_string(),
        },
        models: model_reports,
    }
}

/// Convenience for callers that only want the runnable model targets (skips handled separately).
#[must_use]
pub fn ready_target(resolved: ResolvedModel, completer: Arc<dyn LlmCompleter>) -> ModelTarget {
    ModelTarget::Run {
        resolved,
        completer,
    }
}

// Keep `SuiteOutcome` as a light alias for callers that expect a named result.
pub type SuiteOutcome = EvalSuiteReport;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cases::GoldenCaseV2;

    fn tiny_case(id: &str) -> GoldenCaseV2 {
        serde_json::from_str(&format!(
            r#"{{"id":"{id}","tier":"L3","mode":{{"type":"create_island"}},
               "instruction":"x","expected_policy":"must_commit"}}"#
        ))
        .unwrap()
    }

    #[test]
    fn empty_targets_still_produces_metadata_report() {
        let cases = vec![tiny_case("c1")];
        let opts = SuiteOptions::default();
        let report = run_suite(&cases, Vec::new(), &opts);
        assert_eq!(report.metadata.case_count, 1);
        assert_eq!(report.metadata.evaluable_cases, 1);
        assert!(report.models.is_empty());
    }
}
