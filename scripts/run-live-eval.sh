#!/usr/bin/env bash
#
# run-live-eval.sh — thin, macOS bash 3.2-safe wrapper around the holm-eval
# live multi-model Golden Eval runner (docs/eval-and-p2e-design.md §1.3.2).
#
# It locates the repository root, supplies a sensible default matrix and
# credential-skip policy, then forwards every holm_eval flag verbatim.
#
# Quick single local Magpie model:
#   MAGPIE_API_KEY=... ./scripts/run-live-eval.sh \
#     --base-url http://127.0.0.1:3425/v1 --model claude-sonnet-4 \
#     --protocol open_ai_compatible
#
# Full multi-model matrix (copy the example, then export the key env vars):
#   cp evals/model_matrix.example.json evals/model_matrix.json
#   export OPENAI_API_KEY=... ANTHROPIC_API_KEY=... GEMINI_API_KEY=...
#   ./scripts/run-live-eval.sh --matrix evals/model_matrix.json --concurrency 4
#
# Offline wrapper smoke test (no network; point at any §1.2.1 cases file):
#   ./scripts/run-live-eval.sh \
#     --cases crates/holm-eval/tests/fixtures/golden_cases_min.json \
#     --base-url http://127.0.0.1:3425/v1 --model stub \
#     --protocol open_ai_compatible --no-auth --out-dir /tmp/holm-eval-smoke
#
# Security: API keys are read only from the environment variables named by the
# matrix; they are injected into request headers by the Rust binary and are never
# written to report.json / report.md or printed by this wrapper.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
cd "${ROOT_DIR}"

usage() {
  cat <<'USAGE'
holm-eval live runner (scripts/run-live-eval.sh)

All flags are forwarded to `cargo run -p holm-eval --`.

Case selection
  --cases <path>           Golden cases JSON matching §1.2.1
                           (default: evals/golden_cases_v2.json)
  --filter <substring>    Run only case ids/categories containing substring
  --seeds-dir <path>       Seed island JSON directory (default: seeds)

Model source (choose one)
  --matrix <path>          Model matrix JSON
                           (default: evals/model_matrix.json, else
                           evals/model_matrix.example.json)
  --base-url <url>         Quick single-model endpoint
                           (e.g. http://127.0.0.1:3425/v1)
  --model <id>             Model id for quick mode
  --protocol <name>        open_ai_compatible | anthropic_messages |
                           gemini_generate_content (aliases: openai_compatible,
                           anthropic, gemini)
  --label <name>           Label for a quick-mode model

Execution / output
  --concurrency <n>        Worker threads (default 4)
  --timeout-secs <n>       Per-case wall-clock budget (default 90)
  --out-dir <path>         Report directory (default evals/reports/<UTC stamp>)

Credentials / network
  --api-key-env <NAME>     Env var holding the key (overrides the matrix)
  --skip-unconfigured      Skip entries whose key env is unset (wrapper default)
  --strict-env             Require every configured key env var
  --no-auth                Send no Authorization header (local Ollama)
  --no-proxy               Force direct connections for every model
  --ca-bundle <pem>        Extra trusted PEM roots (enterprise gateways)

  -h, --help               Show this wrapper help
  --cli-help               Show the full holm_eval Rust CLI help

Environment variables
  MAGPIE_BASE_URL          Override the local Magpie gateway URL
  MAGPIE_API_KEY           Bearer key for Magpie (the local gateway also accepts
                           the placeholder token "magpie" when this is unset)
  OPENAI_API_KEY           Key for api.openai.com
  ANTHROPIC_API_KEY        Key for api.anthropic.com
  GEMINI_API_KEY           Key for generativelanguage.googleapis.com
  HTTP_PROXY / HTTPS_PROXY Honoured for non-loopback endpoints unless --no-proxy

Examples
  ./scripts/run-live-eval.sh
  ./scripts/run-live-eval.sh --filter v2_01_l1_copy --concurrency 1
  ./scripts/run-live-eval.sh --matrix evals/model_matrix.json --strict-env

The authoritative flag reference is: cargo run -p holm-eval -- --help
USAGE
}

# Intercept help before paying for a Cargo build.
for arg in "$@"; do
  case "${arg}" in
    -h|--help)
      usage
      exit 0
      ;;
    --cli-help)
      exec cargo run -p holm-eval -- --help
      ;;
  esac
done

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo not found on PATH; install the Rust toolchain (rust-toolchain.toml)" >&2
  exit 127
fi

# Scan arguments for the presence of flags that change our default injection.
# This is token-only (a separate value does not matter for presence checks).
HAS_MATRIX=0
HAS_BASE_URL=0
HAS_CASES=0
HAS_STRICT_ENV=0
HAS_SKIP=0
for arg in "$@"; do
  case "${arg}" in
    --matrix|--matrix=*) HAS_MATRIX=1 ;;
    --base-url|--base-url=*) HAS_BASE_URL=1 ;;
    --cases|--cases=*) HAS_CASES=1 ;;
    --strict-env) HAS_STRICT_ENV=1 ;;
    --skip-unconfigured) HAS_SKIP=1 ;;
  esac
done

# Convenience defaults. User arguments are appended AFTER these so that the
# Rust parser's last-wins semantics let callers override any default.
DEFAULTS=()
if [ "${HAS_MATRIX}" -eq 0 ] && [ "${HAS_BASE_URL}" -eq 0 ]; then
  if [ -f "${ROOT_DIR}/evals/model_matrix.json" ]; then
    DEFAULTS+=(--matrix "${ROOT_DIR}/evals/model_matrix.json")
  else
    DEFAULTS+=(--matrix "${ROOT_DIR}/evals/model_matrix.example.json")
  fi
fi
if [ "${HAS_SKIP}" -eq 0 ] && [ "${HAS_STRICT_ENV}" -eq 0 ]; then
  DEFAULTS+=(--skip-unconfigured)
fi

# The 20-case golden set is owned by WS-A and may not be present on every
# parallel worktree. Warn early; the Rust binary emits the authoritative error.
if [ "${HAS_CASES}" -eq 0 ] && [ ! -f "${ROOT_DIR}/evals/golden_cases_v2.json" ]; then
  echo "note: evals/golden_cases_v2.json is absent (WS-A deliverable)." >&2
  echo "      Pass --cases <file>; offline fixtures live under crates/holm-eval/tests/fixtures/." >&2
fi

# `${arr[@]+...}` guards empty arrays against bash 3.2 `set -u` (unbound).
exec cargo run -p holm-eval -- ${DEFAULTS[@]+"${DEFAULTS[@]}"} "$@"
