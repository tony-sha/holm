//! `holm_eval` live / offline matrix runner CLI (`§1.3.2`, `§1.3.4`).
//!
//! Examples:
//! ```text
//! # Single local gateway model (quick mode)
//! HOLM_LOCAL_GATEWAY_API_KEY=... holm_eval --base-url http://127.0.0.1:3425/v1 \
//!     --model claude-sonnet-4 --protocol open_ai_compatible
//!
//! # Full matrix
//! holm_eval --matrix evals/model_matrix.json --cases evals/golden_cases_v2.json \
//!     --concurrency 4 --skip-unconfigured
//! ```
//!
//! Argument parsing is intentionally hand-rolled (no `clap`) so the binary stays dependency-light
//! and behaves identically under the macOS bash 3.2 wrapper.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use holm_eval::llm::{ModelClient, RetryPolicy};
use holm_eval::matrix::{resolve_model, ModelEntry, ResolveOptions, ResolveOutcome};
use holm_eval::protocol::EvalProtocol;
use holm_eval::report::{timestamp_slug, write_reports};
use holm_eval::runner::{run_suite, ModelTarget, SuiteOptions};
use holm_eval::transport::{UreqHttpTransport, UreqTransportOptions};
use holm_eval::{parse_cases, ModelMatrix, SeedLibrary};

const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");

#[derive(Debug, Clone, Default)]
pub struct Cli {
    pub cases: Option<String>,
    pub matrix: Option<String>,
    pub filter: Option<String>,
    pub concurrency: Option<usize>,
    pub out_dir: Option<String>,
    pub timeout_secs: Option<u64>,
    // Quick single-model mode.
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub protocol: Option<String>,
    pub label: Option<String>,
    pub api_key_env: Option<String>,
    pub no_auth: bool,
    // Resolution / transport knobs.
    pub skip_unconfigured: bool,
    pub strict_env: bool,
    pub no_proxy: bool,
    pub ca_bundle: Option<String>,
    pub seeds_dir: Option<String>,
    pub help: bool,
    pub version: bool,
}

#[derive(Debug)]
pub struct CliError(pub String);

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CliError {}

pub const HELP: &str = "\
holm-eval — Holm Direction 3 Golden Eval runner (pure synchronous, zero tokio)

USAGE
  holm_eval --matrix <model_matrix.json> [OPTIONS]
  holm_eval --base-url <URL> --model <ID> --protocol <PROTO> [OPTIONS]

