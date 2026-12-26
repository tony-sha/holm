# Evaluation Reports

This directory stores local output from `scripts/run-live-eval.sh` and `cargo run -p holm-eval --`.

Each live run writes a timestamped subdirectory containing:

- `report.json`: structured per-case metrics, attempt counts, and redacted diagnostics.
- `report.md`: human-readable summary of Pass@1, Pass@Heal5, safety checks, and latency.

## Running Evaluations Locally

```bash
# Offline deterministic harness (zero network, CI-gated)
cargo test -p holm-eval

# Live single-model evaluation against a local OpenAI-compatible gateway
./scripts/run-live-eval.sh \
  --base-url http://127.0.0.1:3425/v1 \
  --model <model-id> \
  --protocol open_ai_compatible

# Live multi-model matrix
cp evals/model_matrix.example.json evals/model_matrix.json
./scripts/run-live-eval.sh --matrix evals/model_matrix.json --concurrency 4
```

API keys are read only from environment variables named in the matrix and are never written into `report.json` or `report.md`.