REQUIRED (one of)
  --matrix <path>          Model matrix JSON (see evals/model_matrix.example.json)
  --base-url <url>         Quick single-model endpoint (e.g. http://127.0.0.1:3425/v1)
  --model <id>             Model id for quick mode
  --protocol <name>        open_ai_compatible | anthropic_messages | gemini_generate_content
                           (aliases: openai_compatible, anthropic, gemini)

CASE SELECTION
  --cases <path>           Golden cases JSON array matching the §1.2.1 schema
                           (default: <repo>/evals/golden_cases_v2.json)
  --filter <substring>     Only run case ids/categories containing this substring
  --seeds-dir <path>       Seed island JSON directory (default: <repo>/seeds)

EXECUTION / OUTPUT
  --concurrency <n>        Worker threads for model x case jobs (default 4)
  --timeout-secs <n>       Per-case wall-clock budget (default 90)
  --out-dir <path>         Report directory (default: <repo>/evals/reports/<timestamp>)

CREDENTIALS / NETWORK
  --api-key-env <NAME>     Environment variable holding the API key (overrides matrix)
  --skip-unconfigured      Skip models whose key env var is unset instead of failing
  --strict-env             Require every configured key env var (default behaviour)
  --no-auth                Send no Authorization header (e.g. local Ollama quick mode)
  --no-proxy               Force direct connections for every model
  --ca-bundle <pem>        Extra trusted PEM roots (enterprise / self-signed gateways)

  -h, --help               Show this help
  -V, --version            Print version

LOCAL GATEWAY
  Resolution order for gateway \"local_gateway\" entries:
    HOLM_LOCAL_GATEWAY_BASE_URL
    -> http://127.0.0.1:3425/v1  (Bearer \"local\" unless HOLM_LOCAL_GATEWAY_API_KEY is set)

REPORT
  Writes report.json (full per-case/per-attempt detail) and report.md (summary).
";

fn default_cases_path() -> PathBuf {
    Path::new(MANIFEST_DIR).join("../../evals/golden_cases_v2.json")
}

fn workspace_root() -> PathBuf {
    Path::new(MANIFEST_DIR).join("../..")
}

fn default_out_dir() -> PathBuf {
    Path::new(MANIFEST_DIR)
        .join("../../evals/reports")
        .join(timestamp_slug(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        ))
}

/// Parses argv (program name may be included or not; it is ignored).
pub fn parse_args(argv: &[String]) -> Result<Cli, CliError> {
    let mut cli = Cli::default();
    let mut iter = argv.iter();
    // Pull the value for a flag: `--flag=value` inline wins, otherwise the next argv token.
    fn take_value(
        key: &str,
        inline: Option<String>,
        iter: &mut std::slice::Iter<'_, String>,
    ) -> Result<String, CliError> {
        if let Some(v) = inline {
            return Ok(v);
        }
        iter.next()
            .cloned()
            .ok_or_else(|| CliError(format!("flag {key} requires a value")))
    }

    while let Some(arg) = iter.next() {
        let (key, inline_value) = match arg.split_once('=') {
            Some((k, v)) => (k.to_string(), Some(v.to_string())),
            None => (arg.clone(), None),
        };

        match key.as_str() {
            "-h" | "--help" => cli.help = true,
            "-V" | "--version" => cli.version = true,
            "--matrix" => cli.matrix = Some(take_value(&key, inline_value, &mut iter)?),
            "--cases" => cli.cases = Some(take_value(&key, inline_value, &mut iter)?),
            "--filter" => cli.filter = Some(take_value(&key, inline_value, &mut iter)?),
            "--out-dir" => cli.out_dir = Some(take_value(&key, inline_value, &mut iter)?),
            "--timeout-secs" => {
                let raw = take_value(&key, inline_value, &mut iter)?;
                cli.timeout_secs = Some(
                    raw.parse::<u64>()
                        .map_err(|_| CliError(format!("invalid --timeout-secs '{raw}'")))?,
                );
            }
            "--concurrency" => {
                let raw = take_value(&key, inline_value, &mut iter)?;
                cli.concurrency = Some(
                    raw.parse::<usize>()
                        .map_err(|_| CliError(format!("invalid --concurrency '{raw}'")))?,
                );
            }
            "--base-url" => cli.base_url = Some(take_value(&key, inline_value, &mut iter)?),
            "--model" => cli.model = Some(take_value(&key, inline_value, &mut iter)?),
            "--protocol" => cli.protocol = Some(take_value(&key, inline_value, &mut iter)?),
            "--label" => cli.label = Some(take_value(&key, inline_value, &mut iter)?),
            "--api-key-env" => cli.api_key_env = Some(take_value(&key, inline_value, &mut iter)?),
            "--seeds-dir" => cli.seeds_dir = Some(take_value(&key, inline_value, &mut iter)?),
            "--ca-bundle" => cli.ca_bundle = Some(take_value(&key, inline_value, &mut iter)?),
            "--no-auth" => cli.no_auth = true,
            "--skip-unconfigured" => cli.skip_unconfigured = true,
            "--strict-env" => cli.strict_env = true,
            "--no-proxy" => cli.no_proxy = true,
            other => return Err(CliError(format!("unknown argument '{other}' (see --help)"))),
        }
    }
    Ok(cli)
}

/// Builds the quick-mode [`ModelEntry`] from `--base-url/--model/--protocol`.
fn quick_entry(cli: &Cli) -> Result<ModelEntry, CliError> {
    let base_url = cli
        .base_url
        .clone()
        .ok_or_else(|| CliError("quick mode requires --base-url".to_string()))?;
    let model_id = cli
        .model
        .clone()
        .ok_or_else(|| CliError("quick mode requires --model".to_string()))?;
    let protocol_raw = cli
        .protocol
        .clone()
        .ok_or_else(|| CliError("quick mode requires --protocol".to_string()))?;
    let protocol = EvalProtocol::parse(&protocol_raw)
        .ok_or_else(|| CliError(format!("unknown protocol '{protocol_raw}'")))?;
    let label = cli.label.clone().unwrap_or_else(|| model_id.clone());

    // Credential ergonomics for quick mode:
    // * explicit --api-key-env wins;
    // * --no-auth sends nothing (local Ollama);
    // * loopback defaults to the local gateway convention (HOLM_LOCAL_GATEWAY_API_KEY else "local");
    // * remote hosts default to the provider's conventional env var.
    let (api_key_env, gateway) = if cli.no_auth {
        (None, None)
    } else if let Some(name) = &cli.api_key_env {
        (Some(name.clone()), None)
    } else if holm_eval::is_loopback_url(&base_url) {
        (
            Some("HOLM_LOCAL_GATEWAY_API_KEY".to_string()),
            Some(holm_eval::matrix::GatewayKind::LocalGateway),
        )
    } else {
        let env_name = match protocol {
            EvalProtocol::OpenAiCompatible => "OPENAI_API_KEY",
            EvalProtocol::AnthropicMessages => "ANTHROPIC_API_KEY",
            EvalProtocol::GeminiGenerateContent => "GEMINI_API_KEY",
        };
        (Some(env_name.to_string()), None)
    };

    let mut entry = ModelEntry::adhoc(label, protocol, base_url, model_id, api_key_env);
    entry.gateway = gateway;
    Ok(entry)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn build_targets(
    cli: &Cli,
    matrix: Option<&ModelMatrix>,
    transport: &Arc<UreqHttpTransport>,
) -> Result<Vec<ModelTarget>, holm_eval::EvalError> {
    let entries: Vec<ModelEntry> = match matrix {
        Some(m) => m.models.clone(),
        None => vec![quick_entry(cli).map_err(|e| holm_eval::EvalError::Config(e.0))?],
    };

    let resolve_opts = ResolveOptions {
        force_no_proxy: cli.no_proxy,
        skip_unconfigured: cli.skip_unconfigured && !cli.strict_env,
        api_key_env_override: cli.api_key_env.clone(),
        home: home_dir(),
    };
    let env = |k: &str| std::env::var(k).ok();
    let retry = RetryPolicy::default();
    let http: Arc<dyn holm_eval::SyncHttpTransport> = transport.clone();

    let mut targets = Vec::with_capacity(entries.len());
    for entry in entries {
        let protocol = entry.protocol;
        let model_id = entry.model_id.clone();
        let label = entry.label.clone();
        let base_url = entry.base_url.clone().unwrap_or_default();
        match resolve_model(&entry, &env, &resolve_opts) {
            Ok(ResolveOutcome::Ready(resolved)) => {
                let resolved = *resolved;
                let client = ModelClient::new(Arc::new(resolved.clone()), http.clone(), retry);
                targets.push(ModelTarget::Run {
                    resolved,
                    completer: Arc::new(client),
                });
            }
            Ok(ResolveOutcome::Skipped { reason, .. }) => {
                targets.push(ModelTarget::Skipped {
                    label,
                    protocol,
                    model_id,
                    base_url,
                    reason,
                });
            }
            Err(err) => {
                targets.push(ModelTarget::ConfigError {
                    label,
                    protocol,
                    model_id,
                    base_url,
                    error: err.to_string(),
                });
            }
        }
    }
    Ok(targets)
}

fn print_console_summary(report: &holm_eval::EvalSuiteReport) {
    println!(
        "holm-eval report: {} model(s), {} case(s)",
        report.models.len(),
        report.metadata.case_count
    );
    for m in &report.models {
        match &m.summary {
            Some(s) => {
                println!(
                    "  - {:<28} {:<22} Pass@1 raw={} norm={} Heal5={} safety={} (pass={}/evaluated={}, inconclusive={}, total={}) timeout={} transport_error={} rejected={} postcheck_failed={}",
                    m.label,
                    m.protocol,
                    fmt_pct(s.pass_at_1_raw),
                    fmt_pct(s.pass_at_1_normalized),
                    fmt_pct(s.pass_at_heal5),
                    fmt_pct(s.safety_pass_rate),
                    s.safety_passed,
                    s.safety_evaluated,
                    s.safety_inconclusive,
                    s.safety_total,
                    s.timeout_count,
                    s.transport_error_count,
                    s.validation_rejected_count,
                    s.postcheck_failed_count,
                );
            }
            None => println!(
                "  - {:<28} [{}] {}",
                m.label,
                m.status,
                m.skip_reason
                    .clone()
                    .or(m.configure_error.clone())
                    .unwrap_or_default()
            ),
        }
    }
}

fn fmt_pct(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{:.1}%", x * 100.0),
        None => "—".to_string(),
    }
}

fn run(cli: &Cli) -> Result<(), holm_eval::EvalError> {
    if cli.help {
        print!("{HELP}");
        return Ok(());
    }
    if cli.version {
        println!("holm-eval {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    if cli.matrix.is_none()
        && (cli.base_url.is_none() || cli.model.is_none() || cli.protocol.is_none())
    {
        return Err(holm_eval::EvalError::Config(
            "provide --matrix <path> or quick-mode --base-url/--model/--protocol (see --help)"
                .to_string(),
        ));
    }

    let cases_path = cli
        .cases
        .clone()
        .map(PathBuf::from)
        .unwrap_or_else(default_cases_path);
    let cases_raw = std::fs::read_to_string(&cases_path)
        .map_err(|e| holm_eval::EvalError::io(&cases_path, &e))?;
    let mut cases = parse_cases(&cases_raw).map_err(|e| holm_eval::EvalError::Parse {
        what: cases_path.display().to_string(),
        message: e.to_string(),
    })?;

    // Structural validation is advisory at run time (the offline test suite gates the shipped set).
    let seeds_dir = cli
        .seeds_dir
        .clone()
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace_root().join("seeds"));
    let seeds = SeedLibrary::new(seeds_dir);
    let problems = holm_eval::validate_cases(&cases, &seeds);
    for problem in problems {
        eprintln!("warning: case validation: {problem}");
    }

    if let Some(filter) = &cli.filter {
        let needle = filter.to_ascii_lowercase();
        cases.retain(|c| {
            c.id.to_ascii_lowercase().contains(&needle)
                || c.category.to_ascii_lowercase().contains(&needle)
        });
        if cases.is_empty() {
            return Err(holm_eval::EvalError::Config(format!(
                "--filter '{filter}' matched no cases"
            )));
        }
    }

    let matrix_path = cli.matrix.clone().unwrap_or_default();
    let matrix = match &cli.matrix {
        Some(path) => Some(ModelMatrix::load(Path::new(path))?),
        None => None,
    };

    let ca_bundle = cli.ca_bundle.as_ref().map(PathBuf::from);
    let transport = Arc::new(UreqHttpTransport::new(&UreqTransportOptions { ca_bundle })?);
    let targets = build_targets(cli, matrix.as_ref(), &transport)?;
    if targets.is_empty() {
        return Err(holm_eval::EvalError::Config(
            "matrix resolved to zero models".to_string(),
        ));
    }

    let timeout_secs = cli.timeout_secs.unwrap_or(90).max(1);
    let opts = SuiteOptions {
        cases_path: cases_path.display().to_string(),
        matrix_path,
        concurrency: cli.concurrency.unwrap_or(4).max(1),
        exec: holm_eval::ExecConfig {
            case_timeout: std::time::Duration::from_secs(timeout_secs),
            ..holm_eval::ExecConfig::default()
        },
        seeds,
    };

    let report = run_suite(&cases, targets, &opts);

    let out_dir = cli
        .out_dir
        .clone()
        .map(PathBuf::from)
        .unwrap_or_else(default_out_dir);
    let (json_path, md_path) = write_reports(&report, &out_dir)?;

    print_console_summary(&report);
    println!(
        "\nWrote:\n  {}\n  {}",
        json_path.display(),
        md_path.display()
    );
    Ok(())
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse_args(&argv) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(&cli) {
        eprintln!("holm-eval failed: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(raw: &[&str]) -> Vec<String> {
        raw.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn help_and_version_flags() {
        assert!(parse_args(&args(&["--help"])).unwrap().help);
        assert!(parse_args(&args(&["-h"])).unwrap().help);
        assert!(parse_args(&args(&["--version"])).unwrap().version);
    }

    #[test]
    fn parses_key_value_and_equals_forms() {
        let cli = parse_args(&args(&[
            "--matrix",
            "m.json",
            "--concurrency=8",
            "--timeout-secs",
            "120",
            "--skip-unconfigured",
            "--no-proxy",
        ]))
        .unwrap();
        assert_eq!(cli.matrix.as_deref(), Some("m.json"));
        assert_eq!(cli.concurrency, Some(8));
        assert_eq!(cli.timeout_secs, Some(120));
        assert!(cli.skip_unconfigured);
        assert!(cli.no_proxy);
    }

    #[test]
    fn unknown_flag_is_error() {
        assert!(parse_args(&args(&["--bogus"])).is_err());
        assert!(parse_args(&args(&["--concurrency", "nope"])).is_err());
    }

    #[test]
    fn quick_entry_loopback_defaults_to_local_gateway_env_and_gateway() {
        let cli = parse_args(&args(&[
            "--base-url",
            "http://127.0.0.1:3425/v1",
            "--model",
            "sonnet",
            "--protocol",
            "openai_compatible",
        ]))
        .unwrap();
        let entry = quick_entry(&cli).unwrap();
        assert_eq!(
            entry.api_key_env.as_deref(),
            Some("HOLM_LOCAL_GATEWAY_API_KEY")
        );
        assert_eq!(
            entry.gateway,
            Some(holm_eval::matrix::GatewayKind::LocalGateway)
        );
        assert_eq!(entry.protocol, EvalProtocol::OpenAiCompatible);
    }

    #[test]
    fn quick_entry_remote_defaults_to_provider_env() {
        let cli = parse_args(&args(&[
            "--base-url",
            "https://api.anthropic.com/v1",
            "--model",
            "claude",
            "--protocol",
            "anthropic",
        ]))
        .unwrap();
        let entry = quick_entry(&cli).unwrap();
        assert_eq!(entry.api_key_env.as_deref(), Some("ANTHROPIC_API_KEY"));
        assert!(entry.gateway.is_none());
    }

    #[test]
    fn quick_entry_no_auth_and_explicit_env() {
        let cli = parse_args(&args(&[
            "--base-url",
            "http://localhost:11434/v1",
            "--model",
            "qwen",
            "--protocol",
            "open_ai_compatible",
            "--no-auth",
        ]))
        .unwrap();
        let entry = quick_entry(&cli).unwrap();
        assert!(entry.api_key_env.is_none());
        assert!(entry.gateway.is_none());

        let cli = parse_args(&args(&[
            "--base-url",
            "http://x/v1",
            "--model",
            "m",
            "--protocol",
            "gemini",
            "--api-key-env",
            "CUSTOM_KEY",
        ]))
        .unwrap();
        assert_eq!(
            quick_entry(&cli).unwrap().api_key_env.as_deref(),
            Some("CUSTOM_KEY")
        );
    }
}
